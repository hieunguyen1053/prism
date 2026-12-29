//! Bundled actions are independent of files in the user's skill directories.
//! Only the author's selected sources can be read by a scoped request.
use super::{Attachment, Message, PermissionMode, Skill};
use crate::{
    bibliography,
    project::{self, Kind},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

#[cfg(any(test, feature = "visual-tests"))]
pub mod fixtures;
pub mod journal;
pub mod reviewer;
pub mod verification;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Literature,
    Verification,
    Reviewer,
    Journal,
}

pub const ACTIONS: &[Builtin] = &[
    Builtin::Literature,
    Builtin::Verification,
    Builtin::Reviewer,
    Builtin::Journal,
];

impl Builtin {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Literature => tr!("research.literature"),
            Self::Verification => tr!("selection.verification"),
            Self::Journal => tr!("research.journal"),
            Self::Reviewer => tr!("research.reviewer"),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Literature => "Literature Review",
            Self::Verification => "Citation Verification",
            Self::Journal => "Journal Formatting",
            Self::Reviewer => "AI Reviewer",
        }
    }

    pub fn instructions(self) -> &'static str {
        match self {
            Self::Literature => include_str!("research/literature.md"),
            Self::Verification => include_str!("research/verification.md"),
            Self::Journal => include_str!("research/journal.md"),
            Self::Reviewer => include_str!("research/reviewer.md"),
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Self::Journal => {
                "Adapt this manuscript to the attached journal guidelines. Preserve scientific content. Propose one preamble edit for review and check compilation after approval."
            }
            Self::Reviewer => {
                "Review the selected manuscript. Prioritize concerns about the argument, methods, evidence and limitations. Identify missing material and anchor each suggested improvement to a section, location or excerpt. Leave the manuscript unchanged."
            }
            Self::Verification => {
                "Check how well the cited sources support this claim. Give a verdict and a traceable location for each citation."
            }
            Self::Literature => {
                "Compare the selected studies. Where do their findings disagree, and how might differences in methods or limitations explain the results?"
            }
        }
    }

    pub fn skill(self) -> Skill {
        Skill {
            name: self.title().into(),
            slash: String::new(),
            builtin: Some(self),
            description: self.prompt().into(),
            instructions: self.instructions().into(),
        }
    }

    pub fn pin(self) -> Attachment {
        Attachment {
            label: format!("Skill · {}", self.title()),
            builtin: Some(self),
            ..Default::default()
        }
    }

    pub fn permission(self, current: PermissionMode) -> PermissionMode {
        if self == Self::Journal && current != PermissionMode::ReadOnly {
            return PermissionMode::AskForApproval;
        }
        PermissionMode::ReadOnly
    }

    pub fn tools(self) -> Vec<String> {
        if self == Self::Journal {
            return ["Read", "Edit", "request_user_input"]
                .map(String::from)
                .to_vec();
        }
        ["Read", "request_user_input"].map(String::from).to_vec()
    }

    pub fn validate(self, pins: &[Attachment], prompt: &str) -> Result<()> {
        if self == Self::Journal {
            return journal::validate(pins);
        }
        if self == Self::Reviewer {
            ensure!(
                pins.iter().any(|p| p.source()
                    && !p.unavailable
                    && (!p.text.trim().is_empty() || p.image.is_some() || !p.inline.is_empty())),
                "Select manuscript text or add a readable document for review."
            );
            return Ok(());
        }
        if self == Self::Verification {
            return verification::validate(pins, prompt);
        }
        ensure!(
            pins.iter().any(Attachment::source),
            "Select papers with @ or Add sources before sending a literature review."
        );
        Ok(())
    }
}

impl Attachment {
    pub fn source(&self) -> bool {
        self.builtin.is_none() && !self.label.starts_with("Skill · ")
    }

    pub fn unreadable(label: String) -> Self {
        Self {
            label: format!("Unreadable · {label}"),
            text: "No readable content was obtained. Identify this source as unavailable.".into(),
            unavailable: true,
            ..Self::default()
        }
    }

    fn file_path(&self) -> Option<&str> {
        self.project_file
            .as_deref()
            .or(self.external_file.as_deref())
            .or_else(|| self.reference.as_ref().map(|r| r.alias.as_str()))
    }
}

impl Message {
    pub fn builtin(&self) -> Option<Builtin> {
        self.context.iter().find_map(|p| p.builtin)
    }

    pub fn permits_source(&self, rel: &str) -> bool {
        self.context
            .iter()
            .any(|p| p.source() && !p.unavailable && p.file_path() == Some(rel))
    }
}

