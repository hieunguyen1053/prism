//! Bundled resources and small native helper processes.
use crate::project;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

pub const SHORTCUT_PREFIX: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};

pub const fn shortcut_static(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub fn shortcut_label(key: &str) -> String {
    format!("{SHORTCUT_PREFIX}{key}")
}

pub fn platform_label() -> String {
    let os = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    };
    format!("{os} {}", std::env::consts::ARCH)
}

pub fn resources() -> PathBuf {
    // Never discover executables from a document's working directory.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(target_os = "macos")]
        if dir.ends_with("Contents/MacOS") {
            return dir.parent().unwrap().join("Resources");
        }
        #[cfg(not(target_os = "macos"))]
        if dir.join("resources").is_dir() {
            return dir.join("resources");
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".work/vendor")
}

fn helper(name: &str) -> Result<Command> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let exe = resources().join(exe_name);
    ensure!(
        exe.is_file(),
        "Missing {name}. Run scripts/prism bootstrap or reinstall Prism."
    );
    let mut cmd = Command::new(exe);
    cmd.env_clear().env("LANG", "en_US.UTF-8");
    #[cfg(windows)]
    {
        cmd.env("PATH", r"C:\Windows\System32;C:\Windows");
        for var in [
            "SYSTEMROOT",
            "WINDIR",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "USERNAME",
        ] {
            if let Some(value) = std::env::var_os(var) {
                cmd.env(var, value);
            }
        }
    }
    #[cfg(unix)]
    cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    for var in [
        "HOME",
        "TMPDIR",
        "USER",
        "LOGNAME",
        "LC_CTYPE",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
    ] {
        if let Some(value) = std::env::var_os(var) {
            cmd.env(var, value);
        }
    }
    Ok(cmd)
}
static CACHE: Mutex<()> = Mutex::new(());
pub fn tex_cache() -> Result<PathBuf> {
    let seed = resources().join("tex-cache");
    // The distribution seed only contains resources from tracked fixtures.
    // Keep packages requested by development projects in a separate cache.
    let packaged = resources()
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("resources"));
    let base = if cfg!(debug_assertions) && !packaged {
        resources()
            .parent()
            .context("Missing checkout")?
            .join("tex-work")
    } else if std::env::var_os("PRISM_HOME").is_some() {
        crate::storage::home().join("Cache")
    } else {
        dirs::cache_dir()
            .context("Cannot locate cache")?
            .join("com.logitropic.prism")
    };
    let target = base.join("tex-0.17");
    ensure!(
        !base.is_symlink() && !target.is_symlink(),
        "Unexpected TeX cache link"
    );
    // Track new fonts separately so an existing installation at the same
    // application version can pick up the journal and aligned math fixtures.
    let journal_fonts = target.join(".journal-fonts-2");
    let mut refresh = seed.is_dir() && !journal_fonts.is_file();
    let _guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // Include the shared gallery classes, fonts and hyphenation patterns.
    let marker = target.join(concat!(".seed-", env!("CARGO_PKG_VERSION"), "-7"));
    if !marker.is_file() && seed.is_dir() {
        refresh = true;
    }
    if refresh {
        for entry in walkdir::WalkDir::new(&seed) {
            let entry = entry?;
            let out = target.join(entry.path().strip_prefix(&seed)?);
            if entry.file_type().is_dir() {
                fs::create_dir_all(out)?;
            } else if entry.file_type().is_file() && !out.exists() {
                project::atomic_write(&out, &fs::read(entry.path())?)?;
            }
        }
        project::atomic_write(&journal_fonts, b"")?;
        project::atomic_write(&marker, b"")?;
    }
    Ok(target)
}
pub fn compiler_worker() -> Result<Command> {
    let worker = helper("prism-compiler")?;
    Ok(prism_compiler_protocol::worker(Path::new(
        worker.get_program(),
    )))
}

