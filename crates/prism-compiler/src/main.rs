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
    driver::{OutputFormat, PassSetting, ProcessingSessionBuilder},
    status::plain::PlainStatusBackend,
};

mod isolation;

trait LatexCompiler {
    fn compile(&self, request: &CompileRequest) -> Result<()>;
}

struct Xe;
struct Retex;

// Expose exactly the job's own bibliography, never arbitrary auxiliary paths
// supplied by TeX. Both engines hand us the bytes written by this run.
fn bibliography(r: &CompileRequest, name: &str, bytes: &[u8]) -> Result<()> {
    // BibTeX can write an empty .bbl and return success when the database
    // or style is missing. Never advertise that output as a fresh bibliography.
    if name.ends_with(".blg") {
        let log = String::from_utf8_lossy(bytes);
        if let Some(error) = log.lines().find(|line| {
            line.contains("couldn't open style file")
                || (r.mode.publishing() && line.contains("couldn't open database file"))
        }) {
            anyhow::bail!("{error}");
        }
    }
    if r.mode == Mode::Preflight && !bytes.is_empty() {
        let job = r.input.with_extension("bbl");
        let leaf = job.file_name().context("Invalid job name")?;
        if leaf == name {
            fs::write(r.output.join(leaf), bytes)?;
        }
    }
    Ok(())
}

fn tex_bundle(r: &CompileRequest) -> Result<Box<dyn tectonic_bundles::Bundle>> {
    let config = PersistentConfig::default();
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

    Ok(bundle)
}

// Tectonic's default pass always runs BibTeX when the aux contains
// \bibdata, replacing a supplied .bbl with an empty one if the database
// wasn't included. Run XeTeX alone, preserving its cross-reference files,
// then convert the in-memory XDV with the same read-only inputs.
fn convert_xdv(
    r: &CompileRequest,
    status: &mut PlainStatusBackend,
    files: tectonic::io::memory::MemoryFileCollection,
) -> Result<()> {
    use tectonic::io::{FilesystemIo, IoStack, MemoryIo};
    use tectonic_bridge_core::{CoreBridgeLauncher, MinimalDriver};
    let dir = r.input.parent().context("Invalid input parent")?;
    let job = r
        .input
        .file_stem()
        .and_then(|n| n.to_str())
        .context("Invalid input name")?;
    let pdf = format!("{job}.pdf");
    let mut memory = MemoryIo::new(true);
    memory.files.replace(files);
    let mut source = FilesystemIo::new(dir, false, false, Default::default());
    let mut bundle = tex_bundle(r)?;
    let mut driver = MinimalDriver::new(IoStack::new(vec![&mut memory, &mut source, &mut *bundle]));
    let mut launcher = CoreBridgeLauncher::new(&mut driver, status);
    tectonic::XdvipdfmxEngine::default()
        .build_date(std::time::SystemTime::now())
        .process(&mut launcher, &format!("{job}.xdv"), &pdf)?;
    let files = memory.files.borrow();
    fs::write(
        r.output.join(&pdf),
        &files.get(&pdf).context("No PDF output")?.data,
    )?;
    Ok(())
}

impl LatexCompiler for Xe {
    fn compile(&self, r: &CompileRequest) -> Result<()> {
        let mut status = PlainStatusBackend::default();
        status.always_stderr(true);
        let submission = r.mode.publishing();
        let supplied = r.mode == Mode::Submission && r.input.with_extension("bbl").is_file();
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
            .bundle(tex_bundle(r)?)
            .print_stdout(r.mode != Mode::Formula && !submission)
            .shell_escape_disabled()
            .synctex(r.mode.synctex())
            .output_format(OutputFormat::Pdf)
            .build_date_from_env(false);
        if r.mode == Mode::Formula {
            builder.reruns(0);
        }
        if supplied {
            builder.pass(PassSetting::Tex).do_not_write_output_files();
        }
        let mut session = builder.create(&mut status)?;
        let result = (0..if supplied { 3 } else { 1 }).try_for_each(|_| session.run(&mut status));
        let files = session.into_file_data();
        if submission {
            // Only the final pass is relevant. Citations are often undefined on the first.
            let log_path = r.input.with_extension("log");
            if let Some(log) = log_path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| files.get(n))
            {
                io::stderr().write_all(&log.data)?;
            }
        }
        result?;
        if supplied {
            return convert_xdv(r, &mut status, files);
        }
        for (name, file) in files {
            bibliography(r, &name, &file.data)?;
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
        let mut engine = Retex::new()
            .identity(identity)
            .shell(ShellEscape::Off)
            .downloads(if r.downloads {
                Downloads::Always
            } else {
                Downloads::Never
            })
            .synctex(r.mode.synctex())
            .keep_files(r.output.join("intermediates"));
        // ReTeX only preserves a supplied bibliography in its build directory
        // when the corresponding database is unavailable.
        let supplied = r.input.with_extension("bbl");
        if r.mode == Mode::Submission && supplied.is_file() {
            let name = supplied
                .file_name()
                .and_then(|s| s.to_str())
                .context("Invalid job name")?;
            engine = engine.file(name, fs::read(&supplied)?);
        }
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
        if r.mode.publishing() {
            for (name, bytes) in doc.outputs().written() {
                bibliography(r, name, bytes)?;
            }
        }
        if r.mode.synctex() {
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
    ensure!(
        !r.mode.publishing() || !r.downloads,
        "Submission builds must run offline"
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
