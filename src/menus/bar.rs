//! GPUI stores the application menus on Windows and Linux. Render them in the
//! window and resolve each action against the control that opened the menu.
use crate::ui::{Palette, drag_area, row};
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme as _,
    menu::{PopupMenu, PopupMenuItem},
};

const CONTEXT: &str = "PrismMenu";
const HEIGHT: f32 = 30.;

pub(super) fn visible() -> bool {
    #[cfg(feature = "visual-tests")]
    if std::env::var_os("PRISM_TEST_MENU_BAR").is_some() {
        return true;
    }
    !cfg!(target_os = "macos")
}

pub fn height() -> f32 {
    if visible() { HEIGHT } else { 0. }
}

pub fn is_focused(event: &KeystrokeEvent) -> bool {
    event.context_stack.iter().any(|c| c.contains(CONTEXT))
}

actions!(prism, [FocusMenu, PreviousMenu, NextMenu]);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("f10", FocusMenu, None),
        KeyBinding::new("left", PreviousMenu, Some(CONTEXT)),
        KeyBinding::new("right", NextMenu, Some(CONTEXT)),
    ]);
}

pub(super) fn attach(root: Div, p: Palette, w: &mut Window, cx: &mut App) -> Div {
    let bar = w.use_keyed_state("prism-menu", cx, |w, cx| {
        cx.observe_window_activation(w, |bar: &mut Bar, w, cx| {
            if !w.is_window_active() && bar.open.is_some() {
                bar.close(w, cx);
            }
        })
        .detach();
        cx.observe_global_in::<crate::i18n::Language>(w, |bar: &mut Bar, w, cx| {
            bar.close(w, cx);
            bar.menus = cx.get_menus().unwrap_or_default();
        })
        .detach();
        Bar {
            menus: cx.get_menus().unwrap_or_default(),
            open: None,
        }
    });
    root.on_action(w.listener_for(&bar, |bar, _: &FocusMenu, w, cx| {
        if bar.open.is_some() {
            bar.close(w, cx);
        } else {
            bar.show(0, w, cx);
        }
    }))
    .child(
        row()
            .h(px(HEIGHT))
            .flex_shrink_0()
            .w_full()
            .bg(p.side)
            .border_b_1()
            .border_color(p.border)
            .child(bar)
            .child(drag_area().h_full().flex_1()),
    )
}

struct OpenMenu {
    index: usize,
    target: Option<FocusHandle>,
    popup: Entity<PopupMenu>,
    _dismiss: Subscription,
    _blur: Subscription,
}

struct Bar {
    menus: Vec<OwnedMenu>,
    open: Option<OpenMenu>,
}

impl Bar {
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.open.take().and_then(|m| m.target) {
            target.focus(w, cx);
        }
        cx.notify();
    }

    fn toggle(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|m| m.index == index) {
            self.close(w, cx);
        } else {
            self.show(index, w, cx);
        }
    }

    fn step(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.open {
            let index = (menu.index as isize + step).rem_euclid(self.menus.len() as isize);
            self.show(index as usize, w, cx);
        }
    }

    fn show(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menus.get(index) else {
            return;
        };
        let target = self
            .open
            .as_ref()
            .map_or_else(|| w.focused(cx), |m| m.target.clone());
        let popup = PopupMenu::build(w, cx, |popup, w, cx| {
            let mut popup = popup
                .accessibility_label(menu.name.clone())
                .scrollable(true)
                .max_h(w.viewport_size().height - px(HEIGHT + 16.))
                .when_some(target.clone(), |popup, target| popup.action_context(target));
            for item in &menu.items {
                match item {
                    OwnedMenuItem::Action {
                        name,
                        action,
                        disabled,
                        checked,
                        ..
                    } => {
                        let available = target.as_ref().map_or_else(
                            || w.is_action_available(action.as_ref(), cx),
                            |handle| w.is_action_available_in(action.as_ref(), handle, cx),
                        );
                        popup = popup.item(
                            PopupMenuItem::new(name.clone())
                                .action(action.boxed_clone())
                                .checked(*checked)
                                .disabled(*disabled || !available),
                        );
                    }
                    OwnedMenuItem::Separator => popup = popup.separator(),
                    OwnedMenuItem::Submenu(_) | OwnedMenuItem::SystemMenu(_) => {}
                }
            }
            popup
        });
        let dismiss = cx.subscribe(&popup, |bar, _, _: &DismissEvent, cx| {
            bar.open = None;
            cx.notify();
        });
        let focus = popup.focus_handle(cx);
        let blur = cx.on_blur(&focus, w, |bar, _, cx| {
            bar.open = None;
            cx.notify();
        });
        focus.focus(w, cx);
        self.open = Some(OpenMenu {
            index,
            target,
            popup,
            _dismiss: dismiss,
            _blur: blur,
        });
        cx.notify();
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = cx.theme().accent;
        let mut bar = row()
            .id("app-menu-bar")
            .role(Role::MenuBar)
            .aria_label("Prism")
            .key_context(CONTEXT)
            .on_action(cx.listener(|s, _: &PreviousMenu, w, cx| s.step(-1, w, cx)))
            .on_action(cx.listener(|s, _: &NextMenu, w, cx| s.step(1, w, cx)))
            .h_full()
            .px(px(4.))
            .text_size(px(13.))
            .line_height(px(20.));
        for (i, menu) in self.menus.iter().enumerate() {
            let open = self.open.as_ref().filter(|m| m.index == i);
            bar = bar.child(
                div()
                    .id(("app-menu", i))
                    .role(Role::MenuItem)
                    .aria_label(menu.name.clone())
                    .aria_expanded(open.is_some())
                    .relative()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(menu.name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            s.toggle(i, w, cx);
                        }),
                    )
                    .on_click(cx.listener(move |s, e, w, cx| {
                        if matches!(e, ClickEvent::Keyboard(_)) {
                            s.toggle(i, w, cx);
                        }
                    }))
                    .on_hover(cx.listener(move |s, hovered: &bool, w, cx| {
                        if *hovered && s.open.as_ref().is_some_and(|m| m.index != i) {
                            s.show(i, w, cx);
                        }
                    }))
                    .when_some(open, |button, menu| {
                        button.bg(hover).child(deferred(
                            anchored()
                                .anchor(Anchor::TopLeft)
                                .snap_to_window_with_margin(px(5.))
                                .child(div().mt(px(5.)).child(menu.popup.clone())),
                        ))
                    }),
            );
        }
        bar
    }
}
