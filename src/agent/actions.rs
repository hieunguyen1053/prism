use super::*;
use crate::{
    conversation::folders,
    project::Kind,
    reader::{self, Document, MAX_RESULT},
};
use edit::{Change, MAX_TEXT};
use sha2::{Digest, Sha256};
use std::path::Path;
#[cfg(unix)]
use std::{
    io::Read,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn shortened(mut text: String) -> String {
    if text.len() > MAX_RESULT {
        text.truncate(text.floor_char_boundary(MAX_RESULT));
        text.push_str("\n[truncated]");
    }
    text
}

pub(super) fn valid_name(path: &str) -> Result<()> {
    ensure!(
        path.split('/').all(|s| !s.is_empty()
            && !s.starts_with('.')
            && !s.eq_ignore_ascii_case("node_modules")),
        "Use a relative, visible project path."
    );
    let lower = path.to_ascii_lowercase();
    ensure!(
        ![".pem", ".p12", ".pfx", ".key", ".keychain", ".env"]
            .iter()
            .any(|ext| lower.ends_with(ext)),
        "Sensitive file is unavailable to tools"
    );
    Ok(())
}

fn attachment_path(rel: &str) -> bool {
    rel.split_once('/')
        .and_then(|(name, _)| name.strip_prefix("attachment_"))
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

fn external_path(rel: &str) -> Option<(usize, &str)> {
    let (head, path) = rel.split_once('/')?;
    let index = head
        .strip_prefix("external_")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    Some((index, path))
}

pub(super) fn writable(rel: &str) -> Result<()> {
    valid_name(rel)?;
    ensure!(
        external_path(rel).is_none() && !attachment_path(rel),
        "Additional folders and file references are read-only"
    );
    Ok(())
}

fn existing(path: &Path) -> Result<Option<String>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.is_file() && path.metadata()?.len() <= MAX_TEXT,
        "Choose a text file up to 4 MB"
    );
    let s = String::from_utf8(reader::bytes(path)?).context("Only UTF-8 sources are editable")?;
    ensure!(!s.contains('\0'), "Not a text file");
    Ok(Some(s))
}

impl Worker {
    pub(super) fn invoke(&self, tool: &Tool) -> Result<Output> {
        self.check()?;
        let result = match tool {
            Tool::Read(r) => return self.read_file(r),
            Tool::WebSearch(_) => bail!("web_search requires the active model connection."),
            Tool::ZoteroSearch(a) => self.zotero_search(a)?,
            Tool::ZoteroGetItem(a) => self.zotero_item(a)?,
            Tool::ZoteroImport(a) => self.zotero_import(a)?,
            Tool::Edit(e) => self.propose(Change::Edit(e))?,
            Tool::Write(w) => self.propose(Change::Write(w))?,
            Tool::Grep(g) => self.search(&g.pattern, Some(g))?,
            Tool::Glob(g) => self.search(&g.pattern, None)?,
            Tool::RequestUserInput(q) => self.collect_answers(q)?,
            Tool::UpdatePlan(plan) => {
                plan.validate()?;
                "Plan updated".to_owned()
            }
            Tool::Bash(b) => {
                ensure!(
                    SHELL_SUPPORTED,
                    "Shell commands are not available on Windows."
                );
                let command = &b.command;
                ensure!(
                    !command.trim().is_empty() && command.len() <= 4096,
                    "Provide one short command."
                );
                self.check()?;
                if self.turn.permission_mode == PermissionMode::FullAccess
                    && !self.turn.extra_dirs.any()
                {
                    self.shell_full_access(command)?
                } else {
                    ensure!(
                        self.approved(ApprovalAction::Shell(command.to_owned()))?,
                        "The user declined this command."
                    );
                    self.check()?;
                    self.shell(command)?
                }
            }
        };
        Ok(Output::text(result))
    }

    fn approved(&self, action: ApprovalAction) -> Result<bool> {
        let (reply, rx) = mpsc::channel();
        self.send(Event::Approval(Approval { action, reply }))?;
        self.reply(rx)
    }

