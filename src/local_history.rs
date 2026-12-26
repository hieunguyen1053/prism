//! Per-file, machine-local history. The project contains no history metadata.
//! Each resource has one atomic manifest and immutable UTF-8 snapshots.
mod deletion;
mod restore;
pub mod snapshots;
pub mod worker;

use crate::{
    project::{self, Kind},
    vcs::{privacy, relative},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub use restore::Restore;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    pub enabled: bool,
    pub max_file_size_kb: usize,
    pub max_entries: usize,
    pub merge_window: usize,
    pub exclude: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            max_file_size_kb: 256,
            max_entries: 50,
            merge_window: 10,
            exclude: String::new(),
        }
    }
}

impl Options {
    pub fn exclusions(&self) -> Result<globset::GlobSet> {
        let mut builder = globset::GlobSetBuilder::new();
        for pattern in self
            .exclude
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            builder.add(
                globset::GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .case_insensitive(cfg!(windows) || cfg!(target_os = "macos"))
                    .build()
                    .context("Check the exclusion patterns in Local History settings.")?,
            );
        }
        Ok(builder.build()?)
    }

    pub fn allows(&self, rel: &str) -> Result<bool> {
        if !self.enabled || self.max_entries == 0 || !supported(rel) {
            return Ok(false);
        }
        if self.exclude.trim().is_empty() {
            return Ok(true);
        }
        Ok(!excluded(&self.exclusions()?, rel))
    }

    pub fn max_bytes(&self) -> usize {
        self.max_file_size_kb.saturating_mul(1024)
    }
}

fn excluded(rules: &globset::GlobSet, rel: &str) -> bool {
    !rules.is_empty()
        && Path::new(&relative(rel)).ancestors().any(|path| {
            rules.is_match(path) || path.file_name().is_some_and(|name| rules.is_match(name))
        })
}

pub fn supported(rel: &str) -> bool {
    #[cfg(windows)]
    let normalized = relative(rel);
    #[cfg(windows)]
    let rel = normalized.as_str();
    privacy::visible(rel)
        && !rel
            .split('/')
            .any(|s| s.starts_with('.') || s.is_empty() || s.eq_ignore_ascii_case("node_modules"))
        && Kind::from_name(rel).is_some_and(Kind::is_text)
}

fn safe_text(text: &str) -> bool {
    !text.contains('\0') && !privacy::credential(text.as_bytes())
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Original,
    #[default]
    Saved,
    AiEdit,
    AiReverted,
    Refactor,
    Bibliography,
    Deleted,
    Manual,
    BeforeRestore,
    Unsaved,
    Restored,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => tr!("history.source_original"),
            Self::Saved => tr!("history.source_saved"),
            Self::AiEdit => tr!("history.source_ai_edit"),
            Self::AiReverted => tr!("history.source_ai_reverted"),
            Self::Refactor => tr!("history.source_refactor"),
            Self::Bibliography => tr!("history.source_bibliography"),
            Self::Deleted => tr!("history.source_deleted"),
            Self::Manual => tr!("history.source_manual"),
            Self::BeforeRestore => tr!("history.source_before_restore"),
            Self::Unsaved => tr!("history.source_unsaved"),
            Self::Restored => tr!("history.source_restored"),
        }
    }

    fn mergeable(self) -> bool {
        matches!(
            self,
            Self::Saved | Self::AiEdit | Self::AiReverted | Self::Refactor | Self::Bibliography
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub when: i64,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    digest: String,
}

impl Entry {
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| self.source.label())
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();
    ensure!(
        !name.is_empty()
            && name.chars().count() <= 120
            && !name.chars().any(char::is_control)
            && !privacy::credential(name.as_bytes()),
        "Choose a name of up to 120 characters without private information."
    );
    Ok(name.into())
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u8,
    resource: PathBuf,
    // Newest first. Stable order also distinguishes saves in the same millisecond.
    entries: Vec<Entry>,
}

