use super::*;
use std::{ffi::CString, os::unix::ffi::OsStrExt};

const EXE: &str = "Contents/MacOS/prism";

fn bundle(exe: &Path) -> Option<&Path> {
    let app = exe.ancestors().nth(3)?;
    (app.extension()? == "app" && app.join(EXE) == exe).then_some(app)
}

pub(crate) fn installed() -> bool {
    env::current_exe().is_ok_and(|exe| bundle(&exe).is_some())
}

fn verify_bundle(app: &Path, version: &str) -> Result<()> {
    ensure!(
        app.is_dir() && !app.is_symlink(),
        "Invalid application bundle"
    );
    let plist = app.join("Contents/Info.plist");
    for (key, expected) in [
        ("CFBundleIdentifier", "com.logitropic.prism"),
        ("CFBundleShortVersionString", version),
        ("CFBundleExecutable", "prism"),
    ] {
        let output = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw"])
            .arg(&plist)
            .output()?;
        ensure!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == expected,
            "Unexpected Prism bundle identity"
        );
    }
    Ok(())
}

pub(crate) struct Prepared {
    staging: tempfile::TempDir,
    app: PathBuf,
}

pub(crate) fn prepare(package: Package) -> Result<Prepared> {
    let exe = env::current_exe()?.canonicalize()?;
    let app = bundle(&exe).context("Run the installed Prism app")?;
    verify_bundle(app, CURRENT)?;
    stage(package, app)
}

fn stage(package: Package, app: &Path) -> Result<Prepared> {
    // Stage on the installation volume so renamex_np can swap both names
    // atomically. A non-writable location fails before we touch the old app.
    let staging = staging(app.parent().context("No installation directory")?)?;
    let next = staging.path().join("Prism.app");
    let mount = package.dir.path().join("volume");
    fs::create_dir(&mount)?;
    let attached = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount)
        .arg(&package.path)
        .output()?;
    ensure!(
        attached.status.success(),
        "Unable to mount the Prism disk image"
    );
    let copy = Command::new("/usr/bin/ditto")
        .arg(mount.join("Prism.app"))
        .arg(&next)
        .output();
    let detached = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .output();
    if !detached.is_ok_and(|r| r.status.success()) {
        // Never recursively remove a mount point that is still in use.
        let _ = package.dir.keep();
        anyhow::bail!("Unable to detach the Prism disk image");
    }
    ensure!(copy?.status.success(), "Unable to stage the Prism app");
    verify_bundle(&next, &package.version.to_string())?;
    let signature = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"])
        .arg(&next)
        .output()?;
    ensure!(signature.status.success(), "Invalid Prism bundle signature");
    self_check(&next.join(EXE), &package)?;
    Ok(Prepared {
        staging,
        app: app.to_owned(),
    })
}

fn swap(a: &Path, b: &Path) -> Result<()> {
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both C strings are NUL-terminated and live for the entire call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

impl Prepared {
    pub(crate) fn restart(self, projects: &[PathBuf]) -> Result<()> {
        verify_bundle(&self.app, CURRENT)?;
        self.replace(|exe| launch(exe, projects))
    }

    fn replace(self, start: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let next = self.staging.path().join("Prism.app");
        swap(&next, &self.app)?;
        if let Err(error) = start(&self.app.join(EXE)) {
            if swap(&next, &self.app).is_err() {
                // Preserve the last working copy for recovery if rollback fails.
                let _ = self.staging.keep();
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_packaged_app_is_eligible() {
        assert_eq!(
            bundle(Path::new("/Applications/Prism.app/Contents/MacOS/prism")),
            Some(Path::new("/Applications/Prism.app"))
        );
        for path in [
            "/tmp/target/release/prism",
            "/tmp/test/Contents/MacOS/prism",
            "/tmp/Prism.app/Contents/Resources/prism",
        ] {
            assert!(bundle(Path::new(path)).is_none());
        }
    }

    #[test]
    fn replace_in_place_or_restore_on_launch_failure() -> Result<()> {
        let root = tempfile::tempdir()?;
        let app = root.path().join("My Prism.app");
        fs::create_dir(&app)?;
        fs::write(app.join("version"), "old")?;
        for succeeds in [false, true] {
            let staging = staging(root.path())?;
            let next = staging.path().join("Prism.app");
            fs::create_dir(&next)?;
            fs::write(next.join("version"), "new")?;
            let prepared = Prepared {
                staging,
                app: app.clone(),
            };
            let result = prepared.replace(|exe| {
                assert_eq!(exe, app.join(EXE));
                assert_eq!(fs::read_to_string(app.join("version"))?, "new");
                ensure!(succeeds, "Simulated launch failure");
                Ok(())
            });
            assert_eq!(result.is_ok(), succeeds);
            assert_eq!(
                fs::read_to_string(app.join("version"))?,
                if succeeds { "new" } else { "old" }
            );
            assert!(!next.exists());
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires the locally packaged Prism DMG"]
    fn stage_and_swap_packaged_dmg() -> Result<()> {
        let work = Path::new(".work").canonicalize()?;
        let root = tempfile::tempdir_in(&work)?;
        let app = root.path().join("Prism.app");
        fs::create_dir_all(app.join("Contents"))?;
        fs::copy("packaging/Info.plist", app.join("Contents/Info.plist"))?;
        fs::write(app.join("previous"), "fixture")?;
        let dir = tempfile::tempdir_in(&work)?;
        let path = PathBuf::from(format!("dist/Prism-{CURRENT}-macOS-arm64.dmg")).canonicalize()?;
        let package = Package {
            dir,
            path,
            version: CURRENT.parse()?,
        };
        let prepared = stage(package, &app)?;
        prepared.replace(|exe| {
            assert!(!app.join("previous").exists());
            verify_bundle(&app, CURRENT)?;
            let result = Command::new(exe)
                .env("PRISM_HOME", root.path().join("isolated profile"))
                .current_dir(root.path())
                .arg("--self-check")
                .output()?;
            ensure!(result.status.success(), "Replaced app failed to start");
            Ok(())
        })
    }
}
