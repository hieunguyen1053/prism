//! Local LaTeX projects. Paths passed between the UI and services are relative to the project.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub category: String,
    pub subcategory: String,
    pub description: String,
    pub tags: Vec<String>,
    pub document_class: String,
    content: Option<String>,
    pub main_file_name: String,
    pub has_bibliography: bool,
}

#[derive(Deserialize)]
pub struct Registry {
    pub templates: Vec<Template>,
    pub bibliography: String,
}
pub static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/templates/registry.json"))
        .expect("bundled templates")
});
pub const CATEGORIES: [&str; 5] = [
    "Academic",
    "Professional",
    "Creative",
    "Starter",
    "Vietnamese",
];
pub const LARGE_FILE: u64 = 1024 * 1024;
pub const GUIDE: &str = "# Prism LaTeX project\n\nAssist with academic writing and precise LaTeX edits. Preserve the author's intent and document language. Do not invent citations or results. Edit project files directly, preserving the preamble. Prism compiles with Tectonic. Save edits to disk and let the author stage, commit and publish them in Git. Use figures/ for images and attachments/ for references. Leave Git metadata and local configuration untouched.\n";

impl Registry {
    pub fn blank_index(&self) -> usize {
        self.templates
            .iter()
            .position(|t| t.id == "blank-starter")
            .expect("bundled blank template")
    }
}

pub fn category_name(category: &str) -> &str {
    match category {
        "Academic" => tr!("template.academic"),
        "Professional" => tr!("template.professional"),
        "Creative" => tr!("template.creative"),
        "Starter" => tr!("template.starter"),
        "Vietnamese" => tr!("template.vietnamese"),
        _ => category,
    }
}

impl Template {
    /// Stable English metadata remains available to search and to the project generator.
    pub fn labels(&self) -> (&str, &str) {
        match self.id.as_str() {
            "paper-standard" => (tr!("template.paper"), tr!("template.paper_note")),
            "thesis-standard" => (tr!("template.thesis"), tr!("template.thesis_note")),
            "cv-modern" => (tr!("template.cv"), tr!("template.cv_note")),
            "report-technical" => (tr!("template.report"), tr!("template.report_note")),
            "newsletter-creative" => (tr!("template.newsletter"), tr!("template.newsletter_note")),
            "blank-starter" => (tr!("template.blank"), tr!("template.blank_note")),
            "vietnamese-report" => (tr!("template.vi_report"), tr!("template.vi_report_note")),
            "vietnamese-cv" => (tr!("template.vi_cv"), tr!("template.vi_cv_note")),
            _ => (&self.name, &self.description),
        }
    }

