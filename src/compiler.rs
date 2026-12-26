//! Run Tectonic off the GPUI thread. Publish a complete build only on success.
mod draft;
mod glyphs;
pub(crate) use glyphs::missing_character;
mod report;
use crate::{project, runtime, synctex::SyncMap};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
pub use report::{Diagnostic, Report, diagnostics};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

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
    pub fn start(root: PathBuf, tex: String) -> (Self, Receiver<Message>) {
        Self::launch(move |flag, tx| compile(&root, &tex, flag, tx, true))
    }
    pub fn draft(
        root: PathBuf,
        tex: String,
        buffers: crate::bibliography::Files,
    ) -> (Self, Receiver<Message>) {
        Self::launch(move |flag, tx| draft::preview(&root, &tex, &buffers, flag, tx, true))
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
fn pipe(stream: impl Read, tx: &Sender<Message>, log: &Mutex<String>) {
    for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
        let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
        if log.len() >= MAX_LOG {
            continue;
        }
        let text = String::from_utf8_lossy(&line).to_string();
        log.push_str(&text);
        log.push('\n');
        let _ = tx.try_send(Message::Line(text));
    }
}

fn run(
    root: &Path,
    tex: &Path,
    out: &Path,
    offline: bool,
    draft: bool,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
) -> Result<(ExitStatus, String)> {
    let mut cmd = runtime::tectonic()?;
    if offline {
        cmd.arg("--only-cached");
    }
    if !draft {
        cmd.arg("--synctex");
    }
    let mut child = cmd
        .current_dir(root)
        .arg("--outdir")
        .arg(out)
        .arg("--print")
        .arg(tex)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Could not start Tectonic")?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let log = Mutex::new(String::new());
    let start = Instant::now();
    let status = thread::scope(|scope| -> Result<_> {
        scope.spawn(|| pipe(stdout, tx, &log));
        scope.spawn(|| pipe(stderr, tx, &log));
        loop {
            if cancel.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(240) {
                let _ = child.kill();
                let _ = child.wait();
                bail!(if cancel.load(Ordering::Acquire) {
                    "Compilation cancelled"
                } else {
                    "Compilation timed out"
                });
            }
            if let Some(s) = child.try_wait()? {
                return Ok(s);
            }
            thread::sleep(Duration::from_millis(25));
        }
    })?;
    Ok((status, log.into_inner().unwrap_or_else(|e| e.into_inner())))
}

fn missing_dependency(log: &str) -> bool {
    let log = log.to_ascii_lowercase();
    [
        "not found",
        "couldn't open",
        "cannot find",
        "can't find",
        "missing font",
        "failed to find",
        "not available",
        "not loadable",
        "not cached",
        "please check if kpathsea",
        "not in cache",
        "could not open",
        "could not find",
        "wasn't found",
        "does not exist",
    ]
    .iter()
    .any(|s| log.contains(s))
}
fn typeset(
    root: &Path,
    path: &Path,
    out: &Path,
    draft: bool,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
    allow_fetch: bool,
) -> Result<Vec<u8>> {
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    let mut outcome = run(root, path, out, true, draft, cancel, tx)?;
    if !outcome.0.success()
        && allow_fetch
        && !cancel.load(Ordering::Acquire)
        && missing_dependency(&outcome.1)
    {
        let _ = tx.try_send(Message::Line(RETRY.into()));
        outcome = run(root, path, out, false, draft, cancel, tx)?;
    }
    if !outcome.0.success() {
        let cause = outcome
            .1
            .lines()
            .find(|l| l.starts_with("error:") || l.starts_with("! ") || l.starts_with("caused by:"))
            .unwrap_or("Check the compilation log");
        bail!("Tectonic ({}) · {}", outcome.0, cause);
    }
    let data = fs::read(
        out.join(
            path.with_extension("pdf")
                .file_name()
                .context("No PDF name")?,
        ),
    )
    .context("No PDF was generated")?;
    ensure!(data.starts_with(b"%PDF"), "Invalid PDF output");
    Ok(data)
}

static PUBLISH: Mutex<()> = Mutex::new(());
pub fn compile(
    root: &Path,
    tex: &str,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
    allow_fetch: bool,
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
    let data = typeset(root, &path, temp.path(), false, cancel, tx, allow_fetch)?;
    let _guard = PUBLISH.lock().unwrap_or_else(|e| e.into_inner());
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    ensure!(
        report::source_stamp(root, tex, &pdf)? == stamp,
        "Project changed during compilation. Recompile the latest version."
    );
    let output = project::project_path(root, &pdf)?;
    let map_file = project::project_path(root, &sync)?;
    let sync_data = fs::read(temp.path().join(&sync))?;
    project::atomic_write(&output, &data)?;
    project::atomic_write(&map_file, &sync_data)?;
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
    fn offline_templates_and_error_recovery() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (tx, _rx) = async_channel::unbounded();
        let never = AtomicBool::new(false);
        for template in project::TEMPLATES {
            let (root, _) = project::create(tmp.path(), template.id, Some(template), &[], "")?;
            let result = compile(&root, "main.tex", &never, &tx, false)?;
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
            assert!(compile(&root, "main.tex", &never, &tx, false).is_err());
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
        let built = compile(&root, "main.tex", &AtomicBool::new(false), &tx, false)?;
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
        assert!(compile(&root, "main.tex", &AtomicBool::new(true), &tx, false).is_err());
        assert!(!root.join("main.pdf").exists());
        Ok(())
    }
}
