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
        Ok(())
    }
}
