use super::*;
use crate::{
    exercise::{Driver, sandbox},
    vcs::fixture,
};

impl Workspace {
    async fn exercise_version_tab(d: &mut Driver<'_, Self>, root: &Path) -> Result<()> {
        ensure!(!root.join(".git").exists() && !root.join(".prism").exists());
        let sidebar = d.read(|s, _| s.sidebar_width)?;
        let git_y =
            d.cx.update(|w, _| f32::from(w.viewport_size().height) - 33.)?;
        d.click(sidebar - 44., git_y).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Version && s.collaboration.uninitialized)?,
            "The Git button opens Tools → Version without initializing Git"
        );
        d.shot("git-start")?;
        d.click(1150., 181.).await?;
        ensure!(
            d.read(|s, _| s.timeline.open && s.side == Side::Files)? && !root.join(".git").exists(),
            "Local History must work before Git setup"
        );
        d.menu("View", "Toggle Timeline").await?;
        fs::write(root.join(".gitignore"), "/main.pdf\n*.synctex.gz\n")?;
        d.click(1011., 181.).await?;
        d.until("Initialize project Git", |s, _| {
            !s.collaboration.busy && s.collaboration.staging.changes.is_some()
        })
        .await?;
        let repo = crate::vcs::repository(root)?;
        repo.config()?.set_str("user.name", "Test Author")?;
        repo.config()?
            .set_str("user.email", "author@example.invalid")?;
        repo.config()?.set_bool("commit.gpgsign", false)?;
        d.shot("git-changes")?;
        for (stage, y) in [(true, 319.), (false, 291.), (true, 291.)] {
            d.click(1334., y).await?;
            d.until("Stage or unstage all", |s, _| {
                !s.collaboration.busy
                    && s.collaboration
                        .staging
                        .changes
                        .as_ref()
                        .is_some_and(|data| {
                            data.unstaged.is_empty() == stage && data.staged.is_empty() != stage
                        })
            })
            .await?;
            ensure!(repo.head().is_err(), "Staging must leave HEAD alone");
        }
        ensure!(repo.index()?.get_path(Path::new("main.pdf"), 0).is_none());
        d.click(1030., 201.).await?;
        d.type_text("First manuscript").await?;
        d.shot("git-staged")?;
        d.click(993., 243.).await?;
        d.until("Commit staged files", |s, _| {
            !s.collaboration.busy
                && s.collaboration
                    .staging
                    .changes
                    .as_ref()
                    .is_some_and(|v| v.head.id.is_some())
        })
        .await?;
        ensure!(repo.head()?.peel_to_commit()?.summary() == Some("First manuscript"));
        ensure!(repo.remotes()?.is_empty());
        ensure!(!root.join(".prism").exists());
        let scratch = root.join("external.txt");
        fs::write(&scratch, "New in another application\n")?;
        d.until("Notice an external file on Changes", |s, _| {
            s.collaboration
                .staging
                .changes
                .as_ref()
                .is_some_and(|v| v.unstaged.iter().any(|f| f.path == "external.txt"))
        })
        .await?;
        let mut index = repo.index()?;
        index.add_path(Path::new("external.txt"))?;
        index.write()?;
        d.until("Notice external staging without a file change", |s, _| {
            s.collaboration
                .staging
                .changes
                .as_ref()
                .is_some_and(|v| v.staged.iter().any(|f| f.path == "external.txt"))
        })
        .await?;
        index.remove_path(Path::new("external.txt"))?;
        index.write()?;
        fs::remove_file(&scratch)?;
        d.until("Refresh the cleaned working tree", |s, _| {
            s.collaboration
                .staging
                .changes
                .as_ref()
                .is_some_and(|v| v.staged.is_empty() && v.unstaged.is_empty())
        })
        .await?;
        let ratio = d.change(|s, _, cx| {
            cx.notify();
            std::mem::replace(&mut s.settings.editor, 1.)
        })?;
        d.frame().await?;
        d.shot("git-narrow")?;
        d.change(|s, _, cx| {
            s.settings.editor = ratio;
            cx.notify();
        })?;
        d.frame().await?;
        d.click(1145., 90.).await?;
        ensure!(d.read(|s, _| s.collaboration.page == Page::History)?);
        d.frame().await?;
        d.shot("git-history")?;
        d.click(1000., 41.).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Info)?,
            "Tools → Project Info"
        );
        d.click(1250., 41.).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Version && s.collaboration.page == Page::History)?,
            "Tools → Version keeps the same Git view"
        );
        d.click(sidebar - 44., git_y).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Version && s.collaboration.page == Page::History)?,
            "Repeated Git click stays on the same Version page"
        );
        let first = repo.head()?.peel_to_commit()?.id();
        d.until("Show first commit", |s, _| s.has_commit_history())
            .await?;
        d.click(1020., 170.).await?;
        d.until("Initial commit diff", |s, _| {
            s.tools
                .compare
                .as_ref()
                .is_some_and(|view| view.git_page().is_some())
        })
        .await?;
        d.shot("git-commit-diff")?;
        d.change(|s, w, cx| s.modal(Dialog::GitTag(first.to_string()), w, cx))?;
        d.frame().await?;
        d.type_text("submission").await?;
        d.key("enter").await?;
        ensure!(repo.refname_to_id("refs/tags/submission")? == first);
        d.key("escape").await?;
        let chapter = root.join("chapter.tex");
        let before = fs::read(&chapter)?;
        fs::write(&chapter, "Second revision.\n")?;
        let second = fixture::commit(root, &["chapter.tex"])?;
        let index = fs::read(repo.path().join("index"))?;
        d.until("Ready to preview", |s, _| s.build.job.is_none())
            .await?;
        d.change(|s, _, cx| s.preview_restore(&first.to_string(), cx))?;
        d.until("Preview restore", |s, _| {
            s.tools
                .compare
                .as_ref()
                .is_some_and(|view| view.git_page().is_some())
        })
        .await?;
        d.shot("git-restore")?;
        ensure!(fs::read_to_string(&chapter)? == "Second revision.\n");
        d.change(|s, w, cx| s.modal(Dialog::Restore(first.to_string()), w, cx))?;
        d.frame().await?;
        d.shot("git-restore-confirm")?;
        d.key("escape").await?;
        ensure!(fs::read_to_string(&chapter)? == "Second revision.\n");
        d.change(|s, w, cx| {
            s.modal(Dialog::Restore(first.to_string()), w, cx);
            s.submit_dialog(w, cx);
        })?;
        ensure!(repo.head()?.target() == Some(second) && fs::read(&chapter)? == before);
        ensure!(fs::read(repo.path().join("index"))? == index);
        fixture::commit(root, &["chapter.tex"])?;
        eprintln!(
            "✓ Native tag, preview, cancelled and confirmed restore with HEAD and index unchanged"
        );
        for (page, shot) in [(Page::Branches, "git-branches"), (Page::Sync, "git-setup")] {
            d.change(|s, w, cx| s.switch_git(page, w, cx))?;
            d.until("Local Git page", |s, _| !s.collaboration.busy)
                .await?;
            d.shot(shot)?;
        }
        Self::exercise_github_form(d).await?;
        eprintln!("✓ Git → Tools → Version, initialize, stage, unstage, local commit and history");
        Ok(())
    }

    pub(in crate::workspace) async fn exercise_git(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("Initial PDF", |s, _| s.build.job.is_none()).await?;
        let root = sandbox()?.join("projects/sample");
        let file = root.join("chapter.tex");
        let original = "Kết quả ban đầu.\nCần thêm bằng chứng.\n";
        let quote = "Cần thêm bằng chứng.";
        fs::write(&file, original)?;
        Self::exercise_version_tab(d, &root).await?;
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
            s.show_panel(Panel::Pdf, cx);
        })?;
        let sidebar = d.read(|s, _| s.sidebar_width)?;
        let git_y =
            d.cx.update(|w, _| f32::from(w.viewport_size().height) - 33.)?;
        d.click(sidebar - 44., git_y).await?;
        d.until("Reopen Git from the sidebar", |s, _| {
            s.panel == Panel::Version
                && !s.collaboration.busy
                && s.collaboration.discussions.board.is_some()
        })
        .await?;
        d.change(|s, w, cx| s.visit_discussion(&id, w, cx))??;
        ensure!(
            d.read(|s, cx| s.selected_text(cx).is_some_and(|(_, v)| v == quote))?,
            "Moved selection"
        );
        d.frame().await?;
        d.shot("git-discussion")?;
        for width in [200., 432., sidebar] {
            let from = d.read(|s, _| s.sidebar_width)?;
            d.drag((from, 375.), (width, 375.)).await?;
            // Measure the active Git background from the footer's right inset.
            let (scale, frame) =
                d.cx.update(|w, _| (w.scale_factor(), w.render_to_image()))?;
            let frame = frame?;
            let device = |v: f32| (v * scale).round() as u32;
            let at = |x| frame.get_pixel(x, device(git_y));
            let right = device(width - 12.);
            let git_width = (0..right).rev().take_while(|&x| at(x) != at(0)).count();
            ensure!(
                at(right) == at(0) && git_width == device(64.) as usize,
                "Git button changed size or position at sidebar width {width}"
            );
        }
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
        Self::exercise_sync(d).await?;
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
            s.switch_git(Page::Track, w, cx);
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
            s.switch_git(Page::Track, w, cx);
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

