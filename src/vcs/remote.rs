//! Use the system Git transport and its OS credential helper. Network calls
//! always specify one destination and refspec. Never show a credential URL,
//! run a project hook, follow tags, recurse into submodules or alter FETCH_HEAD.
use crate::github::{self, Account};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use git2::Repository;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    fetch: String,
    push: String,
}

fn endpoint(raw: &str) -> Result<String> {
    ensure!(
        !raw.is_empty()
            && raw.len() <= 2048
            && !raw.starts_with('-')
            && !raw.chars().any(char::is_control)
            && !super::privacy::credential(raw.as_bytes()),
        "Invalid Git remote"
    );
    if let Some((host, path)) = raw.strip_prefix("git@").and_then(|s| s.split_once(':')) {
        ensure!(
            !host.starts_with('-')
                && !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
                && !path.is_empty()
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)),
            "Unsupported SSH remote"
        );
        return Ok(raw.into());
    }
    let local = if Path::new(raw).is_absolute() {
        Path::new(raw).to_path_buf()
    } else {
        let url = url::Url::parse(raw)
            .map_err(|_| anyhow::anyhow!("Use an HTTPS, SSH or absolute local Git remote."))?;
        ensure!(
            url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && (url.username().is_empty() || url.scheme() == "ssh" && url.username() == "git"),
            "Remove embedded credentials and use your Git credential manager or SSH agent."
        );
        if matches!(url.scheme(), "https" | "ssh") && url.host_str().is_some() {
            return Ok(raw.into());
        }
        ensure!(
            url.scheme() == "file",
            "Use an HTTPS, SSH or local Git remote."
        );
        url.to_file_path()
            .map_err(|_| anyhow::anyhow!("Invalid local remote"))?
    };
    let path = local
        .canonicalize()
        .context("Local remote is unavailable.")?;
    ensure!(
        path.is_dir()
            && !path
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".prism")),
        "Choose a project repository as remote."
    );
    Ok(path.to_str().context("Unsupported remote path")?.to_owned())
}

impl Remote {
    /// Clone in a new sibling directory. Never let a remote checkout overwrite
    /// an existing project or leave a half-written destination on failure.
    pub(crate) fn clone_into(
        url: &str,
        parent: &Path,
        name: &str,
        account: Option<&Account>,
    ) -> Result<PathBuf> {
        let url = endpoint(url)?;
        let remote = Self {
            name: "origin".into(),
            fetch: url.clone(),
            push: url.clone(),
        };
        std::fs::create_dir_all(parent)?;
        let parent = parent.canonicalize()?;
        ensure!(
            Path::new(name).file_name() == Some(std::ffi::OsStr::new(name)),
            "Choose a valid destination folder."
        );
        let dest = crate::project::project_path(&parent, name)?;
        ensure!(
            !dest.try_exists()?,
            "The destination already exists. Choose another folder."
        );
        let temp = tempfile::Builder::new()
            .prefix(".git-import-")
            .tempdir_in(&parent)?;
        remote.run(
            temp.path(),
            false,
            account,
            &[
                "clone",
                "--no-checkout",
                "--no-local",
                "--no-recurse-submodules",
                "--template=",
                "--",
                &url,
                "checkout",
            ],
        )?;
        let work = temp.path().join("checkout");
        {
            let repo = super::repository(&work)?;
            ensure!(
                Self::configured(&repo)? == remote,
                "Unexpected remote after cloning."
            );
            // An unborn main can differ from libgit2's default initial branch.
            // Inspect HEAD directly so an empty GitHub repo imports correctly.
            if let Some(tip) = super::local::Head::read(&repo)?.id {
                super::privacy::checkout(&repo, tip)?;
                let mut checkout = git2::build::CheckoutBuilder::new();
                checkout
                    .safe()
                    .overwrite_ignored(false)
                    .allow_conflicts(false);
                repo.checkout_head(Some(&mut checkout))?;
            } else {
                ensure!(
                    repo.references()?.next().is_none(),
                    "GitHub has no default branch checked out. Select a default branch and try again."
                );
            }
        }
        crate::project::rename_no_replace(&work, &dest)
            .context("Cannot place the new checkout. Choose another folder.")?;
        Ok(dest)
    }

