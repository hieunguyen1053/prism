//! SSE transport framing and the two model protocols. We only dispatch tools
//! after a complete model response, never on partial JSON or a broken stream.
use super::*;
use std::collections::BTreeMap;

const MAX_FRAME: usize = 16 * 1024 * 1024;
pub(super) const INCOMPLETE: &str = "The connection closed before the response was complete.";

#[derive(Default)]
pub(super) struct Frames {
    line: Vec<u8>,
    data: Vec<u8>,
    event: String,
    cr: bool,
}
impl Frames {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
        let mut frames = Vec::new();
        for &b in chunk {
            if self.cr && b == b'\n' {
                self.cr = false;
                continue;
            }
            self.cr = b == b'\r';
            if b != b'\n' && !self.cr {
                ensure!(
                    self.line.len() + self.data.len() < MAX_FRAME,
                    "Model event exceeds 16 MB"
                );
                self.line.push(b);
                continue;
            }
            if self.line.is_empty() {
                if !self.data.is_empty() {
                    frames.push((
                        std::mem::take(&mut self.event),
                        std::mem::take(&mut self.data),
                    ));
                }
                self.event.clear();
            } else if let Some(value) = self.line.strip_prefix(b"data:") {
                if !self.data.is_empty() {
                    self.data.push(b'\n');
                }
                self.data
                    .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            } else if let Some(value) = self.line.strip_prefix(b"event:") {
                self.event = String::from_utf8_lossy(value).trim().to_owned();
            }
            self.line.clear();
        }
        Ok(frames)
    }
}

#[derive(Debug, Default)]
pub(super) struct Call {
    pub id: String,
    pub name: String,
    pub args: String,
}

#[derive(Default, Debug)]
pub(super) struct Sample {
    pub items: Vec<Value>,
    pub calls: Vec<Call>,
}

