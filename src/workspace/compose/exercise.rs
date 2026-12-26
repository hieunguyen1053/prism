use super::*;
use crate::exercise::Driver;

impl Workspace {
    pub(in crate::workspace) async fn exercise_approvals(d: &mut Driver<'_, Self>) -> Result<()> {
        use crate::agent::ApprovalAction;
        let root = crate::exercise::sandbox()?.join("projects/sample");
        d.until("question", |s, _| {
            s.chat.form.is_some() && !s.chat.animating()
        })
        .await?;
        d.frame().await?;
        d.shot("question")?;
        let answer = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(answer.x.into(), answer.y.into()).await?;
        ensure!(d.read(|s, _| s.chat.form.is_none())?, "Submit answer");
        for name in ["create-file", "edit-note", "edit-main", "command"] {
            d.until(name, |s, _| {
                !s.chat.busy() || (s.chat.approval.is_some() && !s.chat.animating())
            })
            .await?;
            let prompt = d
                .read(|s, _| s.chat.approval.as_ref().map(|q| q.action.clone()))?
                .with_context(|| format!("Missing prompt for {name}"))?;
            if let ApprovalAction::Edit(preview) = &prompt {
                ensure!(
                    name != "command" && preview.additions == 1,
                    "Incorrect diff for {name}"
                );
                let path = root.join(&preview.path);
                if preview.creating {
                    ensure!(
                        name == "create-file" && !path.exists(),
                        "File created before approval"
                    );
                } else {
                    let before = fs::read_to_string(path)?;
                    let deleted = preview
                        .lines
                        .iter()
                        .find(|line| line.tag == similar::ChangeTag::Delete)
                        .context("Missing original line")?;
                    ensure!(
                        before.contains(&deleted.text),
                        "File changed before approval"
                    );
                }
            } else {
                ensure!(name == "command", "Missing diff for {name}");
            }
            d.frame().await?;
            d.shot(name)?;
            let answer = d.read(|s, _| s.chat.layout.answer.get())?;
            d.click(answer.x.into(), answer.y.into()).await?;
            ensure!(
                d.read(|s, _| s.chat.approval.as_ref().is_none_or(|q| {
                    match (&q.action, &prompt) {
                        (ApprovalAction::Edit(a), ApprovalAction::Edit(b)) => !Arc::ptr_eq(a, b),
                        (ApprovalAction::Shell(a), ApprovalAction::Shell(b)) => a != b,
                        _ => true,
                    }
                }))?,
                "Answer button for {name}"
            );
        }
        Ok(())
    }

