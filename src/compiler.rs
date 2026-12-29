//! Run a disposable compiler off the GPUI thread. Publish a complete build only on success.
mod draft;
mod glyphs;
pub(crate) use glyphs::missing_character;
mod report;
use crate::{project, runtime, synctex::SyncMap};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use prism_compiler_protocol::CompileRequest;
pub use prism_compiler_protocol::CompilerEngine;
pub(crate) use prism_compiler_protocol::Mode;
pub(crate) use report::source_stamp;
pub use report::{Diagnostic, Report, diagnostics};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Local to one project. A download grant is deliberately never persisted.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub engine: CompilerEngine,
    pub main: Option<String>,
    pub strict_offline: bool,
}

#[derive(Default, Clone, Copy)]
pub struct Run {
    engine: CompilerEngine,
    approval: Option<[u8; 32]>,
}

impl Options {
    pub fn load(store: &crate::storage::Store, root: &Path) -> Self {
        store.get(&format!("compiler:{}", root.display()))
    }
    pub fn save(&self, store: &crate::storage::Store, root: &Path) -> Result<()> {
        store.set(&format!("compiler:{}", root.display()), self)
    }
    pub fn run(&self, approval: Option<[u8; 32]>) -> Run {
        Run {
            engine: self.engine,
            approval: approval.filter(|_| !self.strict_offline),
        }
    }
}

impl Run {
    // Consent for an earlier failure cannot apply to a new chapter, edit or
    // main file. Re-check offline if the sources changed while Settings was open.
    fn downloads_for(self, revision: Option<[u8; 32]>) -> bool {
        revision.is_some() && self.approval == revision
    }

    fn request(
        self,
        root: &Path,
        input: &Path,
        output: &Path,
        mode: Mode,
        revision: Option<[u8; 32]>,
    ) -> Result<CompileRequest> {
        Ok(CompileRequest {
            root: root.canonicalize()?,
            input: input.canonicalize()?,
            output: output.canonicalize()?,
            cache: runtime::tex_cache()?,
            engine: self.engine,
            downloads: self.downloads_for(revision),
            mode,
        })
    }
}