    pub fn preview(&self) -> &'static [u8] {
        match self.id.as_str() {
            "paper-standard" => include_bytes!("../assets/templates/paper-standard.pdf"),
            "thesis-standard" => include_bytes!("../assets/templates/thesis-standard.pdf"),
            "cv-modern" => include_bytes!("../assets/templates/cv-modern.pdf"),
            "report-technical" => include_bytes!("../assets/templates/report-technical.pdf"),
            "newsletter-creative" => include_bytes!("../assets/templates/newsletter.pdf"),
            "vietnamese-report" => include_bytes!("../assets/templates/vietnamese-report.pdf"),
            "vietnamese-cv" => include_bytes!("../assets/templates/vietnamese-cv.pdf"),
            _ => include_bytes!("../assets/templates/blank.pdf"),
        }
    }
    pub fn matches(&self, query: &str) -> bool {
        let (name, description) = self.labels();
        let category = CATEGORIES
            .iter()
            .find(|c| self.category.eq_ignore_ascii_case(c))
            .map(|c| category_name(c))
            .unwrap_or(&self.category);
        let text = crate::i18n::search_key(&format!(
            "{name} {description} {category} {} {} {} {} {} {}",
            self.name,
            self.category,
            self.subcategory,
            self.description,
            self.tags.join(" "),
            self.document_class
        ));
        crate::i18n::search_key(query)
            .split_whitespace()
            .all(|term| text.contains(term))
    }
    // Compile the same source during packaging and in the editor. The
    // template cache must include every style and font used by the examples.
    fn example(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "vietnamese-cv" => Some(include_str!("../assets/templates/vietnamese-cv/main.tex")),
            "vietnamese-report" => Some(include_str!(
                "../assets/templates/vietnamese-report/main.tex"
            )),
            _ => None,
        }
    }

    pub fn skeleton(&self) -> String {
        let source = self
            .example()
            .or(self.content.as_deref())
            .expect("bundled template source");
        match source.split_once("\\begin{document}") {
            Some((prefix, _)) => {
                format!("{prefix}\\begin{{document}}\n\\mbox{{}}\n\\end{{document}}\n")
            }
            None => source.to_owned(),
        }
    }
}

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
    template: &Template,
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
    let root = parent.canonicalize()?.join(name);
    if !root.exists() {
        fs::create_dir(&root)?;
    }
    ensure!(
        root.is_dir() && !root.is_symlink(),
        "{}",
        tr!("project.location_error")
    );
    ensure!(
        fs::read_dir(&root)?.next().is_none(),
        "{}",
        tr!("project.exists")
    );
    let write_new = |name: &str, s: &str| -> Result<()> {
        let path = project_path(&root, name)?;
        fs::File::create_new(path)?.write_all(s.as_bytes())?;
        Ok(())
    };
    // Vietnamese templates include a complete, editable example. Guided
    // generation only needs the preamble and the user's own description.
    if let Some(example) = template.example()
        && purpose.trim().is_empty()
    {
        write_new(&template.main_file_name, example)?;
    } else {
        write_new(&template.main_file_name, &template.skeleton())?;
    }
    if template.has_bibliography {
        write_new("references.bib", &REGISTRY.bibliography)?;
    }
    if template.id == "blank-starter" {
        write_new("AGENTS.md", GUIDE)?;
    }
    let mut refs = vec![];
    for path in attachments {
        refs.push(import(&root, path, "attachments")?);
    }
    let prompt=(!purpose.trim().is_empty()).then(||format!(
        "## New {} Project\n\n**Template:** {}\n**File:** {}\n\n### What I want to create\n\n{}\n\n### Reference files\n{}\n\nKeep the existing preamble and fill the document body with complete, well-structured content. Review the attached files where relevant.",
        template.name, template.document_class,template.main_file_name, purpose.trim(), refs.join("\n")));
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
    rel.rsplit('/').next().unwrap_or(rel)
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
        .find(|e| matches!(e.name(), "main.tex" | "document.tex"))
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

pub fn tex_root(root: &Path, files: &[Entry], active: &str) -> Option<String> {
    tex_root_with(root, files, active, |file| read(root, &file.rel).ok())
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
    mut source: impl FnMut(&Entry) -> Option<String>,
) -> Option<String> {
    let tex = files
        .iter()
        .filter(|e| e.kind == Kind::Tex)
        .collect::<Vec<_>>();
    if let Some(e) = tex.iter().find(|e| e.rel == active)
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
                .or_else(|| tex.iter().find(|f| f.rel == target || f.name() == target))
            {
                return Some(x.rel.clone());
            }
        }
        if s.contains("\\documentclass") {
            return Some(active.into());
        }
    }
    let mut has_class = |e: &&Entry| source(e).is_some_and(|s| s.contains("\\documentclass"));
    tex.iter()
        .find(|e| matches!(e.name(), "main.tex" | "document.tex") && has_class(e))
        .or_else(|| tex.iter().find(|e| has_class(e)))
        .or_else(|| tex.iter().find(|e| e.rel == active))
        .or_else(|| tex.first())
        .map(|e| e.rel.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_wizard_preserves_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        assert_eq!(REGISTRY.templates.len(), 8);
        for t in &REGISTRY.templates {
            let (root, p) = create(tmp.path(), &t.id, t, &[], "")?;
            assert_eq!(p, None);
            let source = read(&root, "main.tex")?;
            assert!(source.contains(r"\XeTeXinputnormalization=1"));
            if t.category == "vietnamese" {
                assert_eq!(source, t.example().unwrap());
                assert!(t.matches("tieng viet"));
            } else {
                assert!(source.contains(r"\mbox{}"));
            }
            assert_eq!(root.join("references.bib").exists(), t.has_bibliography);
            assert!(t.preview().starts_with(b"%PDF"));
            atomic_write(&root.join("main.tex"), b"original")?;
            assert!(create(tmp.path(), &t.id, t, &[], "Hello").is_err());
            assert_eq!(read(&root, "main.tex")?, "original");
        }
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
            tex_root(root, &files, "a/b.tex").as_deref(),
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
