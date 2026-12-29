//! Local LaTeX projects. Paths passed between the UI and services are relative to the project.
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

mod templates;
pub use templates::{CATEGORIES, TEMPLATES, Template};

/// A new, compilable document is independent of the gallery and its order.
pub const BLANK_DOCUMENT: &str = r"\documentclass[12pt]{article}
\ifdefined\XeTeXinputnormalization
  \XeTeXinputnormalization=1
\fi

\begin{document}
\mbox{}
\end{document}
";
pub const LARGE_FILE: u64 = 1024 * 1024;
pub const GUIDE: &str = "# Prism LaTeX project\n\nAssist with academic writing and precise LaTeX edits. Preserve the author's intent and document language. Do not invent citations or results. Edit project files directly, preserving the preamble. Prism compiles offline using the project's selected engine. Save edits to disk and let the author stage, commit and publish them in Git. Use figures/ for images and attachments/ for references. Leave Git metadata and local configuration untouched.\n";

pub fn random_name() -> String {
    use rand::prelude::*;
    let mut rng = rand::rng();
    let a = [
        "swift", "bright", "calm", "bold", "keen", "warm", "pure", "vast", "deep", "fair",
    ]
    .choose(&mut rng)
    .unwrap();
    let n = [
        "paper", "draft", "thesis", "note", "study", "essay", "report", "brief", "folio", "opus",
    ]
    .choose(&mut rng)
    .unwrap();
    format!("{a}-{n}-{:04x}", rng.random::<u16>())
}

pub fn create(
    parent: &Path,
    name: &str,
    template: Option<&Template>,
    attachments: &[PathBuf],
    purpose: &str,
) -> Result<(PathBuf, Option<String>)> {
    let name = name.trim();
    ensure!(
        !name.is_empty() && !name.contains(['/', ':', '\\', '\0']) && !name.starts_with('.'),
        "{}",
        tr!("project.name_error")
    );
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    let root = parent.join(name);
    let existing = root.try_exists()?;
    ensure!(
        !root.is_symlink() && (!existing || root.is_dir()),
        "{}",
        tr!("project.location_error")
    );
    ensure!(
        !existing || fs::read_dir(&root)?.next().is_none(),
        "{}",
        tr!("project.exists")
    );
    // Prepare the complete project first. A missing attachment must not leave
    // a partial manuscript at the chosen name or prevent the user from retrying.
    let staged = tempfile::Builder::new()
        .prefix(".prism-project-")
        .tempdir_in(if existing { &root } else { &parent })?;
    let write_new = |name: &str, data: &[u8]| -> Result<()> {
        let path = project_path(staged.path(), name)?;
        persist_import(&path, data)
    };
    if let Some(template) = template {
        for &(name, bytes) in template.files {
            write_new(name, bytes)?;
        }
        write_new("main.tex", template.source.as_bytes())?;
    } else {
        write_new("main.tex", BLANK_DOCUMENT.as_bytes())?;
        write_new("AGENTS.md", GUIDE.as_bytes())?;
    }
    let mut refs = vec![];
    for path in attachments {
        refs.push(import(staged.path(), path, "attachments")?);
    }
    if existing {
        // Preserve the user's empty folder and its permissions.
        for item in fs::read_dir(staged.path())? {
            let item = item?;
            rename_no_replace(&item.path(), &root.join(item.file_name()))?;
        }
    } else {
        rename_no_replace(staged.path(), &root)?;
        let _ = staged.keep();
    }
    let prompt = (!purpose.trim().is_empty()).then(|| {
        let kind = template.map(Template::name).unwrap_or("Blank Document");
        format!(
            "## New {kind} Project\n\n**File:** main.tex\n\n### What I want to create\n\n{}\n\n\
             ### Reference files\n{}\n\nReplace the sample text with the requested content. \
             Preserve the preamble, layout, attribution, and supporting files. \
             Review the attached files where relevant.",
            purpose.trim(),
            refs.join("\n")
        )
    });
    Ok((root, prompt))
}

