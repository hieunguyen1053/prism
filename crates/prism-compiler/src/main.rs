//! Disposable native compiler. No command line is accepted. Each request
//! starts with fresh engine state, a private output directory and no shell.
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::GzEncoder};
use prism_compiler_protocol::{CompileRequest, CompilerEngine, Mode, VERSION};
use std::{
    fs,
    io::{self, Read, Write},
    process::ExitCode,
};
use tectonic::{
    config::PersistentConfig,
    driver::{OutputFormat, ProcessingSessionBuilder},
    status::plain::PlainStatusBackend,
};

mod isolation;

trait LatexCompiler {
    fn compile(&self, request: &CompileRequest) -> Result<()>;
}

struct Xe;
struct Retex;

impl LatexCompiler for Xe {
    fn compile(&self, r: &CompileRequest) -> Result<()> {
        let config = PersistentConfig::default();
        let mut status = PlainStatusBackend::default();
        status.always_stderr(true);
        let url = config.default_bundle_loc();
        let bundle: Box<dyn tectonic_bundles::Bundle> = if r.downloads {
            tectonic_bundles::detect_bundle(url.into(), false, Some(r.cache.join("bundles")))?
                .context("Unrecognized TeX bundle")?
        } else {
            // Even an only-cached HTTP bundle can revalidate a stale digest.
            // Use the local directory directly for all ordinary builds.
            let folder = r.cache.join("bundles");
            let key = tectonic_io_base::app_dirs::sanitize(url);
            let hash = fs::read_to_string(folder.join("hashes").join(key))
                .context("Cannot open the local TeX bundle")?;
            let hash = hash.trim();
            ensure!(
                hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid TeX bundle id"
            );
            let dir = folder.join("data").join(hash);
            let stamp = dir.join("SHA256SUM");
            if !stamp.is_file() {
                fs::write(stamp, hash).context("Cannot initialize TeX bundle")?;
            }
            Box::new(tectonic_bundles::dir::DirBundle::new(dir))
        };
        let mut builder = ProcessingSessionBuilder::default();
        builder
            .primary_input_path(&r.input)
            .tex_input_name(
                r.input
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("Invalid input name")?,
            )
            .output_dir(&r.output)
            .format_name("latex")
            .format_cache_path(r.cache.join("formats"))
            .bundle(bundle)
            .print_stdout(r.mode != Mode::Formula)
            .shell_escape_disabled()
            .synctex(r.mode == Mode::Full)
            .output_format(OutputFormat::Pdf)
            .build_date_from_env(false);
        if r.mode == Mode::Formula {
            builder.reruns(0);
        }
        let mut session = builder.create(&mut status)?;
        session.run(&mut status)?;
        // Tectonic can return success after BibTeX failed to load a style.
        // Preserve the exact filename for an offline retry and don't publish
        // the incomplete bibliography over the previous successful build.
        for (name, file) in session.into_file_data() {
            if name.ends_with(".blg") {
                let log = String::from_utf8_lossy(&file.data);
                if let Some(error) = log.lines().find(|l| l.contains("couldn't open style file")) {
                    anyhow::bail!("{error}");
                }
            }
        }
        Ok(())
    }
}

fn diagnostics(items: &[retex::Diagnostic], log: &str) {
    for d in items {
        let level = match d.severity {
            retex::Severity::Error => "error",
            retex::Severity::Warning => "warning",
            _ => "note",
        };
        let file = d.file.as_deref().unwrap_or("");
        let loc = if let Some(line) = d.line {
            format!("{file}:{line}: ")
        } else {
            String::new()
        };
        eprintln!("{level}: {loc}{}", d.message);
        for help in &d.help {
            if !help.contains("tlmgr ") {
                eprintln!("note: {help}");
            }
        }
    }
    eprintln!("{log}");
}

impl LatexCompiler for Retex {
    fn compile(&self, r: &CompileRequest) -> Result<()> {
        use retex::{Downloads, Identity, Retex, ShellEscape};
        let identity = match r.engine {
            CompilerEngine::PdfLatex => Identity::PdfLatex,
            CompilerEngine::LuaLatex => Identity::LuaLatex,
            CompilerEngine::Tectonic => unreachable!(),
        };
        let engine = Retex::new()
            .identity(identity)
            .shell(ShellEscape::Off)
            .downloads(if r.downloads {
                Downloads::Always
            } else {
                Downloads::Never
            })
            .synctex(r.mode == Mode::Full)
            .keep_files(r.output.join("intermediates"));
        let doc = match engine.compile_file(&r.input) {
            Ok(doc) => doc,
            Err(e) => {
                if let retex::Error::Failed {
                    diagnostics: items,
                    log,
                } = &e
                {
                    diagnostics(items, log);
                    if log.lines().any(|line| {
                        line.starts_with("Output written on ") && line.contains(".dvi (")
                    }) {
                        anyhow::bail!(
                            "DVI preview is unavailable. Enable PDF output in this document."
                        );
                    }
                }
                return Err(e.into());
            }
        };
        diagnostics(doc.diagnostics(), doc.log());
        ensure!(
            doc.errors().next().is_none(),
            "The document contains errors"
        );
        let name = r
            .output
            .join(r.input.file_name().context("Invalid input name")?);
        fs::write(name.with_extension("pdf"), doc.pdf())?;
        if r.mode == Mode::Full {
            let file = fs::File::create(name.with_extension("synctex.gz"))?;
            let mut enc = GzEncoder::new(file, Compression::fast());
            enc.write_all(doc.synctex().context("No SyncTeX data")?)?;
            enc.finish()?;
        }
        Ok(())
    }
}

fn execute() -> Result<()> {
    let mut input = Vec::new();
    io::stdin().take(128 * 1024).read_to_end(&mut input)?;
    if input.is_empty() {
        println!("{VERSION}");
        return Ok(());
    }
    let r: CompileRequest = serde_json::from_slice(&input)?;
    ensure!(
        r.root.is_absolute()
            && r.cache.is_absolute()
            && r.output.is_absolute()
            && r.input.canonicalize()?.starts_with(r.root.canonicalize()?),
        "Invalid build paths"
    );
    ensure!(
        r.mode != Mode::Formula || (!r.downloads && r.engine == CompilerEngine::Tectonic),
        "Invalid formula request"
    );
    isolation::restrict(&r)?;
    // Both ReTeX modes share an extracted bundle. Never initialize it twice
    // concurrently. OS locks are released even when a build is cancelled.
    let name = if r.engine == CompilerEngine::Tectonic {
        ".tectonic.lock"
    } else {
        ".retex.lock"
    };
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(r.cache.join(name))
        .context("Cannot open compiler cache lock")?;
    if r.engine == CompilerEngine::Tectonic && !r.downloads {
        // Offline sessions read the seeded bundle and format. A formula
        // preview must not queue behind other documents' full builds.
        lock.lock_shared()?;
    } else {
        lock.lock()?;
    }
    fs::create_dir_all(r.cache.join("formats")).context("Cannot create format cache")?;
    match r.engine {
        CompilerEngine::Tectonic => Xe.compile(&r),
        _ => {
            fs::create_dir_all(r.cache.join("retex")).context("Cannot create ReTeX cache")?;
            Retex.compile(&r)
        }
    }
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
