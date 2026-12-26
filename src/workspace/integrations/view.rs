use super::*;
use gpui_component::button::{Button, ButtonVariants as _};

fn block_message(block: guided::Block) -> &'static str {
    match block {
        guided::Block::Staged => tr!("hub.staged"),
        guided::Block::Existing => tr!("hub.existing"),
        guided::Block::LocalEdits => tr!("hub.local_edits"),
    }
}

fn text_line(text: impl Into<SharedString>, p: Palette) -> Div {
    label(text, 13., 19.)
        .whitespace_normal()
        .text_color(p.secondary)
        .flex_shrink_0()
}
fn primary(id: &'static str, text: &'static str, p: Palette) -> Button {
    button(id)
        .primary()
        .h(px(34.))
        .px(px(16.))
        .bg(p.btn)
        .text_color(p.btn_text)
        .child(label(text, 13., 18.).text_color(p.btn_text))
}
fn divider(p: Palette) -> Div {
    div().h(px(1.)).w_full().bg(p.border).flex_shrink_0()
}

impl Workspace {
    pub(in crate::workspace) fn github_modal(
        &self,
        h: &Hub,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = match h.screen {
            Screen::Send if h.creating() => tr!("hub.create"),
            Screen::Send => tr!("hub.send"),
            Screen::Receive => tr!("hub.receive"),
            Screen::Differences => tr!("hub.differences"),
            _ => tr!("hub.title"),
        };
        let mut body = col()
            .id("hub-body")
            .track_scroll(&h.scroll)
            .w_full()
            .overflow_y_scroll()
            .px(px(24.))
            .py(px(20.))
            .gap(px(13.));
        let mut footer = row()
            .w_full()
            .h(px(62.))
            .px(px(20.))
            .flex_shrink_0()
            .gap(px(8.));
        let close = button("close-hub")
            .child(tr!("common.close"))
            .h(px(32.))
            .px(px(14.))
            .border_1()
            .border_color(p.border_heavy)
            .on_click(cx.listener(|s, _, w, cx| s.close_hub(w, cx)));
        let check = button("check-hub")
            .child(icon("refresh-cw", 14.))
            .child(tr!("hub.check"))
            .text_size(px(13.))
            .on_click(cx.listener(|s, _, w, cx| s.refresh_hub(w, cx)));
        let advanced = button("hub-advanced")
            .child(tr!("command.git"))
            .h(px(32.))
            .px(px(12.))
            .bg(p.hover)
            .on_click(cx.listener(|s, _, w, cx| {
                s.close_hub(w, cx);
                s.side = Side::Files;
                s.open_advanced(w, cx)
            }));
        if let Some(busy) = h.busy {
            body = body.child(center().h(px(100.)).child(title(busy)));
            footer = footer.child(text_line(tr!("hub.busy"), p));
        } else if h.screen == Screen::Connect {
            body = body.child(
                center()
                    .w_full()
                    .flex_col()
                    .gap(px(14.))
                    .py(px(12.))
                    .child(icon("github", 36.))
                    .child(title(tr!("hub.connect")).text_size(px(18.)))
                    .child(
                        text_line(tr!("hub.connect_note"), p)
                            .max_w(px(324.))
                            .text_center(),
                    )
                    .child(
                        primary("connect-github-sync", tr!("import.github"), p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_github_settings(w, cx))),
                    ),
            );
            footer = footer.child(spacer()).child(close);
        } else if h.screen == Screen::Checking {
            body = body.child(
                center()
                    .py(px(32.))
                    .child(text_line(tr!("hub.checking"), p)),
            );
            footer = footer.child(spacer()).child(close);
        } else if h.screen == Screen::Failed {
            body = body
                .child(title(tr!("hub.error")))
                .child(text_line(tr!("hub.error_note"), p));
            footer = footer
                .child(check)
                .child(spacer())
                .child(advanced)
                .child(close);
        } else if let Some(review) = &h.review {
            if h.screen == Screen::Create {
                let mut owners = row().w_full().flex_wrap().gap(px(6.)).flex_shrink_0();
                for (i, name) in h.owners.iter().enumerate() {
                    let owner = name.clone();
                    owners = owners.child(
                        button(("hub-owner", i))
                            .h(px(30.))
                            .px(px(12.))
                            .bg(p.hover)
                            .when(h.owner == *name, |b| {
                                b.bg(p.focus.opacity(0.2)).child(icon("check", 14.))
                            })
                            .child(name.clone())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(h) = &mut s.hub {
                                    h.owner = owner.clone();
                                    cx.notify();
                                }
                            })),
                    );
                }
                body = body
                    .child(title(tr!("hub.create_repo")).text_size(px(16.)))
                    .child(
                        col()
                            .gap(px(6.))
                            .flex_shrink_0()
                            .child(text_line(tr!("publish.owner"), p))
                            .child(owners),
                    )
                    .child(
                        col()
                            .gap(px(6.))
                            .flex_shrink_0()
                            .child(text_line(tr!("input.repository"), p))
                            .child(field(&h.name, p)),
                    );
                for (private, caption, help) in [
                    (true, tr!("common.private"), tr!("hub.private")),
                    (false, tr!("common.public"), tr!("hub.public")),
                ] {
                    body = body.child(
                        row()
                            .id(("visibility", private as usize))
                            .cursor_pointer()
                            .flex_shrink_0()
                            .items_start()
                            .gap(px(10.))
                            .child(div().pt(px(3.)).child(icon(
                                if h.private == private {
                                    "circle-dot"
                                } else {
                                    "circle"
                                },
                                16.,
                            )))
                            .child(
                                col()
                                    .flex_1()
                                    .child(title(caption))
                                    .child(text_line(help, p)),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(h) = &mut s.hub {
                                    h.private = private;
                                    cx.notify();
                                }
                            })),
                    );
                }
                if let Some(block) = review.blocked {
                    body = body.child(text_line(block_message(block), p));
                    footer = footer.child(advanced).child(spacer()).child(close);
                } else if !review.pending() {
                    body = body.child(text_line(tr!("hub.no_files"), p));
                    footer = footer.child(check).child(spacer()).child(close);
                } else {
                    footer = footer.child(spacer()).child(close).child(
                        primary("hub-review-create", tr!("hub.review_create"), p)
                            .on_click(cx.listener(|s, _, _, cx| s.hub_page(Screen::Send, cx))),
                    );
                }
            } else {
                let dest = review
                    .destination
                    .clone()
                    .unwrap_or_else(|| format!("{}/{}", h.owner, value(&h.name, cx).trim()));
                let private = review.private.unwrap_or(h.private);
                let caption = format!(
                    "{}  ·  {}",
                    if private {
                        tr!("common.private")
                    } else {
                        tr!("common.public")
                    },
                    review.branch()
                );
                body = body
                    .child(
                        center()
                            .w_full()
                            .flex_col()
                            .flex_shrink_0()
                            .gap(px(4.))
                            .child(
                                row()
                                    .gap(px(7.))
                                    .child(icon(if private { "lock" } else { "globe" }, 16.))
                                    .child(title(dest.clone()).truncate())
                                    .when(review.destination.is_some(), |r| {
                                        r.child(
                                            icon_btn("github-external", "external-link", p)
                                                .size(px(22.))
                                                .tooltip(tr!("hub.open"))
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    cx.open_url(&format!(
                                                        "https://github.com/{dest}"
                                                    ))
                                                })),
                                        )
                                    }),
                            )
                            .child(text_line(caption, p)),
                    )
                    .child(divider(p));
                let blocked = review.diverged() || review.blocked.is_some();
                match h.screen {
                    Screen::Overview => {
                        if blocked {
                            body = body
                                .child(title(tr!("hub.review")))
                                .child(text_line(
                                    if review.diverged() {
                                        tr!("hub.conflict")
                                    } else {
                                        review.blocked.map(block_message).unwrap_or_default()
                                    },
                                    p,
                                ))
                                .child(
                                    center()
                                        .gap(px(8.))
                                        .when(review.pending() || review.incoming.count > 0, |r| {
                                            r.child(
                                                primary(
                                                    "hub-review-differences",
                                                    tr!("hub.differences"),
                                                    p,
                                                )
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.hub_page(Screen::Differences, cx)
                                                })),
                                            )
                                        })
                                        .child(advanced),
                                );
                        } else if !review.pending() && review.incoming.count == 0 {
                            body = body.child(
                                center()
                                    .py(px(18.))
                                    .gap(px(8.))
                                    .child(icon("circle-check", 18.).text_color(p.focus))
                                    .child(title(tr!("hub.current"))),
                            );
                        } else {
                            body = body.child(title(tr!("hub.incoming")));
                            if review.incoming.count > 0 {
                                body = body.child(summary(&review.incoming, p)).child(
                                    center().child(
                                        primary("hub-review-receive", tr!("hub.receive"), p)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.hub_page(Screen::Receive, cx)
                                            })),
                                    ),
                                );
                            } else {
                                body = body.child(text_line(tr!("hub.none"), p));
                            }
                            body = body.child(divider(p)).child(title(tr!("hub.outgoing")));
                            if review.pending() {
                                if review.outgoing.count > 0 {
                                    body = body.child(summary(&review.outgoing, p));
                                }
                                if !review.files.is_empty() {
                                    body = body.child(text_line(
                                        crate::i18n::count(
                                            "noun.files_changed",
                                            review.files.len(),
                                        ),
                                        p,
                                    ));
                                }
                                body = body.child(center().child(
                                    primary("hub-review-send", tr!("hub.review_send"), p).on_click(
                                        cx.listener(|s, _, _, cx| s.hub_page(Screen::Send, cx)),
                                    ),
                                ));
                            } else {
                                body = body.child(text_line(tr!("hub.clean"), p));
                            }
                        }
                        if review.skipped > 0 {
                            body = body.child(text_line(
                                crate::i18n::count("noun.excluded", review.skipped),
                                p,
                            ));
                        }
                        footer = footer
                            .child(check)
                            .child(spacer())
                            .child(
                                label(
                                    tr!(
                                        "hub.checked",
                                        time = h
                                            .checked
                                            .map(|date| crate::i18n::time(date, false))
                                            .unwrap_or_default()
                                    ),
                                    12.,
                                    18.,
                                )
                                .text_color(p.secondary),
                            )
                            .child(close);
                    }
                    Screen::Send | Screen::Receive | Screen::Differences => {
                        body = body.child(self.hub_changes(h, review, p, cx));
                        let back = if h.creating() {
                            Screen::Create
                        } else {
                            Screen::Overview
                        };
                        footer = footer
                            .child(
                                button("hub-back")
                                    .h(px(32.))
                                    .child(tr!("common.back"))
                                    .on_click(cx.listener(move |s, _, _, cx| s.hub_page(back, cx))),
                            )
                            .child(spacer());
                        if h.screen == Screen::Differences {
                            footer = footer.child(advanced).child(close);
                        } else {
                            let sending = h.screen == Screen::Send;
                            if sending {
                                if !private {
                                    body = body.child(
                                        title(tr!("hub.visible"))
                                            .text_color(rgb(if p.dark {
                                                0xfca5a5
                                            } else {
                                                0xb4232b
                                            }))
                                            .whitespace_normal(),
                                    );
                                }
                                if !h.selected.is_empty() {
                                    body = body.child(
                                        div().flex_shrink_0().child(field(&h.description, p)),
                                    );
                                    if review.identity.is_none() {
                                        body = body.child(text_line(tr!("hub.identity"), p)).child(
                                            row()
                                                .gap(px(8.))
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .w(px(142.))
                                                        .flex_shrink_0()
                                                        .child(field(&h.author, p)),
                                                )
                                                .child(spacer().child(field(&h.email, p))),
                                        );
                                    } else if let Some((name, email)) = &review.identity {
                                        body = body.child(text_line(
                                            tr!("hub.author", name = name, email = email),
                                            p,
                                        ));
                                    }
                                }
                                if h.creating() {
                                    body = body.child(text_line(tr!("hub.initialize"), p));
                                }
                            }
                            let action = if !sending {
                                tr!("hub.update")
                            } else if h.creating() {
                                if private {
                                    tr!("hub.confirm_create")
                                } else {
                                    tr!("hub.confirm_public")
                                }
                            } else {
                                tr!("hub.confirm")
                            };
                            footer = footer.child(
                                primary("hub-confirm", action, p)
                                    .disabled(
                                        blocked
                                            || (sending
                                                && review.outgoing.count == 0
                                                && h.selected.is_empty()),
                                    )
                                    .on_click(cx.listener(|s, _, w, cx| s.confirm_hub(w, cx))),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        overlay().child(
            col()
                .w(px(520.))
                .max_w(relative(0.95))
                .max_h(px((crate::menus::content_height(w) - 48.).max(300.)))
                .rounded(px(16.))
                .bg(p.card)
                .shadow(panel_shadows().to_vec())
                .overflow_hidden()
                .child(
                    row()
                        .h(px(54.))
                        .flex_shrink_0()
                        .px(px(20.))
                        .gap(px(9.))
                        .child(icon("github", 19.))
                        .child(title(name).text_size(px(16.)).flex_1())
                        .child(
                            icon_btn("hub-x", "x", p)
                                .tooltip(tr!("common.close"))
                                .disabled(h.busy.is_some())
                                .on_click(cx.listener(|s, _, w, cx| s.close_hub(w, cx))),
                        ),
                )
                .child(divider(p))
                .child(body)
                .when(!h.error.is_empty(), |modal| {
                    modal.child(
                        div()
                            .id("sync-error")
                            .px(px(24.))
                            .pb(px(12.))
                            .flex_shrink_0()
                            .tooltip(tip(h.error.clone()))
                            .child(
                                text_line(h.error.clone(), p)
                                    .line_clamp(3)
                                    .text_color(rgb(if p.dark { 0xfca5a5 } else { 0xb4232b })),
                            ),
                    )
                })
                .child(divider(p))
                .child(footer),
        )
    }

    fn hub_changes(&self, h: &Hub, review: &Review, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = col().w_full().flex_shrink_0().gap(px(5.));
        let send = h.screen == Screen::Send;
        let mut key = 0;
        let outgoing = if h.screen == Screen::Differences {
            tr!("hub.local_history")
        } else {
            tr!("hub.history")
        };
        for (name, group) in [
            (tr!("hub.incoming"), &review.incoming),
            (outgoing, &review.outgoing),
        ] {
            if group.count == 0 {
                continue;
            }
            list = list.child(title(name)).child(summary(group, p));
            for file in &group.files {
                list = list.child(self.hub_file(
                    h,
                    key,
                    &file.path,
                    file.kind,
                    Inspect::Committed(file.clone()),
                    false,
                    p,
                    cx,
                ));
                key += 1;
            }
            if group.total_files > group.files.len() || group.count > group.commits.len() {
                list = list.child(text_line(tr!("hub.limited"), p));
            }
        }
        if h.screen != Screen::Receive && !review.files.is_empty() {
            list = list.child(title(if send {
                tr!("hub.choose")
            } else {
                tr!("hub.changed")
            }));
            for file in &review.files {
                list = list.child(self.hub_file(
                    h,
                    key,
                    &file.path,
                    file.kind,
                    Inspect::Local(file.clone()),
                    send,
                    p,
                    cx,
                ));
                key += 1;
            }
        }
        if send && review.skipped > 0 {
            list = list.child(text_line(
                crate::i18n::count("noun.excluded", review.skipped),
                p,
            ));
        }
        list
    }

    #[allow(clippy::too_many_arguments)]
    fn hub_file(
        &self,
        h: &Hub,
        key: usize,
        path: &str,
        kind: &str,
        item: Inspect,
        select: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = path.to_owned();
        let mut line = row().w_full().gap(px(8.)).h(px(32.)).flex_shrink_0();
        if select {
            line = line.child(
                Checkbox::new(("hub-selected", key))
                    .accessibility_label(tr!("hub.send_path", path = path))
                    .checked(h.selected.contains(path))
                    .on_change(cx.listener(move |s, on: &bool, _, cx| {
                        if let Some(h) = &mut s.hub {
                            if *on {
                                h.selected.insert(name.clone());
                            } else {
                                h.selected.remove(&name);
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        line = line.child(
            row()
                .id(("hub-file", key))
                .flex_1()
                .h_full()
                .cursor_pointer()
                .rounded(px(6.))
                .px(px(6.))
                .hover(move |r| r.bg(p.hover))
                .child(
                    label(path.to_owned(), 13., 18.)
                        .flex_1()
                        .truncate()
                        .text_ellipsis_middle(),
                )
                .child(
                    label(collaboration::file_status(kind).to_owned(), 12., 18.)
                        .text_color(p.secondary),
                )
                .child(
                    icon(
                        if h.preview.as_ref().is_some_and(|(i, ..)| *i == key) {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        14.,
                    )
                    .text_color(p.muted),
                )
                .on_click(cx.listener(move |s, _, _, cx| s.hub_preview(key, item.clone(), cx))),
        );
        let mut body = col().w_full().flex_shrink_0().child(line);
        if let Some((_, preview, scroll)) = h.preview.as_ref().filter(|(i, ..)| *i == key) {
            body = body.child(assistant::diff_view(
                preview.clone(),
                scroll.clone(),
                key,
                px(170.),
                p,
            ));
        }
        body
    }
}

fn summary(summary: &sync::Summary, p: Palette) -> Div {
    let mut list = col().w_full().flex_shrink_0().gap(px(4.));
    for commit in &summary.commits {
        list = list.child(
            label(
                commit
                    .split_once("  ")
                    .map(|(_, s)| s)
                    .unwrap_or(commit)
                    .to_owned(),
                13.,
                18.,
            )
            .text_color(p.secondary)
            .truncate(),
        );
    }
    list.child(text_line(
        format!(
            "{} · {}",
            crate::i18n::count("noun.versions", summary.count),
            crate::i18n::count("noun.files", summary.total_files)
        ),
        p,
    ))
}