pub fn format_tex(text: &str, root: &Path) -> Result<String> {
    let mut child = helper("tex-fmt")?
        .current_dir(root)
        .arg("--stdin")
        .arg("--noconfig")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().context("Formatter unavailable")?;
    let output = std::thread::scope(|scope| -> Result<_> {
        let writer = scope.spawn(move || input.write_all(text.as_bytes()));
        let output = child.wait_with_output()?;
        writer
            .join()
            .map_err(|_| anyhow::anyhow!("Formatter interrupted"))??;
        Ok(output)
    })?;
    ensure!(
        output.status.success(),
        "tex-fmt: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(
        text.trim().is_empty() || !output.stdout.is_empty(),
        "Empty formatter output"
    );
    Ok(String::from_utf8(output.stdout)?)
}

// This local diagnostic checks the installed helpers
// against the versions pinned for this release, without contacting a server.
pub fn check_versions() -> Result<()> {
    for (name, expected) in [
        ("prism-compiler", prism_compiler_protocol::VERSION),
        ("tex-fmt", "tex-fmt 0.6.0"),
    ] {
        let mut command = if name == "prism-compiler" {
            compiler_worker()?
        } else {
            helper(name)?
        };
        if name == "tex-fmt" {
            command.arg("--version");
        }
        let output = command.stdin(Stdio::null()).output()?;
        ensure!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == expected,
            "Expected {expected}. Reinstall Prism or run scripts/prism bootstrap."
        );
    }
    Ok(())
}

/// Fully offline smoke test for the installed bundle. No credentials or project
/// database are opened, even when invoked from a user's document directory.
pub fn self_check() -> Result<()> {
    check_versions()?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let text = format_tex(include_str!("../tests/tex-resources/basic.tex"), &root)?;
    project::atomic_write(&root.join("main.tex"), text.as_bytes())?;
    let (tx, _rx) = async_channel::unbounded();
    let pdf = crate::compiler::compile(&root, "main.tex", &false.into(), &tx, Default::default())?;
    let page = crate::pdf::thumbnail(&pdf.data, 0, 320.)?;
    ensure!(
        page.1 == 1 && !page.0.bytes().is_empty(),
        "PDF rasterization failed"
    );
    ensure!(
        pdf.map.forward("main.tex", 4).is_some(),
        "No matching SyncTeX entry"
    );
    use crate::reader::{Document, Part};
    let pages =
        Document::parse(Path::new(&pdf.pdf), pdf.data)?.read(None, None, Some("1"), || Ok(()))?;
    ensure!(
        pages
            .parts
            .iter()
            .any(|p| matches!(p,Part::Image(url) if url.starts_with("data:image/"))),
        "The installed document reader could not render a PDF"
    );
    let csv = Document::parse(Path::new("probe.csv"), b"name,value\nPrism,1\n".to_vec())?;
    ensure!(
        matches!(csv,Document::Markdown(ref text) if text.contains("Prism")),
        "The installed document converter could not read CSV"
    );
    for engine in [
        crate::compiler::CompilerEngine::PdfLatex,
        crate::compiler::CompilerEngine::LuaLatex,
    ] {
        let options = crate::compiler::Options {
            engine,
            ..Default::default()
        };
        let built =
            crate::compiler::compile(&root, "main.tex", &false.into(), &tx, options.run(None))?;
        let pages = crate::pdf::dimensions(&built.data)?.len();
        ensure!(
            pages == 1,
            "Expected one page from {}, got {pages}",
            engine.label()
        );
        ensure!(
            built.map.forward("main.tex", 4).is_some(),
            "No SyncTeX position for main.tex from {}",
            engine.label()
        );
    }
    println!("Tectonic, ReTeX, tex-fmt, MuPDF, SyncTeX, AnyDoc and PDF Inspector ready");
    crate::agent::check_runtime()?;
    println!("Prism {}", env!("CARGO_PKG_VERSION"));
    Ok(())
}
