//! Regression exercise for Quick Open, confirmation dialogs and live chat grants.
use super::*;
use crate::{
    conversation::{Attachment, Conversation, PermissionMode},
    i18n::Language,
};

impl Workspace {
    pub(super) async fn exercise_design(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("initial PDF", |s, _| {
            s.build.job.is_none() && !s.preview.data.is_empty()
        })
        .await?;
        let root = sandbox()?.join("projects/sample");
        for dir in ["annex", "chapters", "Đề cương", "notes"] {
            fs::create_dir(root.join(dir))?;
        }
        for path in [
            "annex/intro.tex",
            "chapters/intro.tex",
            "Đề cương/intro.tex",
        ] {
            fs::write(root.join(path), "A sample chapter.\n")?;
        }
        for i in 0..18 {
            fs::write(root.join(format!("notes/draft-{i:02}.tex")), "% Notes")?;
        }
        let previous = d.change(|s, w, cx| {
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.load_files(cx);
            s.active_editor().unwrap().focus_handle(cx).focus(w, cx);
            w.focused(cx)
        })?;
        d.frame().await?;
        d.key("cmd-p").await?;
        d.shot("file-list")?;
        d.key("up").await?;
        d.frame().await?;
        let last = d
            .read(|s, _| {
                let last = s.files.iter().rev().find(|f| f.kind != Kind::Folder)?;
                (s.file_search.selected_path()? == last.rel && s.file_search.scrolled())
                    .then(|| last.rel.clone())
            })?
            .context("An empty query must scroll to the last file on Up")?;
        fs::write(root.join("abstract.tex"), "% Added while searching")?;
        d.change(|s, _, cx| s.load_files(cx))?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.file_search.selected_path() == Some(last.as_str()))?,
            "Refreshing the file list must keep the selected path"
        );
        d.key("down").await?;
        d.type_text("draft").await?;
        d.key("up").await?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s
                .file_search
                .selected_path()
                .is_some_and(|p| basename(p) == "draft-17.tex")
                && s.file_search.scrolled())?,
            "The selection must stay visible while wrapping"
        );
        d.shot("file-scroll")?;
        fs::rename(
            root.join("notes/draft-17.tex"),
            root.join("notes/archive.tex"),
        )?;
        d.change(|s, _, cx| s.load_files(cx))?;
        d.frame().await?;
        ensure!(d.read(|s, _| s.file_search.selected_path().is_none())?);
        d.shot("file-selection-changed")?;
        d.key("enter").await?;
        d.key("enter").await?;
        ensure!(
            d.read(
                |s, _| s.dialog == Some(Dialog::Search) && s.file_search.selected_path().is_none()
            )?,
            "A removed selection must not redirect Enter to another result"
        );
        d.key("down").await?;
        ensure!(d.read(|s, _| {
            s.file_search
                .selected_path()
                .is_some_and(|p| basename(p) == "draft-00.tex")
        })?);
        d.key("cmd-a").await?;
        d.type_text("intro").await?;
        d.key("down").await?;
        d.frame().await?;
        ensure!(d.read(|s, _| {
            s.file_search
                .selected_path()
                .is_some_and(|p| Path::new(p) == Path::new("chapters/intro.tex"))
                && !s.file_search.scrolled()
        })?);
        d.shot("file-search-light")?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        d.shot("file-search-dark")?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s
                .active_tab()
                .is_some_and(|t| Path::new(&t.rel) == Path::new("chapters/intro.tex")))?,
            "Open the selected chapter, not its namesake"
        );
        d.change(|s, w, cx| {
            s.open_tab("main.tex".into(), w, cx);
            previous.as_ref().unwrap().focus(w, cx);
        })?;
        d.key("cmd-p").await?;
        d.type_text("missing").await?;
        d.key("enter").await?;
        ensure!(d.read(|s, _| s.dialog == Some(Dialog::Search))?);
        d.key("escape").await?;
        ensure!(
            d.change(|s, w, cx| s.dialog.is_none() && w.focused(cx) == previous)?,
            "Escape must return focus to the editor"
        );
        d.key("cmd-p").await?;
        d.key("cmd-shift-f").await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::ProjectSearch))?,
            "Switch from file names to project text with the displayed shortcut"
        );
        d.key("escape").await?;
        ensure!(d.change(|s, w, cx| s.dialog.is_none() && w.focused(cx) == previous)?);
        d.cx.update(|w, _| w.resize(size(px(800.), px(600.))))?;
        d.change(|s, _, cx| {
            s.settings.language = *Language::ALL.iter().find(|l| l.code == "vi").unwrap();
            s.settings.language.apply(cx);
        })?;
        d.frame().await?;
        d.key("cmd-p").await?;
        d.type_text("de cuong/intro").await?;
        d.shot("file-search-compact-vi")?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s
                .active_tab()
                .is_some_and(|t| Path::new(&t.rel) == Path::new("Đề cương/intro.tex")))?,
            "Search a Vietnamese path without accents"
        );
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.tab_scroll.offset().x < px(0.))?,
            "The newly opened tab should be visible in a narrow editor"
        );
        d.shot("duplicate-tabs")?;
        d.key("cmd-f").await?;
        d.type_text("sample").await?;
        d.key("cmd-alt-f").await?;
        ensure!(d.read(|s, _| s.find.visible)?);
        d.shot("find-replace-compact")?;
        d.type_text("short").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s
                .active_tab()
                .is_some_and(|t| t.syntax.text.contains("A short chapter.")))?,
            "Replace the match in the selected chapter"
        );
        d.key("escape").await?;
        ensure!(d.read(|s, _| !s.find.visible)?);
        d.key("cmd-s").await?;
        ensure!(fs::read_to_string(root.join("Đề cương/intro.tex"))?.contains("A short chapter."));
        ensure!(fs::read_to_string(root.join("chapters/intro.tex"))?.contains("A sample chapter."));
        d.change(|s, w, cx| {
            let path = s.active_tab().unwrap().rel.clone();
            s.modal(Dialog::Delete(path), w, cx);
        })?;
        d.frame().await?;
        d.shot("delete-nested-file")?;
        d.key("escape").await?;
        ensure!(root.join("Đề cương/intro.tex").is_file());
        d.change(|s, w, cx| {
            s.settings.language = Language::default();
            s.settings.language.apply(cx);
            s.modal(Dialog::New(String::new(), false), w, cx);
        })?;
        d.frame().await?;
        d.type_text("  ").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| matches!(s.dialog, Some(Dialog::New(..))) && s.notice.is_none())?,
            "Whitespace must leave the form open without attempting creation"
        );
        d.shot("new-file-empty")?;
        d.type_text("outline").await?;
        d.key("enter").await?;
        ensure!(root.join("outline.tex").is_file());
        d.change(|s, w, cx| s.modal(Dialog::Delete("outline.tex".into()), w, cx))?;
        d.frame().await?;
        d.shot("delete-file")?;
        d.key("escape").await?;
        ensure!(root.join("outline.tex").is_file() && d.read(|s, _| s.dialog.is_none())?);
        d.change(|s, w, cx| s.modal(Dialog::Debug, w, cx))?;
        d.frame().await?;
        d.shot("debug-preview")?;
        d.key("escape").await?;
        eprintln!("✓ Path search, keyboard navigation, focus, both themes and compact dialogs");

        d.cx.update(|w, _| w.resize(size(px(1400.), px(900.))))?;
        d.change(|s, w, cx| {
            s.side = Side::Chats;
            s.chat.current = Conversation::begin("Review the draft", &s.settings);
            s.save_chat(cx);
            s.choose_permission_mode(PermissionMode::FullAccess, w, cx);
        })?;
        d.frame().await?;
        ensure!(d.read(|s, _| s.dialog == Some(Dialog::FullAccess)
            && s.chat.request_permission() == PermissionMode::AskForApproval)?);
        d.shot("full-access")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.chat.request_permission() == PermissionMode::AskForApproval)?);
        let notes = sandbox()?.join("notes");
        fs::create_dir_all(&notes)?;
        d.change(|s, w, cx| {
            s.choose_permission_mode(PermissionMode::FullAccess, w, cx);
            s.confirm_full_access(w, cx);
            s.chat.set("Unsent draft".into(), w, cx);
            s.chat
                .pins
                .push(Attachment::text("Notes".into(), "Sample text".into()));
            s.change_folders(None, vec![notes.clone()], true, cx);
        })?;
        d.frame().await?;
        d.click(84., 140.).await?;
        d.until("expand the current chat", |s, _| {
            s.chat.mode == ChatMode::Maximum && !s.chat.animating()
        })
        .await?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == "Unsent draft"
                && s.chat.pins.len() == 1
                && s.chat.extra_dirs.get(0).is_some()
                && s.chat.request_permission() == PermissionMode::FullAccess)?,
            "Selecting the active chat must keep the draft, attachment and live grants"
        );
        d.shot("chat-grants")?;
        d.change(|s, _, cx| {
            s.settings.editor = 0.1;
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("chat-grants-narrow")?;
        let remove = d.read(|s, _| s.chat.layout.remove_folder.get())?;
        d.click(remove.x.into(), remove.y.into()).await?;
        ensure!(
            d.read(|s, _| s.chat.extra_dirs.get(0).is_none()
                && s.chat.pins.len() == 1
                && s.chat.permission_mode == PermissionMode::AskForApproval)?,
            "Revoke the folder grant without dropping attachments"
        );
        d.change(|s, w, cx| {
            s.change_folders(None, vec![notes.clone()], true, cx);
            s.new_chat(w, cx);
        })?;
        d.frame().await?;
        d.click(84., 140.).await?;
        ensure!(
            d.read(|s, _| s.chat.current.title == "Review the draft"
                && s.chat.request_permission() == PermissionMode::AskForApproval
                && s.chat.extra_dirs.iter().next().is_none())?,
            "Reopen without live grants"
        );
        eprintln!("✓ Chat drafts, confirmation, folder removal and saved chat permissions");
        let repo = sandbox()?.join("model-code");
        fs::create_dir_all(repo.join("src"))?;
        fs::write(repo.join("src/training.py"), "def train(): pass")?;
        fs::write(repo.join(".gitignore"), "training-private.py")?;
        fs::write(repo.join("training-private.py"), "private")?;
        d.change(|s, w, cx| {
            s.settings.editor = 0.6;
            s.change_folders(None, vec![repo.clone()], false, cx);
            s.new_chat(w, cx);
        })?;
        d.until("linked folder survives new chat", |s, _| {
            s.chat.extra_dirs.any() && !s.chat.animating()
        })
        .await?;
        let add = d.read(|s, _| s.chat.layout.add_button.get())?;
        d.click(add.x.into(), add.y.into()).await?;
        ensure!(d.read(|s, _| matches!(s.menu, Some((Popup::Attachments, _))))?);
        d.shot("linked-menu")?;
        d.change(|s, _, cx| s.menu(Popup::LinkedFolders, add, cx))?;
        d.frame().await?;
        d.shot("linked-folders")?;
        let old = d.read(|s, _| s.chat.extra_dirs.iter().next().unwrap().0)?;
        let moved = sandbox()?.join("renamed-code");
        fs::rename(&repo, &moved)?;
        d.change(|_, _, cx| cx.notify())?;
        d.frame().await?;
        d.shot("linked-missing")?;
        d.change(|s, w, cx| {
            s.menu = None;
            s.change_folders(Some(old), vec![moved.clone()], false, cx);
            s.focus_chat(w, cx);
        })?;
        ensure!(d.read(|s, _| s.chat.extra_dirs.get(old).is_none()
            && s.chat.extra_dirs.get(old + 1) == Some(&moved))?);
        d.type_text("@training").await?;
        d.until("linked file completion", |s, cx| {
            s.linked_suggestions(cx) == 1
        })
        .await?;
        d.shot("linked-file-completion")?;
        d.key("tab").await?;
        ensure!(d.read(|s, _| {
            s.chat.pins.len() == 1
                && s.chat.pins[0]
                    .external_file
                    .as_deref()
                    .is_some_and(|f| f.ends_with("/src/training.py"))
        })?);
        let remove = d.read(|s, _| s.chat.layout.remove_folder.get())?;
        d.click(remove.x.into(), remove.y.into()).await?;
        ensure!(d.read(|s, _| !s.chat.extra_dirs.any() && s.chat.pins.is_empty())?);
        ensure!(moved.join("src/training.py").exists());
        eprintln!("✓ Persistent project links, @ filtering and revocation of pending mentions");
        Ok(())
    }
}