pub struct Build {
    pub tex: String,
    pub pdf: String,
    pub data: Vec<u8>,
    pub map: SyncMap,
    pub elapsed: Duration,
}
pub enum Message {
    Sources([u8; 32]),
    Line(String),
    Done(Result<Build>),
}
pub struct Job {
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Job {
    pub fn start(root: PathBuf, tex: String, run: Run) -> (Self, Receiver<Message>) {
        Self::launch(move |flag, tx| compile(&root, &tex, flag, tx, run))
    }
    pub fn draft(
        root: PathBuf,
        tex: String,
        buffers: crate::bibliography::Files,
        run: Run,
    ) -> (Self, Receiver<Message>) {
        Self::launch(move |flag, tx| draft::preview(&root, &tex, &buffers, flag, tx, run))
    }
    fn launch(
        build: impl FnOnce(&AtomicBool, &Sender<Message>) -> Result<Build> + Send + 'static,
    ) -> (Self, Receiver<Message>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = async_channel::unbounded();
        thread::spawn(move || {
            let r = build(&flag, &tx);
            let _ = tx.send_blocking(Message::Done(r));
        });
        (Self { cancel }, rx)
    }
}
const RETRY: &str = "Checking for missing TeX packages…";
const MAX_LOG: usize = 3_000_000;
fn pipe(mut stream: impl Read, tx: &Sender<Message>, log: &Mutex<String>) {
    // Bound a single unterminated TeX line too. Drain the remaining bytes
    // so a verbose child can still exit after the UI log reaches the cap.
    for line in BufReader::new(stream.by_ref().take(MAX_LOG as u64))
        .split(b'\n')
        .map_while(Result::ok)
    {
        let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
        if log.len() >= MAX_LOG {
            break;
        }
        let mut text = String::from_utf8_lossy(&line).into_owned();
        text.truncate(text.floor_char_boundary(MAX_LOG - log.len()));
        log.push_str(&text);
        log.push('\n');
        let _ = tx.try_send(Message::Line(text));
    }
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
}

fn run(
    request: &CompileRequest,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
) -> Result<(ExitStatus, String)> {
    let mut cmd = runtime::compiler_worker()?;
    request.configure(&mut cmd);
    let payload = serde_json::to_vec(request)?;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Could not start Prism compiler")?;
    if let Err(error) = child.stdin.take().unwrap().write_all(&payload) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    let timeout = Duration::from_secs(if request.mode == Mode::Formula {
        4
    } else {
        240
    });
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let log = Mutex::new(String::new());
    let start = Instant::now();
    let status = thread::scope(|scope| -> Result<_> {
        scope.spawn(|| pipe(stdout, tx, &log));
        scope.spawn(|| pipe(stderr, tx, &log));
        loop {
            if cancel.load(Ordering::Acquire) || start.elapsed() > timeout {
                let _ = child.kill();
                let _ = child.wait();
                bail!(if cancel.load(Ordering::Acquire) {
                    "Compilation cancelled"
                } else {
                    "Compilation timed out"
                });
            }
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => (),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error.into());
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
    })?;
    Ok((status, log.into_inner().unwrap_or_else(|e| e.into_inner())))
}

#[derive(Default, Debug, PartialEq)]
pub enum Recovery {
    #[default]
    None,
    UnicodeEngine,
    Packages {
        names: Vec<String>,
        revision: [u8; 32],
    },
}

impl Recovery {
    pub fn from_failure(
        engine: CompilerEngine,
        lines: &[String],
        revision: Option<[u8; 32]>,
    ) -> Self {
        // A class can request missing metrics before fontspec rejects pdfTeX.
        // A package download cannot fix that engine mismatch.
        if engine == CompilerEngine::PdfLatex
            && lines.iter().any(|line| {
                (line.starts_with("error:") || line.starts_with("! "))
                    && (line.contains("fontspec package requires either XeTeX")
                        || (line.contains("Unicode character ")
                            && line.contains("not set up for use with LaTeX")))
            })
        {
            return Self::UnicodeEngine;
        }
        let Some(revision) = revision else {
            return Self::None;
        };
        let names = missing_resources(lines);
        if names.is_empty() {
            Self::None
        } else {
            Self::Packages { names, revision }
        }
    }
}

/// Only offer to download resources an engine can look up. In particular,
/// a missing chapter, user bibliography or image is a local project error.
fn missing_resources(lines: &[String]) -> Vec<String> {
    use std::sync::LazyLock;
    static RESOURCE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            concat!(
                r"(?i)(?:^|[\s`'“])(",
                r"[[:alnum:]_+.-]+\.(?:sty|cls|clo|bst|bbx|cbx|lbx|def|fd|tfm|otf|ttf|pfb|map|ldf|cfg|enc)",
                r"|(?:load)?hyph-[a-z0-9-]+\.tex|(?:tikz|pgf)library[[:alnum:]_.-]+\.code\.tex",
                r")\b",
            ),
        ).unwrap()
    });
    // ReTeX can report a metric or an OpenType font without a file extension.
    // Keep the reported name since the extension depends on the engine.
    static FONT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bfont `([[:alnum:]_+.-]+)[`'] not found\b").unwrap()
    });
    let mut found = std::collections::BTreeSet::new();
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if ![
            "not found",
            "cannot find",
            "can't find",
            "couldn't open",
            "not loadable",
            "not cached",
            "not in cache",
            "could not find",
            "wasn't found",
            "not installed",
            "missing font",
            "not available",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            continue;
        }
        for hit in RESOURCE.captures_iter(line).chain(FONT.captures_iter(line)) {
            let matched = hit.get(1).unwrap();
            // A class or style at the start of a diagnostic can be the
            // source location, e.g. "article.cls:20: font ... not found".
            if line[matched.end()..]
                .strip_prefix(':')
                .is_some_and(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit))
            {
                continue;
            }
            let name = matched.as_str();
            if name.len() <= 128 && !name.starts_with('.') {
                found.insert(name.to_string());
            }
            if found.len() >= 12 {
                break;
            }
        }
        if found.len() >= 12 {
            break;
        }
    }
    found.into_iter().collect()
}