impl Manifest {
    fn read(dir: &Path) -> Result<Self> {
        let file = dir.join("entries.json");
        ensure!(
            !dir.is_symlink() && !file.is_symlink() && file.is_file(),
            "Invalid Local History manifest."
        );
        let manifest: Manifest = serde_json::from_slice(&fs::read(file)?)?;
        ensure!(
            manifest.version == 1
                && manifest.resource.is_absolute()
                && dir
                    .file_name()
                    .is_some_and(|id| id == resource_id(&manifest.resource).as_str()),
            "Local History belongs to a different file."
        );
        let mut ids = HashSet::new();
        for entry in &manifest.entries {
            let (id, ext) = entry
                .id
                .split_once('.')
                .context("Invalid history file name.")?;
            ensure!(
                Uuid::try_parse(id).is_ok_and(|uuid| uuid.to_string() == id)
                    && valid_extension(ext)
                    && ids.insert(&entry.id),
                "Invalid Local History entry."
            );
        }
        Ok(manifest)
    }

    fn find(&self, id: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .context("This entry has changed. Refresh the Timeline.")
    }
}

fn resource_id(path: &Path) -> String {
    digest(path.as_os_str().as_encoded_bytes())
}

fn valid_extension(ext: &str) -> bool {
    !ext.is_empty() && ext.len() <= 24 && ext.bytes().all(|c| c.is_ascii_alphanumeric())
}

fn private_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    ensure!(
        !path.is_symlink(),
        "Refusing a linked Local History folder."
    );
    builder.recursive(true).create(path)?;
    Ok(())
}

/// Root is canonicalized by the workspace. Tests and isolated profiles use
/// PRISM_HOME so they never write to the author's real history.
#[derive(Clone)]
pub struct Archive {
    root: PathBuf,
    home: Option<PathBuf>,
}