/// Reject paths traversing symlinks, including links to directories that do not exist yet.
pub fn project_path(root: &Path, rel: &str) -> Result<PathBuf> {
    ensure!(
        !rel.is_empty() && !rel.contains('\0'),
        "Empty or invalid path"
    );
    let mut path = root.to_path_buf();
    for part in Path::new(rel).components() {
        match part {
            Component::Normal(n)
                if ![".git", ".prism", ".lumen"]
                    .iter()
                    .any(|d| n.eq_ignore_ascii_case(d)) =>
            {
                path.push(n)
            }
            _ => bail!("Path is outside the project or reserved: {rel}"),
        }
        ensure!(!path.is_symlink(), "Symbolic link in path: {rel}");
    }
    Ok(path)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Missing destination directory")?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    if let Ok(meta) = path.metadata() {
        temp.as_file().set_permissions(meta.permissions())?;
    }
    temp.write_all(bytes)?;
    temp.flush()?;
    temp.persist(path)
        .with_context(|| format!("Could not save {}", path.display()))?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let src = CString::new(from.as_os_str().as_bytes())?;
    let dst = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live for the length of the call.
    let ok = unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) };
    if ok == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let src = CString::new(from.as_os_str().as_bytes())?;
    let dst = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live for the length of the call.
    let ok = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            src.as_ptr(),
            libc::AT_FDCWD,
            dst.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if ok == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> Result<()> {
    use std::{iter::once, os::windows::ffi::OsStrExt};
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let src = from
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect::<Vec<_>>();
    let dst = to
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect::<Vec<_>>();
    // MoveFileW fails when a different destination already exists.
    let ok = unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

/// Move a file or folder inside one project, even if a different application
/// creates the destination between our validation and the rename.
pub fn relocate(root: &Path, old: &str, new: &str) -> Result<()> {
    let from = project_path(root, old)?;
    let to = project_path(root, new)?;
    ensure!(from.is_dir() || from.is_file(), "Item no longer exists");
    if from == to {
        return Ok(());
    }
    ensure!(!to.starts_with(&from), "Cannot move a folder into itself");
    ensure!(
        to.parent().is_some_and(Path::is_dir),
        "Destination folder no longer exists"
    );
    let case_only = to.try_exists()? && from.canonicalize()? == to.canonicalize()?;
    ensure!(
        !to.try_exists()? || case_only,
        "A file or folder with this name already exists"
    );
    #[cfg(target_os = "windows")]
    if case_only {
        // Windows treats the old and new spelling as the same destination.
        // Use a unique sibling name for the two non-overwriting moves.
        let temporary = from.with_file_name(format!(".prism-rename-{}.tmp", uuid::Uuid::new_v4()));
        rename_no_replace(&from, &temporary)
            .with_context(|| format!("Could not move {old} to {new}"))?;
        if let Err(error) = rename_no_replace(&temporary, &to) {
            let _ = rename_no_replace(&temporary, &from);
            return Err(error).with_context(|| format!("Could not move {old} to {new}"));
        }
        return Ok(());
    }
    rename_no_replace(&from, &to).with_context(|| format!("Could not move {old} to {new}"))
}

pub fn import(root: &Path, from: &Path, folder: &str) -> Result<String> {
    let dest = import_destination(root, from, folder)?;
    if dest != from {
        persist_import(&dest, fs::File::open(from)?)?;
    }
    Ok(dest.strip_prefix(root)?.to_string_lossy().into())
}

pub(crate) fn import_destination(root: &Path, from: &Path, folder: &str) -> Result<PathBuf> {
    ensure!(from.is_file(), "Please select a file");
    let name = from
        .file_name()
        .context("Missing filename")?
        .to_string_lossy();
    ensure!(!name.starts_with('.'), "Hidden files cannot be imported");
    let dir = if folder.is_empty() {
        root.to_path_buf()
    } else {
        project_path(root, folder)?
    };
    let mut dest = dir.join(&*name);
    let mut i = 1;
    while dest.try_exists()? || dest.is_symlink() {
        if !dest.is_symlink() && dest == from {
            break;
        }
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        let ext = from
            .extension()
            .map(|s| format!(".{}", s.to_string_lossy()))
            .unwrap_or_default();
        dest = dir.join(format!("{stem} ({i}){ext}"));
        i += 1;
    }
    Ok(dest)
}

pub(crate) fn persist_import(dest: &Path, mut reader: impl std::io::Read) -> Result<()> {
    let dir = dest.parent().context("Missing import directory")?;
    fs::create_dir_all(dir)?;
    let mut f = NamedTempFile::new_in(dir)?;
    std::io::copy(&mut reader, &mut f)?;
    f.persist_noclobber(dest)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Tex,
    Bib,
    Style,
    Text,
    Document,
    Pdf,
    Image,
}
impl Kind {
    pub fn from_name(name: &str) -> Option<Self> {
        let n = name.to_lowercase();
        if n.ends_with(".run.xml") {
            return None;
        }
        let ext = n.rsplit_once('.').map(|x| x.1).unwrap_or("");
        Some(match ext {
            "tex" | "ltx" => Self::Tex,
            "bib" => Self::Bib,
            "pdf" => Self::Pdf,
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "bmp" | "webp" | "tif" | "tiff" => Self::Image,
            "csv" => Self::Text,
            ext if anydoc::Format::from_extension(ext).is_some() => Self::Document,
            "sty" | "cls" | "bst" | "def" | "cfg" | "fd" | "dtx" | "ins" => Self::Style,
            "aux" | "log" | "out" | "toc" | "lof" | "lot" | "fls" | "fdb_latexmk" | "synctex"
            | "blg" | "bbl" | "nav" | "snm" | "vrb" | "bcf" | "hwp" | "hwpx" | "accdb" | "mdb"
            | "zip" | "rar" | "7z" | "tar" | "gz" | "exe" | "dll" | "so" | "dylib" | "o"
            | "obj" | "bin" | "dat" | "iso" | "dmg" | "msi" | "mp3" | "mp4" | "avi" | "mov"
            | "mkv" | "wav" | "flac" | "psd" | "ai" | "sketch" | "fig" | "sqlite" | "db" => {
                return None;
            }
            _ => Self::Text,
        })
    }
    pub fn is_text(self) -> bool {
        matches!(self, Self::Tex | Self::Bib | Self::Style | Self::Text)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub rel: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}
impl Entry {
    pub fn name(&self) -> &str {
        basename(&self.rel)
    }
    pub fn large(&self) -> bool {
        self.size > LARGE_FILE && matches!(self.kind, Kind::Text | Kind::Image)
    }
}
pub fn basename(rel: &str) -> &str {
    rel.rsplit(std::path::is_separator).next().unwrap_or(rel)
}
/// Walk visible files in deterministic order without following symlinks.
/// A compiler input such as a .dat table need not have a sidebar entry.
pub(crate) fn walk(root: &Path) -> impl Iterator<Item = walkdir::Result<walkdir::DirEntry>> {
    WalkDir::new(root)
        .min_depth(1)
        .sort_by(|a, b| {
            b.file_type()
                .is_dir()
                .cmp(&a.file_type().is_dir())
                .then_with(|| {
                    a.file_name()
                        .to_ascii_lowercase()
                        .cmp(&b.file_name().to_ascii_lowercase())
                })
        })
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_symlink()
                && !e.file_name().to_string_lossy().starts_with('.')
                && e.file_name() != "node_modules"
        })
}