#[derive(Default)]
pub(super) struct Stream {
    pub done: bool,
    images: bool,
    web_index: Option<usize>,
    web_done: HashSet<u64>,
    annotations: BTreeMap<(u64, u64), Vec<Value>>,
    text: String,
    items: BTreeMap<u64, Value>,
    chat: BTreeMap<u64, Call>,
    finish_reason: Option<String>,
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

impl Stream {
    pub fn new(images: bool, web_index: Option<usize>) -> Self {
        Self {
            images,
            web_index,
            ..Self::default()
        }
    }
    pub fn accept(
        &mut self,
        event: &str,
        data: &[u8],
        responses: bool,
        plan: bool,
    ) -> Result<Vec<Event>> {
        if data == b"[DONE]" {
            if !responses {
                self.done = true;
            }
            return Ok(Vec::new());
        }
        let value: Value = serde_json::from_slice(data)
            .map_err(|_| anyhow::anyhow!("Malformed model stream event"))?;
        let kind = value["type"].as_str().unwrap_or(event);
        if matches!(kind, "response.failed" | "response.incomplete" | "error")
            || !value["error"].is_null()
        {
            let error = value["response"]
                .get("error")
                .or_else(|| value.get("error"))
                .unwrap_or(&value);
            let code = [
                &value["response"]["error"]["code"],
                &value["error"]["code"],
                &value["code"],
            ]
            .into_iter()
            .find_map(Value::as_str);
            if !(plan && super::model::plan_limit(code))
                && self.web_index.is_some_and(|i| web::rejected(error, i))
            {
                bail!(web::FAILED);
            }
            bail!(
                "{}",
                super::model::public_error(
                    None,
                    code,
                    plan,
                    self.images && kind != "response.incomplete"
                )
            );
        }
        let mut events = Vec::new();
        let mut usage = &value["usage"];
        if responses {
            let index = value["output_index"].as_u64().unwrap_or(0);
            match kind {
                "response.output_text.delta" | "response.refusal.delta" => {
                    self.delta(string(&value["delta"]), &mut events)
                }
                "response.output_text.annotation.added"
                    if value["annotation"]["type"] == "url_citation" =>
                {
                    let part = value["content_index"].as_u64().unwrap_or(0);
                    self.annotations
                        .entry((index, part))
                        .or_default()
                        .push(value["annotation"].clone());
                }
                "response.web_search_call.in_progress" | "response.web_search_call.searching" => {
                    ensure!(self.web_index.is_some(), "Unexpected web_search call");
                    if !self.web_done.contains(&index) {
                        events.push(Event::Activity(vec!["web_search".into()]));
                    }
                }
                "response.web_search_call.failed" => bail!(web::FAILED),
                "response.web_search_call.completed" => {
                    ensure!(self.web_index.is_some(), "Unexpected web_search call");
                    // Some gateways omit output_item.done. Wait for the final
                    // item to obtain its action before emitting the activity.
                    if let Some(item) = self.items.get_mut(&index)
                        && item["type"] == "web_search_call"
                        && matches!(item["status"].as_str(), Some("in_progress" | "searching"))
                    {
                        item["status"] = json!("completed");
                    }
                }
                "response.output_item.added" | "response.output_item.done" => {
                    let item = &value["item"];
                    if item["type"] == "web_search_call" {
                        ensure!(self.web_index.is_some(), "Unexpected web_search call");
                        if kind == "response.output_item.done" {
                            self.complete_search(index, item, &mut events)?;
                        } else {
                            events.push(Event::Activity(vec!["web_search".into()]));
                        }
                    }
                    self.items.insert(index, value["item"].clone());
                }
                "response.function_call_arguments.delta" => {
                    let item = self
                        .items
                        .get_mut(&index)
                        .context("Missing function call")?;
                    let args = item
                        .get_mut("arguments")
                        .context("Missing function arguments")?;
                    if let Value::String(args) = args {
                        args.push_str(string(&value["delta"]));
                    }
                }
                "response.function_call_arguments.done" if value["arguments"].is_string() => {
                    let item = self
                        .items
                        .get_mut(&index)
                        .context("Missing function call")?;
                    item["arguments"] = value["arguments"].clone();
                }
                "response.completed" => {
                    let response = &value["response"];
                    ensure!(
                        response["status"]
                            .as_str()
                            .is_none_or(|status| status == "completed"),
                        "{INCOMPLETE}"
                    );
                    if let Some(items) = response["output"].as_array()
                        && !items.is_empty()
                    {
                        self.items = items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| (i as u64, item.clone()))
                            .collect();
                    }
                    self.complete_output(&mut events)?;
                    usage = &response["usage"];
                    self.done = true;
                }
                _ => {}
            }
        } else {
            for choice in value["choices"].as_array().into_iter().flatten() {
                if choice["index"].as_u64().unwrap_or(0) != 0 {
                    continue;
                }
                let delta = &choice["delta"];
                self.delta(string(&delta["content"]), &mut events);
                self.delta(string(&delta["refusal"]), &mut events);
                for piece in delta["tool_calls"].as_array().into_iter().flatten() {
                    let index = piece["index"].as_u64().unwrap_or(0);
                    let call = self.chat.entry(index).or_default();
                    call.id.push_str(string(&piece["id"]));
                    call.name.push_str(string(&piece["function"]["name"]));
                    call.args.push_str(string(&piece["function"]["arguments"]));
                }
                if let Some(reason) = choice["finish_reason"].as_str() {
                    self.finish_reason = Some(reason.to_owned());
                }
            }
        }
        if let Some(tokens) = usage["total_tokens"].as_u64() {
            let limit = value["response"]["context_window"]
                .as_u64()
                .unwrap_or_default();
            events.push(Event::Usage(tokens, limit));
        }
        Ok(events)
    }
    fn delta(&mut self, text: &str, events: &mut Vec<Event>) {
        if !text.is_empty() {
            self.text.push_str(text);
            events.push(Event::Text(text.to_owned()));
        }
    }

    fn complete_search(&mut self, index: u64, item: &Value, events: &mut Vec<Event>) -> Result<()> {
        ensure!(self.web_index.is_some(), "Unexpected web_search call");
        ensure!(
            item["status"].as_str().is_none_or(|s| s == "completed"),
            web::FAILED
        );
        if self.web_done.insert(index) {
            events.push(web::activity(item));
        }
        Ok(())
    }