/// Collect matching records outside the GUI thread.
/// Only matched citation fields are sent. Never follow a bibliography's
/// file link to open another file, even if the link is absolute.
pub fn records(root: &Path) -> Result<Vec<bibliography::Record>> {
    records_with(root, &project::scan(root)?, Default::default())
}

fn records_with(
    root: &Path,
    inventory: &[project::Entry],
    mut buffers: bibliography::Files,
) -> Result<Vec<bibliography::Record>> {
    let mut budget: u64 = 16 * 1024 * 1024;
    for entry in inventory.iter().filter(|e| e.kind == Kind::Bib) {
        ensure!(
            entry.size <= budget,
            "The project bibliography is too large to resolve reliably."
        );
        budget -= entry.size;
        if !buffers.contains_key(&entry.rel) {
            buffers.insert(entry.rel.clone(), project::read(root, &entry.rel)?);
        }
    }
    Ok(bibliography::catalog(&buffers))
}

fn matches_record(record: &bibliography::Record, file: &str) -> bool {
    let name = Path::new(file);
    if name
        .file_stem()
        .is_some_and(|stem| stem == record.key.as_str())
    {
        return true;
    }
    let fields = bibliography::fields(&record.raw);
    fields.get("file").is_some_and(|files| {
        files.split(';').any(|path| {
            let path = path
                .trim()
                .strip_suffix(":PDF")
                .unwrap_or(path.trim())
                .trim_start_matches(':');
            let path = path.replace('\\', "/");
            path.trim_start_matches("./") == file
        })
    })
}

pub fn manifest(root: &Path, message: &Message) -> Result<Value> {
    if message.builtin() == Some(Builtin::Journal) {
        return journal::scope(message);
    }
    if message.builtin() == Some(Builtin::Reviewer) {
        return Ok(reviewer::scope(message));
    }
    let records = records(root);
    let sources = message.context.iter().filter(|p| p.source()).map(|p|{
        let name = p.project_file.as_deref().unwrap_or(&p.label);
        let mut info = json!({
            "attachment": p.label,
            "file_path": p.file_path(),
            "status": if p.unavailable {"unreadable"} else if name.ends_with(".bib") {"metadata only"} else {"selected"},
        });
        if let Ok(records) = &records {
            let mut matches = records.iter().filter(|r| matches_record(r,name));
            if let Some(r) = matches.next() {
                if matches.next().is_some() || records.iter().filter(|q|q.key==r.key).count()!=1 {
                    info["citation"] = json!("ambiguous citation key, cite the source filename");
                } else {
                    info["citation"] = json!({"key":r.key,"title":r.title,"year":r.year});
                }
            }
        }
        info
    }).collect::<Vec<_>>();
    Ok(json!({
        "selected_sources": sources,
        "bibliography": if records.is_ok() {"metadata only"} else {"unavailable, use source names"},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_skill_and_selected_keys_without_project_setup() -> Result<()> {
        let root = tempfile::tempdir()?;
        let skills = crate::conversation::skills(root.path(), None, &[]);
        assert!(
            skills
                .iter()
                .any(|s| s.name == "Literature Review" && s.instructions.contains("disagreements"))
        );
        let task = Builtin::Literature;
        assert!(task.validate(&[task.pin()], task.prompt()).is_err());
        std::fs::write(
            root.path().join("refs.bib"),
            r"@article{a, title={A}, file={papers/alpha.pdf}}
@article{b, title={B}}
@article{other, title={Private title}}",
        )?;
        let mut user = Message::new(super::super::Role::User, task.prompt());
        user.context.push(task.pin());
        for rel in ["papers/alpha.pdf", "b.docx"] {
            user.context.push(Attachment {
                label: rel.into(),
                project_file: Some(rel.into()),
                ..Default::default()
            });
        }
        user.context
            .push(Attachment::unreadable("damaged.pdf".into()));
        task.validate(&user.context, task.prompt())?;
        let data = manifest(root.path(), &user)?;
        let sources = &data["selected_sources"];
        assert_eq!(sources[0]["citation"]["key"], "a");
        assert_eq!(sources[1]["citation"]["key"], "b");
        assert_eq!(sources[2]["status"], "unreadable");
        assert!(!data.to_string().contains("Private title"));
        assert!(user.permits_source("papers/alpha.pdf"));
        assert!(!user.permits_source("other.pdf"));
        std::fs::write(
            root.path().join("dupe.bib"),
            "@article{a,title={Different}}",
        )?;
        let duplicate = manifest(root.path(), &user)?;
        assert!(
            duplicate["selected_sources"][0]["citation"]
                .as_str()
                .unwrap()
                .contains("ambiguous")
        );
        Ok(())
    }
}
