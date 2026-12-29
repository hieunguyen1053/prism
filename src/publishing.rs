//! A submission never uses the live PDF or the history ZIP. Prepare an isolated
//! full build, review a frozen list of inputs, then test the actual archive.
mod archive;
mod scanner;
#[cfg(test)]
mod tests;

use crate::{
    compiler::{self, CompilerEngine, Diagnostic, SubmissionOutput},
    project::{self, Kind},
    references::{self, Project, health},
    vcs::{privacy, relative},
};
use anyhow::{Context, Result, ensure};
pub use archive::Package;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubmissionProfile {
    #[default]
    Arxiv,
    Journal,
}

impl SubmissionProfile {
    pub fn name(self, root: &Path) -> String {
        let project = root.file_name().unwrap_or_default().to_string_lossy();
        let suffix = match self {
            Self::Arxiv => "arxiv",
            Self::Journal => "journal",
        };
        format!("{project}-{suffix}.zip")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Main,
    Dependency,
    Bibliography,
    Generated,
    ManuscriptPdf,
    Supplement,
}

pub struct SubmissionFile {
    pub path: String,
    pub size: u64,
    pub origin: Origin,
    hash: [u8; 32],
}

impl SubmissionFile {
    fn new(path: String, bytes: &[u8], origin: Origin) -> Self {
        Self {
            path,
            size: bytes.len() as u64,
            origin,
            hash: Sha256::digest(bytes).into(),
        }
    }
}

#[derive(Default)]
pub struct PreflightReport {
    pub compiled: bool,
    pub issues: Vec<Diagnostic>,
}

impl PreflightReport {
    fn add(&mut self, path: &str, line: usize, message: String, severity: &'static str) {
        self.issues.push(Diagnostic {
            severity,
            file: Some(path.to_owned()),
            line: Some(line),
            message,
            context: String::new(),
        });
    }

    fn check(&mut self, project: &Project) {
        for finding in references::check::run(project, Default::default()).0 {
            let item = finding.problem;
            self.add(
                &finding.path,
                item.line,
                item.message.parts_in(&rust_i18n::locale()).0,
                finding.severity,
            );
        }
        let health = health::check(project, Default::default());
        for finding in health
            .findings
            .into_iter()
            .filter(|f| f.issue != health::Issue::Unused)
            .take(2000)
        {
            let kind = if finding.issue == health::Issue::Duplicate {
                tr!("citations.duplicate")
            } else {
                tr!("citations.missing")
            };
            let message = format!(
                "{} · {} · {}",
                tr!("command.citation_health"),
                kind,
                finding.key
            );
            self.add(
                &finding.target.path,
                finding.target.line,
                message,
                if finding.uncertain { "info" } else { "warning" },
            );
        }
    }

    fn build(&mut self, output: SubmissionOutput) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        self.compiled = output.pdf.is_some();
        self.issues.extend(output.diagnostics);
        self.issues.sort_by_key(|d| match d.severity {
            "error" => 0,
            "warning" => 1,
            _ => 2,
        });
        (output.pdf, output.bibliography)
    }
}

pub struct SubmissionManifest {
    root: PathBuf,
    snapshot: TempDir,
    revision: [u8; 32],
    pub main: String,
    pub engine: CompilerEngine,
    pub profile: SubmissionProfile,
    pub files: Vec<SubmissionFile>,
    pub report: PreflightReport,
    pub skipped: usize,
}

pub type Selection = BTreeSet<usize>;

fn active(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    Ok(())
}

fn job_name(main: &str, extension: &str) -> String {
    Path::new(main)
        .with_extension(extension)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn revision(root: &Path, main: &str) -> Result<[u8; 32]> {
    compiler::source_stamp(root, main, &job_name(main, "pdf"))
}

fn safe_path(rel: &str) -> bool {
    privacy::visible(rel)
        && rel.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.eq_ignore_ascii_case("node_modules")
                && !part.eq_ignore_ascii_case("AGENTS.md")
        })
}

// Explicitly list manuscript/supplement types. Kind::Text also covers unknown
// file extensions, editor backups and project-specific configuration.
fn candidate(rel: &str) -> bool {
    let ext = rel
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_ascii_lowercase();
    safe_path(rel)
        && (matches!(
            Kind::from_name(rel),
            Some(Kind::Tex | Kind::Image | Kind::Pdf | Kind::Style | Kind::Bib)
        ) || matches!(
            ext.as_str(),
            "eps"
                | "ps"
                | "pgf"
                | "tikz"
                | "pdf_tex"
                | "texi"
                | "clo"
                | "biblatex"
                | "bbx"
                | "cbx"
                | "lbx"
                | "ldf"
                | "ist"
                | "ind"
                | "otf"
                | "ttf"
                | "pfb"
                | "map"
                | "enc"
                | "lua"
                | "txt"
                | "md"
                | "tsv"
                | "csv"
                | "dat"
                | "data"
                | "xml"
                | "json"
                | "m"
                | "py"
                | "r"
                | "jl"
                | "c"
                | "cpp"
                | "java"
                | "rs"
                | "xlsx"
                | "docx"
                | "odt"
        ))
        && !rel.to_ascii_lowercase().ends_with(".run.xml")
}

