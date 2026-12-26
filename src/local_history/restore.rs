use super::*;

/// The disk and editor copies may be different. Pin both to the preview and
/// compare again before replacing either one.
#[derive(Clone)]
pub struct Restore {
    pub rel: String,
    pub disk: Option<String>,
    pub draft: Option<String>,
    pub contents: String,
    pub local_id: Option<String>,
}

impl Restore {
    pub fn current(&self) -> Option<&str> {
        self.draft.as_deref().or(self.disk.as_deref())
    }

    pub fn changed(&self) -> bool {
        self.current() != Some(&self.contents) || self.disk.as_ref() != Some(&self.contents)
    }

    // The preview remains valid if Prism itself saved the exact buffer being
    // compared. An external change must still fail the on-disk validation.
    pub fn saved(&mut self, before: Option<&str>, after: &str) {
        if self.disk.as_deref() == before && self.draft.as_deref() == Some(after) {
            self.disk = self.draft.take();
        }
    }
}

impl Archive {
    pub fn disk(&self, rel: &str) -> Result<Option<String>> {
        ensure!(
            supported(rel),
            "This file cannot be restored from Timeline."
        );
        let path = project::project_path(&self.root, rel)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        ensure!(
            path.is_file(),
            "The destination is no longer a regular file."
        );
        let text = project::read(&self.root, rel)?;
        ensure!(
            safe_text(&text),
            "Preview hidden for a possible credential."
        );
        Ok(Some(text))
    }

    fn validate_restore(&self, plan: &Restore) -> Result<()> {
        ensure!(
            self.disk(&plan.rel)? == plan.disk,
            "The file changed on disk. Preview it again."
        );
        if let Some(id) = &plan.local_id {
            ensure!(
                self.content(&plan.rel, id)? == plan.contents,
                "The selected entry changed. Preview it again."
            );
        }
        Ok(())
    }

    /// The outer result tells the editor whether the file was replaced. A
    /// subsequent manifest error must not leave the old editor buffer active.
    pub fn restore(&self, plan: &Restore, options: &Options) -> Result<Option<anyhow::Error>> {
        ensure!(plan.changed(), "These contents already match the file.");
        ensure!(
            safe_text(&plan.contents),
            "Cannot restore private or binary contents."
        );
        // The confirmation authorizes safety copies. Recording the incoming
        // file as a new version is still subject to the user's save settings.
        let record_target = plan.contents.len() <= options.max_bytes()
            && options.allows(&plan.rel).unwrap_or(false);
        let _lock = self.lock()?;
        self.validate_restore(plan)?;
        let mut backup = self.history(&plan.rel)?;
        let mut copies = 0;
        let when = now();
        // A restore is an explicit action, including creation of safety copies.
        // Preserve both if the disk copy diverges from an unsaved buffer.
        for (source, text) in [
            (Source::BeforeRestore, &plan.disk),
            (Source::Unsaved, &plan.draft),
        ] {
            let Some(text) = text else { continue };
            if text == &plan.contents || (copies > 0 && backup.matches_latest(text)) {
                continue;
            }
            ensure!(
                safe_text(text) && text.len() <= options.max_bytes(),
                "Cannot back up this file. Check the Local History size limit and private content."
            );
            backup.add(text, source, None, when)?;
            copies += 1;
        }
        if copies > 0 {
            backup.commit(usize::MAX)?;
        }

        let mut restored = self.history(&plan.rel)?;
        if record_target {
            restored.add(&plan.contents, Source::Restored, None, now())?;
        }
        self.validate_restore(plan)?;
        let target = project::project_path(&self.root, &plan.rel)?;
        if plan.disk.is_none() {
            project::persist_import(&target, plan.contents.as_bytes())?;
        } else {
            project::atomic_write(&target, plan.contents.as_bytes())?;
        }
        if !record_target && copies == 0 {
            return Ok(None);
        }
        // Always keep the safety copies through this operation, even when a
        // very small retention limit is configured.
        Ok(restored.commit(options.max_entries.max(copies + 1)).err())
    }
}
