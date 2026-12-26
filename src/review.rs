//! Track exactly the version an agent wrote. Keeping never rewrites a file.
//! Undo is conditional on the current disk bytes matching that version.
pub mod academic;
use crate::project;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::{fs, ops::Range, path::Path};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Proposal {
    pub path: String,
    pub before: Option<String>,
    pub after: String,
    pub tool: String,
}
#[derive(Clone, Debug)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub line: usize,
}

/// A single proposed write, before it can be combined with older review edits.
/// Built on the worker so scrolling and streaming never recompute the diff.
pub struct EditPreview {
    pub path: String,
    pub creating: bool,
    pub additions: usize,
    pub deletions: usize,
    pub lines: Vec<PreviewLine>,
}
pub struct PreviewLine {
    pub number: usize,
    pub tag: ChangeTag,
    pub separated: bool,
    pub text: String,
}

impl Proposal {
    pub fn preview(&self) -> EditPreview {
        let mut preview = EditPreview {
            path: self.path.clone(),
            creating: self.before.is_none(),
            additions: 0,
            deletions: 0,
            lines: Vec::new(),
        };
        let original = self.before.as_deref().unwrap_or_default();
        let diff = TextDiff::configure()
            .timeout(std::time::Duration::from_millis(200))
            .diff_lines(original, &self.after);
        for (i, hunk) in diff
            .unified_diff()
            .context_radius(1)
            .iter_hunks()
            .enumerate()
        {
            for (j, change) in hunk.iter_changes().enumerate() {
                match change.tag() {
                    ChangeTag::Insert => preview.additions += 1,
                    ChangeTag::Delete => preview.deletions += 1,
                    ChangeTag::Equal => {}
                }
                preview.lines.push(PreviewLine {
                    number: change.new_index().or(change.old_index()).unwrap_or(0) + 1,
                    tag: change.tag(),
                    separated: i > 0 && j == 0,
                    text: change.value().to_owned(),
                });
            }
        }
        preview
    }

    pub fn hunks(&self) -> Vec<Hunk> {
        let lines = self.line_hunks();
        if self.academic() {
            self.decisions(&lines)
        } else {
            lines
        }
    }