fn typeset(request: CompileRequest, cancel: &AtomicBool, tx: &Sender<Message>) -> Result<Vec<u8>> {
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    let outcome = run(&request, cancel, tx)?;
    if !outcome.0.success() {
        let cause = outcome
            .1
            .lines()
            .find(|l| l.starts_with("error:") || l.starts_with("! ") || l.starts_with("caused by:"))
            .unwrap_or("Check the compilation log");
        bail!("{} ({}) · {}", request.engine.label(), outcome.0, cause);
    }
    let data = fs::read(
        request.output.join(
            request
                .input
                .with_extension("pdf")
                .file_name()
                .context("No PDF name")?,
        ),
    )
    .context("No PDF was generated")?;
    ensure!(data.starts_with(b"%PDF"), "Invalid PDF output");
    Ok(data)
}

pub fn formula(dir: &Path) -> Result<Vec<u8>> {
    let (tx, _) = async_channel::bounded(1);
    let output = dir.join("output");
    fs::create_dir(&output)?;
    let request =
        Run::default().request(dir, &dir.join("equation.tex"), &output, Mode::Formula, None)?;
    typeset(request, &AtomicBool::new(false), &tx)
}

/// Run in the caller's private tree. In particular, never publish to the
/// workspace or update the live preview's report, SyncTeX map or draft state.
pub(crate) struct SubmissionOutput {
    pub inputs: Vec<String>,
    pub pdf: Option<Vec<u8>>,
    pub bibliography: Option<Vec<u8>>,
    pub diagnostics: Vec<Diagnostic>,
}

pub(crate) fn submission(
    root: &Path,
    tex: &str,
    engine: CompilerEngine,
    mode: Mode,
    cancel: &AtomicBool,
) -> Result<SubmissionOutput> {
    ensure!(mode.publishing(), "Invalid submission mode");
    let input = project::project_path(root, tex)?;
    let output = tempfile::Builder::new()
        .prefix("prism-submit-out-")
        .tempdir()?;
    let (tx, rx) = async_channel::unbounded();
    let result = Run {
        engine,
        approval: None,
    }
    .request(root, &input, output.path(), mode, None)
    .and_then(|request| typeset(request, cancel, &tx));
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    let logs: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|msg| match msg {
            Message::Line(line) => Some(line),
            _ => None,
        })
        .collect();
    let mut diagnostics = diagnostics(&logs, tex, &project::scan(root)?);
    if let Err(e) = &result
        && !diagnostics.iter().any(|d| d.severity == "error")
    {
        diagnostics.push(Diagnostic {
            severity: "error",
            file: None,
            line: None,
            message: format!("{e:#}"),
            context: String::new(),
        });
    }
    let job = output
        .path()
        .join(input.file_name().context("Invalid main document")?);
    let preflight = mode == Mode::Preflight && result.is_ok();
    let inputs = if preflight {
        SyncMap::inputs(root, tex, &job.with_extension("synctex.gz")).unwrap_or_default()
    } else {
        Vec::new()
    };
    let bbl = job.with_extension("bbl");
    let bibliography = if preflight && bbl.is_file() && !bbl.is_symlink() {
        Some(fs::read(bbl)?)
    } else {
        None
    };
    Ok(SubmissionOutput {
        inputs,
        pdf: result.ok(),
        bibliography,
        diagnostics,
    })
}

static PUBLISH: Mutex<()> = Mutex::new(());

