use super::*;

const APP: &str = "/usr/lib/prism-latex/prism";
const DPKG_DEB: &str = "/usr/bin/dpkg-deb";
const PKEXEC: &str = "/usr/bin/pkexec";
const APT_GET: &str = "/usr/bin/apt-get";

pub(crate) fn installed() -> bool {
    env::current_exe().is_ok_and(|exe| exe == Path::new(APP))
        && [DPKG_DEB, PKEXEC, APT_GET]
            .iter()
            .all(|path| Path::new(path).is_file())
}

pub(crate) struct Prepared;

pub(crate) fn prepare(package: Package) -> Result<Prepared> {
    ensure!(
        installed(),
        "Only the installed Debian package can be upgraded"
    );
    let version = package.version.to_string();
    for (field, expected) in [
        ("Package", "prism-latex"),
        ("Version", version.as_str()),
        ("Architecture", "amd64"),
    ] {
        let result = Command::new(DPKG_DEB)
            .arg("--field")
            .arg(&package.path)
            .arg(field)
            .output()?;
        ensure!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).trim() == expected,
            "Unexpected Debian package identity"
        );
    }
    let unpacked = package.dir.path().join("unpacked");
    let result = Command::new(DPKG_DEB)
        .arg("--extract")
        .arg(&package.path)
        .arg(&unpacked)
        .output()?;
    ensure!(result.status.success(), "Cannot unpack the Prism installer");
    self_check(&unpacked.join("usr/lib/prism-latex/prism"), &package)?;
    // Let the OS authenticate the user and manage dependencies. Never use a
    // shell, collect a password, permit package removals or allow a downgrade.
    let result = Command::new(PKEXEC)
        .args([
            APT_GET,
            "--assume-yes",
            "--no-remove",
            "--no-install-recommends",
            "install",
        ])
        .arg(package.path.canonicalize()?)
        .output()?;
    ensure!(
        result.status.success(),
        "System installation declined or failed"
    );
    Ok(Prepared)
}

impl Prepared {
    pub(crate) fn restart(self, projects: &[PathBuf]) -> Result<()> {
        launch(Path::new(APP), projects)
    }
}
