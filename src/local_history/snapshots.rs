//! Project history lives beside per-file history, never in the manuscript or Git.
//! A version is a set of paths referencing immutable, content-addressed objects.
mod pdfs;
mod restore;
#[cfg(test)]
mod tests;

use super::*;
pub(crate) use pdfs::Outputs;
pub use restore::Plan;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

const GROUP_MS: i64 = 300_000;
const MAX_ASSET: u64 = 64 * 1024 * 1024;
const MAX_PROJECT: u64 = 512 * 1024 * 1024;
pub type Files = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub id: i64,
    pub when: i64,
    pub source: String,
    pub labels: Vec<String>,
    pub files: Files,
    // Never interpret an omitted file as a request to delete it on restore.
    skipped: BTreeSet<String>,
    exclusions: String,
}

impl Version {
    pub fn omitted(&self) -> usize {
        self.skipped.len()
    }
    pub fn differences(&self, old: &Version) -> Vec<String> {
        paths(&self.files, &old.files)
            .into_iter()
            .filter(|path| self.files.get(path) != old.files.get(path))
            .collect()
    }
}

pub fn paths(a: &Files, b: &Files) -> BTreeSet<String> {
    a.keys().chain(b.keys()).cloned().collect()
}

fn valid_path(path: &str) -> bool {
    privacy::visible(path)
        && !path.contains('\\')
        && path
            .split('/')
            .all(|part| !part.starts_with('.') && !part.eq_ignore_ascii_case("node_modules"))
}

/// A PDF included as artwork is a source. The compiler's same-stem PDF isn't.
pub(crate) fn input_file(root: &Path, path: &str) -> bool {
    if !valid_path(path) {
        return false;
    }
    match Kind::from_name(path) {
        Some(Kind::Pdf) => !["tex", "ltx", "TEX", "LTX", "synctex.gz"]
            .iter()
            .any(|ext| root.join(path).with_extension(ext).is_file()),
        Some(Kind::Image | Kind::Tex | Kind::Bib | Kind::Style | Kind::Text) => true,
        _ => path.to_ascii_lowercase().ends_with(".dat"),
    }
}

fn binary_asset(path: &str) -> bool {
    matches!(Kind::from_name(path), Some(Kind::Image | Kind::Pdf))
        || path.to_ascii_lowercase().ends_with(".eps")
}

// Avoid rereading and hashing the entire figure collection on every autosave.
// Only reuse the last recorded asset when its filesystem identity and change
// time match. Restores and exports always verify bytes independently.
#[cfg(unix)]
fn asset_stamp(meta: &fs::Metadata) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    Some(format!(
        "{}:{}:{}:{}:{}:{}:{}",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec()
    ))
}

#[cfg(not(unix))]
fn asset_stamp(_: &fs::Metadata) -> Option<String> {
    None
}

fn object(db: &Connection, hash: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = db
        .query_row("SELECT data FROM objects WHERE hash=?1", [hash], |r| {
            r.get(0)
        })
        .context("Version data is missing. No files were replaced.")?;
    ensure!(
        digest(&bytes) == hash && !privacy::credential(&bytes),
        "Cannot read a damaged or private snapshot."
    );
    Ok(bytes)
}

fn versions(db: &Connection, latest: bool) -> Result<Vec<Version>> {
    let mut query = db.prepare("SELECT id, stamp, source, labels, skipped, exclusions FROM versions ORDER BY id DESC LIMIT ?1")?;
    let mut rows = query.query([if latest { 1 } else { -1 }])?;
    let mut files = db.prepare("SELECT path, hash FROM files WHERE version=?1")?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        let files: Files = files
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        ensure!(
            files.keys().all(|p| valid_path(p)),
            "Invalid path in project history."
        );
        result.push(Version {
            id,
            when: row.get(1)?,
            source: row.get(2)?,
            labels: serde_json::from_str(&row.get::<_, String>(3)?)?,
            skipped: serde_json::from_str(&row.get::<_, String>(4)?)?,
            exclusions: row.get(5)?,
            files,
        });
    }
    Ok(result)
}

fn add_version(db: &Connection, capture: &Version, start: i64, limit: usize) -> Result<i64> {
    db.execute("INSERT INTO versions(stamp, source, started, labels, skipped, exclusions) VALUES(?1,?2,?3,'[]',?4,?5)",
        params![capture.when, capture.source, start, serde_json::to_string(&capture.skipped)?, capture.exclusions])?;
    let id = db.last_insert_rowid();
    let mut statement = db.prepare("INSERT INTO files VALUES(?1,?2,?3)")?;
    for (path, hash) in &capture.files {
        statement.execute(params![id, path, hash])?;
    }
    // Labels pin versions independently of the rolling limit for automatic entries.
    db.execute("DELETE FROM versions WHERE id IN (SELECT id FROM versions WHERE labels='[]' ORDER BY id DESC LIMIT -1 OFFSET ?1)",
        [limit.clamp(2, i64::MAX as usize) as i64])?;
    db.execute(
        "DELETE FROM objects WHERE NOT EXISTS (SELECT 1 FROM files WHERE files.hash=objects.hash)",
        [],
    )?;
    Ok(id)
}

