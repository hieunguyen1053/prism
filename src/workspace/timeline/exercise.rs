use super::*;
use crate::{
    exercise::{Driver, sandbox},
    vcs::fixture,
};
use gpui_component::scroll::ScrollbarHandle;

async fn entry_action(d: &mut Driver<'_, Workspace>, y: f32, index: usize) -> Result<()> {
    d.down(91., y, MouseButton::Right, 1).await?;
    d.up(91., y, MouseButton::Right, 1)?;
    ensure!(d.read(|s, _| matches!(s.menu, Some((Popup::TimelineEntry(_), _))))?);
    let extra = usize::from(d.read(|s, _| s.timeline.selected.is_some())?);
    if index == 0 {
        d.shot("timeline-entry-menu")?;
    }
    let height = (8 + extra) as f32 * 32. + 16.;
    let screen = d.cx.update(|w, _| f32::from(w.viewport_size().height))?;
    let top = if y + 10. + height > screen {
        y - 8. - height
    } else {
        y + 10.
    };
    let divider = if index >= 4 + extra { 9. } else { 0. };
    d.click(165., top + 22. + index as f32 * 32. + divider)
        .await?;
    Ok(())
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_timeline(d: &mut Driver<'_, Self>) -> Result<()> {
        let dir = sandbox()?;
        let root = dir.join("projects/sample");
        let archive = Archive::new(&root);
        let original = fs::read_to_string(root.join("main.tex"))?;
        d.until("initial paper", |s, _| {
            s.build.job.is_none() && s.has_outline()
        })
        .await?;
        d.change(|s, _, cx| {
            s.settings.realtime = false;
            s.save_settings(cx);
        })?;
        d.key("cmd-s").await?;
        worker::flush()?;
        ensure!(
            !dir.join("home/History").exists(),
            "Opening, compiling and clean saves must not create entries"
        );
        d.shot("timeline-collapsed")?;
        let bottom = d.cx.update(|w, _| f32::from(w.viewport_size().height))?;
        d.click(78., bottom - 84.).await?;
        ensure!(d.read(|s, _| s.timeline.open)?, "Open Timeline in Files");
        let edit = original.replace("{Title}", "{Local History}");
        d.change(|s, w, cx| s.replace(0..original.len(), edit.clone(), Some(0..0), w, cx))?;
        d.until("two-second autosave", |s, _| {
            s.timeline.rows.len() == 2 && !s.active_tab().unwrap().dirty
        })
        .await?;
        ensure!(
            fs::read_to_string(root.join("main.tex"))? == edit && dir.join("home/History").is_dir()
        );
        ensure!(!root.join(".git").exists() && !root.join(".prism").exists());
        let next = edit.replace("Author Name", "Jane Doe");
        d.change(|s, w, cx| s.replace(0..edit.len(), next.clone(), None, w, cx))?;
        d.key("cmd-s").await?;
        worker::flush()?;
        let saved = archive.list("main.tex")?;
        ensure!(
            saved.len() == 2
                && archive.content("main.tex", &saved[0].id)? == next
                && archive.content("main.tex", &saved[1].id)? == original,
            "Save coalescing and baseline"
        );
        d.until("latest row", |s, _| {
            s.timeline.rows.first().is_some_and(|r| r.id == saved[0].id)
        })
        .await?;
        let scroll = d.read(|s, _| s.timeline.scroll.clone())?;
        let top = f32::from(scroll.viewport_bounds().top());
        let row_y = |i: usize| top + (i as f32 + 0.5) * view::ROW;
        d.shot("timeline-automatic")?;
        let [filter, more] = d.read(|s, _| s.timeline.buttons.get())?;
        d.click(more.center().x.into(), more.center().y.into())
            .await?;
        ensure!(d.read(|s, _| matches!(s.menu, Some((Popup::TimelineActions, _))))?);
        d.shot("timeline-actions")?;
        d.click(f32::from(more.left()) + 72., f32::from(more.bottom()) + 26.)
            .await?;
        ensure!(
            d.read(|s, _| matches!(s.dialog, Some(Dialog::HistoryCreate(_))))?,
            "Create named version"
        );
        d.type_text("Before edits").await?;
        d.key("enter").await?;
        d.until("named entry", |s, _| {
            s.timeline.rows.len() == 3
                && s.timeline.rows[0]
                    .title
                    .eq_ignore_ascii_case("Before edits")
        })
        .await?;
        entry_action(d, row_y(0), 0).await?;
        d.until("open contents", |s, _| {
            matches!(&s.tools.compare, Some(Comparison::Timeline(v))
                if matches!(v.mode, Mode::Contents) &&
                v.page.as_ref().is_some_and(|p| p.plan.contents == next && p.plan.disk.is_none()))
        })
        .await?;
        d.shot("timeline-contents")?;
        entry_action(d, row_y(0), 5).await?;
        ensure!(d.read(|s, _| matches!(s.dialog, Some(Dialog::HistoryRename(_))))?);
        d.key("cmd-a").await?;
        d.type_text("Submission").await?;
        d.key("enter").await?;
        d.until("rename active entry", |s, _| {
            matches!(&s.tools.compare, Some(Comparison::Timeline(v))
                if v.version.title.eq_ignore_ascii_case("Submission")
                && s.timeline.rows.first() == Some(&v.version))
        })
        .await?;
        entry_action(d, row_y(1), 2).await?;
        d.until("compare with previous", |s, _| {
            matches!(&s.tools.compare, Some(Comparison::Timeline(v))
                if v.page.is_some() && v.version.id == saved[0].id
                && matches!(&v.mode, Mode::With(other) if other.id == saved[1].id))
        })
        .await?;
        entry_action(d, row_y(2), 3).await?;
        ensure!(d.read(|s, _| {
            s.timeline
                .selected
                .as_ref()
                .is_some_and(|v| v.id == saved[1].id)
        })?);
        entry_action(d, row_y(0), 3).await?;
        d.until("compare with selected", |s, _| {
            s.timeline.selected.is_none()
                && matches!(&s.tools.compare, Some(Comparison::Timeline(v))
                if v.page.is_some() && v.version.title.eq_ignore_ascii_case("Submission")
                && matches!(&v.mode, Mode::With(other) if other.id == saved[1].id))
        })
        .await?;
        d.shot("timeline-compare-selected")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.tools.compare.is_none())?);
        eprintln!("✓ Open contents, rename, compare with previous and select two entries");
        d.click(filter.center().x.into(), filter.center().y.into())
            .await?;
        d.click(
            f32::from(filter.left()) + 60.,
            f32::from(filter.bottom()) + 26.,
        )
        .await?;
        ensure!(d.read(|s, _| s.timeline.hide_local && s.timeline.rows.is_empty())?);
        d.click(
            f32::from(filter.left()) + 60.,
            f32::from(filter.bottom()) + 26.,
        )
        .await?;
        d.key("escape").await?;
        d.until("source filter restored", |s, _| s.timeline.rows.len() == 3)
            .await?;
        d.change(|s, w, cx| {
            s.notice = None;
            s.replace(0..0, "% Unsaved introduction\n".into(), None, w, cx)
        })?;
        d.click(103., row_y(2)).await?;
        d.until("baseline diff", |s, _| {
            matches!(&s.tools.compare,Some(Comparison::Timeline(v))
            if v.page.as_ref().is_some_and(|p| p.plan.draft.is_some() && p.plan.changed()))
        })
        .await?;
        d.shot("timeline-diff")?;
        let x = d.read(|s, _| s.sidebar_width + s.editor_width - 86.)?;
        d.click(x, 92.).await?;
        ensure!(
            d.read(|s, _| matches!(s.dialog, Some(Dialog::HistoryRestore(_))))?,
            "Preview restore confirmation"
        );
        d.shot("timeline-confirm")?;
        d.change(|s, w, cx| s.submit_dialog(w, cx))?;
        ensure!(
            d.read(|s, _| s.dialog.is_none()
                && s.tools.compare.is_none()
                && s.active_tab().unwrap().saved == original)?,
            "Restore old contents"
        );
        let versions = archive.list("main.tex")?;
        ensure!(versions[0].source == Source::Restored);
        ensure!(
            archive
                .content("main.tex", &versions[1].id)?
                .starts_with("% Unsaved")
        );
        ensure!(archive.content("main.tex", &versions[2].id)? == next);
        eprintln!(
            "✓ Real autosave, manual save, named version, source filter, preview, unsaved safety copies"
        );
        d.until("File Restored row", |s, _| s.timeline.rows.len() == 6)
            .await?;
        d.change(|s, _, cx| {
            s.notice = None;
            cx.notify()
        })?;
        d.motion(320., 60., None).await?;
        d.shot("timeline-restored")?;
        d.drag((110., top - 38.), (110., top - 108.)).await?;
        ensure!(d.read(|s, _| s.timeline.height > 260.)?, "Resize Timeline");
        d.change(|s, w, cx| s.open_history_settings(w, cx))?;
        d.until("history settings", |_, cx| settings::current(cx).is_some())
            .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        prefs.frame().await?;
        prefs.shot("timeline-settings")?;
        prefs.setting("Enable Local History").await?;
        d.until("disable Local History", |s, _| {
            !s.settings.local_history.enabled
        })
        .await?;
        ensure!(
            archive.list("main.tex")? == versions,
            "Disabling recording preserves stored entries"
        );
        prefs.setting("Enable Local History").await?;
        d.until("enable Local History", |s, _| {
            s.settings.local_history.enabled
        })
        .await?;
        for seconds in [0, 10] {
            prefs.setting("Merge window (seconds)").await?;
            prefs.key("cmd-a").await?;
            prefs.type_text(&seconds.to_string()).await?;
            prefs.key("enter").await?;
            d.until("apply merge window", |s, _| {
                s.settings.local_history.merge_window == seconds
            })
            .await?;
        }
        for (size, n) in [(true, 128), (false, 25), (true, 256), (false, 50)] {
            prefs
                .setting(if size {
                    "Max file size (KB)"
                } else {
                    "Max entries"
                })
                .await?;
            prefs.key("cmd-a").await?;
            prefs.type_text(&n.to_string()).await?;
            prefs.key("enter").await?;
            d.until("apply history limits", |s, _| {
                let options = &s.settings.local_history;
                if size {
                    options.max_file_size_kb == n
                } else {
                    options.max_entries == n
                }
            })
            .await?;
        }
        prefs.setting("Exclude").await?;
        prefs.type_text("main.tex").await?;
        d.until("apply exclusion", |s, _| {
            s.settings
                .local_history
                .allows("main.tex")
                .is_ok_and(|allowed| !allowed)
        })
        .await?;
        d.change(|s, w, cx| {
            s.replace(0..0, "% excluded\n".into(), None, w, cx);
            s.manual_save(w, cx);
            s.replace(0.."% excluded\n".len(), String::new(), None, w, cx);
            s.manual_save(w, cx);
        })?;
        worker::flush()?;
        ensure!(
            archive.list("main.tex")? == versions
                && fs::read_to_string(root.join("main.tex"))? == original
        );
        prefs.key("cmd-a").await?;
        prefs.key("backspace").await?;
        d.until("clear exclusion", |s, _| {
            s.settings.local_history.exclude.is_empty()
        })
        .await?;
        prefs.dispatch_key("cmd-w")?;
        d.until("settings closed", |_, cx| settings::current(cx).is_none())
            .await?;
        let chapter = "notes.bib";
        let source = "% Version one\r\n";
        fs::write(root.join(chapter), source)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.open_tab(chapter.into(), w, cx);
            s.replace(0..0, "% Version two\n".into(), None, w, cx);
            s.manual_save(w, cx);
        })?;
        d.until("switch active Timeline", |s, _| {
            s.timeline.rows.len() == 2 && s.timeline.rows[0].rel == chapter
        })
        .await?;
        d.change(|s, w, cx| {
            s.modal(Dialog::Rename(chapter.into()), w, cx);
            set_input(&s.entry, "moved.bib", w, cx);
            s.submit_dialog(w, cx);
        })?;
        d.until("move history", |s, _| {
            s.timeline.rows.len() == 2 && s.timeline.rows[0].rel == "moved.bib"
        })
        .await?;
        d.change(|s, w, cx| s.close_tab(s.active.unwrap(), w, cx))?;
        fs::remove_file(root.join("moved.bib"))?;
        let draft = (source.to_owned(), "% Local draft\n".to_owned());
        d.change(|s, _, cx| {
            s.load_files(cx);
            s.store.set(&s.recovery_key("moved.bib"), &draft)
        })??;
        d.frame().await?;
        d.menu("Tools", "Find Entry to Restore…").await?;
        d.type_text("moved").await?;
        d.until("deleted entries", |s, _| {
            s.timeline.search.filtered.len() == 2
        })
        .await?;
        d.shot("timeline-search")?;
        d.key("down").await?;
        d.key("enter").await?;
        d.until("restore deleted preview", |s, _| {
            matches!(&s.tools.compare,Some(Comparison::Timeline(v))
            if v.page.as_ref().is_some_and(|p| p.plan.disk.is_none() && p.plan.contents==source
                && p.plan.draft.as_deref() == Some("% Local draft\r\n")))
        })
        .await?;
        let recovered = |s: &Workspace, _: &App| {
            s.store
                .get::<Option<(String, String)>>(&s.recovery_key("moved.bib"))
        };
        fs::write(root.join("moved.bib"), "% External copy")?;
        let stale = d.change(|s, w, cx| s.restore_history("moved.bib", w, cx))?;
        ensure!(
            stale.is_err()
                && fs::read_to_string(root.join("moved.bib"))? == "% External copy"
                && d.read(recovered)? == Some(draft),
            "Reject a stale restore and roll back the draft record"
        );
        fs::remove_file(root.join("moved.bib"))?;
        d.click(x, 92.).await?;
        d.change(|s, w, cx| s.submit_dialog(w, cx))?;
        ensure!(
            fs::read_to_string(root.join("moved.bib"))? == source,
            "Restoring a deleted file preserves CRLF"
        );
        ensure!(archive.list(chapter)?.is_empty() && !root.join(".prism").exists());
        let moved = archive.list("moved.bib")?;
        ensure!(
            d.read(recovered)?.is_none()
                && moved[1].source == Source::Unsaved
                && archive.content("moved.bib", &moved[1].id)? == "% Local draft\r\n"
        );
        eprintln!("✓ Follow file rename, search deleted files and recreate the selected bytes");
        let head = fixture::init(&root, &["main.tex", "moved.bib"])?;
        let index = fs::read(root.join(".git/index"))?;
        d.change(|s, w, cx| {
            s.notice = None;
            s.open_tab("main.tex".into(), w, cx);
            s.replace(0..0, "% Change after checkout\n".into(), None, w, cx);
            s.manual_save(w, cx);
            s.refresh_timeline(cx);
        })?;
        d.until("combined Git and Local History", |s, _| {
            s.timeline.rows.len() >= 8 && s.timeline.rows.iter().any(|v| v.author.is_some())
        })
        .await?;
        ensure!(
            fs::read(root.join(".git/index"))? == index
                && crate::vcs::repository(&root)?.head()?.target() == Some(head)
        );
        d.motion(340., 68., None).await?;
        for (theme, width) in [("Light", 280.), ("Dark", 200.), ("Dark", 432.)] {
            d.change(|s, w, cx| {
                s.settings.theme = theme.into();
                s.settings.sidebar = width / f32::from(w.viewport_size().width);
                s.p(w).apply(w, cx);
                s.restyle(w, cx);
            })?;
            d.frame().await?;
            d.shot(&format!("timeline-{}-{width}", theme.to_lowercase()))?;
        }
        let filter = d.read(|s, _| s.timeline.buttons.get()[0])?;
        d.click(filter.center().x.into(), filter.center().y.into())
            .await?;
        d.shot("timeline-filter")?;
        let source_x = f32::from(filter.left()) + 60.;
        let local_y = f32::from(filter.bottom()) + 26.;
        d.click(source_x, local_y).await?;
        d.until("only Git history", |s, _| {
            s.timeline.rows.len() == 1 && s.timeline.rows[0].author.is_some()
        })
        .await?;
        d.key("escape").await?;
        let row_top = d.read(|s, _| f32::from(s.timeline.scroll.viewport_bounds().top()))?;
        d.click(91., row_top + view::ROW / 2.).await?;
        d.until("compare a Git revision", |s, _| {
            matches!(&s.tools.compare, Some(Comparison::Timeline(v))
                if v.version.author.is_some() && v.page.as_ref().is_some_and(|p|
                    p.plan.contents == original && p.plan.changed() && p.plan.local_id.is_none()))
        })
        .await?;
        d.shot("timeline-git-diff")?;
        d.key("escape").await?;
        d.click(filter.center().x.into(), filter.center().y.into())
            .await?;
        d.click(source_x, local_y).await?;
        d.click(source_x, local_y + 32.).await?;
        d.until("only Local History", |s, _| {
            s.timeline.rows.len() == 7 && s.timeline.rows.iter().all(|row| row.author.is_none())
        })
        .await?;
        d.click(source_x, local_y + 32.).await?;
        d.key("escape").await?;
        d.until("show both sources", |s, _| s.timeline.rows.len() == 8)
            .await?;
        eprintln!("✓ File size and retention settings, exclusions, Git comparison and filtering");
        let latest = archive.list("main.tex")?.remove(0);
        let prior = archive.content("main.tex", &latest.id)?;
        d.change(|s, w, cx| {
            s.replace(0..0, "% Wait for autosave\n".into(), None, w, cx);
            s.open_version(
                Version::local("main.tex", latest.clone()),
                Mode::File,
                w,
                cx,
            );
        })?;
        d.until("autosave while comparing", |s, _| {
            !s.active_tab().unwrap().dirty
                && matches!(&s.tools.compare,Some(Comparison::Timeline(v))
                if v.page.as_ref().is_some_and(|p|p.plan.draft.is_none() && p.plan.changed()))
        })
        .await?;
        worker::flush()?;
        ensure!(
            archive.content("main.tex", &latest.id)? == prior,
            "Coalescing discarded a previewed entry"
        );
        d.change(|s, w, cx| {
            s.modal(Dialog::HistoryRestore("main.tex".into()), w, cx);
            s.submit_dialog(w, cx);
        })?;
        ensure!(
            fs::read_to_string(root.join("main.tex"))? == prior,
            "The unchanged preview still restores after autosave"
        );
        d.until("restore before deleting entries", |s, _| {
            s.timeline
                .rows
                .first()
                .is_some_and(|r| r.title == Source::Restored.label())
        })
        .await?;
        let remove = archive.list("main.tex")?[0].id.clone();
        entry_action(d, row_top + view::ROW / 2., 6).await?;
        ensure!(d.read(|s, _| matches!(s.dialog, Some(Dialog::HistoryDelete(_))))?);
        d.key("escape").await?;
        ensure!(archive.content("main.tex", &remove)? == prior);
        entry_action(d, row_top + view::ROW / 2., 6).await?;
        d.change(|s, w, cx| s.submit_dialog(w, cx))?;
        d.until("delete one local entry", |s, _| {
            s.timeline.rows.iter().all(|r| r.id != remove)
        })
        .await?;
        ensure!(archive.content("main.tex", &remove).is_err());
        let more = d.read(|s, _| s.timeline.buttons.get()[1])?;
        d.click(more.center().x.into(), more.center().y.into())
            .await?;
        d.click(
            f32::from(more.left()) + 70.,
            f32::from(more.bottom()) + 163.,
        )
        .await?;
        ensure!(d.read(|s, _| s.dialog == Some(Dialog::HistoryClear))?);
        d.shot("timeline-clear")?;
        d.change(|s, w, cx| s.submit_dialog(w, cx))?;
        d.until("clear only local entries", |s, _| {
            s.timeline.rows.len() == 1 && s.timeline.rows[0].author.is_some()
        })
        .await?;
        ensure!(archive.files()?.is_empty() && fs::read_to_string(root.join("main.tex"))? == prior);
        ensure!(
            fs::read(root.join(".git/index"))? == index
                && crate::vcs::repository(&root)?.head()?.target() == Some(head)
        );
        d.frame().await?;
        d.menu("View", "Toggle Timeline").await?;
        ensure!(!d.read(|s, _| s.timeline.open)?);
        eprintln!(
            "✓ Resizable Timeline, native settings, light/dark layout, Git index and HEAD untouched"
        );
        Ok(())
    }
}