impl Archive {
    pub fn new(root: &Path) -> Self {
        let home = std::env::var_os("PRISM_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|home| home.join(".prism")));
        Self {
            root: root.into(),
            home,
        }
    }

    fn base(&self) -> Result<PathBuf> {
        let home = self
            .home
            .as_ref()
            .context("Could not locate your home folder.")?;
        let base = home.join("History");
        ensure!(
            !home.is_symlink()
                && !base.is_symlink()
                && !self.root.starts_with(&base)
                && !base.starts_with(&self.root),
            "Invalid Local History folder."
        );
        Ok(base)
    }

    // The worker serializes windows. This lock also covers a second process.
    fn lock(&self) -> Result<fs::File> {
        let base = self.base()?;
        private_directory(&base)?;
        let path = base.join(".lock");
        ensure!(!path.is_symlink(), "Invalid Local History lock.");
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.lock()?;
        Ok(file)
    }

    fn history(&self, rel: &str) -> Result<FileHistory> {
        ensure!(
            supported(rel),
            "Local History is unavailable for this file."
        );
        let resource = project::project_path(&self.root, rel)?;
        let dir = self.base()?.join(resource_id(&resource));
        let file = dir.join("entries.json");
        ensure!(
            !dir.is_symlink() && !file.is_symlink(),
            "Invalid Local History folder."
        );
        let data = if file.try_exists()? {
            let manifest = Manifest::read(&dir)?;
            ensure!(
                manifest.resource == resource,
                "Local History belongs to a different file."
            );
            manifest
        } else {
            Manifest {
                version: 1,
                resource,
                entries: vec![],
            }
        };
        Ok(FileHistory {
            dir,
            data,
            removed: vec![],
            added: vec![],
        })
    }

    pub fn list(&self, rel: &str) -> Result<Vec<Entry>> {
        Ok(std::mem::take(&mut self.history(rel)?.data.entries))
    }

    pub fn content(&self, rel: &str, id: &str) -> Result<String> {
        let file = self.history(rel)?;
        file.read(file.data.find(id)?)
    }

    // Only enumerate manifests for explicit search, bulk deletion or a folder move.
    pub fn files(&self) -> Result<Vec<(String, Vec<Entry>)>> {
        let mut result = Vec::new();
        let base = self.base()?;
        if !base.try_exists()? {
            return Ok(result);
        }
        for folder in fs::read_dir(base)? {
            let folder = folder?;
            if !folder.file_type()?.is_dir() || folder.file_name().len() != 64 {
                continue;
            }
            let dir = folder.path();
            if !dir.join("entries.json").try_exists()? {
                continue;
            }
            // One corrupt manifest must not hide recovery entries for other files.
            let Ok(manifest) = Manifest::read(&dir) else {
                continue;
            };
            let Ok(path) = manifest.resource.strip_prefix(&self.root) else {
                continue;
            };
            let Some(path) = path.to_str() else { continue };
            let rel = relative(path);
            if !manifest.entries.is_empty()
                && supported(&rel)
                && project::project_path(&self.root, &rel).is_ok_and(|p| p == manifest.resource)
            {
                result.push((rel, manifest.entries));
            }
        }
        Ok(result)
    }

    /// Record only bytes from successful writes. A first save or an external
    /// change gets a separate baseline that the merge window cannot replace.
    pub fn record(
        &self,
        options: &Options,
        rel: &str,
        before: Option<&str>,
        after: Option<&str>,
        source: Source,
        when: i64,
    ) -> Result<()> {
        if before == after || !options.allows(rel)? {
            return Ok(());
        }
        let eligible = |s: &&str| s.len() <= options.max_bytes() && safe_text(s);
        let Some(text) = after.or(before).filter(eligible) else {
            return Ok(());
        };
        let _lock = self.lock()?;
        let mut file = self.history(rel)?;
        if after.is_some()
            && let Some(previous) = before.filter(eligible)
            && !file.matches_latest(previous)
        {
            file.add(previous, Source::Original, None, when.saturating_sub(1))?;
        }
        if !file.matches_latest(text) {
            if source.mergeable()
                && options.merge_window > 0
                && let Some(latest) = file.data.entries.first()
                && latest.source == source
                && latest.name.is_none()
                && latest.when <= when
                && latest.when.abs_diff(when) < (options.merge_window as u64).saturating_mul(1000)
            {
                file.remove(0);
            }
            file.add(text, source, None, when)?;
        }
        file.commit(options.max_entries)
    }

    pub fn create(&self, options: &Options, rel: &str, text: &str, name: &str) -> Result<()> {
        ensure!(
            options.allows(rel)? && text.len() <= options.max_bytes() && safe_text(text),
            "This file is private, too large or excluded by Local History settings."
        );
        let name = valid_name(name)?;
        let _lock = self.lock()?;
        let mut file = self.history(rel)?;
        file.add(text, Source::Manual, Some(name), now())?;
        file.commit(options.max_entries)
    }

    pub fn rename(&self, rel: &str, id: &str, name: &str) -> Result<()> {
        let name = valid_name(name)?;
        let _lock = self.lock()?;
        let mut file = self.history(rel)?;
        let entry = file
            .data
            .entries
            .iter_mut()
            .find(|item| item.id == id)
            .context("Entry no longer exists.")?;
        entry.name = Some(name);
        file.commit(usize::MAX)
    }

    pub fn delete(&self, rel: &str, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let mut file = self.history(rel)?;
        let index = file
            .data
            .entries
            .iter()
            .position(|item| item.id == id)
            .context("Entry no longer exists.")?;
        file.remove(index);
        file.commit(usize::MAX)
    }

    pub fn clear_project(&self) -> Result<()> {
        let _lock = self.lock()?;
        self.clear_snapshots()?;
        for (rel, _) in self.files()? {
            self.history(&rel)?.commit(0)?;
        }
        Ok(())
    }

    pub fn relocate(&self, old: &str, new: &str, folder: bool, limit: usize) -> Result<()> {
        let (old, new) = (relative(old), relative(new));
        if !self.base()?.try_exists()? || old == new {
            return Ok(());
        }
        let _lock = self.lock()?;
        let paths = if folder {
            self.files()?
                .into_iter()
                .map(|(rel, _)| rel)
                .filter(|rel| Path::new(rel).starts_with(&old))
                .collect()
        } else {
            vec![old.clone()]
        };
        for rel in paths {
            let suffix = rel
                .strip_prefix(&old)
                .context("The original file path changed.")?;
            let dest = format!("{new}{suffix}");
            if !supported(&rel) || !supported(&dest) {
                continue;
            }
            let source = self.history(&rel)?;
            if source.data.entries.is_empty() {
                continue;
            }
            let mut target = self.history(&dest)?;
            ensure!(
                source.dir != target.dir,
                "The file already has this history location."
            );
            // Preserve any older versions of a previously deleted destination.
            for entry in source.data.entries.iter().rev() {
                let text = source.read(entry)?;
                target.add(&text, entry.source, entry.name.clone(), entry.when)?;
            }
            target
                .data
                .entries
                .sort_by_key(|e| std::cmp::Reverse(e.when));
            target.commit(limit.max(1))?;
            source.commit(0)?;
        }
        Ok(())
    }
}

struct FileHistory {
    dir: PathBuf,
    data: Manifest,
    removed: Vec<String>,
    added: Vec<PathBuf>,
}

impl FileHistory {
    fn read(&self, entry: &Entry) -> Result<String> {
        let path = self.dir.join(&entry.id);
        ensure!(
            !path.is_symlink() && path.is_file(),
            "Local History file is missing or linked."
        );
        let text = fs::read_to_string(path)?;
        ensure!(
            safe_text(&text) && digest(text.as_bytes()) == entry.digest,
            "Local History file is damaged or contains private information."
        );
        Ok(text)
    }