    // Compatible gateways may only send the final output. Keep the raw wire
    // items for replay, adding missing citation links only to visible text.
    fn complete_output(&mut self, events: &mut Vec<Event>) -> Result<()> {
        let mut original = String::new();
        let mut text = String::new();
        let items = std::mem::take(&mut self.items);
        for (&index, item) in &items {
            if item["type"] == "web_search_call" {
                self.complete_search(index, item, events)?;
            }
            if item["type"] != "message" {
                continue;
            }
            for (part_index, part) in item["content"].as_array().into_iter().flatten().enumerate() {
                if part["type"] == "refusal" {
                    original.push_str(string(&part["refusal"]));
                    text.push_str(string(&part["refusal"]));
                } else if part["type"] == "output_text" {
                    let raw = string(&part["text"]);
                    original.push_str(raw);
                    let annotations = part["annotations"]
                        .as_array()
                        .filter(|a| !a.is_empty())
                        .or_else(|| self.annotations.get(&(index, part_index as u64)));
                    if let Some(linked) = annotations.and_then(|a| web::linked_text(raw, a)) {
                        text.push_str(&linked);
                    } else {
                        text.push_str(raw);
                    }
                }
            }
        }
        self.items = items;
        if self.text.is_empty() {
            self.delta(&text, events);
        } else if !original.is_empty() && self.text.ends_with(&original) && text != original {
            events.push(Event::Citations {
                original,
                linked: text,
            });
        } else if original.is_empty()
            && self.annotations.len() == 1
            && let Some(linked) =
                web::linked_text(&self.text, self.annotations.values().next().unwrap())
        {
            events.push(Event::Citations {
                original: self.text.clone(),
                linked,
            });
        }
        Ok(())
    }

