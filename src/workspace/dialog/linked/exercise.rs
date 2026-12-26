use super::*;
impl Workspace {
    pub(in crate::workspace) async fn exercise_linked_bibliography(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("zotero.bib");
        d.change(|s, w, cx| {
            s.modal(Dialog::New("".into(), false), w, cx);
            s.select_zotero_source(true, w, cx);
        })?;
        d.until("Library list", |s, _| {
            s.linking.choices.as_ref().is_some_and(|v| v.len() == 2)
        })
        .await?;
        d.change(|s, _, cx| {
            s.linking.selected = 1;
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("zotero-new-file")?;
        d.key("enter").await?;
        d.until("Linked group library", |s, cx| {
            s.dialog.is_none()
                && s.links.contains("zotero.bib")
                && s.active_tab().is_some_and(|t| t.rel == "zotero.bib")
                && s.active_editor().is_some_and(|e| !e.read(cx).is_editable())
        })
        .await?;
        d.shot("zotero-linked")?;
        let snapshot = fs::read_to_string(&path)?;
        ensure!(snapshot.contains("hopper1952") && !snapshot.contains("hopper1959"));
        d.type_text("forbidden").await?;
        ensure!(d.read(|s, _| s.active_tab().unwrap().syntax.text == snapshot)?);
        d.change(|s, w, cx| {
            let lib = s.links.0["zotero.bib"].library.clone();
            s.download_link("zotero.bib".into(), lib, false, w, cx)
        })??;
        d.until("Refresh", |s, _| s.linking.transfer.is_none())
            .await?;
        let snapshot = fs::read_to_string(&path)?;
        ensure!(
            snapshot.contains("(revised)")
                && d.read(|s, cx| s.active_tab().unwrap().syntax.text == snapshot
                    && !s.active_editor().unwrap().read(cx).is_editable())?,
            "Refresh should replace the snapshot and update the open read-only tab"
        );
        d.change(|s, w, cx| {
            let lib = s.links.0["zotero.bib"].library.clone();
            s.download_link("zotero.bib".into(), lib, false, w, cx)
        })??;
        d.until("Failed refresh", |s, _| s.linking.transfer.is_none())
            .await?;
        ensure!(
            fs::read_to_string(&path)? == snapshot
                && d.read(|s, _| s.notice.as_ref().is_some_and(|n| n.message.contains("503")))?,
            "Failed refresh must report the service error and preserve the snapshot"
        );
        d.change(|s, w, cx| -> Result<()> {
            s.notice = None;
            let lib = s.links.0["zotero.bib"].library.clone();
            s.download_link("zotero.bib".into(), lib, false, w, cx)?;
            s.linking.reset();
            Ok(())
        })??;
        d.frame().await?;
        ensure!(
            fs::read_to_string(&path)? == snapshot,
            "Cancelled refresh changed the snapshot"
        );
        fs::write(&path, "% external change")?;
        let blocked = d.change(|s, w, cx| {
            let lib = s.links.0["zotero.bib"].library.clone();
            s.download_link("zotero.bib".into(), lib, false, w, cx)
                .is_err()
        })?;
        ensure!(blocked && fs::read_to_string(&path)? == "% external change");
        fs::write(&path, &snapshot)?;
        d.change(|s, _, cx| {
            let account = s.settings.zotero_user.take();
            s.unlink_bibliography("zotero.bib", cx)?;
            s.settings.zotero_user = account;
            Ok::<_, anyhow::Error>(())
        })??;
        ensure!(
            fs::read_to_string(&path)? == snapshot
                && d.read(|s, cx| !s.links.contains("zotero.bib")
                    && s.active_editor().unwrap().read(cx).is_editable())?
        );
        eprintln!(
            "✓ From Zotero, read-only linked library, refresh, external changes and offline unlink"
        );
        Ok(())
    }
}
