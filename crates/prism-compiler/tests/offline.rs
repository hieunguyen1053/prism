use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use prism_compiler_protocol::{CompileRequest, CompilerEngine, Mode, worker};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Output, Stdio},
};

fn copy(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir(dst)?;
    for e in src.read_dir()? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy(&e.path(), &to)?;
        } else if e.file_type()?.is_file() {
            fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

fn run(request: &CompileRequest) -> Result<Output> {
    let mut command = worker(Path::new(env!("CARGO_BIN_EXE_prism-compiler")));
    request.configure(&mut command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(request)?)?;
    Ok(child.wait_with_output()?)
}

#[test]
fn all_engines_compile_offline_and_leave_sources_untouched() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let cache = base.join("cache");
    let seed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/vendor/tex-cache");
    copy(&seed, &cache).context("Run scripts/prism bootstrap before compiler tests")?;
    let root = base.join("input");
    fs::create_dir(&root)?;
    let input = root.join("paper.tex");
    fs::write(root.join("section.tex"), r"Hello $\frac{a}{b}$.")?;
    for engine in CompilerEngine::ALL {
        let output = base.join(format!("{engine:?}"));
        fs::create_dir(&output)?;
        let mut req = CompileRequest {
            engine,
            root: root.clone(),
            input: input.clone(),
            output: output.clone(),
            cache: cache.clone(),
            downloads: false,
            mode: Mode::Full,
        };
        let check = match engine {
            CompilerEngine::Tectonic => {
                r"\ifdefined\XeTeXversion\else\errmessage{Expected XeTeX}\fi"
            }
            CompilerEngine::PdfLatex => {
                r"\ifdefined\pdftexversion\else\errmessage{Expected pdfTeX}\fi"
            }
            CompilerEngine::LuaLatex => r"\directlua{tex.sprint('Lua')}",
        };
        fs::write(
            &input,
            format!(
                r"\documentclass{{article}}
\usepackage{{amsmath}}
\begin{{document}}
{check}
\input{{section}}
\end{{document}}"
            ),
        )?;
        let result = run(&req)?;
        ensure!(
            result.status.success(),
            "{engine:?} failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(fs::read(output.join("paper.pdf"))?.starts_with(b"%PDF"));
        let mut sync = String::new();
        GzDecoder::new(fs::File::open(output.join("paper.synctex.gz"))?)
            .read_to_string(&mut sync)?;
        assert!(
            sync.lines()
                .any(|l| l.starts_with("Input:") && l.ends_with("section.tex"))
        );
        assert_eq!(root.read_dir()?.count(), 2);
        let samples: &[&str] = match engine {
            CompilerEngine::Tectonic => &[], // Covered by the main app's gallery tests.
            CompilerEngine::PdfLatex => &["lab-report", "technical-report", "resume"],
            CompilerEngine::LuaLatex => &["vietnamese-report", "cover-letter", "two-column"],
        };
        for sample in samples {
            let folder = base.join(format!("{engine:?}-{sample}"));
            let template = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/templates")
                .join(sample);
            copy(&template, &folder)?;
            let output = base.join(format!("{engine:?}-{sample}-out"));
            fs::create_dir(&output)?;
            let result = run(&CompileRequest {
                root: folder.clone(),
                input: folder.join("main.tex"),
                output: output.clone(),
                cache: cache.clone(),
                engine,
                downloads: false,
                mode: Mode::Full,
            })?;
            ensure!(
                result.status.success(),
                "{engine:?} {sample} failed: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(fs::read(output.join("main.pdf"))?.starts_with(b"%PDF"));
            assert!(fs::metadata(output.join("main.synctex.gz"))?.len() > 0);
            ensure!(
                !String::from_utf8_lossy(&result.stderr).contains("Missing character:"),
                "{engine:?} {sample} glyphs missing"
            );
        }
        // Formula rendering is always offline, even if the caller sends a
        // malformed request. Invalid documents must not start an engine.
        req.mode = Mode::Formula;
        req.downloads = true;
        assert!(!run(&req)?.status.success());
        req.mode = Mode::Full;
        req.downloads = false;
        req.input = base.join("outside.tex");
        fs::write(&req.input, "not a project file")?;
        assert!(!run(&req)?.status.success());
    }
    Ok(())
}

#[test]
fn submission_uses_the_current_bibliography_offline() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let cache = base.join("cache");
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/vendor/tex-cache"),
        &cache,
    )?;
    for engine in CompilerEngine::ALL {
        let root = base.join(format!("{engine:?}"));
        fs::create_dir(&root)?;
        let input = root.join("study.tex");
        fs::write(
            &input,
            r"\documentclass{article}
\begin{document}
Results \cite{light}.
\bibliographystyle{ieeetr}
\bibliography{sources}
\end{document}",
        )?;
        fs::write(
            root.join("sources.bib"),
            "@book{light, title={Brightness}, author={White, Alice}, publisher={Prism}, year={2026}}",
        )?;
        let output = root.with_extension("out");
        fs::create_dir(&output)?;
        let mut request = CompileRequest {
            engine,
            mode: Mode::Preflight,
            root: root.clone(),
            input,
            output,
            cache: cache.clone(),
            downloads: true,
        };
        assert!(!run(&request)?.status.success());
        request.downloads = false;
        let result = run(&request)?;
        let log = String::from_utf8_lossy(&result.stderr);
        let bbl = fs::read_to_string(request.output.join("study.bbl")).unwrap_or_default();
        ensure!(
            result.status.success() && bbl.contains("Brightness"),
            "{engine:?}: {log}\n{bbl}"
        );
        assert!(!root.join("study.bbl").exists());
        fs::remove_file(root.join("sources.bib"))?;
        fs::write(root.join("study.bbl"), &bbl)?;
        assert!(request.output.join("study.synctex.gz").is_file());
        request.mode = Mode::Submission;
        request.downloads = true;
        assert!(!run(&request)?.status.success());
        request.downloads = false;
        request.output = root.with_extension("verify");
        fs::create_dir(&request.output)?;
        let result = run(&request)?;
        let log = String::from_utf8_lossy(&result.stderr);
        ensure!(
            result.status.success()
                && !log.contains("There were undefined citations")
                && !log.contains("Empty `thebibliography")
                && !log.contains("errors were issued by the BibTeX engine"),
            "{engine:?} cannot rebuild from bbl: {log}"
        );
        assert!(fs::read(request.output.join("study.pdf"))?.starts_with(b"%PDF"));
        assert_eq!(fs::read_to_string(root.join("study.bbl"))?, bbl);
        assert!(!request.output.join("study.synctex.gz").exists());
    }
    Ok(())
}