pub fn scan(root: &Path) -> Result<Vec<Entry>> {
    let mut files = vec![];
    for entry in walk(root) {
        let e = entry?;
        let rel = e.path().strip_prefix(root)?.to_string_lossy().into_owned();
        let kind = if e.file_type().is_dir() {
            Kind::Folder
        } else if !e.file_type().is_file() {
            continue;
        } else if let Some(k) = Kind::from_name(&rel) {
            k
        } else {
            continue;
        };
        let metadata = e.metadata()?;
        files.push(Entry {
            rel,
            kind,
            size: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
    Ok(files)
}
pub fn initial(files: &[Entry]) -> Option<String> {
    files
        .iter()
        .filter(|e| e.kind == Kind::Tex && matches!(e.name(), "main.tex" | "document.tex"))
        .min_by_key(|e| Path::new(&e.rel).components().count())
        .or_else(|| files.iter().find(|e| e.kind == Kind::Tex))
        .or_else(|| files.iter().find(|e| e.kind != Kind::Folder))
        .map(|e| e.rel.clone())
}
pub fn read(root: &Path, rel: &str) -> Result<String> {
    let s = fs::read_to_string(project_path(root, rel)?)
        .with_context(|| format!("Cannot read {rel} as UTF-8"))?;
    ensure!(!s.contains('\0'), "Binary file");
    Ok(s)
}

pub fn tex_root(
    root: &Path,
    files: &[Entry],
    active: &str,
    selected: Option<&str>,
) -> Option<String> {
    tex_root_with(root, files, active, selected, |file| {
        read(root, &file.rel).ok()
    })
}

/// Resolve a source reference lexically before looking it up in the inventory.
/// Both the base directory and result are relative to the opened project.
pub(crate) fn source_reference(dir: &Path, target: &str) -> Option<PathBuf> {
    let mut path = dir.to_path_buf();
    for part in Path::new(target).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if path.pop() => {}
            Component::Normal(part) => path.push(part),
            _ => return None,
        }
    }
    Some(path)
}

// Resolve only names already present in the visible file inventory. Even a
// malicious TeX argument cannot cause a filesystem lookup outside the project.
pub(crate) struct Sources<'a> {
    pub files: HashMap<&'a Path, &'a Entry>,
    pub main_dir: &'a Path,
}

