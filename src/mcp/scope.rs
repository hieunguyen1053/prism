//! A session exposes a fixed set of saved bytes. Neither a client path nor a
//! later file replacement can expand this grant. Re-enable to share new work.
use crate::{
    compiler,
    project::{self, Entry, Kind},
    review::Proposal,
};
use anyhow::{Context, Result, ensure};
use same_file::Handle;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_SOURCE: u64 = 4 * 1024 * 1024;
const MAX_ASSET: u64 = 32 * 1024 * 1024;
const MAX_PROJECT: u64 = 128 * 1024 * 1024;

pub(super) struct Scope {
    pub links: crate::zotero::Links,
    pub main: String,
    run: compiler::Run,
    pub sources: BTreeMap<String, String>,
    assets: BTreeMap<String, Vec<u8>>,
    root: PathBuf,
    directory: Handle,
}

fn visible(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && lower.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with(['.', ' '])
                && !matches!(
                    part,
                    "node_modules" | "attachments" | "history.git" | "cache" | "target" | "dist"
                )
                && !part.split(['.', '_', '-']).any(|word| {
                    matches!(
                        word,
                        "secret"
                            | "secrets"
                            | "credentials"
                            | "password"
                            | "passwords"
                            | "token"
                            | "tokens"
                            | "keychain"
                            | "private"
                            | "apikey"
                            | "env"
                    )
                })
        })
}

fn credentials(text: &str) -> bool {
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
        r"(?i)-----begin [a-z ]*private key-----|\b(?:sk-[a-z0-9_-]{20,}|gh[pousr]_[a-z0-9]{20,}|github_pat_[\w]{20,}|bearer\s+[a-z0-9._-]{15,})|(?:api[_-]?key|password|access[_-]?token|client[_-]?secret|prism_mcp_session)\s*[:=]"
    ).unwrap()
    });
    PRIVATE.is_match(text)
}

#[cfg(unix)]
fn single_link(file: &File) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink() == 1)
}
#[cfg(windows)]
fn single_link(file: &File) -> Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the file owns a live handle, the output is read only on success.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(info.assume_init().nNumberOfLinks == 1)
    }
}

fn checked_path(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(visible(name), "Unsupported source path");
    let path = project::project_path(root, name)?;
    let canonical = path.canonicalize()?;
    ensure!(
        canonical.starts_with(root) && canonical == path && path.is_file(),
        "Linked source"
    );
    ensure!(
        !crate::storage::home()
            .canonicalize()
            .is_ok_and(|home| canonical.starts_with(home)),
        "Private application data"
    );
    Ok(path)
}

fn read(root: &Path, name: &str, max: u64) -> Result<Vec<u8>> {
    let path = checked_path(root, name)?;
    let file = File::open(path)?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.len() <= max && single_link(&file)?,
        "Source is linked or too large"
    );
    let handle = Handle::from_file(file)?;
    let mut bytes = Vec::new();
    handle.as_file().take(max + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == info.len() && Handle::from_path(checked_path(root, name)?)? == handle,
        "File changed during sharing"
    );
    Ok(bytes)
}

fn relative(name: &str) -> String {
    if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.to_string()
    }
}