/// The PDF is the final publication step. A failed or blocked SyncTeX write
/// must leave the last successful document intact. If the PDF is locked,
/// restore the matching map as well.
fn publish(output: &Path, pdf: &[u8], map: &Path, sync: &[u8]) -> Result<()> {
    ensure!(
        !map.exists() || map.is_file(),
        "Invalid SyncTeX destination"
    );
    let old = match fs::read(map) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("Cannot read {}", map.display())),
    };
    project::atomic_write(map, sync)?;
    if let Err(error) = project::atomic_write(output, pdf) {
        match old {
            Some(bytes) => project::atomic_write(map, &bytes)?,
            None => fs::remove_file(map)?,
        }
        return Err(error);
    }
    Ok(())
}

pub fn compile(
    root: &Path,
    tex: &str,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
    options: Run,
) -> Result<Build> {
    let start = Instant::now();
    let path = project::project_path(root, tex)?;
    ensure!(path.is_file(), "Main document missing: {tex}");
    let stem = path.file_stem().context("No filename")?.to_string_lossy();
    let pdf = format!("{stem}.pdf");
    let sync = format!("{stem}.synctex.gz");
    let stamp = report::source_stamp(root, tex, &pdf)?;
    // Failed builds also need an identity. A newer edit must invalidate
    // old diagnostics even when the last successful PDF is still visible.
    let _ = tx.try_send(Message::Sources(stamp));
    let temp = tempfile::Builder::new().prefix("prism-build-").tempdir()?;
    let request = options.request(root, &path, temp.path(), Mode::Full, Some(stamp))?;
    let data = typeset(request, cancel, tx)?;
    let _guard = PUBLISH.lock().unwrap_or_else(|e| e.into_inner());
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    ensure!(
        report::source_stamp(root, tex, &pdf)? == stamp,
        "Project changed during compilation. Recompile the latest version."
    );
    let output = project::project_path(root, &pdf)?;
    let map_file = project::project_path(root, &sync)?;
    let sync_data = fs::read(temp.path().join(&sync))?;
    publish(&output, &data, &map_file, &sync_data)?;
    let map = SyncMap::load(root, tex).unwrap_or_default();
    Ok(Build {
        tex: tex.to_string(),
        pdf,
        data,
        map,
        elapsed: start.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publish_errors_preserve_the_last_document_and_map() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let pdf = tmp.path().join("main.pdf");
        let map = tmp.path().join("main.synctex.gz");
        fs::write(&pdf, b"old pdf")?;
        fs::create_dir(&map)?;
        assert!(publish(&pdf, b"new pdf", &map, b"new map").is_err());
        assert_eq!(fs::read(&pdf)?, b"old pdf");
        fs::remove_dir(&map)?;
        fs::remove_file(&pdf)?;
        fs::create_dir(&pdf)?;
        assert!(publish(&pdf, b"new pdf", &map, b"new map").is_err());
        assert!(!map.exists());
        fs::write(&map, b"old map")?;
        assert!(publish(&pdf, b"new pdf", &map, b"new map").is_err());
        assert_eq!(fs::read(&map)?, b"old map");
        Ok(())
    }

    #[test]
    fn preferences_are_per_project_and_consent_is_per_build() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let store = crate::storage::Store::at(tmp.path().join("profile"))?;
        let root = tmp.path().join("paper");
        let mut options = Options::load(&store, &root);
        assert_eq!(options, Options::default());
        assert_eq!(options.engine, CompilerEngine::Tectonic);
        let revision = Some([1; 32]);
        assert!(!options.run(None).downloads_for(None));
        assert!(!options.run(None).downloads_for(revision));
        options.engine = CompilerEngine::LuaLatex;
        options.main = Some("chapters/other.tex".into());
        assert!(options.run(revision).downloads_for(revision));
        assert!(!options.run(revision).downloads_for(Some([2; 32])));
        assert!(!options.run(revision).downloads_for(None));
        options.save(&store, &root)?;
        let restored = Options::load(&store, &root);
        assert_eq!(restored, options);
        assert!(!restored.run(None).downloads_for(revision));
        assert_eq!(
            Options::load(&store, &tmp.path().join("other")),
            Options::default()
        );
        options.strict_offline = true;
        assert!(!options.run(revision).downloads_for(revision));
        Ok(())
    }

    #[test]
    fn unicode_failures_take_priority_over_missing_fonts_in_pdftex() {
        let missing = "error: tikzposter.cls:220: font `ecrm2488` not found".to_owned();
        let revision = [3; 32];
        let engine = CompilerEngine::PdfLatex;
        let logs = std::slice::from_ref(&missing);
        assert_eq!(Recovery::from_failure(engine, logs, None), Recovery::None);
        assert_eq!(
            Recovery::from_failure(engine, logs, Some(revision)),
            Recovery::Packages {
                names: vec!["ecrm2488".into()],
                revision
            }
        );
        for fatal in [
            "! Fatal Package fontspec Error: The fontspec package requires either XeTeX or",
            "error: main.tex:35: Unicode character ạ (U+1EA1) not set up for use with LaTeX",
        ] {
            let logs = [missing.clone(), fatal.to_owned()];
            assert_eq!(
                Recovery::from_failure(engine, &logs, Some(revision)),
                Recovery::UnicodeEngine
            );
            assert_ne!(
                Recovery::from_failure(CompilerEngine::LuaLatex, &logs, Some(revision)),
                Recovery::UnicodeEngine
            );
        }
    }

    #[test]
    fn only_missing_distribution_resources_offer_downloads() {
        let logs = [
            "error: main.tex:3: ! LaTeX Error: File `cancel.sty' not found.",
            "! LaTeX Error: File `cancel.sty' not found.",
            "error: File `figure.png' not found.",
            "error: File `chapter.tex' not found.",
            "error: File `custom/private.sty' not found.",
            "error: article.cls:26: File `logo.png' not found.",
            "error: local.sty:10: File `cancel.sty' not found.",
            "error: main.tex:17: Undefined control sequence",
            "I couldn't open style file plain.bst",
            "error: file `hyph-fr.tex` not found",
            "error: main.tex:39: font `tcrm1000` not found",
        ]
        .map(str::to_owned);
        assert_eq!(
            missing_resources(&logs),
            ["cancel.sty", "hyph-fr.tex", "plain.bst", "tcrm1000"]
        );
    }

    #[test]
    fn missing_bibliography_style_is_actionable_offline() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        fs::write(
            root.join("main.tex"),
            r"\documentclass{article}
\begin{document}
\cite{key}
\bibliographystyle{nosuchprismstyle}
\bibliography{library}
\end{document}",
        )?;
        fs::write(
            root.join("library.bib"),
            "@article{key,author={A},title={B},year={2026}}",
        )?;
        let (tx, rx) = async_channel::unbounded();
        assert!(compile(&root, "main.tex", &false.into(), &tx, Run::default()).is_err());
        let mut lines = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let Message::Line(line) = event {
                lines.push(line);
            }
        }
        assert_eq!(missing_resources(&lines), ["nosuchprismstyle.bst"]);
        assert!(!root.join("main.pdf").exists());
        Ok(())
    }

    #[test]
    fn selected_main_precedes_active_file_and_never_escapes_inventory() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        fs::write(root.join("main.tex"), r"\documentclass{article}")?;
        fs::write(root.join("second.tex"), r"\documentclass{book}")?;
        fs::write(root.join("data.bib"), "")?;
        let files = project::scan(&root)?;
        let resolve = |main| project::tex_root(&root, &files, "second.tex", main);
        assert_eq!(resolve(None).as_deref(), Some("second.tex"));
        assert_eq!(resolve(Some("main.tex")).as_deref(), Some("main.tex"));
        for invalid in ["no.tex", "../main.tex", "data.bib"] {
            assert_eq!(resolve(Some(invalid)), None);
        }
        Ok(())
    }

    #[test]
    fn compatibility_engines_sync_and_preserve_the_last_good_pdf() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        fs::create_dir(root.join("chapters"))?;
        let file = "chapters/paper.tex";
        let body = r"\documentclass{article}