    pub fn finish(self, responses: bool) -> Result<Sample> {
        ensure!(self.done, "{INCOMPLETE}");
        let mut sample = Sample::default();
        if responses {
            for mut item in self.items.into_values() {
                match string(&item["type"]) {
                    "function_call" => {
                        ensure!(
                            item["namespace"].is_null() || item["namespace"] == "prism",
                            "Unknown tool namespace"
                        );
                        ensure!(
                            item["status"].as_str().is_none_or(|s| s == "completed"),
                            "{INCOMPLETE}"
                        );
                        sample.calls.push(Call {
                            id: string(&item["call_id"]).into(),
                            name: string(&item["name"]).into(),
                            args: string(&item["arguments"]).into(),
                        });
                    }
                    "web_search_call" => {
                        // The provider executed this item. Preserve the full
                        // action for the next request without a function reply.
                        sample.items.push(item);
                        continue;
                    }
                    "reasoning" | "message" => {}
                    _ => continue,
                }
                // Replay stateless output (including encrypted reasoning) inline.
                if let Some(map) = item.as_object_mut() {
                    map.remove("id");
                }
                sample.items.push(item);
            }
        } else {
            ensure!(
                matches!(self.finish_reason.as_deref(), Some("stop" | "tool_calls")),
                "{INCOMPLETE}"
            );
            sample.calls = self.chat.into_values().collect();
            let mut assistant = json!({"role":"assistant","content":self.text});
            if !sample.calls.is_empty() {
                assistant["tool_calls"] = Value::Array(sample.calls.iter().map(|call|json!({
                    "id":call.id,"type":"function","function":{"name":call.name,"arguments":call.args}
                })).collect());
            }
            sample.items.push(assistant);
        }
        ensure!(
            !sample.calls.is_empty() || !self.text.trim().is_empty(),
            "Empty response from model"
        );
        ensure!(sample.calls.len() <= 128, "Too many tools in one response");
        for call in &sample.calls {
            ensure!(
                !call.id.is_empty() && !call.name.is_empty(),
                "Missing tool name or call ID"
            );
        }
        Ok(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_stream_accepts_final_only_items_and_separate_annotation_events() -> Result<()> {
        let url = json!({"type":"url_citation", "url":"https://source.example/a", "end_index":1});
        let search = json!({"type":"web_search_call", "status":"completed", "id":"ws_42",
            "action":{"type":"search","query":"example"}});
        let msg = json!({"type":"message", "role":"assistant", "content":[
            {"type":"output_text", "text":"A", "annotations":[url]},
            {"type":"output_text", "text":" B"}
        ]});
        let mut stream = Stream::new(false, Some(1));
        let events = stream.accept(
            "response.completed",
            &serde_json::to_vec(&json!({
                "response":{"output":[search, msg]}
            }))?,
            true,
            true,
        )?;
        assert!(
            matches!(&events[..], [Event::Action(_, _), Event::Text(text)] if text == "A [source.example](<https://source.example/a>) B")
        );
        let sample = stream.finish(true)?;
        assert!(sample.calls.is_empty());
        assert_eq!(sample.items, [search, msg]);

        let mut stream = Stream::new(false, Some(1));
        stream.accept(
            "response.output_item.added",
            br#"{"item":{"type":"web_search_call","id":"ws","status":"in_progress"}}"#,
            true,
            true,
        )?;
        stream.accept("response.web_search_call.completed", b"{}", true, true)?;
        stream.accept(
            "response.output_text.delta",
            br#"{"output_index":1,"delta":"A B"}"#,
            true,
            true,
        )?;
        stream.accept(
            "response.output_text.annotation.added",
            &serde_json::to_vec(&json!({"output_index":1,"annotation":url}))?,
            true,
            true,
        )?;
        let events = stream.accept(
            "response.completed",
            br#"{"response":{"status":"completed"}}"#,
            true,
            true,
        )?;
        assert!(
            matches!(&events[..], [Event::Action(_, _), Event::Citations{original,linked}]
            if original == "A B" && linked == "A [source.example](<https://source.example/a>) B")
        );
        assert!(stream.finish(true)?.calls.is_empty());
        Ok(())
    }

    #[test]
    fn rejected_or_unexpected_search_cannot_invoke_local_tools() {
        for (index, event, body, expected) in [
            (
                None,
                "response.output_item.added",
                json!({"item":{"type":"web_search_call"}}),
                "Unexpected web_search call",
            ),
            (
                Some(1),
                "response.web_search_call.failed",
                json!({}),
                web::FAILED,
            ),
            (
                Some(1),
                "response.failed",
                json!({"response":{"error":{"param":"tools[1].type","message":"secret"}}}),
                web::FAILED,
            ),
            (
                Some(1),
                "response.failed",
                json!({"response":{"error":{"message":"web_search", "code":"subscription_sharing_usage_limit_exceeded"}}}),
                super::super::model::LIMIT,
            ),
            (
                Some(1),
                "response.completed",
                json!({"response":{"output":[
                    {"type":"function_call","name":"Edit","call_id":"call_x","arguments":"{}"},
                    {"type":"web_search_call","id":"ws","status":"failed"}
                ]}}),
                web::FAILED,
            ),
        ] {
            let mut stream = Stream::new(false, index);
            let failure = stream
                .accept(event, body.to_string().as_bytes(), true, true)
                .err()
                .unwrap();
            assert_eq!(failure.to_string(), expected);
            assert!(stream.finish(true).is_err());
        }
    }

    #[test]
    fn event_boundaries_can_split_utf8_crlf_and_json() -> Result<()> {
        let payload = concat!(
            ": keepalive\r\n\r\n",
            "event: response.output_text.delta\r\n",
            "data: {\"delta\":\r\n",
            "data: \"Tiếng Việt ✓\"}\r\n\r\n",
            "event: response.completed\rdata: {\"response\":{\"status\":\"completed\"}}\r\r"
        );
        let mut s = Stream::default();
        let mut frames = Frames::default();
        let mut visible = String::new();
        for byte in payload.as_bytes() {
            for (kind, data) in frames.push(&[*byte])? {
                for event in s.accept(&kind, &data, true, false)? {
                    if let Event::Text(t) = event {
                        visible.push_str(&t);
                    }
                }
            }
        }
        assert_eq!(visible, "Tiếng Việt ✓");
        assert!(s.finish(true)?.calls.is_empty());
        Ok(())
    }

    #[test]
    fn incomplete_tools_never_dispatch_and_interleaved_chat_calls_keep_their_ids() -> Result<()> {
        let start = json!({"choices":[{"delta":{"tool_calls":[
            {"index":1,"id":"b","function":{"name":"Grep","arguments":"{"}},
            {"index":0,"id":"a","function":{"name":"Read","arguments":"{\"file_"}}
        ]}}]});
        let end = json!({"choices":[{"delta":{"tool_calls":[
            {"index":0,"function":{"arguments":"path\":\"a.tex\"}"}},
            {"index":1,"function":{"arguments":"\"pattern\":\"x\"}"}}
        ]},"finish_reason":"tool_calls"}]});
        for complete in [false, true] {
            let mut s = Stream::default();
            for item in [&start, &end] {
                s.accept("", item.to_string().as_bytes(), false, false)?;
            }
            if !complete {
                assert!(s.finish(false).is_err());
                continue;
            }
            s.accept("", b"[DONE]", false, false)?;
            let sample = s.finish(false)?;
            assert_eq!(sample.calls.len(), 2);
            assert_eq!(sample.calls[0].id, "a");
            assert_eq!(sample.calls[0].args, r#"{"file_path":"a.tex"}"#);
            assert_eq!(sample.calls[1].id, "b");
            assert_eq!(sample.calls[1].args, r#"{"pattern":"x"}"#);
            assert_eq!(sample.items[0]["tool_calls"][0]["function"]["name"], "Read");
        }
        Ok(())
    }

    #[test]
    fn responses_replay_includes_only_complete_items_and_the_expected_namespace() -> Result<()> {
        let mut s = Stream::default();
        for item in [
            json!({"type":"response.output_item.done","output_index":0,"item":{"id":"rs","type":"reasoning","summary":[],"encrypted_content":"local"}}),
            json!({"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","name":"Read","namespace":"prism","call_id":"read1","arguments":""}}),
            json!({"type":"response.function_call_arguments.delta","output_index":1,"delta":"{\"file_path\":"}),
            json!({"type":"response.function_call_arguments.delta","output_index":1,"delta":"\"a.tex\"}"}),
            json!({"type":"response.completed","response":{"status":"completed"}}),
        ] {
            s.accept("", item.to_string().as_bytes(), true, true)?;
        }
        let sample = s.finish(true)?;
        assert_eq!(sample.items[0]["encrypted_content"], "local");
        assert!(sample.items[0].get("id").is_none());
        assert_eq!(sample.calls[0].args, r#"{"file_path":"a.tex"}"#);
        for (ns, status) in [("other", "completed"), ("prism", "in_progress")] {
            let item = json!({"type":"response.completed","response":{"output":[{
                "type":"function_call","namespace":ns,"status":status,
                "call_id":"call","name":"Write","arguments":"{}"
            }]}});
            let mut s = Stream::default();
            s.accept("", item.to_string().as_bytes(), true, true)?;
            assert!(s.finish(true).is_err());
        }
        Ok(())
    }

    #[test]
    fn streaming_errors_are_safe_and_actionable() {
        for (images, plan, code, hint) in [
            (true, false, "image_not_supported", "support image"),
            (
                false,
                true,
                "subscription_sharing_usage_unavailable",
                "Manage usage",
            ),
            (false, false, "unknown", "did not complete"),
        ] {
            let event = json!({"type":"response.failed","response":{"error":{"message":"local-secret","code":code}}});
            let mut s = Stream::new(images, None);
            let error = s
                .accept("", event.to_string().as_bytes(), true, plan)
                .err()
                .expect("Expected a stream error")
                .to_string();
            assert!(error.contains(hint), "{error}");
            assert!(!error.contains("local-secret"));
        }
    }
}