const SNAPSHOT_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ITEMS: usize = 10_000;

impl SubmissionManifest {
    pub fn prepare(
        root: PathBuf,
        main: String,
        engine: CompilerEngine,
        profile: SubmissionProfile,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        active(cancel)?;
        ensure!(
            safe_path(&relative(&main)) && Kind::from_name(&main) == Some(Kind::Tex),
            "{}",
            tr!("submit.no_main")
        );
        project::project_path(&root, &main)?;
        let revision = revision(&root, &main)?;
        let snapshot = tempfile::Builder::new()
            .prefix("prism-submission-")
            .tempdir()?;
        let mut files = Vec::new();
        let mut skipped = 0;
        let mut total = 0;
        let pdf_name = job_name(&main, "pdf");
        for entry in project::walk(&root) {
            active(cancel)?;
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(rel) = entry.path().strip_prefix(&root)?.to_str() else {
                skipped += 1;
                continue;
            };
            let path = relative(rel);
            if !candidate(&path) || path.eq_ignore_ascii_case(&pdf_name) {
                skipped += 1;
                continue;
            }
            ensure!(
                entry.metadata()?.len() <= SNAPSHOT_BYTES - total && files.len() < MAX_ITEMS,
                "{}",
                tr!("submit.limit")
            );
            let from = project::project_path(&root, rel)?;
            let mut bytes = Vec::new();
            fs::File::open(&from)?
                .take(SNAPSHOT_BYTES - total + 1)
                .read_to_end(&mut bytes)?;
            total += bytes.len() as u64;
            ensure!(total <= SNAPSHOT_BYTES, "{}", tr!("submit.limit"));
            if privacy::credential(&bytes) {
                ensure!(path != relative(&main), "{}", tr!("submit.private"));
                skipped += 1;
                continue;
            }
            let to = project::project_path(snapshot.path(), &path)?;
            fs::create_dir_all(to.parent().unwrap())?;
            fs::write(to, &bytes)?;
            files.push(SubmissionFile::new(path, &bytes, Origin::Supplement));
        }
        ensure!(
            files.iter().any(|f| f.path == relative(&main)),
            "{}",
            tr!("submit.no_main")
        );
        let mut sources = project::scan(snapshot.path())?;
        // A data file is not normally editable but can be an explicit plot input.
        for file in &files {
            if Kind::from_name(&file.path).is_none() {
                sources.push(project::Entry {
                    rel: file.path.clone(),
                    kind: Kind::Text,
                    size: file.size,
                    modified: None,
                });
            }
        }
        let project = Project {
            root: snapshot.path().to_path_buf(),
            selected: Some(main.clone()),
            active: main.clone(),
            files: sources,
            buffers: Default::default(),
        };
        let mut report = PreflightReport::default();
        report.check(&project);
        active(cancel)?;
        let build = compiler::submission(
            snapshot.path(),
            &main,
            engine,
            compiler::Mode::Preflight,
            cancel,
        )?;
        let used = scanner::dependencies(&project, &main, &build.inputs, &mut report, cancel)?;
        for file in &mut files {
            if file.path == relative(&main) {
                file.origin = Origin::Main;
            } else if used.contains(&file.path) {
                file.origin = if Kind::from_name(&file.path) == Some(Kind::Bib) {
                    Origin::Bibliography
                } else {
                    Origin::Dependency
                };
            }
        }
        active(cancel)?;
        let (pdf, bbl) = report.build(build);
        let mut generated = |name: String, bytes: &[u8], origin| -> Result<()> {
            ensure!(
                safe_path(&name) && !privacy::credential(bytes),
                "{}",
                tr!("submit.private")
            );
            let dest = project::project_path(snapshot.path(), &name)?;
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::File::create_new(dest)?.write_all(bytes)?;
            files.push(SubmissionFile::new(name, bytes, origin));
            Ok(())
        };
        if let Some(bbl) = bbl {
            let name = Path::new(&main).with_extension("bbl");
            generated(relative(&name.to_string_lossy()), &bbl, Origin::Generated)?;
        }
        if profile == SubmissionProfile::Journal
            && let Some(pdf) = pdf
        {
            generated(pdf_name, &pdf, Origin::ManuscriptPdf)?;
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let result = Self {
            root,
            snapshot,
            revision,
            main,
            engine,
            profile,
            files,
            report,
            skipped,
        };
        result.check_current()?;
        Ok(result)
    }

    pub fn selection(&self) -> Selection {
        let bbl = self.files.iter().any(|f| f.origin == Origin::Generated);
        self.files
            .iter()
            .enumerate()
            .filter_map(|(i, file)| match file.origin {
                Origin::Main | Origin::Generated | Origin::Dependency => Some(i),
                Origin::Bibliography if !bbl || self.profile == SubmissionProfile::Journal => {
                    Some(i)
                }
                _ => None,
            })
            .collect()
    }

    pub fn check_current(&self) -> Result<()> {
        ensure!(
            revision(&self.root, &self.main)? == self.revision,
            "{}",
            tr!("submit.changed")
        );
        Ok(())
    }
}
