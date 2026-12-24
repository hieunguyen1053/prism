//! Agent requests go through the same workspace job as the Recompile button.
//! The worker never starts a competing compiler or copies the cached preview.
use super::*;
use crate::compiler::Report;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(super) struct Builds {
    pub changed: bool,
    pub stopped: bool,
    previous_failure: Option<String>,
    repairs: usize,
    last_checked: Option<u64>,
}

impl Builds {
    fn record(&mut self, report: &Report) -> Option<&'static str> {
        self.last_checked = Some(report.id);
        let changed = std::mem::take(&mut self.changed);
        if report.artifact.is_some() {
            self.previous_failure = None;
            return None;
        }
        // Count new edits followed by a failing build, not inspections of the
        // same failure, manual compiles, or a request for the diagnostics.
        let failure = report
            .issues
            .iter()
            .filter(|d| d.severity == "error")
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if changed && let Some(previous) = &self.previous_failure {
            self.repairs += 1;
            if previous == &failure || self.repairs >= 3 {
                self.stopped = true;
                return Some(if self.repairs >= 3 {
                    "Three repair attempts failed. Stop editing and report the remaining errors."
                } else {
                    "The same compilation errors remain. Stop editing and report the unresolved problem."
                });
            }
        }
        self.previous_failure = Some(failure);
        None
    }

    pub fn compile(&mut self, worker: &Worker, automatic: bool) -> Result<Output> {
        ensure!(!self.stopped, "Repair limit reached");
        let report = match worker.build(BuildMode::Compile) {
            Ok(Some(report)) => report,
            result => {
                // A cancelled or superseded explicit compile must not be
                // restarted automatically at the end of this same batch.
                self.changed = false;
                return Err(result
                    .err()
                    .unwrap_or_else(|| anyhow::anyhow!("Compilation returned no result")));
            }
        };
        let stop = self.record(&report);
        if automatic {
            worker.action("Compile", &report.tex, &report.summary(false))?;
        }
        let diagnose =
            report.artifact.is_none() && tools::permits(&worker.turn.allowed, "ReadCompileErrors");
        let mut details = report.details(diagnose);
        if diagnose {
            worker.action("ReadCompileErrors", &report.tex, &details.to_string())?;
        }
        if let Some(msg) = stop {
            details["repair_status"] = json!(msg);
            worker.action("Repair stopped", "", msg)?;
        }
        Ok(Output::text(details.to_string()))
    }

    pub fn execute(&mut self, worker: &Worker, tool: &Tool) -> Result<Output> {
        ensure!(
            !self.stopped,
            "Repair limit reached. Report the unresolved problem."
        );
        match tool {
            Tool::Compile(_) => self.compile(worker, false),
            Tool::ReadCompileErrors(_) => {
                let report = worker
                    .build(BuildMode::Diagnostics)?
                    .context("No completed build. Use Compile first.")?;
                Ok(Output::text(report.summary(true)))
            }
            Tool::ExportPDF(export) => self.export(worker, &export.file_path),
            Tool::Edit(_) | Tool::Write(_) => {
                let result = worker.invoke(tool)?;
                self.changed |= tool.affects_build();
                Ok(result)
            }
            _ => worker.invoke(tool),
        }
    }

    fn export(&mut self, worker: &Worker, rel: &str) -> Result<Output> {
        actions::writable(rel)?;
        ensure!(
            project::Kind::from_name(rel) == Some(project::Kind::Pdf),
            "Choose a .pdf destination in the project"
        );
        let root = &worker.turn.root;
        let dest = project::project_path(root, rel)?;
        let old = version(&dest)?;
        if old.is_some() {
            let choice = worker.ask(
                rel.to_owned(),
                vec!["Cancel".into(), "Overwrite".into()],
                QuestionKind::Overwrite,
            )?;
            ensure!(
                choice == "Overwrite",
                "The author declined the overwrite. Do not retry."
            );
        }
        worker.check()?;
        ensure!(
            project::project_path(root, rel)? == dest && version(&dest)? == old,
            "Destination changed. Request approval again."
        );
        let mut report = worker.build(BuildMode::Current)?;
        let current = match &report {
            Some(r) => r.current(root)?,
            None => false,
        };
        if !current {
            ensure!(
                tools::permits(&worker.turn.allowed, "Compile"),
                "Compile permission is required for a fresh PDF"
            );
            let result = self.compile(worker, true)?;
            report = worker.build(BuildMode::Current)?;
            if report
                .as_ref()
                .is_none_or(|r| r.artifact.is_none() || self.last_checked != Some(r.id))
            {
                return Ok(Output::text(format!(
                    "Export failed. No current PDF.\n{}",
                    result.summary()
                )));
            }
        }
        let report = report.context("No current build to export")?;
        let artifact = report
            .artifact
            .as_ref()
            .context("Cannot export a failed build")?;
        worker.check()?;
        ensure!(
            report.current(root)?,
            "Source changed. Recompile before exporting."
        );
        // The compiler already publishes the canonical PDF. Do not write it twice.
        let published = project::project_path(root, &artifact.name)?;
        if dest.try_exists()?
            && published.try_exists()?
            && dest.canonicalize()? == published.canonicalize()?
        {
            ensure!(
                fs::read(&dest)? == *artifact.data,
                "Published PDF has changed. Recompile before exporting."
            );
        } else {
            save_export(root, rel, &artifact.data, old, || {
                worker.check()?;
                ensure!(
                    worker
                        .build(BuildMode::Current)?
                        .is_some_and(|r| r.id == report.id)
                        && report.current(root)?,
                    "Project changed during export. Recompile first."
                );
                worker.check()
            })?;
        }
        Ok(Output::text(
            json!({"success":true,"file_path":rel,"build_id":report.id,
            "bytes":artifact.data.len()})
            .to_string(),
        ))
    }
}