impl Archive {
    fn snapshot_path(&self) -> Result<PathBuf> {
        let dir = self.base()?.join("projects");
        ensure!(
            !dir.is_symlink() && !dir.starts_with(&self.root),
            "History must be outside the project."
        );
        let file = dir.join(format!("{}.sqlite3", resource_id(&self.root)));
        ensure!(!file.is_symlink(), "Invalid project history path.");
        Ok(file)
    }

    fn snapshot_db(&self) -> Result<Connection> {
        let path = self.snapshot_path()?;
        private_directory(path.parent().unwrap())?;
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA foreign_keys=ON;
            PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS versions (
                id INTEGER PRIMARY KEY AUTOINCREMENT, stamp INTEGER NOT NULL, source TEXT NOT NULL,
                started INTEGER NOT NULL, labels TEXT NOT NULL, skipped TEXT NOT NULL, exclusions TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS objects (hash TEXT PRIMARY KEY, data BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS assets (
                path TEXT PRIMARY KEY, stamp TEXT NOT NULL,
                hash TEXT NOT NULL REFERENCES objects(hash) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS pdf_roles (
                path TEXT PRIMARY KEY, stamp TEXT NOT NULL, generated INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS files (
                version INTEGER NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
                path TEXT NOT NULL, hash TEXT NOT NULL REFERENCES objects(hash),
                PRIMARY KEY(version, path));
            CREATE INDEX IF NOT EXISTS files_hash ON files(hash);")?;
        Ok(db)
    }

    pub(super) fn clear_snapshots(&self) -> Result<()> {
        if self.snapshot_path()?.exists() {
            let mut db = self.snapshot_db()?;
            let tx = db.transaction()?;
            tx.execute_batch("DELETE FROM versions; DELETE FROM objects; DELETE FROM pdf_roles;")?;
            tx.commit()?;
            db.execute_batch("VACUUM")?;
        }
        Ok(())
    }

    fn scan_version(
        &self,
        db: &Connection,
        options: &Options,
        source: &str,
        when: i64,
        cache_assets: bool,
    ) -> Result<Version> {
        let rules = options.exclusions()?;
        let mut files = Files::new();
        let mut skipped = BTreeSet::new();
        let mut total = 0;
        let mut pdfs = pdfs::Scan::new(db)?;
        let mut insert = db.prepare_cached("INSERT OR IGNORE INTO objects VALUES(?1,?2)")?;
        for item in project::walk(&self.root) {
            let item = item?;
            if !item.file_type().is_file() {
                continue;
            }
            let path = item
                .path()
                .strip_prefix(&self.root)?
                .to_str()
                .context("Unsupported file name in project.")?;
            let rel = relative(path);
            if !valid_path(&rel) || excluded(&rules, &rel) {
                continue;
            }
            let input = input_file(&self.root, &rel);
            let pdf = Kind::from_name(&rel) == Some(Kind::Pdf);
            if !input && !pdf {
                continue;
            }
            let path = project::project_path(&self.root, &rel)?;
            let meta = path.metadata()?;
            if pdf && pdfs.ignore(&rel, &meta, input)? {
                continue;
            }
            let binary = binary_asset(&rel);
            let limit = if binary {
                MAX_ASSET
            } else {
                (options.max_bytes() as u64).min(MAX_ASSET)
            };
            if meta.len() > limit {
                skipped.insert(rel);
                continue;
            }
            total += meta.len();
            ensure!(
                total <= MAX_PROJECT && files.len() < 10_000,
                "Project history limit exceeded. Exclude large folders in Local History settings."
            );
            let stamp = (cache_assets && binary)
                .then(|| asset_stamp(&meta))
                .flatten();
            if let Some(stamp) = &stamp
                && let Some(hash) = db
                    .query_row(
                        "SELECT hash FROM assets WHERE path=?1 AND stamp=?2",
                        params![rel, stamp],
                        |row| row.get(0),
                    )
                    .optional()?
            {
                files.insert(rel, hash);
                continue;
            }
            let mut bytes = Vec::with_capacity(meta.len() as usize);
            fs::File::open(&path)?
                .take(limit + 1)
                .read_to_end(&mut bytes)?;
            if meta.len() != bytes.len() as u64
                || path.metadata()?.modified()? != meta.modified()?
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "The project changed during capture. Try again.",
                )
                .into());
            }
            if (!binary && (bytes.contains(&0) || std::str::from_utf8(&bytes).is_err()))
                || privacy::credential(&bytes)
            {
                skipped.insert(rel);
                continue;
            }
            let hash = digest(&bytes);
            insert.execute(params![hash, bytes])?;
            if let Some(stamp) = stamp {
                db.execute(
                    "INSERT OR REPLACE INTO assets VALUES(?1,?2,?3)",
                    params![rel, stamp, hash],
                )?;
            }
            files.insert(rel, hash);
        }
        pdfs.finish()?;
        Ok(Version {
            id: 0,
            when,
            source: source.into(),
            labels: vec![],
            files,
            skipped,
            exclusions: options.exclude.clone(),
        })
    }

    /// A fixed window starts at the *first* save. Continuous typing should
    /// produce multiple versions even if every save is only seconds apart.
    pub fn capture(&self, options: &Options, source: &str, when: i64) -> Result<()> {
        if !options.enabled || options.max_entries == 0 {
            return Ok(());
        }
        // An editor can rename a file between directory enumeration and
        // reading it. Never save a partial version or report a transient move.
        for _ in 0..2 {
            match self.capture_once(options, source, when) {
                Err(e)
                    if e.chain().any(|cause| {
                        cause.downcast_ref::<std::io::Error>().is_some_and(|e| {
                            matches!(
                                e.kind(),
                                std::io::ErrorKind::NotFound | std::io::ErrorKind::Interrupted
                            )
                        })
                    }) && self.root.is_dir() =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                result => return result,
            }
        }
        self.capture_once(options, source, when)
    }

    fn capture_once(&self, options: &Options, source: &str, when: i64) -> Result<()> {
        let _lock = self.lock()?;
        let mut db = self.snapshot_db()?;
        let tx = db.transaction()?;
        let previous = versions(&tx, true)?.pop();
        let capture = self.scan_version(&tx, options, source, when, true)?;
        let mut start = when;
        if let Some(prev) = previous {
            if prev.files == capture.files
                && prev.skipped == capture.skipped
                && prev.exclusions == capture.exclusions
            {
                tx.commit()?;
                return Ok(());
            }
            let since: i64 =
                tx.query_row("SELECT started FROM versions WHERE id=?1", [prev.id], |r| {
                    r.get(0)
                })?;
            if prev.labels.is_empty()
                && since > 0
                && (0..GROUP_MS).contains(&when.saturating_sub(since))
                && prev.source == source
                // Preserve both sides of renames, additions and deletions.
                && prev.files.keys().eq(capture.files.keys())
                && prev.skipped == capture.skipped
                && prev.exclusions == capture.exclusions
            {
                start = since;
                tx.execute("DELETE FROM versions WHERE id=?1", [prev.id])?;
            }
        } else {
            start = 0;
        }
        add_version(&tx, &capture, start, options.max_entries)?;
        tx.commit()?;
        Ok(())
    }

    pub fn project_versions(&self) -> Result<Vec<Version>> {
        let _lock = self.lock()?;
        if !self.snapshot_path()?.exists() {
            return Ok(vec![]);
        }
        let db = self.snapshot_db()?;
        // Keep the selected end point stable while inspecting earlier versions.
        db.execute(
            "UPDATE versions SET started=0 WHERE id=(SELECT max(id) FROM versions)",
            [],
        )?;
        versions(&db, false)
    }

    pub fn change_label(&self, id: i64, old: Option<&str>, new: Option<&str>) -> Result<()> {
        let _lock = self.lock()?;
        let db = self.snapshot_db()?;
        let raw: String = db
            .query_row("SELECT labels FROM versions WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .context("The version no longer exists.")?;
        let mut labels: Vec<String> = serde_json::from_str(&raw)?;
        if let Some(old) = old {
            let position = labels
                .iter()
                .position(|name| name == old)
                .context("Label changed. Reopen History.")?;
            labels.remove(position);
        }
        if let Some(name) = new {
            let name = valid_name(name)?;
            ensure!(
                !labels.contains(&name),
                "This version already has that label."
            );
            labels.push(name);
        }
        db.execute(
            "UPDATE versions SET labels=?1, started=0 WHERE id=?2",
            params![serde_json::to_string(&labels)?, id],
        )?;
        Ok(())
    }

    pub fn snapshot_bytes(&self, hash: &str) -> Result<Vec<u8>> {
        let _lock = self.lock()?;
        object(&self.snapshot_db()?, hash)
    }

    pub fn export_version(&self, version: &Version, dest: &Path) -> Result<()> {
        ensure!(
            dest.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                && !dest.is_symlink(),
            "Choose a .zip destination."
        );
        let _lock = self.lock()?;
        let db = self.snapshot_db()?;
        let mut temp =
            tempfile::NamedTempFile::new_in(dest.parent().context("Missing download folder")?)?;
        let mut zip = zip::ZipWriter::new(temp.as_file_mut());
        for (path, hash) in &version.files {
            ensure!(valid_path(path), "Invalid archive path.");
            zip.start_file(path.as_str(), zip::write::SimpleFileOptions::default())?;
            zip.write_all(&object(&db, hash)?)?;
        }
        zip.finish()?;
        temp.persist_noclobber(dest)
            .context("Choose a new ZIP name to avoid overwriting an existing file.")?;
        Ok(())
    }
}
