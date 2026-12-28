//! Prepare and smoke-test the complete package in isolation before committing.
//! Only a packaged copy of Prism can replace itself. Never rewrite a checkout.
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::CURRENT;
use super::download::Package;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use anyhow::Context;
use anyhow::{Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(any(windows, test))]
#[path = "windows_files.rs"]
mod windows_files;
#[cfg(target_os = "windows")]
pub(super) use platform::cleanup;
pub(super) use platform::{Prepared, installed, prepare};

pub(super) fn staging(parent: &Path) -> Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".prism-update-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

fn self_check(exe: &Path, package: &Package) -> Result<()> {
    ensure!(
        exe.is_file() && !exe.is_symlink(),
        "Invalid Prism executable"
    );
    let result = Command::new(exe)
        .current_dir(package.dir.path())
        .env("PRISM_HOME", package.dir.path().join("profile"))
        .arg("--self-check")
        .output()?;
    let expected = format!("Prism {}", package.version);
    ensure!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout)
                .lines()
                .any(|s| s == expected),
        "The downloaded Prism app failed its self-check"
    );
    Ok(())
}

#[cfg(not(windows))]
fn launch(exe: &Path, projects: &[PathBuf]) -> Result<()> {
    ensure!(
        projects.iter().all(|path| path.is_absolute()),
        "Invalid project path"
    );
    Command::new(exe).args(projects).spawn()?;
    Ok(())
}