fn version(path: &Path) -> Result<Option<[u8; 32]>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Destination is not a regular file"
    );
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(Some(hash.finalize().into()))
}

fn save_export(
    root: &Path,
    rel: &str,
    data: &[u8],
    old: Option<[u8; 32]>,
    check: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let dest = project::project_path(root, rel)?;
    let parent = dest.parent().context("Missing export directory")?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(data)?;
    temp.flush()?;
    check()?;
    ensure!(
        project::project_path(root, rel)? == dest && version(&dest)? == old,
        "Destination changed while exporting. File preserved."
    );
    if old.is_some() {
        temp.as_file()
            .set_permissions(dest.metadata()?.permissions())?;
        temp.persist(&dest)?;
    } else {
        temp.persist_noclobber(&dest)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn failed(error: &str) -> Report {
        Report {
            id: 1,
            tex: "main.tex".into(),
            elapsed: Duration::ZERO,
            issues: compiler::diagnostics(&[format!("error: main.tex:10: {error}")]),
            artifact: None,
        }
    }

    #[test]
    fn at_most_three_repairs_and_no_retries_without_progress() {
        let mut builds = Builds::default();
        for (index, message) in ["first", "second", "third", "fourth"].iter().enumerate() {
            builds.changed = true;
            let failure = failed(message);
            assert_eq!(builds.record(&failure).is_some(), index == 3);
            assert_eq!(builds.repairs, index);
            assert_eq!(builds.stopped, index == 3);
            builds.record(&failure);
            assert_eq!(builds.repairs, index);
        }
        let mut builds = Builds::default();
        builds.record(&failed("same"));
        builds.changed = true;
        assert!(builds.record(&failed("same")).is_some());
        assert!(builds.stopped);
    }

    #[test]
    fn export_preserves_new_or_changed_destinations() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let rel = "exports/thesis.pdf";
        let path = tmp.path().join(rel);
        save_export(tmp.path(), rel, b"first", None, || Ok(()))?;
        assert!(save_export(tmp.path(), rel, b"unexpected", None, || Ok(())).is_err());
        let version_before = version(&path)?;
        assert!(
            save_export(tmp.path(), rel, b"unexpected", version_before, || {
                fs::write(&path, b"second")?;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(fs::read(&path)?, b"second");
        save_export(tmp.path(), rel, b"third", version(&path)?, || Ok(()))?;
        assert_eq!(fs::read(&path)?, b"third");
        Ok(())
    }
}
