//! A short-lived guard for one passage prepared in the editor. Persist the
//! visible excerpt in chat, never the rest of the buffer or its edit scope.
use super::{Attachment, PermissionMode, TEXT_LIMIT};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Revise,
    Explain,
    Academic,
}

#[derive(Clone, Debug)]
pub struct Passage {
    pub path: String,
    range: Range<usize>,
    source: [u8; 32],
    intent: Intent,
}

impl Passage {
    pub fn pin(
        label: String,
        path: &str,
        buffer: &str,
        range: Range<usize>,
        intent: Intent,
    ) -> Result<Attachment> {
        let text = buffer.get(range.clone()).unwrap_or_default();
        ensure!(
            !text.trim().is_empty(),
            "Select a passage in the editor first."
        );
        ensure!(text.len() <= TEXT_LIMIT, "Select at most 512 KiB of text.");
        let mut pin = Attachment::text(label, text.into());
        pin.passage = Some(Self {
            path: path.into(),
            range,
            source: Sha256::digest(buffer).into(),
            intent,
        });
        Ok(pin)
    }

    pub fn academic(&self) -> bool {
        self.intent == Intent::Academic
    }

    pub fn permission(&self, mode: PermissionMode) -> PermissionMode {
        if self.intent == Intent::Explain || mode == PermissionMode::ReadOnly {
            PermissionMode::ReadOnly
        } else {
            PermissionMode::AskForApproval
        }
    }

    pub fn current(&self, source: &str) -> Result<()> {
        ensure!(
            <[u8; 32]>::from(Sha256::digest(source)) == self.source,
            "{} changed since selection. Remove the excerpt and select it again.",
            self.path
        );
        Ok(())
    }

    pub fn check(&self, path: &str, before: &str, after: &str) -> Result<()> {
        ensure!(
            self.intent != Intent::Explain && path == self.path,
            "Only the selected passage may be revised."
        );
        // Editor offsets are UTF-8 byte positions in logical lines. Edit
        // already translates replacement line breaks to the file convention.
        let before = before.replace("\r\n", "\n");
        let after = after.replace("\r\n", "\n");
        self.current(&before)?;
        let prefix = &before[..self.range.start];
        let suffix = &before[self.range.end..];
        ensure!(
            after
                .strip_prefix(prefix)
                .and_then(|s| s.strip_suffix(suffix))
                .is_some(),
            "Keep every character outside the selection unchanged."
        );
        if self.academic() {
            ensure!(
                crate::review::academic::preserves_terms(
                    &before[self.range.clone()],
                    &after[prefix.len()..after.len() - suffix.len()]
                ),
                "Keep terminology, numbers, units and qualifications intact. Discuss changes in meaning separately."
            );
        }
        ensure!(
            crate::latex::preserves_markup(&before, &after),
            "Preserve LaTeX commands, citations, labels, comments and mathematics verbatim."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::PermissionMode::*;

    #[test]
    fn scope_is_transient_and_cannot_elevate_permissions() -> Result<()> {
        let pin = Passage::pin(
            "@p.tex:1:1-1:2".into(),
            "p.tex",
            "a secret",
            0..1,
            Intent::Explain,
        )?;
        let p = pin.passage.as_ref().unwrap();
        assert_eq!(p.permission(FullAccess), ReadOnly);
        assert!(p.check("p.tex", "a secret", "b secret").is_err());
        let history = serde_json::to_string(&pin)?;
        assert!(!history.contains("secret") && !history.contains("passage"));
        assert!(
            serde_json::from_str::<Attachment>(&history)?
                .passage
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn academic_edit_rejects_changes_to_evidence() -> Result<()> {
        let text = r"The RNA samples may shows a 12 mg shift in $e^2$ \cite{study}.";
        let p = Passage::pin(
            "@a.tex".into(),
            "a.tex",
            text,
            0..text.len(),
            Intent::Academic,
        )?
        .passage
        .unwrap();
        p.check("a.tex", text, &text.replace("shows", "show"))?;
        for (old, new) in [
            ("RNA", "DNA"),
            ("may ", ""),
            ("12", "11"),
            ("mg", "kg"),
            ("e^2", "e^3"),
            ("study", "other"),
        ] {
            assert!(
                p.check("a.tex", text, &text.replace(old, new)).is_err(),
                "{old}"
            );
        }
        Ok(())
    }

    #[test]
    fn only_prose_inside_the_original_selection_can_change() -> Result<()> {
        let body = r"Chúng tôi dùng \emph{X}, \parencite[p. 4]{foo} and $α^2$.";
        let file = format!("Đầu\n{body}\nEnd");
        let at = file.find(body).unwrap();
        let p = Passage::pin(
            "excerpt".into(),
            "paper.tex",
            &file,
            at..at + body.len(),
            Intent::Revise,
        )?
        .passage
        .unwrap();
        assert_eq!(p.permission(FullAccess), AskForApproval);
        assert_eq!(p.permission(ReadOnly), ReadOnly);
        let revised = file.replace("Chúng tôi dùng", "We use");
        p.check(
            "paper.tex",
            &file.replace('\n', "\r\n"),
            &revised.replace('\n', "\r\n"),
        )?;
        assert!(p.check("other.tex", &file, &revised).is_err());
        assert!(p.check("paper.tex", &revised, &file).is_err());
        for s in ["Đầu", "End", "emph", "foo", "α", "p. 4"] {
            assert!(
                p.check("paper.tex", &file, &revised.replace(s, "new"))
                    .is_err(),
                "{s}"
            );
        }
        Ok(())
    }
}
