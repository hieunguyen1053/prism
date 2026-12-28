//! Windows can rename a running executable but cannot overwrite it. Move only
//! the entries shipped by Setup, leaving the executable at its old name until
//! last. These filesystem operations can be exercised on any test host.
use anyhow::{Result, ensure};
use std::{fs, path::Path};

pub(super) const APP: &str = "Prism.exe";
pub(super) const INSTALLED: [&str; 4] = ["resources", "Prism.ico", "Uninstall.exe", APP];

pub(super) fn replace(
    root: &Path,
    staging: tempfile::TempDir,
    register_and_launch: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let next = staging.path().join("new");
    let old = staging.path().join("previous");
    fs::create_dir(&old)?;
    let mut moved = Vec::new();
    let result = (|| -> Result<()> {
        for name in INSTALLED {
            let target = root.join(name);
            ensure!(!target.is_symlink(), "Unexpected installation link");
            fs::rename(&target, old.join(name))?;
            moved.push(name);
            fs::rename(next.join(name), &target)?;
        }
        register_and_launch(staging.path())
    })();
    if let Err(error) = result {
        let mut restored = true;
        for name in moved.into_iter().rev() {
            let target = root.join(name);
            if target.exists() && fs::rename(&target, next.join(name)).is_err() {
                restored = false;
                continue;
            }
            restored &= fs::rename(old.join(name), target).is_ok();
        }
        if !restored {
            // Never destroy the previous copy after a failed rollback.
            let _ = staging.keep();
        }
        return Err(error);
    }
    discard_previous_resources(staging.path());
    Ok(())
}

// A recursive TempDir cleanup can encounter the still-locked Prism.exe first
// and stop. Remove its large siblings now, while we own the staging directory.
// The new process only has to retry deleting the old executable after exit.
fn discard_previous_resources(stage: &Path) {
    let old = stage.join("previous");
    let _ = fs::remove_dir_all(old.join("resources"));
    let _ = fs::remove_file(old.join("Prism.ico"));
    let _ = fs::remove_file(old.join("Uninstall.exe"));
    let _ = fs::remove_dir(stage.join("new"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_update_leaves_only_the_running_executable_to_retry() -> Result<()> {
        let stage = tempfile::tempdir()?;
        let old = stage.path().join("previous");
        fs::create_dir_all(old.join("resources/tex-cache"))?;
        fs::create_dir(stage.path().join("new"))?;
        fs::write(old.join("resources/tex-cache/example"), "cache")?;
        for name in &INSTALLED[1..] {
            fs::write(old.join(name), "old")?;
        }
        discard_previous_resources(stage.path());
        assert_eq!(fs::read_dir(&old)?.count(), 1);
        assert_eq!(fs::read_to_string(old.join(APP))?, "old");
        assert!(!stage.path().join("new").exists());
        Ok(())
    }

    #[test]
    fn replace_only_setup_entries_and_roll_back_partial_or_failed_updates() -> Result<()> {
        for failure in ["partial", "launch", "none"] {
            let root = tempfile::tempdir()?;
            let staging = tempfile::tempdir_in(root.path())?;
            let next = staging.path().join("new");
            fs::create_dir(&next)?;
            fs::write(root.path().join("unrelated.txt"), "keep")?;
            for (dir, value) in [(root.path(), "old"), (next.as_path(), "new")] {
                fs::create_dir(dir.join("resources"))?;
                fs::write(dir.join("resources/tex-fmt.exe"), value)?;
                for name in &INSTALLED[1..] {
                    fs::write(dir.join(name), value)?;
                }
            }
            if failure == "partial" {
                fs::remove_file(next.join("Uninstall.exe"))?;
            }
            let result = replace(root.path(), staging, |stage| {
                assert_ne!(failure, "partial");
                assert_eq!(fs::read_to_string(root.path().join(APP))?, "new");
                assert_eq!(fs::read_to_string(stage.join("previous").join(APP))?, "old");
                ensure!(failure == "none", "Simulated launch failure");
                Ok(())
            });
            assert_eq!(result.is_ok(), failure == "none");
            let expected = if result.is_ok() { "new" } else { "old" };
            for name in &INSTALLED[1..] {
                assert_eq!(fs::read_to_string(root.path().join(name))?, expected);
            }
            assert_eq!(
                fs::read_to_string(root.path().join("resources/tex-fmt.exe"))?,
                expected
            );
            assert_eq!(
                fs::read_to_string(root.path().join("unrelated.txt"))?,
                "keep"
            );
        }
        Ok(())
    }
}
