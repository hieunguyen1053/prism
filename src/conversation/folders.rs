//! Project links and temporary chat grants share one stable external_N namespace.
//! Only local settings contain paths. Never serialize grants with a chat.
use super::*;
use crate::{
    project,
    vcs::{privacy, relative},
};
#[cfg(unix)]
use anyhow::Context;
use ignore::WalkBuilder;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct SharedFolders {
    slots: Vec<Option<PathBuf>>,
    temporary: HashSet<usize>,
}

impl SharedFolders {
    fn key(root: &Path) -> String {
        format!("linked-folders:{}", root.display())
    }

    pub fn load(store: &Store, root: &Path) -> Self {
        Self {
            slots: store.get(&Self::key(root)),
            ..Default::default()
        }
    }

    pub fn save(&self, store: &Store, root: &Path) -> Result<()> {
        let mut saved = self.clone();
        saved.clear_temporary();
        store.set(&Self::key(root), &saved.slots)
    }

    pub fn refresh(&self, store: &Store, root: &Path) -> Self {
        let mut saved = Self::load(store, root);
        // Slots reserved by /add-dir are blank on disk. Preserve this window's
        // live grants without copying them into other windows.
        for &i in &self.temporary {
            if let Some(Some(path)) = self.slots.get(i)
                && !saved
                    .iter()
                    .any(|(_, p)| p.starts_with(path) || path.starts_with(p))
                && let Some(slot @ None) = saved.slots.get_mut(i)
            {
                *slot = Some(path.clone());
                saved.temporary.insert(i);
            }
        }
        saved
    }

    pub fn clear_temporary(&mut self) {
        for i in self.temporary.drain() {
            self.slots[i] = None;
        }
    }

    pub fn temporary(&self, i: usize) -> bool {
        self.temporary.contains(&i)
    }

    pub fn link(&mut self, project: &Path, path: &Path, temporary: bool) -> Result<()> {
        let path = path.canonicalize()?;
        ensure!(
            path.is_dir() && path.to_str().is_some(),
            "{}",
            tr!("folder.missing")
        );
        let overlaps = |other: &Path| path.starts_with(other) || other.starts_with(&path);
        ensure!(
            !overlaps(project) && !self.iter().any(|(_, p)| overlaps(p)),
            "{}",
            tr!("folder.overlap")
        );
        if temporary {
            self.temporary.insert(self.slots.len());
        }
        self.slots.push(Some(path));
        Ok(())
    }

    pub fn remove(&mut self, index: usize) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = None;
            self.temporary.remove(&index);
        }
    }

    pub fn get(&self, index: usize) -> Option<&PathBuf> {
        self.slots.get(index)?.as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &PathBuf)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| Some((i, slot.as_ref()?)))
    }

    pub fn any(&self) -> bool {
        self.iter().next().is_some()
    }
}

pub fn available(root: &Path) -> bool {
    root.is_dir() && root.canonicalize().is_ok_and(|p| p == root)
}

fn visible(name: &str) -> bool {
    !name.starts_with('.')
        && privacy::visible(name)
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "node_modules"
                | "target"
                | "build"
                | "dist"
                | "__pycache__"
                | "venv"
                | "vendor"
                | "cache"
        )
}