    pub fn configured(repo: &Repository) -> Result<Self> {
        let remotes = repo.remotes()?;
        let upstream = repo.head().ok().and_then(|head| {
            let name = head.shorthand()?;
            repo.config()
                .ok()?
                .get_string(&format!("branch.{name}.remote"))
                .ok()
        });
        let name = upstream
            .or_else(|| {
                remotes
                    .iter()
                    .flatten()
                    .find(|r| *r == "origin")
                    .map(String::from)
            })
            .or_else(|| {
                (remotes.len() == 1)
                    .then(|| remotes.get(0).map(String::from))
                    .flatten()
            })
            .context("Configure a Git remote or upstream branch first.")?;
        ensure!(
            !name.is_empty()
                && name.len() <= 128
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !super::privacy::credential(name.as_bytes())
                && name != "."
                && name != "..",
            "Invalid remote name."
        );
        let remote = repo.find_remote(&name)?;
        let fetch = endpoint(remote.url().context("Missing Git URL")?)?;
        let push = remote
            .pushurl()
            .map(endpoint)
            .transpose()?
            .unwrap_or_else(|| fetch.clone());
        Ok(Self { name, fetch, push })
    }

    pub(super) fn github_name(&self) -> Result<&str> {
        ensure!(
            self.same_endpoint(),
            "Different send and receive destinations. Use Advanced Git."
        );
        #[cfg(test)]
        if Path::new(&self.fetch).is_absolute() {
            return Ok("fixture/paper");
        }
        let name = self
            .fetch
            .strip_prefix("https://github.com/")
            .or_else(|| self.fetch.strip_prefix("git@github.com:"))
            .or_else(|| self.fetch.strip_prefix("ssh://git@github.com/"))
            .filter(|s| github::https_repository(&format!("https://github.com/{s}")))
            .context("This project uses a different service. Use Advanced Git.")?
            .trim_end_matches('/');
        Ok(name.strip_suffix(".git").unwrap_or(name))
    }

    pub(super) fn branch_exists(
        &self,
        root: &Path,
        branch: &str,
        account: Option<&Account>,
    ) -> Result<bool> {
        ensure!(super::sync::valid_branch(branch), "Invalid branch.");
        self.run_checked(
            root,
            false,
            account,
            &[
                "ls-remote",
                "--exit-code",
                "--heads",
                "--",
                &self.fetch,
                &format!("refs/heads/{branch}"),
            ],
        )
    }

    pub fn same_endpoint(&self) -> bool {
        self.fetch == self.push
    }

    pub fn destination(&self, publish: bool) -> String {
        let url = if publish { &self.push } else { &self.fetch };
        if Path::new(url).is_absolute() {
            format!(
                "{} · local {}",
                self.name,
                Path::new(url)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            )
        } else {
            format!("{} · {url}", self.name)
        }
    }

    pub fn fetch(
        &self,
        root: &Path,
        source: &str,
        destination: &str,
        account: Option<&Account>,
    ) -> Result<()> {
        self.run(
            root,
            false,
            account,
            &[
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-prune",
                "--no-prune-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "--no-auto-maintenance",
                "--refmap=",
                "--",
                &self.fetch,
                &format!("+{source}:{destination}"),
            ],
        )
    }
    pub fn push(
        &self,
        root: &Path,
        source: git2::Oid,
        destination: &str,
        account: Option<&Account>,
    ) -> Result<()> {
        self.run(
            root,
            true,
            account,
            &[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--",
                &self.push,
                &format!("{source}:{destination}"),
            ],
        )
    }

    fn run(
        &self,
        root: &Path,
        publish: bool,
        account: Option<&Account>,
        args: &[&str],
    ) -> Result<()> {
        self.run_checked(root, publish, account, args).map(|_| ())
    }