\begin{document}
Text.
\input{body}
\end{document}";
        fs::write(root.join("chapters/body.tex"), "One.\n\nTwo.\n")?;
        let cancel = AtomicBool::new(false);
        for engine in [CompilerEngine::PdfLatex, CompilerEngine::LuaLatex] {
            let (tx, _rx) = async_channel::unbounded();
            let run = Options {
                engine,
                ..Default::default()
            }
            .run(None);
            fs::write(root.join(file), body)?;
            let built = compile(&root, file, &cancel, &tx, run)?;
            assert_eq!(built.pdf, "paper.pdf");
            assert_eq!(crate::pdf::dimensions(&built.data)?.len(), 1);
            let node = built
                .map
                .forward("chapters/body.tex", 3)
                .context("No included source in SyncTeX")?;
            assert_eq!(node.page, 1);
            let sync = fs::read(root.join("paper.synctex.gz"))?;
            let draft = draft::preview(&root, file, &Default::default(), &cancel, &tx, run)?;
            assert!(draft.data.starts_with(b"%PDF"));
            fs::write(
                root.join(file),
                body.replace("Text.", r"\unknownprismcommand"),
            )?;
            let (tx, rx) = async_channel::unbounded();
            assert!(compile(&root, file, &cancel, &tx, run).is_err());
            let mut lines = vec![];
            while let Ok(message) = rx.try_recv() {
                if let Message::Line(line) = message {
                    lines.push(line);
                }
            }
            let issues = diagnostics(&lines, file, &project::scan(&root)?);
            assert!(
                issues
                    .iter()
                    .any(|d| d.file.as_deref() == Some(file) && d.line == Some(3)),
                "{issues:?}"
            );
            assert_eq!(built.data, fs::read(root.join("paper.pdf"))?);
            assert_eq!(sync, fs::read(root.join("paper.synctex.gz"))?);
        }
        Ok(())
    }

    #[test]
    fn offline_templates_and_error_recovery() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (tx, _rx) = async_channel::unbounded();
        let never = AtomicBool::new(false);
        for template in project::TEMPLATES {
            let (root, _) = project::create(tmp.path(), template.id, Some(template), &[], "")?;
            let result = compile(&root, "main.tex", &never, &tx, Default::default())?;
            assert!(result.data.len() > 300);
            assert_eq!(
                crate::pdf::dimensions(&result.data)?,
                crate::pdf::dimensions(template.preview)?,
                "{}",
                template.id
            );
            let old = fs::read(root.join("main.pdf"))?;
            project::atomic_write(
                &root.join("main.tex"),
                b"\\documentclass{article}\n\\begin{document}\n\\badcommand{}\n\\end{document}\n",
            )?;
            assert!(compile(&root, "main.tex", &never, &tx, Default::default()).is_err());
            assert_eq!(fs::read(root.join("main.pdf"))?, old);
        }
        Ok(())
    }
    #[test]
    fn sync_map_after_format() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let (tx, _rx) = async_channel::unbounded();
        let tex = runtime::format_tex(
            "\\documentclass{article}\n\\begin{document}\nText.\n\\section{More} Hello.\n\\end{document}\n",
            &root,
        )?;
        assert!(tex.contains("Text."));
        project::atomic_write(&root.join("main.tex"), tex.as_bytes())?;
        let built = compile(
            &root,
            "main.tex",
            &AtomicBool::new(false),
            &tx,
            Default::default(),
        )?;
        let n = built.map.forward("main.tex", 4).unwrap();
        assert_eq!(built.map.inverse(n.page, n.x, n.y).unwrap().0, "main.tex");
        assert_eq!(n.page, 1);
        Ok(())
    }
    #[test]
    fn cancel_before_publish() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (tx, _rx) = async_channel::unbounded();
        let root = tmp.path().canonicalize()?;
        project::atomic_write(
            &root.join("main.tex"),
            b"\\documentclass{article}\\begin{document}Hello.\\end{document}",
        )?;
        assert!(
            compile(
                &root,
                "main.tex",
                &AtomicBool::new(true),
                &tx,
                Default::default()
            )
            .is_err()
        );
        assert!(!root.join("main.pdf").exists());
        Ok(())
    }
}
