//! Compiler preferences belong to the window that opened Settings. Download
//! consent is a separate action tied to that project's most recent failure.
use super::*;
use gpui_component::Disableable as _;

impl SettingsWindow {
    pub(super) fn main_choices(&self, cx: &App) -> Vec<(String, String)> {
        let mut items = vec![(String::new(), tr!("zotero.auto").to_string())];
        if let Some(view) = self.project.as_ref().and_then(|p| p.view.upgrade()) {
            items.extend(
                view.read(cx)
                    .files
                    .iter()
                    .filter(|f| f.kind == Kind::Tex)
                    .map(|f| (f.rel.clone(), f.rel.clone())),
            );
        }
        items
    }

    fn with_project(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
    ) {
        let Some(target) = &self.project else {
            return;
        };
        let updated = target.window.update(cx, |_, w, cx| {
            target.view.update(cx, |s, cx| change(s, w, cx))
        });
        if !matches!(updated, Ok(Ok(()))) {
            self.project = None;
        }
        cx.notify();
    }

    pub(super) fn update_compiler(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut compiler::Options),
    ) {
        self.with_project(cx, |s, w, cx| {
            let mut options = s.compiler_options.clone();
            edit(&mut options);
            if options == s.compiler_options {
                return;
            }
            if let Err(e) = options.save(&s.store, &s.root) {
                s.error(e, cx);
                return;
            }
            let main_changed = options.main != s.compiler_options.main;
            let rebuild = main_changed || options.engine != s.compiler_options.engine;
            let cancel_fetch = options.strict_offline && s.build.fetching;
            s.compiler_options = options;
            if rebuild {
                s.invalidate_submission(cx);
            }
            if rebuild || cancel_fetch {
                s.build.scheduled = None;
                if s.build.job.is_some() {
                    s.interrupt_build(cx);
                }
                s.build.report = None;
                s.build.logs.clear();
                s.build.recovery = Default::default();
                s.build.error = None;
                if main_changed {
                    s.preview.clear(w, cx);
                    s.preview.file.clear();
                    s.preview.map = Default::default();
                    s.update_outline(cx);
                    s.schedule_check(cx);
                    s.refresh_project_tools(cx);
                }
                // A settings edit must never implicitly save an unsaved buffer
                // when automatic compilation is disabled.
                if s.build.draft || s.settings.realtime || !s.tabs.iter().any(|t| t.dirty) {
                    s.compile(false, w, cx);
                }
            }
            cx.notify();
        });
    }

    pub(super) fn compiler_setting(
        &self,
        field: Field,
        name: &'static str,
        note: SharedString,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(view) = self.project.as_ref().and_then(|p| p.view.upgrade()) else {
            return option_row(name, tr!("settings.open_project"), p);
        };
        let workspace = view.read(cx);
        let options = &workspace.compiler_options;
        match field {
            Field::Engine => {
                let note = if workspace.build.recovery == compiler::Recovery::UnicodeEngine {
                    tr!("compiler.unicode").into()
                } else {
                    note
                };
                option_row(name, note, p).child(menu_choice(
                    "compiler",
                    options.engine.label(),
                    p,
                    cx,
                ))
            }
            Field::MainDocument => {
                let main = options
                    .main
                    .clone()
                    .unwrap_or_else(|| tr!("zotero.auto").to_string());
                option_row(name, note, p)
                    .child(menu_choice("main-tex", main.clone(), p, cx).tooltip(main))
            }
            Field::StrictOffline => option_row(name, note, p).child(
                Switch::new("strict-offline")
                    .checked(options.strict_offline)
                    .accessibility_label(name)
                    .on_change(cx.listener(|s, checked, _, cx| {
                        s.update_compiler(cx, |options| options.strict_offline = *checked);
                    })),
            ),
            Field::Packages => {
                let build = &workspace.build;
                let seq = build.seq;
                let mut body = col()
                    .w_full()
                    .flex_shrink_0()
                    .child(option_row(name, note, p));
                if let compiler::Recovery::Packages { names, .. } = &build.recovery {
                    let missing = format!("{} · {}", build.root, names.join(", "));
                    body = body.child(
                        row()
                            .gap(px(8.))
                            .w_full()
                            .pb(px(10.))
                            .child(
                                label(missing, 13., 19.)
                                    .flex_1()
                                    .whitespace_normal()
                                    .text_color(p.danger),
                            )
                            .child(
                                action("download-packages", tr!("compiler.download"), p)
                                    .disabled(options.strict_offline || build.job.is_some())
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.with_project(cx, |s, w, cx| {
                                            s.download_packages(seq, w, cx)
                                        });
                                    })),
                            ),
                    );
                }
                body
            }
            _ => unreachable!(),
        }
    }
}