impl<'a> Sources<'a> {
    pub fn resolve(&self, from: &Path, arg: &str, extensions: &[&str]) -> Option<&'a str> {
        let name = arg.trim().trim_matches('"');
        if name.is_empty() || name.len() > 1024 || name.contains(['\\', '#', '\0']) {
            return None;
        }
        for dir in [self.main_dir, from, Path::new("")] {
            let Some(path) = source_reference(dir, name) else {
                continue;
            };
            if let Some(file) = self.files.get(path.as_path()) {
                return Some(&file.rel);
            }
            for extension in extensions {
                let mut candidate = path.clone();
                candidate.add_extension(extension);
                if let Some(file) = self.files.get(candidate.as_path()) {
                    return Some(&file.rel);
                }
            }
        }
        None
    }
}

pub(crate) fn declared_root(source: &str) -> Option<&str> {
    static MAGIC: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)^\s*%\s*!TEX\s+root\s*=\s*(.+)").unwrap());
    source.lines().take(20).find_map(|line| {
        let target = MAGIC
            .captures(line)?
            .get(1)?
            .as_str()
            .trim()
            .trim_matches('"');
        (!target.is_empty()).then_some(target)
    })
}

/// Share the compiler's root selection with callers that only need a bounded
/// look at the source headers.
pub(crate) fn tex_root_with(
    root: &Path,
    files: &[Entry],
    active: &str,
    selected: Option<&str>,
    mut source: impl FnMut(&Entry) -> Option<String>,
) -> Option<String> {
    // A pinned document must be present in this caller's inventory. In
    // particular, never resolve a filtered MCP file or silently publish
    // another document after the selected source has been removed.
    if let Some(path) = selected {
        return files
            .iter()
            .find(|e| e.kind == Kind::Tex && e.rel == path)
            .map(|e| e.rel.clone());
    }
    let tex = files
        .iter()
        .filter(|e| e.kind == Kind::Tex)
        .collect::<Vec<_>>();
    if let Some(e) = tex.iter().find(|e| Path::new(&e.rel) == Path::new(active))
        && let Some(s) = source(e)
    {
        if let Some(target) = declared_root(&s) {
            let dir = Path::new(active).parent().unwrap_or(Path::new(""));
            let relative = Path::new(target)
                .strip_prefix(root)
                .ok()
                .map(Path::to_path_buf)
                .or_else(|| source_reference(dir, target));
            if let Some(x) = tex
                .iter()
                .find(|f| Some(Path::new(&f.rel)) == relative.as_deref())
                .or_else(|| tex.iter().find(|f| Path::new(&f.rel) == Path::new(target)))
                .or_else(|| tex.iter().find(|f| f.name() == target))
            {
                return Some(x.rel.clone());
            }
        }
        if s.contains("\\documentclass") {
            return Some(e.rel.clone());
        }
    }
    let mut has_class = |e: &&Entry| source(e).is_some_and(|s| s.contains("\\documentclass"));
    // The project wizard may import a second main.tex under attachments/.
    // Prefer the project's own source after explicit root and active-file hints.
    let mut candidates: Vec<_> = tex
        .iter()
        .filter(|e| matches!(e.name(), "main.tex" | "document.tex"))
        .collect();
    candidates.sort_by_key(|e| Path::new(&e.rel).components().count());
    candidates
        .into_iter()
        .find(|e| has_class(e))
        .or_else(|| tex.iter().find(|e| has_class(e)))
        .or_else(|| tex.iter().find(|e| Path::new(&e.rel) == Path::new(active)))
        .or_else(|| tex.first())
        .map(|e| e.rel.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_wizard_preserves_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut ids = std::collections::HashSet::new();
        let mut origins = std::collections::HashSet::new();
        for t in TEMPLATES {
            assert!(ids.insert(t.id) && CATEGORIES.contains(&t.category));
            let origin = t
                .source
                .split_whitespace()
                .find(|word| word.starts_with("https://www.overleaf.com/latex/templates/"))
                .context("Missing template attribution")?;
            assert!(origins.insert(origin), "Duplicate source for {}", t.id);
            assert!(include_str!("../licenses/Templates.txt").contains(origin));
            assert!(t.source.contains("CC BY 4.0"));
            assert!(t.preview.starts_with(b"%PDF"));
            let (root, prompt) = create(tmp.path(), t.id, Some(t), &[], "")?;
            assert!(prompt.is_none());
            assert_eq!(read(&root, "main.tex")?, t.source);
            for &(name, data) in t.files {
                assert_eq!(fs::read(root.join(name))?, data);
            }
            atomic_write(&root.join("main.tex"), b"original")?;
            assert!(create(tmp.path(), t.id, Some(t), &[], "Hello").is_err());
            assert_eq!(read(&root, "main.tex")?, "original");
        }
        Ok(())
    }

    #[test]
    fn a_missing_attachment_leaves_the_name_available() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let existing = tmp.path().join("empty");
        fs::create_dir(&existing)?;
        let missing = tmp.path().join("missing.pdf");
        for name in ["new", "empty"] {
            assert!(
                create(
                    tmp.path(),
                    name,
                    TEMPLATES.first(),
                    std::slice::from_ref(&missing),
                    ""
                )
                .is_err()
            );
            assert!(!tmp.path().join("new").exists());
            assert!(fs::read_dir(&existing)?.next().is_none());
        }
        let (ready, _) = create(tmp.path(), "empty", TEMPLATES.first(), &[], "")?;
        assert!(ready.join("main.tex").is_file());
        Ok(())
    }

    #[test]
    fn blank_and_guided_projects() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (root, _) = create(tmp.path(), "blank", None, &[], "")?;
        assert_eq!(read(&root, "main.tex")?, BLANK_DOCUMENT);
        assert_eq!(read(&root, "AGENTS.md")?, GUIDE);
        let t = TEMPLATES.iter().find(|t| t.id == "thesis").unwrap();
        let (guided, prompt) = create(
            tmp.path(),
            "guided",
            Some(t),
            &[root.join("main.tex")],
            "Viết luận văn",
        )?;
        assert_eq!(read(&guided, "main.tex")?, t.source);
        assert!(guided.join("chapters/Introduction.tex").is_file());
        assert_eq!(read(&guided, "attachments/main.tex")?, BLANK_DOCUMENT);
        let files = scan(&guided)?;
        assert_eq!(initial(&files).as_deref(), Some("main.tex"));
        assert_eq!(
            tex_root(&guided, &files, "", None).as_deref(),
            Some("main.tex")
        );
        let reference = Path::new("attachments").join("main.tex");
        assert_eq!(
            tex_root(&guided, &files, "attachments/main.tex", None).as_deref(),
            reference.to_str()
        );
        let prompt = prompt.unwrap();
        assert!(prompt.contains("Viết luận văn") && prompt.contains("main.tex"));
        assert!(TEMPLATES.iter().any(|t| t.matches("ly lich khoa hoc")));
        assert!(t.matches("university luận văn"));
        assert!(!t.matches("thesis unrelated"));
        Ok(())
    }
    #[test]
    fn move_and_import_safely() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().canonicalize()?;
        atomic_write(&root.join("first/chapter.tex"), b"alpha")?;
        atomic_write(&root.join("second/chapter.tex"), b"beta")?;
        atomic_write(&root.join(".git"), b"hidden")?;
        assert!(import(root, &root.join(".git"), "").is_err());
        assert!(relocate(root, "first", "first/tree").is_err());
        assert!(relocate(root, "first/chapter.tex", "second/chapter.tex").is_err());
        assert!(relocate(root, "first/chapter.tex", "../outside").is_err());
        #[cfg(unix)]
        std::os::unix::fs::symlink("second", root.join("link"))?;
        assert!(relocate(root, "first", "link/first").is_err());
        assert_eq!(
            import(root, &root.join("first/chapter.tex"), "second")?,
            "second/chapter (1).tex"
        );
        relocate(root, "first", "second/first")?;
        relocate(root, "second/first/chapter.tex", "chapter.tex")?;
        assert_eq!(read(root, "second/chapter.tex")?, "beta");
        assert_eq!(read(root, "chapter.tex")?, "alpha");
        relocate(root, "chapter.tex", "Chapter.tex")?;
        assert!(scan(root)?.iter().any(|f| f.rel == "Chapter.tex"));
        Ok(())
    }
    #[test]
    fn roots_and_safety() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().canonicalize()?;
        atomic_write(&root.join("main.tex"), b"\\documentclass{x}")?;
        atomic_write(
            &root.join("a/b.tex"),
            b"% !TEX root = ../main.tex\n\\documentclass{x}",
        )?;
        atomic_write(&root.join(".prism/a.tex"), b"hidden")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink("/tmp", root.join("link"))?;
        let files = scan(root)?;
        assert_eq!(files.len(), 3);
        assert_eq!(initial(&files).as_deref(), Some("main.tex"));
        assert_eq!(
            tex_root(root, &files, "a/b.tex", None).as_deref(),
            Some("main.tex")
        );
        let mut invalid = vec!["../x", "/etc/passwd", ".git/log", "x/.PRISM/a"];
        #[cfg(unix)]
        invalid.push("link/test");
        for path in invalid {
            assert!(project_path(root, path).is_err());
        }
        Ok(())
    }
}
