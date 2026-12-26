//! Render the guided flow with an isolated project and fixture account.
//! No token access or network operation is allowed in this exercise.
use super::*;
use crate::exercise::{Driver, sandbox};

impl Workspace {
    pub(in crate::workspace) async fn exercise_integrations(
        d: &mut Driver<'_, Self>,
    ) -> Result<()> {
        let root = sandbox()?.join("projects/sample");
        d.until("initial preview", |s, _| s.build.job.is_none())
            .await?;
        Self::exercise_settings_tool(d, "GitHub Sync").await?;
        ensure!(d.read(|s, _| s.hub.as_ref().is_some_and(|h| h.screen == Screen::Connect))?);
        d.shot("github-connect")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.hub.is_none())?);
        let account: Account = serde_json::from_str(r#"{"id":53,"login":"researcher"}"#)?;
        let mut review = guided::inspect(&root, None)?;
        review.identity = None;
        d.change(|s, w, cx| {
            let mut h = Hub::new(&root, Some(account), w, cx);
            h.owners.push("research-group".into());
            h.accept(review, w, cx);
            s.hub = Some(h);
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("github-create")?;
        d.click(472., 550.).await?;
        ensure!(d.read(|s, _| s.hub.as_ref().is_some_and(|h| !h.private))?);
        d.click(472., 499.).await?;
        d.click(870., 631.).await?;
        ensure!(d.read(|s, _| s.hub.as_ref().is_some_and(|h| h.screen == Screen::Send))?);
        ensure!(d.read(|s, _| s.hub.as_ref().is_some_and(|h| h.private
            && h.selected.contains("main.tex")
            && !h.selected.contains("main.pdf")))?);
        d.frame().await?;
        d.shot("github-send")?;
        d.click(472., 400.).await?;
        ensure!(d.read(|s, _| {
            s.hub
                .as_ref()
                .is_some_and(|h| h.selected.len() == 1 && h.selected.contains("main.tex"))
        })?);
        d.click(640., 364.).await?;
        d.until("file preview", |s, _| {
            s.hub.as_ref().is_some_and(|h| h.preview.is_some())
        })
        .await?;
        d.shot("github-diff")?;
        let mut review = guided::inspect(&root, None)?;
        review.destination = Some("researcher/sample".into());
        review.private = Some(true);
        d.change(|s, w, cx| {
            s.hub.as_mut().unwrap().accept(review, w, cx);
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("github-overview")?;
        d.change(|s, _, cx| {
            s.settings.language = *crate::i18n::Language::ALL
                .iter()
                .find(|l| l.code == "vi")
                .unwrap();
            s.settings.language.apply(cx);
        })?;
        d.frame().await?;
        d.shot("github-overview-vi")?;
        d.change(|s, _, cx| s.hub_page(Screen::Send, cx))?;
        d.frame().await?;
        d.shot("github-send-vi")?;
        d.change(|s, _, cx| {
            s.settings.language = Default::default();
            s.settings.language.apply(cx);
        })?;
        d.cx.update(|w, _| w.resize(size(px(800.), px(600.))))?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.hub_page(Screen::Send, cx);
        })?;
        d.frame().await?;
        d.shot("github-dark-narrow")?;
        let mut review = guided::inspect(&root, None)?;
        review.destination = Some("researcher/sample".into());
        review.private = Some(true);
        review.incoming.count = 1;
        review.incoming.total_files = 1;
        review
            .incoming
            .commits
            .push("12345678  Add references".into());
        d.change(|s, w, cx| {
            s.hub.as_mut().unwrap().accept(review, w, cx);
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("github-conflict")?;
        d.click(337., 357.).await?;
        ensure!(d.read(|s, _| {
            s.hub
                .as_ref()
                .is_some_and(|h| h.screen == Screen::Differences)
        })?);
        d.shot("github-review-both")?;
        let mut receive = guided::inspect(&root, None)?;
        receive.files.clear();
        receive.destination = Some("researcher/sample".into());
        receive.private = Some(true);
        receive.incoming.count = 1;
        receive.incoming.total_files = 1;
        receive
            .incoming
            .commits
            .push("12345678  Add references".into());
        d.change(|s, w, cx| {
            s.hub.as_mut().unwrap().accept(receive, w, cx);
            s.hub_page(Screen::Receive, cx);
        })?;
        d.frame().await?;
        d.shot("github-receive")?;
        d.key("escape").await?;
        d.menu("Tools", "Advanced Git").await?;
        ensure!(d.read(|s, _| s.panel == Panel::Version && s.hub.is_none())?);
        d.shot("advanced-git")?;
        ensure!(!root.join(".git").exists());
        // A PDF left behind by a renamed source is still a build output.
        let project = sandbox()?.join("projects/renamed");
        std::fs::create_dir(&project)?;
        std::fs::write(project.join("chapter.tex"), "chapter")?;
        std::fs::write(project.join("chapter.pdf"), b"compiled")?;
        crate::local_history::Archive::new(&project).capture(&Default::default(), "You", 1)?;
        std::fs::rename(project.join("chapter.tex"), project.join("appendix.tex"))?;
        let review = guided::inspect(&project, None)?;
        ensure!(review.files.len() == 1 && review.files[0].path == "appendix.tex");
        ensure!(!project.join(".git").exists());
        Ok(())
    }
}
