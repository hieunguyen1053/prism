use super::*;
use crate::{
    exercise::{Driver, sandbox},
    vcs::fixture,
};

impl Workspace {
    pub(in crate::workspace) async fn exercise_git(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("Initial PDF", |s, _| s.build.job.is_none()).await?;
        let root = sandbox()?.join("projects/sample");
        let file = root.join("chapter.tex");
        let original = "Kết quả ban đầu.\nCần thêm bằng chứng.\n";
        let quote = "Cần thêm bằng chứng.";
        fs::write(&file, original)?;
        fixture::init(&root, &["main.tex", "chapter.tex", "references.bib"])?;
        let staged = fs::read(root.join(".git/index"))?;
        let at = original.find(quote).unwrap();
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            s.open_tab("chapter.tex".into(), w, cx);
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(at..at + quote.len(), cx));
            s.open_collaboration(true, w, cx);
        })?;
        d.until("Open discussion", |s, _| {
            !s.collaboration.busy && s.collaboration.discussions.board.is_some()
        })
        .await?;
        d.frame().await?;
        d.type_text("Could we cite the pilot study here?").await?;
        d.shot("git-comment-draft")?;
        d.key("enter").await?;
        d.until("Local comment", |s, _| {
            !s.collaboration.busy && s.collaboration.discussions.controls.borrow().len() == 3
        })
        .await?;
        let id = d.read(|s, _| {
            s.collaboration.discussions.board.as_ref().unwrap().threads[0]
                .id
                .clone()
        })?;
        let at = d.read(|s, _| s.collaboration.discussions.controls.borrow()[0])?;
        d.click(at.x.into(), at.y.into()).await?;
        d.frame().await?;
        d.type_text("Yes, see Table 2.").await?;
        d.key("enter").await?;
        d.until("Reply", |s, _| {
            !s.collaboration.busy
                && s.collaboration.discussions.board.as_ref().unwrap().threads[0]
                    .notes
                    .len()
                    == 2
        })
        .await?;
        for resolved in [true, false] {
            d.frame().await?;
            let at = d.read(|s, _| s.collaboration.discussions.controls.borrow()[1])?;
            d.click(at.x.into(), at.y.into()).await?;
            d.until("Resolve or reopen", |s, _| {
                !s.collaboration.busy
                    && s.collaboration.discussions.board.as_ref().unwrap().threads[0].resolved
                        == resolved
            })
            .await?;
        }
        ensure!(
            fs::read_to_string(&file)? == original && fs::read(root.join(".git/index"))? == staged
        );
        fs::write(&file, format!("Dòng mới.\n{original}"))?;
        d.change(|s, w, cx| {
            s.collaboration.discussions.board = None;
            s.refresh_project(w, cx);
            s.open_collaboration(false, w, cx);
        })?;
        d.until("Reload discussion", |s, _| !s.collaboration.busy)
            .await?;
        d.change(|s, w, cx| s.visit_discussion(&id, w, cx))??;
        ensure!(
            d.read(|s, cx| s.selected_text(cx).is_some_and(|(_, v)| v == quote))?,
            "Moved selection"
        );
        d.frame().await?;
        d.shot("git-discussion")?;
        let changed = "Updated interpretation.\n";
        fs::write(&file, changed)?;
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            s.open_collaboration(false, w, cx)
        })?;
        d.until("Detached comment", |s, _| !s.collaboration.busy)
            .await?;
        ensure!(
            d.change(|s, w, cx| s.visit_discussion(&id, w, cx))?
                .is_err()
        );
        d.change(|s, _, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(0..changed.len() - 1, cx))
        })?;
        d.frame().await?;
        d.shot("git-detached")?;
        let at = d.read(|s, _| s.collaboration.discussions.controls.borrow()[2])?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Manual reattachment", |s, _| {
            !s.collaboration.busy
                && s.collaboration.discussions.board.as_ref().unwrap().threads[0]
                    .anchor
                    .quote
                    == changed.trim_end()
        })
        .await?;
        ensure!(
            fs::read_to_string(&file)? == changed && fs::read(root.join(".git/index"))? == staged
        );
        eprintln!(
            "✓ Local comment, reply, resolve, reopen, relocated Unicode selection and reattachment"
        );
        Self::exercise_changes(d).await?;
        Ok(())
    }

    async fn exercise_changes(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = sandbox()?.join("projects/sample");
        let file = root.join("chapter.tex");
        let other = root.join("references.bib");
        let references = fs::read_to_string(&other)?;
        let base = "Early results\nKeep this sentence.\nProvisional finding.\nEnd of chapter.\n";
        fs::write(&file, base)?;
        let head = fixture::commit(&root, &["chapter.tex"])?;
        let index = fs::read(root.join(".git/index"))?;
        let accepted = base.replace("Early results", "Pilot results");
        fs::write(&file, accepted.replace("Provisional", "Conclusive"))?;
        fs::write(&other, format!("{references}\n% Verify author name.\n"))?;
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            s.switch_git(Page::Changes, w, cx);
        })?;
        d.until("Three manuscript changes", |s, _| {
            !s.collaboration.busy
                && s.collaboration
                    .changes
                    .review
                    .as_ref()
                    .is_some_and(|r| r.changes.len() == 3)
        })
        .await?;
        for which in [1, 0] {
            d.change(|s, _, cx| {
                s.collaboration.changes.recent = true;
                cx.notify();
            })?;
            d.frame().await?;
            let point = d.read(|s, _| s.collaboration.changes.choices.borrow()[which])?;
            d.click(point.x.into(), point.y.into()).await?;
            d.until("Pick baseline from history", |s, _| {
                !s.collaboration.busy
                    && !s.collaboration.changes.recent
                    && s.collaboration
                        .changes
                        .review
                        .as_ref()
                        .is_some_and(|r| r.baseline == r.revisions[which].0)
            })
            .await?;
        }
        for (pos, path) in [(2, "references.bib"), (0, "chapter.tex")] {
            d.change(|s, w, cx| s.show_git_change(pos, true, w, cx))?;
            ensure!(
                d.read(|s, _| s.active_tab().is_some_and(|t| t.rel == path))?,
                "Navigate to {path}"
            );
        }
        d.frame().await?;
        d.shot("git-review")?;
        for (button, count) in [(0, 2), (1, 1)] {
            d.frame().await?;
            let at = d.read(|s, _| s.collaboration.changes.controls.borrow()[button])?;
            d.click(at.x.into(), at.y.into()).await?;
            d.until("Individual decision", |s, _| {
                !s.collaboration.busy
                    && s.collaboration
                        .changes
                        .review
                        .as_ref()
                        .is_some_and(|r| r.accepted == 1 && r.changes.len() == count)
            })
            .await?;
        }
        ensure!(fs::read_to_string(&file)? == accepted);
        d.change(|s, w, cx| {
            s.collaboration.changes = changes::Changes::new(w, cx);
            s.switch_git(Page::Changes, w, cx);
        })?;
        d.until("Remaining decision after reopen", |s, _| {
            !s.collaboration.busy
                && s.collaboration.changes.review.as_ref().is_some_and(|r| {
                    r.baseline == head.to_string()
                        && r.accepted == 1
                        && r.changes.len() == 1
                        && r.changes[0].path() == "references.bib"
                })
        })
        .await?;
        d.frame().await?;
        let incoming = format!("{references}\n% External edit.\n");
        fs::write(&other, &incoming)?;
        let at = d.read(|s, _| s.collaboration.changes.controls.borrow()[1])?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Reject stale change", |s, _| {
            s.collaboration.error.contains("Refresh")
        })
        .await?;
        d.frame().await?;
        d.shot("git-stale")?;
        ensure!(fs::read_to_string(&other)? == incoming);
        ensure!(fs::read(root.join(".git/index"))? == index);
        ensure!(git2::Repository::open(&root)?.head()?.target() == Some(head));
        eprintln!(
            "✓ Git review across two files, individual accept/reject, saved decisions and concurrent edit"
        );
        Ok(())
    }
}
