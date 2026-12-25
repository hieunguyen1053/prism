//! Index only the supplied text. An excerpt is never a grant to read its file.
use super::{Attachment, Message};
use crate::{
    latex::{OutlineKind, Syntax},
    project::Kind,
};
use serde_json::{Value, json};

pub fn manuscript(label: String, text: String) -> Attachment {
    Attachment {
        evidence: true,
        ..Attachment::text(label, text)
    }
}

fn headings(text: &str) -> Vec<Value> {
    let mut headings = Vec::new();
    if text.contains('\\') {
        let syntax = Syntax::new(Kind::Tex, text.into());
        for entry in syntax
            .outline
            .iter()
            .filter(|e| matches!(e.kind, OutlineKind::Section(_)))
            .take(80)
        {
            headings.push(json!({"heading":entry.title, "line":entry.line}));
        }
    }
    if headings.is_empty() {
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            let rest = line.trim_start_matches('#');
            if line != rest && rest.starts_with(' ') {
                headings.push(json!({"heading":rest.trim(),"line":i+1}));
                if headings.len() == 80 {
                    break;
                }
            }
        }
    }
    headings
}

pub(super) fn scope(message: &Message) -> Value {
    let sources = message
        .context
        .iter()
        .filter(|p| p.source())
        .map(|pin| {
            json!({
                "attachment":pin.label, "file_path":pin.file_path(),
                "status":if pin.unavailable {"unavailable"} else {"selected"},
                "headings_in_attached_text": headings(&pin.text),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "selected_manuscript":sources,
        "locations":"Heading lines are one-based within each supplied excerpt. For PDF pages use their printed page labels in the attachment. Confirm content before reporting omissions.",
    })
}

#[cfg(any(test, feature = "visual-tests"))]
pub const SAMPLE: &str = r"\section{Methods}
We surveyed eight volunteers at one site without a comparison group.
\section{Results}
Two volunteers reported higher recall after the course.
\section{Conclusion}
The course proves that all students improve their recall.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::{Role, research::Builtin};
    #[test]
    fn selected_excerpt_is_not_an_authorization_to_open_the_manuscript() {
        let mut message = Message::new(Role::User, Builtin::Reviewer.prompt());
        message.context.push(Builtin::Reviewer.pin());
        message
            .context
            .push(manuscript("@chapter.tex:11:1-16:40".into(), SAMPLE.into()));
        let info = &scope(&message)["selected_manuscript"][0];
        assert_eq!(
            info["headings_in_attached_text"][2]["heading"],
            "Conclusion"
        );
        assert_eq!(info["headings_in_attached_text"][2]["line"], 5);
        assert!(info["file_path"].is_null());
        assert!(!message.permits_source("chapter.tex"));
        assert_eq!(headings("# Introduction\ntext\n## Methods")[1]["line"], 3);
    }
}