    fn read_file(&self, args: &tools::Read) -> Result<Output> {
        let rel = &args.file_path;
        if let Some(message) = self.turn.selected_material() {
            ensure!(
                message.permits_source(rel),
                "This file is outside the selected materials. Ask the author to attach it."
            );
        }
        let read = |doc: Document| {
            let pages = args.pages.as_ref().map(tools::Pages::selection);
            doc.read(args.offset, args.limit, pages.as_deref(), || self.check())
        };
        if attachment_path(rel) {
            let doc = self
                .turn
                .transcript
                .messages
                .iter()
                .flat_map(|m| &m.context)
                .filter_map(|pin| pin.reference.as_ref())
                .find(|r| &r.alias == rel)
                .context("Attachment unavailable. Ask the author to attach it again.")?
                .open()?;
            return read(doc);
        }
        valid_name(rel)?;
        let external = external_path(rel);
        let (root, path) = match external {
            Some((i, path)) => (
                self.turn
                    .extra_dirs
                    .get(i)
                    .context("Unknown extra folder")?,
                path,
            ),
            None => (&self.turn.root, rel.as_str()),
        };
        let dest = project::project_path(root, path)?;
        if external.is_none() && !dest.try_exists()? {
            self.turn.transcript.observed.lock().unwrap().remove(rel);
            bail!("{rel} no longer exists. Use Write only if the author wants it created.");
        }
        let data = if external.is_some() {
            folders::read(root, path)?
        } else {
            reader::bytes(&dest)?
        };
        let editable = external.is_none()
            && data.len() as u64 <= MAX_TEXT
            && Kind::from_name(rel).is_some_and(Kind::is_text);
        let digest = editable.then(|| <[u8; 32]>::from(Sha256::digest(&data)));
        // CSV has no binary container. Its default view uses AnyDoc, while
        // a line range gives the author an exact editable source excerpt.
        let source_csv = dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
            && (args.offset.is_some() || args.limit.is_some())
            && !data.contains(&0);
        let doc = if source_csv {
            Document::Text(String::from_utf8(data).context("CSV source is not UTF-8")?)
        } else {
            Document::parse(&dest, data)?
        };
        let plain = matches!(doc, Document::Text(_));
        let output = read(doc)?;
        if let Some(digest) = digest
            && plain
            && !output.partial
        {
            self.turn
                .transcript
                .observed
                .lock()
                .unwrap()
                .insert(rel.clone(), digest);
        }
        Ok(output)
    }

    fn propose(&self, change: Change<'_>) -> Result<String> {
        let rel = change.path();
        if let Some(user) = self.turn.selected_material() {
            ensure!(
                self.turn.journal() == Some(rel)
                    && matches!(change, Change::Edit(_))
                    && self.turn.permission_mode == PermissionMode::AskForApproval,
                "Only a reviewed manuscript edit is available."
            );
            crate::conversation::research::journal::validate(&user.context)?;
        }
        writable(rel)?;
        self.turn.links.writable(&self.turn.root, rel)?;
        ensure!(
            Kind::from_name(rel).is_some_and(Kind::is_text),
            "Only text sources are editable"
        );
        let ext = Path::new(rel)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        ensure!(
            matches!(
                ext.as_str(),
                "tex"
                    | "ltx"
                    | "bib"
                    | "txt"
                    | "md"
                    | "sty"
                    | "cls"
                    | "bst"
                    | "def"
                    | "cfg"
                    | "fd"
                    | "dtx"
                    | "ins"
                    | "csv"
                    | "tsv"
                    | "tikz"
                    | "json"
                    | "yaml"
                    | "yml"
            ),
            "Choose a LaTeX, bibliography, plain text, or data file."
        );
        let file = project::project_path(&self.turn.root, rel)?;
        let before = existing(&file)?;
        let seen = self
            .turn
            .transcript
            .observed
            .lock()
            .unwrap()
            .get(rel)
            .copied();
        if let Some(text) = &before {
            let digest=seen.with_context(||format!("Use Read on {rel} before editing. If the result was truncated or converted, read the source with offset and limit."))?;
            ensure!(
                <[u8; 32]>::from(Sha256::digest(text)) == digest,
                "{rel} changed since it was read. Read the current file before editing."
            );
        } else {
            ensure!(
                seen.is_none(),
                "{rel} was deleted since it was read. Check the file before recreating it."
            );
        }
        let (mut tool, after, detail) = change.apply(before.as_deref())?;
        ensure!(
            !after.contains('\0') && after.len() as u64 <= MAX_TEXT,
            "Invalid text or over 4 MB"
        );
        ensure!(
            before.as_deref() != Some(&after),
            "The file already contains exactly this text"
        );
        if let Some(selection) = self
            .turn
            .transcript
            .messages
            .last()
            .and_then(|message| message.context.iter().find_map(|pin| pin.passage.as_ref()))
        {
            ensure!(tool == "Edit", "Use Edit for the selected text.");
            selection.check(
                rel,
                before.as_deref().context("Selected file removed")?,
                &after,
            )?;
            if selection.academic() {
                tool = crate::review::academic::NAME;
            }
        }
        if let Some(user) = self.turn.selected_material() {
            crate::conversation::research::journal::check(
                &user.context,
                rel,
                before.as_deref().context("Missing manuscript")?,
                &after,
            )?;
        }
        let proposal = Proposal {
            path: rel.into(),
            tool: tool.into(),
            before,
            after,
        };
        self.submit_proposal(proposal, detail)
    }

