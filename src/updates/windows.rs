use super::windows_files::{self, APP, INSTALLED};
use super::*;
use std::{os::windows::process::CommandExt, time::Duration};

const PREVIOUS: &str = "PRISM_PREVIOUS_UPDATE";

fn location() -> Option<PathBuf> {
    let root = dirs::data_local_dir()?.join(r"Programs\Prism");
    let exe = env::current_exe().ok()?;
    (!root.is_symlink()
        && root.join("Uninstall.exe").is_file()
        && same_file::is_same_file(exe, root.join(APP)).ok()?)
    .then_some(root)
}

pub(crate) fn installed() -> bool {
    location().is_some()
}

/// Windows keeps an executable locked until the previous process exits.
/// Only delete that one old executable inside our private staging directory.
pub(crate) fn cleanup() {
    let (Some(root), Ok(name)) = (location(), env::var(PREVIOUS)) else {
        return;
    };
    let Some(suffix) = name.strip_prefix(".prism-update-") else {
        return;
    };
    if suffix.is_empty() || !suffix.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return;
    }
    let stage = root.join(name);
    let old = stage.join("previous");
    if stage.is_symlink() || old.is_symlink() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..60 {
            if fs::remove_file(old.join(APP)).is_ok() || !old.join(APP).exists() {
                let _ = fs::remove_dir(&old);
                let _ = fs::remove_dir(&stage);
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

pub(crate) struct Prepared {
    staging: tempfile::TempDir,
    root: PathBuf,
    version: String,
}

pub(crate) fn prepare(package: Package) -> Result<Prepared> {
    let root = location().context("Run the per-user Windows installation")?;
    let staging = staging(&root)?;
    let next = staging.path().join("new");
    fs::create_dir(&next)?;
    // NSIS requires an unquoted /D= argument at the very end, even for
    // paths with spaces. Staging must not change shortcuts or the registry.
    let mut destination = std::ffi::OsString::from("/D=");
    destination.push(&next);
    let result = Command::new(&package.path)
        .args(["/S", "/PRISMSTAGE"])
        .raw_arg(destination)
        .status()?;
    ensure!(result.success(), "Setup failed");
    for file in INSTALLED {
        let path = next.join(file);
        ensure!(
            path.exists() && !path.is_symlink(),
            "Incomplete Windows installer"
        );
    }
    self_check(&next.join(APP), &package)?;
    Ok(Prepared {
        staging,
        root,
        version: package.version.to_string(),
    })
}

fn display_version(version: &str) -> Result<()> {
    let reg = PathBuf::from(env::var_os("SystemRoot").context("Missing SystemRoot")?)
        .join(r"System32\reg.exe");
    let result = Command::new(reg)
        .args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.logitropic.prism",
            "/v",
            "DisplayVersion",
            "/t",
            "REG_SZ",
            "/d",
            version,
            "/f",
        ])
        .creation_flags(0x08000000)
        .output()?;
    ensure!(
        result.status.success(),
        "Cannot update the Windows application version"
    );
    Ok(())
}

impl Prepared {
    pub(crate) fn restart(self, projects: &[PathBuf]) -> Result<()> {
        ensure!(
            location().as_ref() == Some(&self.root),
            "Installation has changed"
        );
        windows_files::replace(&self.root, self.staging, |stage| {
            display_version(&self.version)?;
            let result = Command::new(self.root.join(APP))
                .env(
                    PREVIOUS,
                    stage.file_name().context("Missing update directory")?,
                )
                .args(projects)
                .spawn();
            if let Err(error) = result {
                let _ = display_version(CURRENT);
                return Err(error.into());
            }
            Ok(())
        })
    }
}