    pub(in crate::workspace) async fn exercise_activity(d: &mut Driver<'_, Self>) -> Result<()> {
        Self::exercise_access(d).await?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.settings.model = "cancel".into();
            s.chat.set("Check this document for errors".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("reply in progress", |s, _| {
            s.chat.busy() && !s.chat.animating()
        })
        .await?;
        d.shot("stop-dark")?;
        let ratio = d.change(|s, _, cx| {
            cx.notify();
            std::mem::replace(&mut s.settings.editor, 0.1)
        })?;
        d.frame().await?;
        let (frame, stop) =
            d.read(|s, _| (s.chat.layout.frame.get(), s.chat.layout.controls.get()[2]))?;
        ensure!(
            stop.size == size(px(28.), px(28.))
                && frame.contains(&stop.center())
                && stop.right() < frame.right(),
            "Stop button outside narrow composer {stop:?} {frame:?}"
        );
        d.shot("stop-compact")?;
        let stop = d.read(|s, _| s.chat.layout.controls.get()[2].center())?;
        d.click(stop.x.into(), stop.y.into()).await?;
        d.until("cancelled reply", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s
                .chat
                .current
                .messages
                .last()
                .is_some_and(|m| { m.role == Role::Status && m.text == "Stopped" }))?,
            "Stop did not cancel"
        );
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            s.new_chat(w, cx);
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.settings.model = "fixture".into();
            s.chat
                .set("Update the paper title and leave a note".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        Self::exercise_approvals(d).await?;
        d.until("agent completion", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.review.files.len() == 2
                && s.chat.pending_tools.is_empty()
                && s.chat
                    .commands_by_step
                    .values()
                    .any(|c| c == "head -n 1 note.txt"))?,
            "Agent result"
        );
        d.shot("activity")?;
        for (header, i, name) in [("tool-group", 1, "steps"), ("tool-step", 2, "output")] {
            let at = d
                .read(|s, _| s.chat.layout.activity.borrow().get(&(header, i)).copied())?
                .context("Activity control missing")?;
            d.click(at.x.into(), at.y.into()).await?;
            ensure!(
                d.read(|s, _| if header == "tool-group" {
                    s.chat.open_groups.contains(&i)
                } else {
                    s.chat.open_tool.contains(&i)
                })?,
                "Open {name}"
            );
            d.shot(name)?;
        }
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        d.shot("output-dark")?;
        d.change(|s, _, cx| {
            s.chat.open_groups.clear();
            s.chat.open_tool.clear();
            let first = s
                .chat
                .current
                .messages
                .iter()
                .position(|m| m.text == "Write  note.txt")
                .unwrap();
            let edit = s
                .chat
                .current
                .messages
                .iter()
                .position(|m| m.text == "Edit  main.tex")
                .unwrap();
            s.chat.open_groups.insert(first);
            s.chat.open_tool.insert(edit);
            s.chat.follow_latest();
            cx.notify();
        })?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.chat.edit_results.len() == 3)?,
            "Missing per-edit result"
        );
        d.shot("edit-result")?;
        Self::exercise_questions(d).await?;
        Self::exercise_decline(d).await?;
        Self::exercise_latex_feedback(d).await?;
        Self::exercise_academic_writing(d).await?;
        eprintln!("✓ Stop, approval previews, file changes and expandable tool results");
        Self::exercise_skills(d).await
    }

    pub(in crate::workspace) async fn exercise_skills(d: &mut Driver<'_, Self>) -> Result<()> {
        Self::exercise_composer_completions(d).await?;
        eprintln!("✓ File mentions, slash commands and custom skills");
        Self::exercise_literature(d).await?;
        Self::exercise_verification(d).await?;
        Self::exercise_reviewer(d).await?;
        Self::exercise_journal(d).await
    }

    async fn exercise_composer_completions(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let code = root.join(".agents/skills/code");
        fs::create_dir_all(&code)?;
        fs::write(code.join("SKILL.md"), "Check code listings.")?;
        let custom = root.join(".agents/skills/style");
        fs::create_dir_all(&custom)?;
        fs::write(
            custom.join("SKILL.md"),
            "---\nname: House Style\ndescription: Punctuation\n---\nCheck commas.",
        )?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.chat.skills = conversation::skills(&root, None, &s.chat.commands);
        })?;
        d.until("Chat ready for completions", |s, _| !s.chat.animating())
            .await?;
        d.type_text("@").await?;
        ensure!(
            d.read(|s, cx| {
                let options = s.completions(cx);
                !options.is_empty() && options.iter().all(|item| item.kind == CompletionKind::File)
            })?,
            "Only files should appear under @"
        );
        d.type_text("main.tex").await?;
        d.key("tab").await?;
        d.until("Main file attached", |s, _| {
            s.chat
                .pins
                .iter()
                .any(|p| p.project_file.as_deref() == Some("main.tex"))
        })
        .await?;
        d.type_text("/").await?;
        ensure!(
            d.read(|s, cx| {
                let options = s.completions(cx);
                options.len() == s.chat.commands.len() + s.chat.skills.len()
                    && options[0].kind == CompletionKind::Command
                    && options
                        .last()
                        .is_some_and(|item| item.label == "/house-style")
            })?,
            "Show all commands and skills"
        );
        d.key("up").await?;
        ensure!(
            d.read(|s, _| s.chat.suggest_scroll.offset().y < px(0.))?,
            "Reveal last skill"
        );
        d.key("enter").await?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx).is_empty()
                && s.chat.pins.len() == 2
                && s.chat.pins[1].text.ends_with("Check commas.")
                && !s.chat.busy())?,
            "Selecting a custom skill should preserve attached files"
        );
        d.change(|s, w, cx| s.new_chat(w, cx))?;
        d.type_text("/punctuation").await?;
        let at = d
            .read(|s, _| s.chat.suggest_scroll.bounds_for_item(1))?
            .context("Custom skill by description")?
            .center();
        d.click(at.x.into(), at.y.into()).await?;
        ensure!(
            d.read(|s, _| s
                .chat
                .pins
                .first()
                .is_some_and(|pin| pin.label == "Skill · House Style"))?,
            "Mouse selection of a custom skill"
        );
        d.change(|s, w, cx| s.new_chat(w, cx))?;
        d.type_text("/code").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s
                .chat
                .pins
                .first()
                .is_some_and(|pin| pin.label == "Skill · code"))?,
            "Exact skill name should take precedence over the description of /review"
        );
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.chat.set("/house-style Check my abstract.".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == "Check my abstract."
                && s.chat.pins.len() == 1
                && !s.chat.busy())?,
            "Pasting a skill with a question should prepare an editable draft"
        );
        Ok(())
    }

    async fn exercise_questions(d: &mut Driver<'_, Self>) -> Result<()> {
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "interaction".into();
            s.chat
                .set("Plan a new introduction for my paper".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("questionnaire", |s, _| {
            s.chat.form.is_some() && !s.chat.animating()
        })
        .await?;
        d.frame().await?;
        let todo = d
            .read(|s, _| s.chat.layout.activity.borrow().get(&("todo", 1)).copied())?
            .context("Missing plan")?;
        d.click(todo.x.into(), todo.y.into()).await?;
        ensure!(d.read(|s, _| s.chat.open_tool.contains(&1))?, "Expand plan");
        d.shot("todo-questions")?;
        d.change(|s, w, cx| s.focus_chat(w, cx))?;
        d.key("down").await?;
        d.key("enter").await?;
        d.type_text("entropy").await?;
        d.shot("question-text")?;
        // Escape stops an active turn. The header control only collapses it.
        for mode in [ChatMode::Regular, ChatMode::Minimal] {
            let at = d.read(|s, _| s.chat.layout.frame.get().origin)?;
            d.click(f32::from(at.x) + 22., f32::from(at.y) + 20.)
                .await?;
            d.until("collapsed questions", |s, _| {
                s.chat.mode == mode && !s.chat.animating() && s.chat.form.is_some()
            })
            .await?;
        }
        d.shot("question-collapsed")?;
        let resume = d.read(|s, _| s.chat.layout.controls.get()[0].center())?;
        d.click(resume.x.into(), resume.y.into()).await?;
        d.until("restored questions", |s, _| {
            s.chat.mode == ChatMode::Maximum && !s.chat.animating() && s.chat.form.is_some()
        })
        .await?;
        let next = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(next.x.into(), next.y.into()).await?;
        let skip = d.read(|s, _| s.chat.layout.decline.get())?;
        d.click(skip.x.into(), skip.y.into()).await?;
        d.until("answers received", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.form.is_none()
                && s.chat
                    .current
                    .messages
                    .iter()
                    .filter(|m| m.text == "update_plan")
                    .count()
                    == 1
                && s.chat
                    .current
                    .messages
                    .iter()
                    .filter(|m| m.role == Role::Answer)
                    .count()
                    == 3)?,
            "Expected one updated plan and three answers"
        );
        let row = d
            .read(|s, _| {
                s.chat
                    .layout
                    .activity
                    .borrow()
                    .get(&("tool-step", 2))
                    .copied()
            })?
            .context("Missing answer disclosure")?;
        d.click(row.x.into(), row.y.into()).await?;
        ensure!(
            d.read(|s, _| s.chat.open_tool.contains(&2))?,
            "Expand answers"
        );
        d.shot("answers-dark")?;
        eprintln!("✓ Todo progress → multiple questions → custom answer → skip → inspect answers");
        Ok(())
    }

    async fn exercise_decline(d: &mut Driver<'_, Self>) -> Result<()> {
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "reject".into();
            s.chat
                .set("Check the source and draft some notes".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("long change", |s, _| {
            s.chat.approval.is_some() && !s.chat.animating()
        })
        .await?;
        d.frame().await?;
        d.shot("long-preview")?;
        let initial = d.read(|s, _| s.chat.layout.answer.get())?;
        d.change(|s, _, cx| {
            s.chat.preview_lines.scroll_to_end();
            cx.notify();
        })?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.chat.layout.answer.get())? == initial,
            "Scrolling the diff moved Allow edit"
        );
        ensure!(
            d.read(|s, _| s.chat.preview_lines.bounds_for_item(90).is_some())?,
            "Last line of proposed edit unreachable"
        );
        d.shot("long-preview-end")?;
        let deny = d.read(|s, _| s.chat.layout.decline.get())?;
        d.click(deny.x.into(), deny.y.into()).await?;
        d.until("decline", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| !s.root.join("draft-notes.tex").exists()
                && s.chat.error.is_empty()
                && s.chat
                    .current
                    .messages
                    .iter()
                    .any(|m| m.detail.contains("declined")))?,
            "Rejected change was applied or missing in chat"
        );
        d.shot("declined")?;
        eprintln!("✓ Failed read → long diff → deny without modifying disk");
        Ok(())
    }

    async fn exercise_latex_feedback(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let main = root.join("main.tex");
        d.change(|s, w, cx| {
            s.decide_review(None, true, w, cx);
            s.decide_review(None, true, w, cx);
            s.open_tab("main.tex".into(), w, cx);
        })?;
        ensure!(
            d.read(|s, _| s.chat.review.is_empty())?,
            "Resolve earlier changes"
        );
        let original =
            "\\documentclass{article}\n\\begin{document}\nStarting content\n\\end{document}\n";
        fs::write(&main, original)?;
        d.change(|s, w, cx| {
            s.refresh_project(w, cx);
            if s.build.job.is_none() {
                s.compile(false, w, cx);
            }
        })?;
        d.until("initial report", |s, _| s.build.job.is_none())
            .await?;
        let seq = d.read(|s, _| s.build.seq)?;
        let previous = fs::read(root.join("main.pdf"))?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "repair".into();
            s.chat
                .set("Revise the text and check the document".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        for attempt in 0..2 {
            d.until("proposed edit", |s, _| {
                s.chat.approval.is_some() && !s.chat.animating()
            })
            .await?;
            if attempt == 1 {
                ensure!(
                    d.read(|s, _| s
                        .build
                        .report
                        .as_ref()
                        .is_some_and(|r| r.pdf.is_none()
                            && r.issues.iter().any(|issue| issue.line == Some(3))))?,
                    "Missing error in workspace report"
                );
                ensure!(
                    fs::read(root.join("main.pdf"))? == previous,
                    "Failed build replaced the previous PDF"
                );
                let i = d
                    .read(|s, _| {
                        s.chat
                            .current
                            .messages
                            .iter()
                            .position(|m| m.text == "LaTeX check  main.tex")
                    })?
                    .context("Missing LaTeX check")?;
                let at = d
                    .read(|s, _| {
                        s.chat
                            .layout
                            .activity
                            .borrow()
                            .get(&("tool-step", i))
                            .copied()
                    })?
                    .context("Missing error disclosure")?;
                d.click(at.x.into(), at.y.into()).await?;
                ensure!(
                    d.read(|s, _| s.chat.open_tool.contains(&i))?,
                    "Should expand diagnostics"
                );
                d.shot("latex-error")?;
                let open = d
                    .read(|s, _| {
                        s.chat
                            .layout
                            .activity
                            .borrow()
                            .get(&("tool-open", i))
                            .copied()
                    })?
                    .context("Missing link to LaTeX source")?;
                d.click(open.x.into(), open.y.into()).await?;
                d.until("source of diagnostic", |s, cx| {
                    s.chat.mode == ChatMode::Minimal
                        && !s.chat.animating()
                        && s.active_editor()
                            .is_some_and(|e| e.read(cx).cursor_position().line == 2)
                })
                .await?;
                ensure!(
                    d.read(|s, _| s.chat.approval.is_some())?,
                    "Opening the error consumed approval"
                );
                ensure!(
                    d.read(|s, _| s
                        .active_tab()
                        .is_some_and(|t| !t.dirty && t.merge.is_some()))?,
                    "The first saved edit should still be visible for review"
                );
                d.shot("latex-source")?;
                let resume = d.read(|s, _| s.chat.layout.controls.get()[0].center())?;
                d.click(resume.x.into(), resume.y.into()).await?;
                d.until("resume review", |s, _| {
                    s.chat.mode == ChatMode::Maximum && !s.chat.animating()
                })
                .await?;
            }
            let approve = d.read(|s, _| s.chat.layout.answer.get())?;
            d.click(approve.x.into(), approve.y.into()).await?;
        }
        d.until("LaTeX repair", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.build.seq == seq + 2
                && s.build
                    .report
                    .as_ref()
                    .is_some_and(|r| r.pdf.as_deref() == Some("main.pdf")))?,
            "Expected exactly two automatic builds, ending in a successful repair"
        );
        ensure!(
            fs::read_to_string(main)?.contains("Fixed by Prism")
                && fs::read(root.join("main.pdf"))? != previous,
            "Expected the repaired PDF in the project root"
        );
        ensure!(
            d.read(
                |s, _| s.chat.review.for_file("main.tex").is_some_and(|edit| {
                    edit.before.as_deref() == Some(original)
                        && edit.after.contains("Fixed by Prism")
                })
            )?,
            "Both edits should be reversible as one change"
        );
        d.shot("latex-repaired")?;
        eprintln!("✓ Automatic LaTeX diagnostics → failed edit → repair → PDF readback");
        // Type and send immediately, before the editor's debounce would fire.
        d.change(|s, w, cx| {
            s.decide_review(None, true, w, cx);
            s.new_chat(w, cx);
            s.settings.model = "diagnose".into();
            let source = &s.active_tab().unwrap().syntax.text;
            let bad = source.replace("Fixed by Prism", r"\badprismcommand");
            s.replace(0..source.len(), bad, None, w, cx);
            s.chat.set("Does this build?".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("current editor diagnostics", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.build.seq == seq + 3
                && s.build.scheduled.is_none()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.role == Role::Assistant && m.text.contains("line 3")))?,
            "The new turn did not pick up the editor's pending LaTeX check"
        );
        eprintln!("✓ Immediate chat after typing → current diagnostics without another build");
        d.change(|s, w, cx| {
            let source = &s.active_tab().unwrap().syntax.text;
            let corrected = source.replace(r"\badprismcommand", "Fixed by Prism");
            s.replace(0..source.len(), corrected, None, w, cx);
        })?;
        d.until("automatic editor preview", |s, _| {
            s.build.seq > seq + 3 && s.build.job.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.seq == seq + 4
                && s.build.scheduled.is_none()
                && s.build.report.as_ref().is_some_and(|r| r.pdf.is_some())
                && !s.chat.busy())?,
            "The editor should automatically refresh its PDF outside chat"
        );
        Ok(())
    }

    pub(in crate::workspace) fn check_chat_border(d: &mut Driver<'_, Self>) -> Result<()> {
        let (mode, frame, input) = d.read(|s, _| {
            let layout = &s.chat.layout;
            (s.chat.mode, layout.frame.get(), layout.input.get())
        })?;
        let theme = d.read(|s, _| s.settings.theme.clone())?;
        let (scale, palette, image) = d.cx.update(|w, _| {
            (
                w.scale_factor(),
                Palette::for_theme(&theme, w),
                w.render_to_image(),
            )
        })?;
        let image = image?;
        let device = |p: Pixels| (f32::from(p) * scale).round() as u32;
        let left = device(frame.left());
        let right = device(frame.right()) - 1;
        let bottom = device(frame.bottom()) - 1;
        let top = device(frame.top());
        let y = device(input.top());
        let mid = device(input.center().x);
        let straight = device(px(CHAT_COMPOSER_RADIUS + 2.));
        let side = y + straight;
        let inside = image.get_pixel(mid, y + 3);
        let stroke = image.get_pixel(mid, bottom);
        let outside = image.get_pixel(left - 3, side);
        ensure!(
            stroke != inside
                && stroke != outside
                && (palette.composer == palette.code || inside != outside),
            "The chat border must separate the composer from the editor"
        );
        // Sample straight edges away from glyphs, controls and rounded corners.
        for (u, v) in [
            (mid, top),
            (left, side),
            (right, side),
            (left, top + straight),
        ] {
            ensure!(
                image.get_pixel(u, v) == stroke,
                "Inconsistent {mode:?} chat border at {u},{v}"
            );
        }
        // A one-device-pixel GPU stroke can antialias its inner edge. Check
        // that no second solid stroke appears and the next pixel is pure fill.
        let inner_edge = |x, y, dx: i32, dy: i32| {
            let at = |n| image.get_pixel((x as i32 + dx * n) as u32, (y as i32 + dy * n) as u32);
            at(2) == at(3)
                && (0..3).all(|c| {
                    let fill = at(3)[c];
                    at(1)[c].abs_diff(fill) <= at(0)[c].abs_diff(fill) / 5 + 1
                })
        };
        ensure!(
            inner_edge(left, side, 1, 0)
                && inner_edge(right, side, -1, 0)
                && inner_edge(mid, bottom, 0, -1)
                && inner_edge(mid, top, 0, 1),
            "Chat border should be one physical pixel wide"
        );
        if mode != ChatMode::Minimal {
            let above = image.get_pixel(mid, y - 1);
            ensure!(
                (above != inside) == (palette.conversation != palette.composer)
                    && above == image.get_pixel(mid, y - 3)
                    && image.get_pixel(mid, y) == inside,
                "The chat boundary must follow the two theme fills without a divider"
            );
        }
        Ok(())
    }

    async fn check_dock(
        d: &mut Driver<'_, Self>,
        mode: ChatMode,
        baseline: [Bounds<Pixels>; 3],
    ) -> Result<()> {
        let tolerance = d.cx.update(|w, _| hairline(w))?;
        for _ in 0..30 {
            d.frame().await?;
            let (animating, controls, frame, area, input) = d.read(|s, _| {
                let layout = &s.chat.layout;
                (
                    s.chat.animating(),
                    layout.controls.get(),
                    layout.frame.get(),
                    layout.available.get(),
                    layout.input.get(),
                )
            })?;
            for (i, (a, b)) in baseline.iter().zip(controls).enumerate() {
                let expands = mode == ChatMode::Maximum && area.size.width > px(MAX_CHAT_WIDTH);
                ensure!(
                    a.size.width > px(0.)
                        && (expands || {
                            (a.left() - b.left()).abs() <= tolerance
                                && (a.right() - b.right()).abs() <= tolerance
                        })
                        && (a.top() - b.top()).abs() <= tolerance
                        && (a.bottom() - b.bottom()).abs() <= tolerance,
                    "{mode:?} moved control {i} from {a:?} to {b:?}"
                );
            }
            let expected_width = if mode == ChatMode::Maximum {
                area.size.width
            } else {
                area.size.width.min(px(MAX_CHAT_WIDTH))
            };
            let expected_left = area.center().x - expected_width / 2.;
            ensure!(
                (frame.left() - expected_left).abs() <= tolerance
                    && (frame.size.width - expected_width).abs() <= tolerance
                    && frame.bottom() == area.bottom()
                    && input.bottom() == area.bottom(),
                "Misaligned or over-wide {mode:?} composer {frame:?} in {area:?}"
            );
            if !animating {
                let actual = d.read(|s, _| s.chat.mode)?;
                ensure!(actual == mode, "Expected {mode:?}, got {actual:?}");
                let expected = match mode {
                    ChatMode::Minimal => input.size.height,
                    ChatMode::Regular => (area.size.height * 0.45)
                        .max(input.size.height + px(96.))
                        .min(area.size.height),
                    ChatMode::Maximum => area.size.height,
                };
                ensure!(
                    (frame.size.height - expected).abs() <= tolerance,
                    "{mode:?} height {:?}, expected {expected:?}",
                    frame.size.height
                );
                return Ok(());
            }
        }
        anyhow::bail!("Chat animation never settled")
    }

    pub(in crate::workspace) async fn exercise_composer(d: &mut Driver<'_, Self>) -> Result<()> {
        d.frame().await?;
        let baseline = d.read(|s, _| s.chat.layout.controls.get())?;
        Self::check_dock(d, ChatMode::Maximum, baseline).await?;
        Self::check_chat_border(d)?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, baseline).await?;
        Self::check_chat_border(d)?;
        d.shot("composer-regular")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;

        Self::check_chat_border(d)?;

        // A wrapped line and a pin must affect only the input's intrinsic height.
        let draft = "Please check the next paragraph and the references. ".repeat(4);
        d.change(|s, w, cx| {
            s.pin_text("main.tex".into(), "draft".into(), cx);
            s.chat.set(draft.clone(), w, cx);
        })?;
        d.frame().await?;
        d.frame().await?;
        let multiline = d.read(|s, _| s.chat.layout.controls.get())?;
        ensure!(
            multiline[0].size.height > baseline[0].size.height && multiline[2] == baseline[2],
            "Composer must grow up from the footer"
        );
        let at = multiline[0].center();
        d.click(at.x.into(), at.y.into()).await?;
        Self::check_dock(d, ChatMode::Regular, multiline).await?;
        d.change(|s, _, cx| {
            s.chat
                .input
                .update(cx, |input, cx| input.set_selected_range(2..8, cx));
            s.chat.scroll.set_offset(point(px(0.), px(-48.)));
            cx.notify();
        })?;
        let frame = d.read(|s, _| s.chat.layout.frame.get())?;
        d.click(f32::from(frame.right()) - 22., f32::from(frame.top()) + 20.)
            .await?;
        Self::check_dock(d, ChatMode::Maximum, multiline).await?;
        d.shot("composer-multiline")?;
        let reduced = d.change(|_, _, cx| {
            let reduced = cx.reduce_motion();
            cx.set_reduce_motion(true);
            reduced
        })?;
        d.key("escape").await?;
        ensure!(!d.read(|s, _| s.chat.animating())?, "Reduce Motion");
        Self::check_dock(d, ChatMode::Regular, multiline).await?;
        ensure!(
            d.read(|s, _| (s.chat.scroll.offset().y + px(48.)).abs() <= px(1.))?,
            "Reading position moved after expanding and shrinking history"
        );
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, multiline).await?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == draft
                && s.chat.pins.len() == 1
                && s.chat.input.read(cx).selected_range() == (2..8))?,
            "Lost composer state"
        );
        // Exercise the minimum editor width at a fractional display scale.
        let ratio = d.change(|s, w, cx| {
            let ratio = s.settings.editor;
            s.settings.editor = 0.1;
            #[cfg(prism_native_gpui)]
            w.set_content_zoom(1.1, cx);
            cx.notify();
            ratio
        })?;
        for _ in 0..3 {
            d.frame().await?;
        }
        let compact = d.read(|s, _| s.chat.layout.controls.get())?;
        ensure!(
            d.read(|s, _| s.editor_width <= 247.
                && compact[2].right() < s.chat.layout.input.get().right())?,
            "Send button clipped at minimum width"
        );
        Self::check_dock(d, ChatMode::Minimal, compact).await?;
        d.change(|s, w, cx| s.expand_chat(w, cx))?;
        Self::check_dock(d, ChatMode::Maximum, compact).await?;
        d.shot("composer-narrow")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, compact).await?;
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            #[cfg(prism_native_gpui)]
            w.set_content_zoom(s.settings.app_zoom, cx);
            cx.set_reduce_motion(reduced);
            s.chat.pins.clear();
            s.chat.set(String::new(), w, cx);
            cx.notify();
        })?;
        for _ in 0..3 {
            d.frame().await?;
        }
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;

        // Simulate a wide full-screen editor and verify the chat stays centered.
        let original_viewport = d.cx.update(|w, _| w.viewport_size())?;
        d.cx.update(|w, _| w.resize(size(px(2200.), original_viewport.height)))?;
        for _ in 0..4 {
            d.frame().await?;
        }
        let wide_baseline = d.read(|s, _| s.chat.layout.controls.get())?;
        let wide_area = d.read(|s, _| s.chat.layout.available.get())?;
        ensure!(
            wide_area.size.width > px(MAX_CHAT_WIDTH),
            "Wide-window test did not exceed the chat width limit"
        );
        Self::check_dock(d, ChatMode::Minimal, wide_baseline).await?;
        d.change(|s, w, cx| s.expand_chat(w, cx))?;
        Self::check_dock(d, ChatMode::Maximum, wide_baseline).await?;
        d.shot("composer-wide-maximum")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, wide_baseline).await?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, wide_baseline).await?;
        d.cx.update(|w, _| w.resize(original_viewport))?;
        for _ in 0..3 {
            d.frame().await?;
        }
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;
        eprintln!("✓ Composer width by mode, multiline draft, attachment and Reduce Motion");
        Ok(())
    }
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_document_tools(
        d: &mut Driver<'_, Self>,
        root: &std::path::Path,
    ) -> Result<()> {
        let source = include_bytes!("../../../tests/documents/text.docx");
        fs::write(root.join("reference.docx"), source)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.open_tab("reference.docx".into(), w, cx);
        })?;
        d.until("Office preview", |s, _| {
            s.active_tab()
                .is_some_and(|t| t.document.as_ref().is_some_and(|cell| cell.get().is_some()))
        })
        .await?;
        ensure!(
            d.read(|s, _| s.active_tab().is_some_and(|t| t.editor.is_none()
                && t.kind == Kind::Document
                && !t.dirty
                && t.document
                    .as_ref()
                    .and_then(|cell| cell.get())
                    .is_some_and(|m| !m.is_empty() && !m.contains("Preview unavailable"))))?,
            "Read-only Office preview"
        );
        d.shot("document")?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "documents".into();
            s.chat.set("@reference.docx".into(), w, cx);
            s.chat.suggest = true;
            s.select_completion(0, w, cx);
        })?;
        d.until("document mention", |s, _| s.chat.pending_pins == 0)
            .await?;
        ensure!(
            d.read(|s, _| s.chat.pins.len() == 1
                && s.chat.pins[0].label == "$reference.docx"
                && !s.chat.pins[0].text.is_empty())?,
            "Office mention not attached"
        );
        d.change(|s, w, cx| {
            s.chat
                .set("Compare this document with the current PDF".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("project PDF readback", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.current.messages.iter().any(
                    |m| m.text.starts_with("Read  main.pdf") && m.detail.contains("Page 1 of ")
                ))?,
            "Failed to read the project PDF"
        );
        ensure!(
            fs::read(root.join("reference.docx"))? == source,
            "Original Office document changed"
        );
        d.change(|s, w, cx| {
            s.settings.model = "fixture".into();
            s.new_chat(w, cx);
            s.collapse_chat(w, cx);
            s.open_tab("main.tex".into(), w, cx);
        })?;
        eprintln!("✓ Office tab → @ mention → project PDF readback");
        Ok(())
    }
}
