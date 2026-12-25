//! Resolve keys from the editable claim. A bibliography can suggest an
//! existing item in the project's inventory, never an arbitrary file to open.
use super::{Attachment, Builtin, Kind, matches_record};
use crate::{
    bibliography, latex,
    project::{self, Entry},
    references::{
        self,
        lookup::{self, KindOfKey},
    },
};
use anyhow::{Result, ensure};
use std::{collections::HashSet, path::Path};

pub fn keys(prompt: &str) -> Vec<String> {
    let code = latex::code_only(prompt);
    let mut seen = HashSet::new();
    references::args(&code)
        .filter(|arg| {
            !arg.name.eq_ignore_ascii_case("nocite")
                && lookup::command(arg.name) == Some(KindOfKey::Citation)
        })
        .flat_map(|arg| lookup::keys(&arg, KindOfKey::Citation))
        .map(|k| k.name)
        .filter(|key| key != "*" && seen.insert(key.clone()))
        .collect()
}

fn metadata(key: &str, reason: &str) -> Attachment {
    Attachment {
        label: format!("{key} · {reason}"),
        text: format!("Citation {key}. {reason}. No source text in this attachment."),
        evidence: true,
        unavailable: true,
        ..Attachment::default()
    }
}

pub fn resolve(
    root: &Path,
    inventory: &[Entry],
    buffers: bibliography::Files,
    wanted: &[String],
    existing: &HashSet<String>,
) -> Result<Vec<Attachment>> {
    let records = super::records_with(root, inventory, buffers)?;
    let papers = inventory
        .iter()
        .filter(|e| {
            matches!(e.kind, Kind::Pdf | Kind::Document)
                || e.rel.ends_with(".md")
                || e.rel.ends_with(".txt")
        })
        .collect::<Vec<_>>();
    let mut result = Vec::new();
    let mut images = 0;
    let mut included = existing.clone();
    for key in wanted {
        let mut matches = records.iter().filter(|r| &r.key == key);
        let Some(record) = matches.next() else {
            result.push(metadata(key, "Missing key"));
            continue;
        };
        if matches.next().is_some() {
            result.push(metadata(key, "Duplicate key"));
            continue;
        }
        let mut files = papers
            .iter()
            .filter(|file| matches_record(record, &file.rel));
        let Some(file) = files.next() else {
            let mut pin = metadata(key, "Metadata only");
            pin.text
                .push_str(&format!(" Title from bibliography only — {}", record.title));
            result.push(pin);
            continue;
        };
        if files.next().is_some() {
            result.push(metadata(key, "Multiple candidate files"));
            continue;
        }
        if !included.insert(file.rel.clone()) {
            continue;
        }
        let label = format!("{key} · {}", file.rel);
        let mut pin = project::project_path(root, &file.rel)
            .and_then(|path| Attachment::file(label.clone(), &path, Some(&file.rel)))
            .unwrap_or_else(|_| Attachment::unreadable(label));
        pin.evidence = true;
        if images + pin.image_bytes() > crate::reader::MAX_IMAGES {
            pin.inline = Default::default();
            pin.text.push_str(" Use Read with a page range.");
        }
        images += pin.image_bytes();
        result.push(pin);
    }
    Ok(result)
}

pub fn validate(pins: &[Attachment], prompt: &str) -> Result<()> {
    let wanted = keys(prompt);
    let resolved = pins.iter().find_map(|p| p.resolved.as_ref());
    ensure!(
        resolved == Some(&wanted),
        "The citation keys changed. Choose Resolve to update the source list and inspect it before sending."
    );
    ensure!(
        !wanted.is_empty() || pins.iter().any(|p| p.source() && !p.evidence),
        "Add a citation to your claim or attach the full text of the source."
    );
    Ok(())
}

pub fn gap(pins: &[Attachment]) -> Option<String> {
    if !pins
        .iter()
        .any(|p| p.builtin == Some(Builtin::Verification))
        || pins.iter().any(|p| {
            p.source()
                && !p.unavailable
                && !p
                    .project_file
                    .as_ref()
                    .unwrap_or(&p.label)
                    .to_lowercase()
                    .ends_with(".bib")
        })
    {
        return None;
    }
    let keys = pins
        .iter()
        .find_map(|p| p.resolved.as_ref())
        .filter(|keys| !keys.is_empty())
        .map(|v| v.join(", "))
        .unwrap_or_else(|| "selected claim".into());
    Some(format!(
        "**Unverifiable** — {keys}\n\nThere is no readable source text in scope. Bibliographic metadata cannot establish what a paper reports. Attach the relevant full text or pages to check this claim."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_keys_only_and_metadata_gap_needs_no_model() -> Result<()> {
        let root = tempfile::tempdir()?;
        let text = r"One \citep[see][p. 2]{a,b,a} \nocite{other} % \cite{ignored}
\verb|\cite{fake}| \textcite{c} \eqref{eq}";
        let wanted = keys(text);
        assert_eq!(wanted, ["a", "b", "c"]);
        let data = r"@article{a,title={Metadata only},file={../outside.pdf}}
@article{b,title={First}}
@article{b,title={Second}}";
        let files = bibliography::Files::from([("refs.bib".into(), data.into())]);
        let mut pins = resolve(root.path(), &[], files, &wanted, &HashSet::new())?;
        for (p, what) in pins
            .iter()
            .zip(["Metadata only", "Duplicate key", "Missing key"])
        {
            assert!(p.label.contains(what));
            assert!(p.project_file.is_none());
        }
        let mut skill = Builtin::Verification.pin();
        skill.resolved = Some(wanted);
        pins.push(skill);
        validate(&pins, text)?;
        assert!(validate(&pins, r"Other \cite{other}").is_err());
        let reply = gap(&pins).unwrap();
        assert!(
            reply.contains("Unverifiable")
                && !reply.contains("p. 2")
                && !reply.contains("Metadata only")
        );
        Ok(())
    }
}