// Match direct Read against the same walk as discovery. Prune unrelated
// directories, but let the walker load each ancestor's .gitignore.
pub fn files<'a>(root: &'a Path, only: Option<&'a str>) -> impl Iterator<Item = String> + 'a {
    let target = only.map(|rel| root.join(rel));
    WalkBuilder::new(root)
        .parents(false)
        .hidden(false)
        .ignore(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .follow_links(false)
        .max_filesize(Some(reader::FILE_LIMIT))
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(move |entry| {
            entry.depth() == 0
                || (entry
                    .file_type()
                    .is_some_and(|ty| ty.is_dir() || ty.is_file())
                    && entry.file_name().to_str().is_some_and(visible)
                    && target.as_ref().is_none_or(|p| p.starts_with(entry.path())))
        })
        .build()
        .filter_map(move |entry| {
            let entry = entry.ok()?;
            if !entry.file_type()?.is_file() {
                return None;
            }
            let rel = relative(entry.path().strip_prefix(root).ok()?.to_str()?);
            (privacy::visible(&rel) && project::Kind::from_name(&rel).is_some()).then_some(rel)
        })
}

/// Use only for paths admitted by files(). Recheck containment before opening.
pub fn contents(root: &Path, rel: &str) -> Result<Vec<u8>> {
    let path = project::project_path(root, rel)?;
    ensure!(path.canonicalize()? == path, "Linked file unavailable");
    let bytes = reader::bytes(&path)?;
    ensure!(
        !privacy::credential(&bytes),
        "Sensitive file is unavailable to tools"
    );
    Ok(bytes)
}

pub fn read(root: &Path, rel: &str) -> Result<Vec<u8>> {
    ensure!(available(root), "Linked folder unavailable");
    ensure!(
        privacy::visible(rel) && files(root, Some(rel)).any(|path| path == rel),
        "File unavailable in linked folder"
    );
    contents(root, rel)
}

#[cfg(unix)]
pub struct ShellSnapshot {
    pub dir: tempfile::TempDir,
    pub ids: Vec<usize>,
}

#[cfg(unix)]
impl ShellSnapshot {
    pub fn prepare(folders: &SharedFolders, check: impl Fn() -> Result<()>) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix(".prism-linked-")
            .tempdir()?;
        let mut ids = Vec::new();
        let mut total = 0;
        let mut count = 0;
        for (i, root) in folders.iter() {
            if !available(root) {
                continue;
            }
            let id = i + 1;
            let dest = dir.path().join(format!("external_{id}"));
            fs::create_dir(&dest)?;
            ids.push(id);
            for rel in files(root, None) {
                check()?;
                let Ok(bytes) = contents(root, &rel) else {
                    continue;
                };
                total += bytes.len();
                count += 1;
                ensure!(
                    total <= 1024 * 1024 * 1024 && count <= 50000,
                    "Linked folders exceed the shell snapshot limit. Link a smaller folder."
                );
                let path = dest.join(&rel);
                fs::create_dir_all(path.parent().context("Missing parent")?)?;
                fs::write(path, bytes)?;
            }
        }
        Ok(Self { dir, ids })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_local_stable_and_project_scoped() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let store = Store::at(base.join("prefs"))?;
        let paper = base.join("paper");
        let code = base.join("code");
        let notes = base.join("notes");
        for dir in [&paper, &code, &notes] {
            fs::create_dir(dir)?
        }
        let mut dirs = SharedFolders::default();
        dirs.link(&paper, &code, false)?;
        dirs.link(&paper, &notes, true)?;
        for bad in [&base, &paper, &code, &notes] {
            assert!(dirs.link(&paper, bad, false).is_err())
        }
        dirs.save(&store, &paper)?;
        assert_eq!(dirs.refresh(&store, &paper), dirs);
        let mut restored = SharedFolders::load(&store, &paper);
        assert_eq!(restored.get(0), Some(&code));
        assert!(restored.get(1).is_none());
        assert!(!SharedFolders::load(&store, &notes).any());
        fs::rename(&code, base.join("new-code"))?;
        assert!(!available(restored.get(0).unwrap()));
        restored.remove(0);
        restored.link(&paper, &base.join("new-code"), false)?;
        restored.save(&store, &paper)?;
        let refreshed = dirs.refresh(&store, &paper);
        assert!(refreshed.get(0).is_none());
        assert_eq!(refreshed.get(1), Some(&notes));
        assert_eq!(
            SharedFolders::load(&store, &paper).iter().next().unwrap().0,
            2
        );
        assert_eq!(fs::read_dir(paper)?.count(), 0);
        Ok(())
    }
}