    pub(crate) fn line_hunks(&self) -> Vec<Hunk> {
        let before = self.before.as_deref().unwrap_or_default();
        let diff = TextDiff::from_lines(before, &self.after);
        let mut hunks = vec![];
        let mut h: Option<Hunk> = None;
        let (mut a, mut b, mut line) = (0, 0, 1);
        for part in diff.iter_all_changes() {
            let size = part.value().len();
            if part.tag() == ChangeTag::Equal {
                if let Some(h) = h.take() {
                    hunks.push(h);
                }
                a += size;
                b += size;
                line += 1;
            } else {
                let h = h.get_or_insert(Hunk {
                    old: a..a,
                    new: b..b,
                    line,
                });
                if part.tag() == ChangeTag::Delete {
                    a += size;
                    h.old.end = a;
                } else {
                    b += size;
                    h.new.end = b;
                    line += 1;
                }
            }
        }
        if let Some(h) = h {
            hunks.push(h);
        }
        hunks
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Review {
    pub files: Vec<Proposal>,
}

pub struct Reverted {
    pub before: String,
    pub after: Option<String>,
}
fn expect_version(root: &Path, path: &str, expected: Option<&str>) -> Result<std::path::PathBuf> {
    let p = project::project_path(root, path)?;
    let matches = if let Some(expected) = expected {
        p.is_file()
            && p.metadata()?.len() == expected.len() as u64
            && fs::read(&p)? == expected.as_bytes()
    } else {
        !p.try_exists()?
    };
    ensure!(
        matches,
        "{path} changed since this edit. Your current copy has been preserved."
    );
    Ok(p)
}
impl Review {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
    pub fn for_file(&self, path: &str) -> Option<&Proposal> {
        self.files.iter().find(|f| f.path == path)
    }
    pub fn apply(&mut self, root: &Path, mut edit: Proposal) -> Result<()> {
        let path = expect_version(root, &edit.path, edit.before.as_deref())?;
        if let Some(existing) = self.for_file(&edit.path) {
            ensure!(
                Some(existing.after.as_str()) == edit.before.as_deref(),
                "Review the previous change in {} first",
                edit.path
            );
            edit.before = existing.before.clone();
        }
        project::atomic_write(&path, edit.after.as_bytes())?;
        self.files.retain(|f| f.path != edit.path);
        if edit.before.as_deref() != Some(&edit.after) {
            self.files.push(edit);
        }
        Ok(())
    }
    pub fn resolve(
        &mut self,
        root: &Path,
        path: &str,
        hunk: Option<usize>,
        keep: bool,
    ) -> Result<Option<Reverted>> {
        let i = self
            .files
            .iter()
            .position(|p| p.path == path)
            .context("Change already resolved")?;
        let mut item = self.files[i].clone();
        let mut output = item.after.clone();
        let mut done = true;
        if let Some(n) = hunk {
            let hunks = item.hunks();
            let part = hunks.get(n).context("Change already resolved")?;
            let mut original = item.before.clone().unwrap_or_default();
            if keep {
                original.replace_range(part.old.clone(), &item.after[part.new.clone()]);
                item.before = Some(original);
            } else {
                output.replace_range(part.new.clone(), &original[part.old.clone()]);
            }
            done = hunks.len() == 1 || item.before.as_deref() == Some(&output);
        } else if !keep {
            output = item.before.clone().unwrap_or_default();
        }
        let mut reverted = None;
        if !keep {
            let dest = expect_version(root, path, Some(&item.after))?;
            let deleted = done && item.before.is_none();
            if deleted {
                fs::remove_file(dest)?;
            } else {
                project::atomic_write(&dest, output.as_bytes())?;
            }
            reverted = Some(Reverted {
                before: std::mem::replace(&mut item.after, output),
                after: (!deleted).then(|| item.after.clone()),
            });
        }
        if done {
            self.files.remove(i);
        } else {
            self.files[i] = item;
        }
        Ok(reverted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change(before: Option<&str>, after: &str) -> Proposal {
        Proposal {
            path: "chapters/a.tex".into(),
            before: before.map(str::to_owned),
            after: after.into(),
            tool: "Edit".into(),
        }
    }
    #[test]
    fn approval_preview_keeps_disjoint_ranges_and_exact_line_endings() {
        let edit = change(
            Some("α\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7"),
            "Việt\r\n2\r\n3\r\n4\r\n5\r\n6\r\n",
        );
        let preview = edit.preview();
        assert!(!preview.creating);
        assert_eq!((preview.additions, preview.deletions), (1, 2));
        let rows = preview
            .lines
            .iter()
            .map(|l| (l.number, l.tag, l.separated, l.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                (1, ChangeTag::Delete, false, "α\r\n"),
                (1, ChangeTag::Insert, false, "Việt\r\n"),
                (2, ChangeTag::Equal, false, "2\r\n"),
                (6, ChangeTag::Equal, true, "6\r\n"),
                (7, ChangeTag::Delete, false, "7"),
            ]
        );
        let empty = change(None, "").preview();
        assert!(empty.creating && empty.lines.is_empty());
    }
    #[test]
    fn individual_decisions_and_merge() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let path = root.join("chapters/a.tex");
        let old = "a\r\nb\r\nc\r\n";
        project::atomic_write(&path, old.as_bytes())?;
        let mut r = Review::default();
        let edit = "新\r\nb\r\nc\r\n";
        r.apply(root, change(Some(old), edit))?;
        r.apply(root, change(Some(edit), "新\r\nb\r\nmới"))?;
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].hunks().len(), 2);
        r.resolve(root, "chapters/a.tex", Some(0), true)?;
        r.resolve(root, "chapters/a.tex", Some(0), false)?;
        assert!(r.is_empty());
        assert_eq!(fs::read_to_string(path)?, edit);
        Ok(())
    }
    #[test]
    fn prevent_external_edits_from_being_overwritten() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mut r = Review::default();
        r.apply(root, change(None, "hello"))?;
        let p = root.join("chapters/a.tex");
        r.resolve(root, "chapters/a.tex", None, false)?;
        assert!(!p.exists());
        r.apply(root, change(None, "hello"))?;
        fs::write(&p, "manual change")?;
        assert!(r.resolve(root, "chapters/a.tex", None, false).is_err());
        assert!(r.apply(root, change(Some("hello"), "abc")).is_err());
        assert_eq!(fs::read_to_string(p)?, "manual change");
        Ok(())
    }
}
