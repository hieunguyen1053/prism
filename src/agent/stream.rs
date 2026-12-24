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
    text: String,
    items: BTreeMap<u64, Value>,
    chat: BTreeMap<u64, Call>,
    finish_reason: Option<String>,
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

impl Stream {
    pub fn new(images: bool) -> Self {
        Self {
            images,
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
            let code = [
                &value["response"]["error"]["code"],
                &value["error"]["code"],
                &value["code"],
            ]
            .into_iter()
            .find_map(Value::as_str);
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
                "response.output_item.added" | "response.output_item.done" => {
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
                    // Some compatible gateways only send the final output.
                    if self.text.is_empty() {
                        let mut text = String::new();
                        for item in self.items.values().filter(|item| item["type"] == "message") {
                            for part in item["content"].as_array().into_iter().flatten() {
                                if part["type"] == "output_text" {
                                    text.push_str(string(&part["text"]));
                                }
                                if part["type"] == "refusal" {
                                    text.push_str(string(&part["refusal"]));
                                }
                            }
                        }
                        self.delta(&text, &mut events);
                    }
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
            let mut s = Stream::new(images);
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
