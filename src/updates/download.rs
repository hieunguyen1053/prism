//! The notification cache is only a hint. Look up the release again on consent,
//! before opening any installer, and do not forward account credentials to the CDN.
use super::{RELEASES, Release, fetch, platform};
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Response;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;

pub(super) const MAX_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const MANIFEST: &str = "SHA256SUMS.txt";
pub(super) const MAX_MANIFEST: u64 = 16 * 1024;

/// A retry must fetch a new offer. Never install bytes that differ from the
/// release the user accepted, even if a publisher reused the version number.
#[derive(Debug)]
pub(super) struct Unverified;

impl std::fmt::Display for Unverified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The update does not match the accepted release")
    }
}

impl std::error::Error for Unverified {}

pub(super) struct Package {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub version: Version,
}

fn trusted_asset_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}

fn asset(version: &Version, name: &str) -> Result<Response> {
    let client = crate::net::client()?;
    let mut url = Url::parse(&format!("{RELEASES}/download/v{version}/{name}"))?;
    for _ in 0..4 {
        ensure!(trusted_asset_url(&url), Unverified);
        let response = client
            .get(url.clone())
            .timeout(Duration::from_secs(600))
            .send()?;
        if response.status().is_redirection() {
            url = url.join(
                response
                    .headers()
                    .get("location")
                    .context("Missing release redirect")?
                    .to_str()?,
            )?;
            continue;
        }
        ensure!(
            response.status() == reqwest::StatusCode::OK,
            "Asset download failed"
        );
        return Ok(response);
    }
    anyhow::bail!("Too many release redirects")
}

pub(super) fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|ch| ch.is_ascii_hexdigit())
}

fn checksum(manifest: &[u8], file: &str) -> Result<String> {
    let mut found = None;
    for line in std::str::from_utf8(manifest)?.lines() {
        let (hash, name) = line.split_once("  ").context("Invalid checksum list")?;
        if name == file {
            ensure!(found.is_none() && valid_hash(hash), "Invalid checksum");
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found.context("Missing installer checksum")
}

fn receive(
    mut input: impl Read,
    mut output: impl Write,
    size: u64,
    hash: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u8),
) -> Result<()> {
    ensure!((1..=MAX_BYTES).contains(&size), Unverified);
    let mut received = 0u64;
    let mut sha = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut previous = 0;
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        received += n as u64;
        ensure!(received <= size, Unverified);
        output.write_all(&buf[..n])?;
        sha.update(&buf[..n]);
        let percent = (100 * received / size) as u8;
        if percent != previous {
            progress(percent);
            previous = percent;
        }
    }
    ensure!(
        received == size && format!("{:x}", sha.finalize()) == hash,
        Unverified
    );
    Ok(())
}

fn confirm(accepted: &Release, live: &Release) -> Result<()> {
    ensure!(
        live.newer() && live.installer.is_some() && live == accepted,
        Unverified
    );
    Ok(())
}

pub(super) fn get(
    accepted: &Release,
    cancel: &AtomicBool,
    progress: impl FnMut(u8),
) -> Result<Package> {
    let release = fetch()?;
    confirm(accepted, &release)?;
    verified_package(&release, cancel, progress)
}

fn verified_package(
    release: &Release,
    cancel: &AtomicBool,
    progress: impl FnMut(u8),
) -> Result<Package> {
    let installer = release
        .installer
        .as_ref()
        .context("Missing release asset")?;
    let version = &release.version;
    let file = format!(
        "Prism-{version}-{}",
        platform().context("Unsupported platform")?
    );
    ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
    let mut manifest = Vec::new();
    asset(version, MANIFEST)?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut manifest)?;
    ensure!(manifest.len() as u64 <= MAX_MANIFEST, Unverified);
    let sha256 = checksum(&manifest, &file).context(Unverified)?;
    ensure!(sha256 == installer.sha256, Unverified);

    ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
    let dir = super::install::staging(&std::env::temp_dir())?;
    let path = dir.path().join(&file);
    let mut output = File::create_new(&path)?;
    receive(
        asset(version, &file)?,
        &mut output,
        installer.size,
        &sha256,
        cancel,
        progress,
    )?;
    output.sync_all()?;
    Ok(Package {
        dir,
        path,
        version: version.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_covers_version_size_and_digest() -> Result<()> {
        let accepted = Release {
            version: Version::new(42, 0, 0),
            installer: Some(super::super::Installer {
                size: 256,
                sha256: "a".repeat(64),
            }),
        };
        confirm(&accepted, &accepted)?;
        let mut live = accepted.clone();
        live.installer.as_mut().unwrap().sha256 = "b".repeat(64);
        assert!(confirm(&accepted, &live).unwrap_err().is::<Unverified>());
        live = accepted.clone();
        live.installer.as_mut().unwrap().size += 1;
        assert!(confirm(&accepted, &live).is_err());
        live = accepted.clone();
        live.version.patch += 1;
        assert!(confirm(&accepted, &live).is_err());
        live.installer = None;
        assert!(confirm(&live, &live).is_err());
        live = accepted.clone();
        live.version = Version::new(1, 0, 0);
        assert!(confirm(&live, &live).is_err());
        Ok(())
    }

    #[test]
    fn only_github_release_hosts_over_https() {
        for url in [
            "https://github.com/a",
            "https://release-assets.githubusercontent.com/path?token=opaque",
            "https://objects.githubusercontent.com/",
        ] {
            assert!(trusted_asset_url(&Url::parse(url).unwrap()));
        }
        for url in [
            "https://github.com.attacker.test/",
            "http://github.com/",
            "https://github.com:8443/",
            "https://user@github.com/",
            "file:///tmp/update",
        ] {
            assert!(!trusted_asset_url(&Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn require_one_exact_checksum_and_verified_bytes() -> Result<()> {
        let bytes = b"test installer";
        let size = bytes.len() as u64;
        let hash = format!("{:x}", Sha256::digest(bytes));
        let line = format!("{hash}  package.dmg\r\n");
        assert_eq!(checksum(line.as_bytes(), "package.dmg")?, hash);
        assert!(checksum(line.as_bytes(), "age.dmg").is_err());
        assert!(checksum(line.repeat(2).as_bytes(), "package.dmg").is_err());
        assert!(checksum(b"fake  package.dmg", "package.dmg").is_err());
        let mut out = vec![];
        let mut progress = Vec::new();
        receive(&bytes[..], &mut out, size, &hash, &false.into(), |p| {
            progress.push(p)
        })?;
        assert_eq!(out, bytes);
        assert_eq!(progress, [100]);
        for (size, digest, cancel) in [
            (0, &hash[..], false),
            (size - 1, &hash, false),
            (size + 1, &hash, false),
            (MAX_BYTES + 1, &hash, false),
            (size, "bad", false),
            (size, &hash, true),
        ] {
            let error =
                receive(&bytes[..], Vec::new(), size, digest, &cancel.into(), |_| {}).unwrap_err();
            assert_eq!(error.is::<Unverified>(), !cancel);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Downloads the latest public installer to a temporary directory without executing it"]
    fn public_package_integrity() -> Result<()> {
        let package = verified_package(&fetch()?, &false.into(), |_| {})?;
        assert!(package.path.is_file());
        Ok(())
    }
}