    fn matches_latest(&self, text: &str) -> bool {
        self.data.entries.first().is_some_and(|entry| {
            // A missing, linked or damaged snapshot cannot stand in for the
            // last good contents when saving or restoring a file.
            entry.digest == digest(text.as_bytes()) && self.read(entry).is_ok()
        })
    }

    fn add(&mut self, text: &str, source: Source, name: Option<String>, when: i64) -> Result<()> {
        private_directory(&self.dir)?;
        let ext = self
            .data
            .resource
            .extension()
            .and_then(|s| s.to_str())
            .filter(|ext| valid_extension(ext))
            .unwrap_or("txt");
        let id = format!("{}.{ext}", Uuid::new_v4());
        let path = self.dir.join(&id);
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
        temp.write_all(text.as_bytes())?;
        temp.flush()?;
        temp.persist_noclobber(&path)?;
        self.added.push(path);
        self.data.entries.insert(
            0,
            Entry {
                id,
                when,
                source,
                name,
                digest: digest(text.as_bytes()),
            },
        );
        Ok(())
    }

    fn remove(&mut self, index: usize) {
        self.removed.push(self.data.entries.remove(index).id);
    }

    fn commit(mut self, limit: usize) -> Result<()> {
        while self.data.entries.len() > limit {
            self.remove(self.data.entries.len() - 1);
        }
        let manifest = self.dir.join("entries.json");
        if self.data.entries.is_empty() {
            if manifest.try_exists()? {
                fs::remove_file(&manifest)?;
            }
        } else {
            project::atomic_write(&manifest, &serde_json::to_vec(&self.data)?)?;
        }
        // Old snapshots remain readable until the new manifest is published.
        self.added.clear();
        for id in &self.removed {
            let path = self.dir.join(id);
            if path.try_exists()? || path.is_symlink() {
                fs::remove_file(path)?;
            }
        }
        if self.data.entries.is_empty() {
            let _ = fs::remove_dir(&self.dir);
        }
        Ok(())
    }
}

impl Drop for FileHistory {
    fn drop(&mut self) {
        // On a failed write the original manifest is still authoritative.
        for path in &self.added {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests;