pub(super) fn revision(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

impl Scope {
    pub fn capture(
        root: &Path,
        inventory: &[Entry],
        active: &str,
        options: &compiler::Options,
    ) -> Result<Self> {
        let root = root.canonicalize()?;
        ensure!(
            root.is_dir()
                && !root
                    .components()
                    .any(|p| p.as_os_str().eq_ignore_ascii_case(".git")
                        || p.as_os_str().eq_ignore_ascii_case(".prism")),
            "Select a project folder"
        );
        let directory = Handle::from_path(&root)?;
        let mut sources = BTreeMap::new();
        let mut assets = BTreeMap::new();
        let mut total = 0u64;
        for entry in inventory {
            let rel = relative(&entry.rel);
            if !visible(&rel) {
                continue;
            }
            let ext = rel
                .rsplit_once('.')
                .map(|(_, s)| s.to_ascii_lowercase())
                .unwrap_or_default();
            let source = matches!(ext.as_str(), "tex" | "ltx" | "bib" | "sty" | "cls" | "bst");
            let asset = rel.starts_with("figures/")
                && matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "pdf");
            if !source && !asset {
                continue;
            }
            let limit = if source { MAX_SOURCE } else { MAX_ASSET };
            if entry.size > limit {
                continue;
            }
            ensure!(
                total + entry.size <= MAX_PROJECT && assets.len() + sources.len() < 4096,
                "Project exceeds the MCP snapshot limit (128 MB or 4096 files)"
            );
            let Ok(bytes) = read(&root, &rel, limit.min(MAX_PROJECT - total)) else {
                continue;
            };
            total += bytes.len() as u64;
            if source {
                if let Ok(text) = String::from_utf8(bytes)
                    && !text.contains('\0')
                    && !credentials(&text)
                {
                    sources.insert(rel, text);
                }
            } else if bytes.starts_with(b"%PDF")
                || bytes.starts_with(b"\x89PNG")
                || bytes.starts_with(b"\xff\xd8")
            {
                assets.insert(rel, bytes);
            }
        }
        let files = inventory
            .iter()
            .filter(|e| e.kind == Kind::Tex && sources.contains_key(&relative(&e.rel)))
            .cloned()
            .collect::<Vec<_>>();
        let main = project::tex_root_with(&root, &files, active, options.main.as_deref(), |e| {
            sources.get(&relative(&e.rel)).cloned()
        })
        .context("Select a project with a shareable, saved LaTeX source.")?;
        ensure!(
            Handle::from_path(&root)? == directory,
            "Project folder changed"
        );
        Ok(Self {
            links: Default::default(),
            main: relative(&main),
            run: options.run(None),
            sources,
            assets,
            root,
            directory,
        })
    }

    pub fn source(&self, path: &str) -> Result<&str> {
        self.sources
            .get(path)
            .map(String::as_str)
            .context("Source outside this session")
    }

    pub fn proposal(&self, path: &str, version: &str, old: &str, new: &str) -> Result<Proposal> {
        let before = self.source(path)?;
        self.links.writable(&self.root, path)?;
        ensure!(
            version == revision(before),
            "Read the current snapshot before proposing changes."
        );
        ensure!(
            !old.is_empty()
                && old != new
                && before.find(old).is_some()
                && before.find(old) == before.rfind(old),
            "Choose one unique nonempty passage and provide a different replacement."
        );
        let after = before.replacen(old, new, 1);
        ensure!(
            !after.contains('\0') && after.len() as u64 <= MAX_SOURCE && !credentials(&after),
            "Unsupported replacement."
        );
        Ok(Proposal {
            path: path.into(),
            before: Some(before.into()),
            after,
            tool: "MCP".into(),
        })
    }

    pub fn current(&self, root: &Path, proposal: &Proposal) -> Result<()> {
        ensure!(
            root.canonicalize()? == self.root && Handle::from_path(root)? == self.directory,
            "The project changed. Revoke this session."
        );
        let original = self.source(&proposal.path)?;
        ensure!(
            proposal.before.as_deref() == Some(original)
                && read(&self.root, &proposal.path, MAX_SOURCE)? == original.as_bytes(),
            "Source changed. Revoke and share a fresh snapshot."
        );
        Ok(())
    }

    pub fn diagnostics(&self, cancel: &AtomicBool) -> Result<Value> {
        let dir = tempfile::Builder::new().prefix("prism-mcp-").tempdir()?;
        let root = dir.path();
        for (path, bytes) in self
            .sources
            .iter()
            .map(|(k, v)| (k, v.as_bytes()))
            .chain(self.assets.iter().map(|(k, v)| (k, v.as_slice())))
        {
            ensure!(!cancel.load(Ordering::Acquire), "Cancelled");
            let dest = project::project_path(root, path)?;
            fs::create_dir_all(dest.parent().context("Missing source folder")?)?;
            fs::write(dest, bytes)?;
        }
        let (tx, rx) = async_channel::unbounded();
        // The offline compiler writes only to this disposable project. No raw
        // terminal output, PDF or local paths leave Prism.
        let result = compiler::compile(root, &self.main, cancel, &tx, self.run);
        ensure!(!cancel.load(Ordering::Acquire), "Cancelled");
        let mut lines = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let compiler::Message::Line(line) = event {
                lines.push(line)
            }
        }
        if result.is_err() && lines.is_empty() {
            lines.push("Error: Offline compilation failed".into());
        }
        let diagnostics = compiler::diagnostics(&lines, &self.main, &project::scan(root)?);
        let total = diagnostics.len();
        let issues = diagnostics
            .into_iter()
            .take(64)
            .map(|issue| {
                let file = issue
                    .file
                    .map(|f| relative(&f))
                    .filter(|f| self.sources.contains_key(f));
                let message = summary(&issue.message, issue.severity);
                json!({"file":file,"line":issue.line,"severity":issue.severity,"message":message})
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"success":result.is_ok(),"main":self.main,"diagnostics":issues,"omitted":total.saturating_sub(64)}),
        )
    }
}

// Never echo arbitrary TeX output. A source may include filenames or log text
// with secrets, and the client only needs the category and source location.
fn summary(message: &str, severity: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    for (key, description) in [
        ("undefined control sequence", "Undefined control sequence"),
        ("missing $", "Missing math delimiter"),
        ("missing }", "Missing closing brace"),
        ("extra }", "Unexpected closing brace"),
        ("citation", "Check citation references"),
        ("reference", "Check cross-references"),
        ("overfull", "Overfull box"),
        ("underfull", "Underfull box"),
        ("not found", "Missing file or package"),
        ("not loadable", "Unavailable font"),
        ("emergency stop", "Emergency stop"),
    ] {
        if lower.contains(key) {
            return description;
        }
    }
    if severity == "error" {
        "LaTeX error"
    } else {
        "LaTeX warning"
    }
}
