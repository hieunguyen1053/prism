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

pub fn resources() -> PathBuf {
    // Never discover executables from a document's working directory.
    if let Ok(exe) = std::env::current_exe()
        && let Some(mac) = exe.parent()
        && mac.ends_with("Contents/MacOS")
    {
        return mac.parent().unwrap().join("Resources");
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".work/vendor")
}

fn helper(name: &str) -> Result<Command> {
    let exe = resources().join(name);
    ensure!(
        exe.is_file(),
        "Missing {name}. Run scripts/prism bootstrap or reinstall Prism."
    );
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("LANG", "en_US.UTF-8");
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
    let base = if cfg!(debug_assertions) && !resources().ends_with("Contents/Resources") {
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
    let _guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let marker = target.join(concat!(".seed-", env!("CARGO_PKG_VERSION")));
    if !marker.is_file() && seed.is_dir() {
        for entry in walkdir::WalkDir::new(&seed) {
            let entry = entry?;
            let out = target.join(entry.path().strip_prefix(&seed)?);
            if entry.file_type().is_dir() {
                fs::create_dir_all(out)?;
            } else if entry.file_type().is_file() && !out.exists() {
                project::atomic_write(&out, &fs::read(entry.path())?)?;
            }
        }
        project::atomic_write(&marker, b"")?;
    }
    Ok(target)
}
pub fn tectonic() -> Result<Command> {
    let mut cmd = helper("tectonic")?;
    cmd.env("TECTONIC_CACHE_DIR", tex_cache()?)
        .arg("--untrusted")
        .arg("--color")
        .arg("never")
        .stdin(Stdio::null());
    Ok(cmd)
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

// This local build has no public update channel. Check the installed helpers
// against the versions pinned for this release, without contacting a server.
pub fn check_versions() -> Result<()> {
    for (name, expected) in [
        ("tectonic", "Tectonic 0.17.0"),
        ("tex-fmt", "tex-fmt 0.6.0"),
    ] {
        let output = helper(name)?.arg("--version").output()?;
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
    let pdf = crate::compiler::compile(&root, "main.tex", &false.into(), &tx, false)?;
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
    println!("Tectonic, tex-fmt, MuPDF, SyncTeX, AnyDoc and PDF Inspector ready");
    crate::agent::check_runtime()?;
    Ok(())
}