impl Workspace {
    async fn exercise_sync(d: &mut Driver<'_, Self>) -> Result<()> {
        use git2::Repository;
        async fn control(d: &mut Driver<'_, Workspace>, slot: usize) -> Result<()> {
            d.frame().await?;
            let point = d
                .read(|s, _| s.collaboration.sync.controls.borrow().get(slot).copied())?
                .context("Missing Git action")?;
            d.click(point.x.into(), point.y.into()).await
        }
        async fn counts(
            d: &mut Driver<'_, Workspace>,
            incoming: usize,
            outgoing: usize,
        ) -> Result<()> {
            d.until(
                &format!("Git comparison {incoming} incoming · {outgoing} outgoing"),
                |s, _| {
                    !s.collaboration.busy
                        && s.collaboration.sync.snapshot.as_ref().is_some_and(|a| {
                            a.comparison.as_ref().is_ok_and(|c| {
                                c.target.name() == "origin/manuscript"
                                    && (c.incoming.count, c.outgoing.count) == (incoming, outgoing)
                            })
                        })
                },
            )
            .await
        }
        let home = sandbox()?;
        let root = home.join("projects/sample");
        let peer = home.join("peer");
        let bare = home.join("shared.git");
        let repo = Repository::open(&root)?;
        let start = fixture::commit(&root, &["chapter.tex", "references.bib"])?;
        repo.branch("manuscript", &repo.find_commit(start)?, false)?;
        repo.set_head("refs/heads/manuscript")?;
        let remote = Repository::init_bare(&bare)?;
        remote.set_head("refs/heads/manuscript")?;
        let url = bare.to_str().context("Test remote path")?;
        let spec = "refs/heads/manuscript:refs/heads/manuscript";
        repo.remote("origin", url)?.push(&[spec], None)?;
        let other = Repository::clone(url, &peer)?;
        let file = root.join("chapter.tex");
        let sent = "Pilot results\nKeep this sentence.\nRevised finding.\nEnd of chapter.\n";
        fs::write(peer.join("chapter.tex"), sent)?;
        let incoming = fixture::commit(&peer, &["chapter.tex"])?;
        other.find_remote("origin")?.push(&[spec], None)?;
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            s.open_tab("chapter.tex".into(), w, cx);
            s.switch_git(Page::Sync, w, cx);
        })?;
        counts(d, 0, 0).await?;
        control(d, 0).await?;
        counts(d, 1, 0).await?;
        let point = d
            .read(|s, _| s.collaboration.sync.files.borrow().first().copied())?
            .context("Missing incoming file")?;
        d.click(point.x.into(), point.y.into()).await?;
        d.until("Preview incoming text", |s, _| {
            !s.collaboration.busy
                && s.collaboration
                    .sync
                    .preview
                    .as_ref()
                    .is_some_and(|(_, _, p, _)| {
                        p.path == "chapter.tex" && p.additions == 1 && p.deletions == 1
                    })
        })
        .await?;
        d.shot("git-sync-incoming")?;
        d.until("Idle editor", |s, _| s.build.job.is_none()).await?;
        control(d, 1).await?;
        d.until("Confirm pull destination", |s, _| {
            s.collaboration
                .sync
                .confirm
                .as_ref()
                .is_some_and(|(_, t)| t.fetched == Some(incoming) && t.branch == "manuscript")
        })
        .await?;
        d.shot("git-pull")?;
        ensure!(repo.head()?.target() == Some(start));
        control(d, 0).await?;
        ensure!(repo.head()?.target() == Some(start));
        control(d, 1).await?;
        let pending_index = fs::read(repo.path().join("index"))?;
        d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.active_editor().unwrap().update(cx, |e, cx| {
                e.set_selected_range(0..0, cx);
                e.focus(w, cx);
            })
        })?;
        d.type_text("draft ").await?;
        control(d, 1).await?;
        ensure!(
            d.read(|s, _| s.collaboration.error.contains("editor")
                && s.active_tab()
                    .is_some_and(|t| t.dirty && t.syntax.text.starts_with("draft ")))?,
            "Pull must preserve newly typed work"
        );
        ensure!(
            repo.head()?.target() == Some(start)
                && fs::read(repo.path().join("index"))? == pending_index
        );
        d.shot("git-unsaved")?;
        d.change(|s, w, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |e, cx| e.focus(w, cx))
        })?;
        d.key("cmd-z").await?;
        d.until("Undo test edit", |s, _| {
            s.active_tab().is_some_and(|t| !t.dirty)
        })
        .await?;
        control(d, 1).await?;
        control(d, 1).await?;
        counts(d, 0, 0).await?;
        ensure!(repo.head()?.target() == Some(incoming) && fs::read_to_string(&file)? == sent);
        ensure!(d.read(|s, _| {
            s.tabs
                .iter()
                .any(|tab| tab.rel == "chapter.tex" && tab.syntax.text == sent)
        })?);
        d.change(|s, w, cx| s.switch_git(Page::Comments, w, cx))?;
        d.until("Discussion after pull", |s, _| {
            !s.collaboration.busy
                && s.collaboration
                    .discussions
                    .board
                    .as_ref()
                    .is_some_and(|board| {
                        board.threads.len() == 1 && board.revision == incoming.to_string()
                    })
        })
        .await?;
        d.change(|s, w, cx| s.switch_git(Page::Track, w, cx))?;
        d.until("Review after pull", |s, _| {
            !s.collaboration.busy
                && s.collaboration.changes.review.as_ref().is_some_and(|r| {
                    r.accepted == 1 && r.changes.iter().any(|c| c.path() == "chapter.tex")
                })
        })
        .await?;
        let reply = sent.replace("Revised finding.", "Revised finding with evidence.");
        fs::write(&file, &reply)?;
        let local = fixture::commit(&root, &["chapter.tex"])?;
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            s.switch_git(Page::Sync, w, cx);
        })?;
        counts(d, 0, 1).await?;
        control(d, 2).await?;
        d.until("Confirm push destination", |s, _| {
            s.collaboration
                .sync
                .confirm
                .as_ref()
                .is_some_and(|(_, t)| t.local == local && t.name() == "origin/manuscript")
        })
        .await?;
        d.shot("git-push")?;
        ensure!(remote.head()?.target() == Some(incoming));
        control(d, 0).await?;
        ensure!(remote.head()?.target() == Some(incoming));
        control(d, 2).await?;
        control(d, 1).await?;
        counts(d, 0, 0).await?;
        ensure!(remote.head()?.target() == Some(local));
        ensure!(remote.find_reference(crate::vcs::comments::NOTES).is_err());
        ensure!(remote.find_reference("refs/heads/main").is_err());
        d.shot("git-in-sync")?;
        let offline = home.join("offline");
        fs::create_dir(&offline)?;
        repo.remote_set_url("origin", offline.to_str().unwrap())?;
        fs::write(root.join("references.bib"), "% Staged edit\n")?;
        let mut index = repo.index()?;
        index.add_path(Path::new("references.bib"))?;
        index.write()?;
        let staged = fs::read(repo.path().join("index"))?;
        d.change(|s, w, cx| {
            s.switch_git(Page::Sync, w, cx);
            s.active_editor().unwrap().update(cx, |e, cx| {
                e.set_selected_range(0..0, cx);
                e.focus(w, cx);
            });
        })?;
        counts(d, 0, 0).await?;
        d.type_text("keep ").await?;
        // Keep the test buffer dirty even on a slow development machine.
        d.change(|s, _, _| s.save_seq += 1)?;
        control(d, 0).await?;
        d.until("Unreachable remote", |s, _| {
            !s.collaboration.busy && s.collaboration.error.contains("reach")
        })
        .await?;
        ensure!(d.read(|s, _| {
            s.active_tab()
                .is_some_and(|t| t.dirty && t.syntax.text.starts_with("keep "))
        })?);
        ensure!(
            fs::read(repo.path().join("index"))? == staged && fs::read_to_string(&file)? == reply
        );
        d.shot("git-offline")?;
        eprintln!(
            "✓ Unsaved edits, a staged bibliography, discussions and pinned reviews survive sync and offline failures"
        );
        eprintln!(
            "✓ Git comparison, incoming diff, cancel and confirm fast-forward and publication to a test branch"
        );
        Ok(())
    }
}
