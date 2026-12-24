//! Track exactly the version an agent wrote. Keeping never rewrites a file.
//! Undo is conditional on the current disk bytes matching that version.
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
impl Proposal {
    pub fn hunks(&self) -> Vec<Hunk> {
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
    ) -> Result<()> {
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
        if !keep {
            let dest = expect_version(root, path, Some(&item.after))?;
            if done && item.before.is_none() {
                fs::remove_file(dest)?;
            } else {
                project::atomic_write(&dest, output.as_bytes())?;
            }
            item.after = output;
        }
        if done {
            self.files.remove(i);
        } else {
            self.files[i] = item;
        }
        Ok(())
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
