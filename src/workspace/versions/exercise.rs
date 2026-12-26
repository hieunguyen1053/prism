use super::*;
use crate::exercise::{Driver, sandbox};

impl Workspace {
    pub(in crate::workspace) async fn exercise_versions(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = sandbox()?.join("projects/sample");
        let path = root.join("main.tex");
        let original = fs::read_to_string(&path)?;
        let loaded = |s: &Self, _: &App| {
            s.versions
                .as_ref()
                .is_some_and(|v| !v.loading && v.page.is_some())
        };
        d.until("initial preview", |s, _| s.build.job.is_none())
            .await?;
        d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.replace(0..0, "% Updated results\n".into(), None, w, cx)
        })?;
        d.frame().await?;
        d.click(1358., 40.).await?;
        d.until("Version history", loaded).await?;
        ensure!(!root.join(".git").exists());
        d.shot("history")?;
        let last = d.read(|s, _| s.versions.as_ref().unwrap().items.len() - 1)?;
        ensure!(last > 0, "Original and changed versions");
        d.click(1368., 166.).await?;
        ensure!(
            d.read(|s, _| matches!(s.menu, Some((Popup::Snapshot(0), _))))?,
            "Current version menu"
        );
        d.shot("history-actions")?;
        d.key("escape").await?;
        d.change(|s, w, cx| s.edit_version_label(last, None, w, cx))?;
        d.type_text("first submission").await?;
        d.shot("history-label")?;
        d.key("enter").await?;
        d.until("Saved label", |s, _| {
            s.versions
                .as_ref()
                .is_some_and(|v| v.items[v.selected].labels == ["first submission"])
        })
        .await?;
        d.click(1305., 78.).await?;
        ensure!(d.read(|s, _| s.versions.as_ref().is_some_and(|v| v.labels))?);
        d.shot("history-labels")?;
        d.change(|s, w, cx| {
            s.edit_version_label(last, Some("first submission".into()), w, cx);
            set_input(&s.entry, "Bản gửi thầy".to_string(), w, cx);
        })?;
        d.key("enter").await?;
        d.until("Rename Unicode label", |s, _| {
            s.versions
                .as_ref()
                .is_some_and(|v| !v.loading && v.items[v.selected].labels == ["Bản gửi thầy"])
        })
        .await?;
        d.click(1165., 78.).await?;
        d.change(|s, _, cx| {
            s.begin_compare(last, cx);
            s.select_version(0, cx);
        })?;
        d.until("Compare versions", |s, _| {
            s.versions
                .as_ref()
                .is_some_and(|v| matches!(v.page,Some(Page::Source(_,_,n)) if n>0))
        })
        .await?;
        d.shot("history-compare")?;
        for (width, height) in [(1280., 800.), (800., 600.), (1400., 900.)] {
            d.cx.update(|w, _| w.resize(size(px(width), px(height))))?;
            d.frame().await?;
            d.frame().await?;
            d.shot(&format!("history-{width}"))?;
            if width == 800. {
                d.click(25., 70.).await?;
                ensure!(d.read(|s, _| s.versions.as_ref().unwrap().drawer)?);
                d.shot("history-drawer")?;
                d.key("escape").await?;
            }
        }
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.select_version(last, cx);
        })?;
        d.until("Read original", loaded).await?;
        d.shot("history-dark")?;
        d.change(|s, _, cx| s.preview_snapshot_restore(last, None, cx))?;
        d.until("Preview restore", |s, _| {
            matches!(
                s.versions.as_ref().and_then(|v| v.sheet.as_ref()),
                Some(Sheet::Confirm(..))
            )
        })
        .await?;
        d.shot("history-restore")?;
        d.change(|s, w, cx| {
            let Some(Sheet::Confirm(plan, _)) = s.versions.as_mut().unwrap().sheet.take() else {
                unreachable!()
            };
            s.apply_project_restore(plan, false, w, cx);
        })?;
        d.until("Back to editor", |s, _| {
            s.versions.is_none() && s.undo_restore.is_some()
        })
        .await?;
        ensure!(fs::read_to_string(&path)? == original);
        d.shot("history-restored")?;
        d.change(|s, w, cx| s.undo_project_restore(w, cx))?;
        d.until("Undo restore", |s, _| s.versions.is_none()).await?;
        ensure!(fs::read_to_string(&path)?.starts_with("% Updated results"));
        // Exercise a project with additions, deletions, changed figures and
        // a real non-ASCII milestone, using the Vietnamese interface.
        let figure = root.join("figures/results.svg");
        fs::create_dir_all(figure.parent().unwrap())?;
        let chart = |values: &str| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="250" viewBox="0 0 360 250">
            <rect width="360" height="250" fill="white"/>
            <path stroke="#e5e7eb" d="M35 50H340M35 100H340M35 150H340"/>
            <path stroke="#556375" stroke-width="2" fill="none" d="M35 20V215H340"/>
            <polyline points="{values}" stroke="#1478aa" fill="none" stroke-width="4"/>
            </svg>"##
            )
        };
        fs::write(&figure, chart("35,184 94,105 154,125 221,72 275,94 335,56"))?;
        fs::write(root.join("appendix.tex"), "Appendix")?;
        worker::flush()?;
        let archive = Archive::new(&root);
        archive.capture(&Default::default(), "You", local_history::now())?;
        let old = archive.project_versions()?[0].id;
        archive.change_label(old, None, Some("Bản phản biện"))?;
        fs::write(
            &figure,
            chart("35,190 94,159 154,128 221,115 275,56 335,27"),
        )?;
        fs::remove_file(root.join("appendix.tex"))?;
        fs::write(root.join("results.tex"), "Results")?;
        fs::write(
            &path,
            original.replace(
                "Your abstract here.",
                "We compare the two models using the same sample.",
            ),
        )?;
        d.change(|s, w, cx| {
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.settings.language = *crate::i18n::Language::ALL
                .iter()
                .find(|l| l.code == "vi")
                .unwrap();
            s.settings.language.apply(cx);
            s.open_history(w, cx);
        })?;
        d.until("Reopen recent versions", loaded).await?;
        let older = d
            .read(|s, _| {
                s.versions
                    .as_ref()
                    .unwrap()
                    .items
                    .iter()
                    .position(|v| v.id == old)
            })?
            .context("Labeled version disappeared")?;
        d.change(|s, _, cx| {
            s.begin_compare(older, cx);
            s.select_version(0, cx);
        })?;
        d.until("Show Vietnamese comparison", loaded).await?;
        d.shot("history-vi")?;
        d.change(|s, _, cx| {
            s.versions.as_mut().unwrap().file = "figures/results.svg".into();
            s.load_history_file(cx);
        })?;
        d.until("Show both images", |s, _| matches!(
            s.versions.as_ref().and_then(|v| v.page.as_ref()),
            Some(Page::Pictures(pair)) if pair.len() == 2 && pair.iter().all(|(_, image)| image.is_some())
        )).await?;
        d.frame().await?;
        d.shot("history-images-vi")?;
        d.change(|s, _, cx| s.select_version(older, cx))?;
        d.until("Single file history", loaded).await?;
        d.click(1035., 70.).await?;
        d.until("Only restore the selected image", |s, _| matches!(
            s.versions.as_ref().and_then(|v| v.sheet.as_ref()),
            Some(Sheet::Confirm(plan, _)) if plan.changes.len() == 1 && plan.changes[0].path == "figures/results.svg"
        )).await?;
        d.shot("history-one-vi")?;
        d.key("escape").await?;
        d.change(|s, _, cx| s.preview_snapshot_restore(older, None, cx))?;
        d.until("Restore the project including deleted files", |s, _| {
            matches!(
                s.versions.as_ref().and_then(|v| v.sheet.as_ref()),
                Some(Sheet::Confirm(plan, _)) if plan.changes.len() == 4
            )
        })
        .await?;
        d.shot("history-restore-vi")?;
        d.key("escape").await?;
        d.click(169., 25.).await?;
        ensure!(d.read(|s, _| s.versions.is_none())?);
        ensure!(!root.join(".git").exists());
        Ok(())
    }
}