    fn run_checked(
        &self,
        root: &Path,
        publish: bool,
        account: Option<&Account>,
        args: &[&str],
    ) -> Result<bool> {
        if publish {
            let repo = super::repository(root)?;
            let configured = repo.config()?.get_path("core.hooksPath").ok();
            let hooks = configured
                .map(|path| root.join(path))
                .unwrap_or_else(|| repo.commondir().join("hooks"));
            ensure!(
                !hooks.join("pre-push").exists(),
                "Use Git to publish this repository with its configured pre-push hook."
            );
        }
        let hooks = tempfile::tempdir()?;
        let helper = if cfg!(target_os = "macos") {
            "osxkeychain"
        } else if cfg!(windows) {
            "manager"
        } else {
            "libsecret"
        };
        let mut cmd = Command::new("git");
        cmd.current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_NAMESPACE")
            .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
            .env_remove("GIT_EXEC_PATH")
            .env_remove("GIT_TRACE")
            .env_remove("GIT_TRACE2")
            .env_remove("GIT_TRACE2_EVENT")
            .env_remove("GIT_TRACE2_PERF")
            .env_remove("GIT_TRACE2_ENV_VARS")
            .env_remove("GIT_TRACE2_CONFIG_PARAMS")
            .env_remove("GIT_TRACE_CURL")
            .env_remove("GIT_CURL_VERBOSE")
            .env_remove("GIT_SSL_NO_VERIFY")
            .env_remove("GIT_SSH")
            .env_remove("OPENAI_API_KEY")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=15")
            .env(
                "GIT_ALLOW_PROTOCOL",
                if Path::new(if publish { &self.push } else { &self.fetch }).is_absolute() {
                    "file"
                } else {
                    "https:ssh"
                },
            )
            .env("LC_ALL", "C")
            .args([
                "--no-pager",
                "-c",
                &format!("core.hooksPath={}", hooks.path().display()),
                "-c",
                "core.fsmonitor=false",
                "-c",
                "credential.helper=",
                "-c",
                &format!("credential.helper={helper}"),
                "-c",
                "http.lowSpeedLimit=1",
                "-c",
                "http.lowSpeedTime=30",
                "-c",
                "fetch.writeCommitGraph=false",
                "-c",
                "fetch.fsckObjects=true",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let destination = if publish { &self.push } else { &self.fetch };
        if let Some(account) = account.filter(|_| github::https_repository(destination)) {
            // Limit authorization to this URL, process and operation. Do not
            // place credentials in a remote URL, command line or config file.
            let token = account.token()?;
            let basic = zeroize::Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(
                zeroize::Zeroizing::new(format!("x-access-token:{}", token.as_str())).as_bytes(),
            ));
            cmd.env("GIT_ALLOW_PROTOCOL", "https")
                .env("GIT_CONFIG_COUNT", "1")
                .env(
                    "GIT_CONFIG_KEY_0",
                    format!("http.{destination}.extraHeader"),
                )
                .env(
                    "GIT_CONFIG_VALUE_0",
                    format!("Authorization: Basic {}", basic.as_str()),
                )
                .env_remove("GIT_TRACE_REDACT")
                .args([
                    "-c",
                    "credential.helper=",
                    "-c",
                    "http.followRedirects=false",
                    "-c",
                    "http.sslVerify=true",
                ]);
        }
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd.spawn().context("Install Git to sync with a remote.")?;
        let mut pipe = child.stderr.take().unwrap();
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.by_ref().take(16 * 1024).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(90) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Git timed out. Fetch to verify the remote state before retrying.");
            }
            thread::sleep(Duration::from_millis(25));
        };
        let message = reader.join().unwrap_or_default();
        if status.success() {
            return Ok(true);
        }
        if args.first() == Some(&"ls-remote") && status.code() == Some(2) {
            return Ok(false);
        }
        Err(transport_error(&message, publish))
    }
}

pub(super) fn transport_error(message: &str, publish: bool) -> anyhow::Error {
    let message = message.to_ascii_lowercase();
    if [
        "authentication",
        "permission denied",
        "username",
        "could not read password",
        "access denied",
        "403",
        "401",
    ]
    .iter()
    .any(|s| message.contains(s))
    {
        return anyhow::anyhow!(
            "Git authentication failed. Reconnect GitHub or check Git credentials and repository permissions."
        );
    }
    if message.contains("couldn't find remote ref refs/notes/") {
        return anyhow::anyhow!("No discussion notes have been published on this remote.");
    }
    if message.contains("couldn't find remote ref") {
        return anyhow::anyhow!("The requested branch has not been published on this remote.");
    }
    if publish
        && [
            "rejected",
            "fetch first",
            "non-fast-forward",
            "failed to push",
        ]
        .iter()
        .any(|s| message.contains(s))
    {
        return anyhow::anyhow!(
            "Push rejected. Fetch current changes and review the branch before retrying."
        );
    }
    anyhow::anyhow!(
        "Git could not reach the remote. Check the connection, repository and credentials."
    )
}
