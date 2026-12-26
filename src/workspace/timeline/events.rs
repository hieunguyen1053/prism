use super::*;

impl Workspace {
    /// Copy from the successful write itself. Reading the path later on the
    /// worker would risk recording a newer save under the wrong event.
    pub(in crate::workspace) fn record_history(
        &self,
        rel: &str,
        before: Option<&str>,
        after: Option<&str>,
        source: Source,
        cx: &mut Context<Self>,
    ) {
        if before != after {
            self.capture_project(
                match source {
                    Source::AiEdit | Source::AiReverted => "Prism Assistant",
                    Source::Bibliography => "Bibliography",
                    _ => "You",
                },
                cx,
            );
        }
        let options = &self.settings.local_history;
        if !options.enabled
            || before == after
            || !local_history::supported(rel)
            || after
                .or(before)
                .is_none_or(|text| text.len() > options.max_bytes())
        {
            return;
        }
        let archive = Archive::new(&self.root);
        let mut options = options.clone();
        // Opening a comparison blurs the editor, which may trigger a save.
        // Don't coalesce away an entry the user is currently inspecting.
        if matches!(&self.tools.compare, Some(Comparison::Timeline(view)) if view.version.rel == rel)
            || self
                .timeline
                .selected
                .as_ref()
                .is_some_and(|v| v.rel == rel)
        {
            options.merge_window = 0;
        }
        let path = rel.to_owned();
        let before = before
            .filter(|t| t.len() <= options.max_bytes())
            .map(str::to_owned);
        let after = after.map(str::to_owned);
        let when = local_history::now();
        let pending = worker::submit(move || {
            archive.record(
                &options,
                &path,
                before.as_deref(),
                after.as_deref(),
                source,
                when,
            )
        });
        self.history_result(pending, Some(rel.into()), None, cx);
    }

    pub(super) fn history_result(
        &self,
        pending: worker::Pending<()>,
        rel: Option<String>,
        message: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = pending.result().await;
            let _ = this.update(cx, |s, cx| {
                if s.quitting {
                    return;
                }
                match result {
                    Ok(()) => {
                        if s.timeline.open && (rel.is_none() || s.timeline.path == rel) {
                            s.refresh_local_rows(cx);
                        }
                        if let Some(message) = message {
                            s.msg(message, false, cx);
                        }
                    }
                    Err(e) => s.error(tr!("history.error", error = format!("{e:#}")), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::workspace) fn move_history(
        &self,
        old: &str,
        new: &str,
        folder: bool,
        cx: &mut Context<Self>,
    ) {
        let archive = Archive::new(&self.root);
        let limit = self.settings.local_history.max_entries;
        let (old, new) = (old.to_owned(), new.to_owned());
        let pending = worker::submit(move || archive.relocate(&old, &new, folder, limit));
        self.history_result(pending, None, None, cx);
    }

    pub(in crate::workspace) fn trash_with_history(
        &mut self,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let target = project::project_path(&self.root, path)?;
        let captured = Archive::new(&self.root).capture_deletion(
            &self.settings.local_history,
            path,
            &self.files,
        );
        trash::delete(&target)
            .map_err(|e| anyhow::anyhow!("{}", tr!("history.move_error", e = e)))?;
        match captured {
            Ok(Some(batch)) => {
                let pending = worker::submit(move || batch.record());
                self.history_result(pending, None, None, cx);
            }
            Err(error) => self.error(tr!("history.moved_error", error = error), cx),
            Ok(None) => {}
        }
        Ok(())
    }
}
