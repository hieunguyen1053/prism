use super::*;
use crate::exercise::{Driver, sandbox};

impl Workspace {
    pub(in crate::workspace) async fn exercise_files(d: &mut Driver<'_, Self>) -> Result<()> {
        let file = sandbox()?.join("projects/sample/notes.txt");
        fs::write(&file, "first version\r\n")?;
        d.until("new Finder item", |s, _| {
            s.files.iter().any(|f| f.rel == "notes.txt")
        })
        .await?;
        d.change(|s, w, cx| s.open_tab("notes.txt".into(), w, cx))?;
        d.frame().await?;
        project::atomic_write(&file, b"other editor\r\n")?;
        d.until("external edit", |s, _| {
            s.active_tab()
                .is_some_and(|t| t.syntax.text == "other editor\n")
        })
        .await?;

        // Reproduce an edit done by a second application before Prism autosaves.
        let rel = "notes.txt".to_string();
        d.change(|s, w, cx| s.replace(0..12, "Prism draft".into(), None, w, cx))?;
        fs::write(&file, "new outside edit\r\n")?;
        d.change(|s, w, cx| -> Result<()> {
            ensure!(
                s.save_all(cx).is_err() && s.dialog == Some(Dialog::Conflict(rel.clone())),
                "Expected conflict dialog"
            );
            let recovered = s.read_tab(rel.clone(), false, w, cx)?;
            ensure!(
                recovered.dirty
                    && recovered.syntax.text == "Prism draft\n"
                    && recovered.saved == "other editor\r\n",
                "Restore unsaved draft with original disk contents"
            );
            let index = s.active.context("No current tab")?;
            s.tabs[index] = recovered;
            ensure!(
                s.save_all(cx).is_err(),
                "A recovered draft must not overwrite an external edit"
            );
            ensure!(
                fs::read_to_string(&file)? == "new outside edit\r\n",
                "External edit was lost"
            );
            s.submit_dialog(w, cx);
            ensure!(
                s.dialog.is_none() && fs::read_to_string(&file)? == "Prism draft\r\n",
                "Confirmed overwrite must preserve line endings"
            );
            ensure!(
                s.store
                    .get::<Option<(String, String)>>(&s.recovery_key(&rel))
                    .is_none(),
                "Stale draft after resolution"
            );
            Ok(())
        })??;
        d.change(|s, w, cx| {
            if let Some(i) = s.active {
                s.close_tab(i, w, cx);
            }
            s.open_tab("main.tex".into(), w, cx);
        })?;
        fs::remove_file(file)?;
        d.until("removed Finder item", |s, _| {
            !s.files.iter().any(|f| f.rel == "notes.txt")
        })
        .await?;
        eprintln!(
            "✓ Finder changes → external save conflict → draft recovery → confirmed overwrite"
        );
        Ok(())
    }
}
