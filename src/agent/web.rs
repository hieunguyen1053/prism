//! Provider-hosted web search. Only visible queries, URLs and cited text
//! belong in chat. Provider IDs and encrypted output remain in turn history.
use super::*;
use url::Url;

pub(super) const FAILED: &str = "web_search failed. Check whether this model and provider allow web search, or turn off Web search in Settings → Integrations.";

pub(super) fn rejected(error: &Value, tool_index: usize) -> bool {
    let param = error["param"].as_str().unwrap_or_default();
    let tool = format!("tools[{tool_index}]");
    let dotted = format!("tools.{tool_index}");
    [tool, dotted].iter().any(|key| {
        param
            .strip_prefix(key)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('.'))
    }) || ["code", "param", "message", "detail"]
        .into_iter()
        .any(|key| {
            error[key].as_str().is_some_and(|text| {
                let text = text.to_ascii_lowercase();
                text.contains("web_search") || text.contains("web search")
            })
        })
}

fn public_url(raw: &str) -> Option<Url> {
    if raw.len() > 4096 || raw.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

pub(super) fn activity(item: &Value) -> Event {
    let action = &item["action"];
    let mut lines = vec![];
    match action["type"].as_str() {
        Some("open_page" | "find_in_page") => {
            if let Some(url) = action["url"].as_str().and_then(public_url) {
                lines.push(url.to_string());
            }
            if let Some(pattern) = action["pattern"].as_str() {
                lines.push(pattern.to_owned());
            }
        }
        _ => {
            for query in action["queries"]
                .as_array()
                .into_iter()
                .flatten()
                .chain([&action["query"]])
                .filter_map(Value::as_str)
                .take(20)
            {
                if !query.trim().is_empty() && !lines.iter().any(|q| q == query) {
                    lines.push(query.to_owned());
                }
            }
        }
    }
    let mut detail = lines.join("\n");
    detail.truncate(detail.floor_char_boundary(12_000));
    let label = detail.lines().next().unwrap_or_default();
    let title = format!("web_search  {}", &label[..label.floor_char_boundary(240)]);
    Event::Action(title.trim_end().to_owned(), detail)
}

fn citation(annotation: &Value) -> Option<(&Value, Url)> {
    if annotation["type"] != "url_citation" {
        return None;
    }
    let data = annotation.get("url_citation").unwrap_or(annotation);
    Some((data, public_url(data["url"].as_str()?)?))
}

/// Responses normally supplies inline Markdown already. For providers that
/// only send annotations, add links after the cited text using character
/// offsets. Never remove manuscript text based on provider-supplied indices.
pub(super) fn linked_text(text: &str, annotations: &[Value]) -> Option<String> {
    let mut links = Vec::new();
    for (data, url) in annotations.iter().filter_map(citation).take(128) {
        let raw = data["url"].as_str()?;
        if text.contains(&format!("]({raw})")) || text.contains(&format!("](<{raw}>)")) {
            continue;
        }
        let end = data["end_index"].as_u64().unwrap_or(u64::MAX);
        let host = url.host_str()?.trim_matches(['[', ']']);
        let link = format!(" [{host}](<{url}>)");
        if !links.contains(&(end, link.clone())) {
            links.push((end, link));
        }
    }
    if links.is_empty() {
        return None;
    }
    links.sort_by_key(|(end, _)| *end);
    let mut chars = text.chars();
    let mut output = String::with_capacity(text.len());
    let mut position = 0u64;
    for (end, link) in links {
        output.extend(chars.by_ref().take((end - position) as usize));
        output.push_str(&link);
        position = end;
    }
    output.extend(chars);
    Some(output)
}

/// Chat Completions adapters may silently ignore web_search_options. Require
/// citations before treating a second model answer as web evidence.
pub(super) fn chat_output(response: &Value) -> Result<Output> {
    let choice = &response["choices"][0];
    let message = &choice["message"];
    ensure!(
        choice["finish_reason"] == "stop" && response["error"].is_null(),
        FAILED
    );
    let text = message["content"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .context(FAILED)?;
    let annotations = message["annotations"].as_array().context(FAILED)?;
    ensure!(annotations.iter().any(|a| citation(a).is_some()), FAILED);
    let linked = linked_text(text, annotations).unwrap_or_else(|| text.to_owned());
    Ok(Output::text(actions::shortened(linked)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citations_keep_unicode_and_filter_unsafe_urls_and_duplicates() {
        let url = "https://example.org/paper";
        let note = json!({"type":"url_citation","url":url,"end_index":3});
        let other = json!({"type":"url_citation","url_citation":{"url":"https://b.example","end_index":999}});
        let text = "Đề📄 mới.";
        let linked = linked_text(text, &[note.clone(), note.clone(), other]).unwrap();
        assert_eq!(
            linked,
            "Đề📄 [example.org](<https://example.org/paper>) mới. [b.example](<https://b.example/>)"
        );
        assert!(linked_text(&linked, std::slice::from_ref(&note)).is_none());
        assert!(linked_text(&format!("[paper]({url})"), &[note]).is_none());
        for url in [
            "javascript:alert(1)",
            "file:///tmp/private",
            "https://u:k@example.org/",
            "https://a.org/\nmore",
        ] {
            assert!(linked_text(text, &[json!({"type":"url_citation","url":url})]).is_none());
        }
    }

    #[test]
    fn activity_only_shows_search_terms_or_public_page_details() {
        for (action, expected) in [
            (
                json!({"type":"search","query":"two","queries":["one","two"]}),
                "one\ntwo",
            ),
            (
                json!({"type":"open_page","url":"https://example.org"}),
                "https://example.org/",
            ),
            (
                json!({"type":"find_in_page","pattern":"p. 9","url":"https://example.org/paper"}),
                "https://example.org/paper\np. 9",
            ),
        ] {
            let item = json!({"action":action, "id":"internal", "encrypted_content":"secret"});
            let Event::Action(label, detail) = activity(&item) else {
                panic!()
            };
            assert_eq!(detail, expected);
            assert_eq!(
                label,
                format!("web_search  {}", expected.lines().next().unwrap())
            );
        }
        assert!(rejected(&json!({"param":"tools.3.type"}), 3));
        assert!(!rejected(&json!({"param":"tools.30.type"}), 3));
    }
}