    pub(super) fn submit_proposal(&self, proposal: Proposal, detail: String) -> Result<String> {
        let rel = proposal.path.clone();
        // Preview and apply the very same proposal. Review::apply verifies the
        // original bytes again if the author changed the file while deciding.
        let preview = Arc::new(proposal.preview());
        if proposal.tool == "ZoteroImport"
            || (self.turn.zotero.is_some() && Kind::from_name(&rel) == Some(Kind::Bib))
            || self.turn.permission_mode == PermissionMode::AskForApproval
        {
            ensure!(
                self.approved(ApprovalAction::Edit(Arc::clone(&preview)))?,
                "The user declined this edit."
            );
        }
        let digest = Sha256::digest(&proposal.after);
        let (tx, rx) = mpsc::channel();
        self.send(Event::Change(proposal, preview, tx))?;
        self.reply(rx)??;
        self.turn
            .transcript
            .observed
            .lock()
            .unwrap()
            .insert(rel.to_owned(), digest.into());
        Ok(format!(
            "Updated {rel}. {detail}The change is available for review."
        ))
    }
    fn search(&self, pattern: &str, grep: Option<&tools::Grep>) -> Result<String> {
        ensure!(pattern.len() <= 2048, "Pattern too long");
        let glob = if let Some(grep) = grep {
            grep.glob
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("**/*")
        } else {
            pattern
        };
        let matcher = globset::Glob::new(glob)?.compile_matcher();
        let regex = if let Some(grep) = grep {
            Some(
                regex::RegexBuilder::new(pattern)
                    .case_insensitive(grep.ignore_case.unwrap_or(false))
                    .size_limit(2 * 1024 * 1024)
                    .build()?,
            )
        } else {
            None
        };
        let mut out = String::new();
        let mut count = 0;
        for (i, dir) in std::iter::once((0, &self.turn.root))
            .chain(self.turn.extra_dirs.iter().map(|(i, dir)| (i + 1, dir)))
        {
            let prefix = if i > 0 {
                format!("external_{i}/")
            } else {
                String::new()
            };
            let paths: Box<dyn Iterator<Item = String> + '_> = if i == 0 {
                Box::new(
                    project::scan(dir)?
                        .into_iter()
                        .filter(|f| f.kind != Kind::Folder)
                        .map(|f| crate::vcs::relative(&f.rel)),
                )
            } else if folders::available(dir) {
                Box::new(folders::files(dir, None))
            } else {
                out.push_str(&format!("{prefix} [unavailable]\n"));
                continue;
            };
            for rel in paths {
                self.check()?;
                let name = format!("{prefix}{rel}");
                if valid_name(&name).is_err() || !matcher.is_match(&name) {
                    continue;
                }
                if let Some(re) = &regex {
                    if !Kind::from_name(&rel).is_some_and(Kind::is_text) {
                        continue;
                    }
                    let Ok(path) = project::project_path(dir, &rel) else {
                        continue;
                    };
                    if !path.metadata().is_ok_and(|m| m.len() <= MAX_TEXT) {
                        continue;
                    }
                    let Ok(data) = (if i == 0 {
                        reader::bytes(&path)
                    } else {
                        folders::contents(dir, &rel)
                    }) else {
                        continue;
                    };
                    if data.len() as u64 > MAX_TEXT || data.contains(&0) {
                        continue;
                    }
                    let Ok(content) = std::str::from_utf8(&data) else {
                        continue;
                    };
                    for (line, text) in content.lines().enumerate() {
                        if re.is_match(text) {
                            let text = &text[..text.floor_char_boundary(1500)];
                            out.push_str(&format!("{name}:{}: {text}\n", line + 1));
                            count += 1;
                            if count >= 400 || out.len() > MAX_RESULT {
                                break;
                            }
                        }
                    }
                } else {
                    if i != 0 && folders::contents(dir, &rel).is_err() {
                        continue;
                    }
                    out.push_str(&name);
                    out.push('\n');
                    count += 1;
                }
                if count >= 400 || out.len() > MAX_RESULT {
                    out.push_str("[truncated]");
                    return Ok(shortened(out));
                }
            }
        }
        if out.is_empty() {
            out = "No matches".into();
        }
        Ok(out)
    }
    /// Ask mode runs one approved command in the read-only sandbox.
    #[cfg(target_os = "macos")]
    pub(super) fn shell(&self, command: &str) -> Result<String> {
        let linked = folders::ShellSnapshot::prepare(&self.turn.extra_dirs, || self.check())?;
        let linked_root = linked.dir.path().canonicalize()?;
        let root = self.turn.root.canonicalize()?;
        let profile = include_str!("readonly.sb");
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.arg("-D")
            .arg(format!("LINKED={}", linked_root.display()))
            .arg("-D")
            .arg(format!("PROJECT={}", root.display()))
            .arg("-p")
            .arg(profile)
            .args(["/bin/bash", "--noprofile", "--norc", "-c", command])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LANG", "en_US.UTF-8")
            .current_dir(&self.turn.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.env("PRISM_PROJECT", root);
        for id in &linked.ids {
            cmd.env(
                format!("PRISM_EXTERNAL_{id}"),
                linked_root.join(format!("external_{id}")),
            );
        }
        self.capture_shell(cmd)
    }

    /// Full Access deliberately runs outside the shell sandbox after the user
    /// confirms that permission mode in the composer.
    #[cfg(unix)]
    pub(super) fn shell_full_access(&self, command: &str) -> Result<String> {
        let mut cmd = Command::new("/bin/bash");
        cmd.args(["--noprofile", "--norc", "-c", command])
            .current_dir(&self.turn.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        self.capture_shell(cmd)
    }

    #[cfg(windows)]
    pub(super) fn shell_full_access(&self, _command: &str) -> Result<String> {
        bail!("Full Access shell commands are not available on Windows yet.")
    }

    #[cfg(target_os = "linux")]
    pub(super) fn shell(&self, command: &str) -> Result<String> {
        let root = self.turn.root.canonicalize()?;
        let linked = folders::ShellSnapshot::prepare(&self.turn.extra_dirs, || self.check())?;
        let mut cmd = Command::new("bwrap");
        cmd.args([
            "--die-with-parent",
            "--new-session",
            "--unshare-pid",
            "--unshare-net",
            "--ro-bind",
            "/usr",
            "/usr",
            // The ELF interpreter for /usr/bin/bash lives under /lib or /lib64.
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--ro-bind",
            "/etc",
            "/etc",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/project",
            "--ro-bind",
        ])
        .arg(root)
        .arg("/project")
        .arg("--ro-bind")
        .arg(linked.dir.path())
        .args([
            "/linked",
            "--chdir",
            "/project",
            "--",
            "/usr/bin/bash",
            "--noprofile",
            "--norc",
            "-c",
            command,
        ])
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        cmd.env("PRISM_PROJECT", "/project");
        for id in &linked.ids {
            cmd.env(
                format!("PRISM_EXTERNAL_{id}"),
                format!("/linked/external_{id}"),
            );
        }
        self.capture_shell(cmd)
    }

    #[cfg(windows)]
    pub(super) fn shell(&self, _command: &str) -> Result<String> {
        bail!("Read-only shell commands are not available on Windows yet.");
    }

    #[cfg(unix)]
    fn capture_shell(&self, mut command: Command) -> Result<String> {
        let mut child = command.process_group(0).spawn()?;
        let start = Instant::now();
        fn capture(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
            std::thread::spawn(move || {
                let mut buf = vec![];
                let _ = (&mut r).take(MAX_RESULT as u64).read_to_end(&mut buf);
                let _ = std::io::copy(&mut r, &mut std::io::sink());
                buf
            })
        }
        let stdout = capture(child.stdout.take().unwrap());
        let stderr = capture(child.stderr.take().unwrap());
        let status = loop {
            if let Some(exit) = child.try_wait()? {
                break Some(exit);
            }
            if self.check().is_err() || start.elapsed() > Duration::from_secs(30) {
                break None;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        // The command got a new process group. Close any of its remaining pipe holders.
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
        let _ = child.wait();
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        let status = status.context("Command interrupted or timed out")?;
        Ok(shortened(format!(
            "{status}\n{}{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        )))
    }
}
