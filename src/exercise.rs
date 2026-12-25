//! Native input driver. Available only to development builds with visual-tests.
use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use std::{path::PathBuf, time::Duration};

pub fn sandbox() -> Result<PathBuf> {
    let requested = crate::storage::home().canonicalize()?;
    let base = requested.parent().context("Missing test directory")?;
    let runs = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(".work/visual-temp")
        .canonicalize()?;
    ensure!(
        base.parent() == Some(runs.as_path())
            && base.join("exercise").is_file()
            && requested == base.join("home"),
        "Test must run in a Prism GUI fixture"
    );
    Ok(base.to_owned())
}

pub struct Driver<'a, T: 'static> {
    view: WeakEntity<T>,
    pub cx: &'a mut AsyncWindowContext,
}
impl<'a, T: 'static> Driver<'a, T> {
    pub fn new(view: WeakEntity<T>, cx: &'a mut AsyncWindowContext) -> Self {
        Self { view, cx }
    }
    pub fn read<R>(&self, f: impl FnOnce(&T, &App) -> R) -> Result<R> {
        self.view
            .read_with(self.cx, f)
            .context("read GUI test state")
    }
    pub fn change<R>(
        &mut self,
        f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Result<R> {
        self.view
            .update_in(self.cx, f)
            .context("update GUI test state")
    }
    pub async fn frame(&mut self) -> Result<()> {
        self.cx
            .background_executor()
            .timer(Duration::from_millis(24))
            .await;
        self.cx
            .update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            })
            .context("draw GUI test window")?;
        Ok(())
    }
    pub async fn until(&mut self, desc: &str, condition: impl Fn(&T, &App) -> bool) -> Result<()> {
        for _ in 0..270 {
            self.frame().await?;
            if self.read(&condition)? {
                return Ok(());
            }
        }
        anyhow::bail!("Timeout waiting for {desc}")
    }
    pub fn shot(&mut self, name: &str) -> Result<()> {
        let path = sandbox()?.join(format!("{name}.png"));
        let pixels = self.cx.update(|w, _| w.render_to_image())??;
        pixels.save(path)?;
        Ok(())
    }
    pub async fn key(&mut self, key: &str) -> Result<()> {
        self.dispatch_key(key)?;
        self.frame().await
    }
    pub async fn menu(&mut self, group: &str, label: &str) -> Result<()> {
        self.cx.update(|w, cx| -> Result<()> {
            let menu = cx
                .get_menus()
                .context("Registered menus")?
                .into_iter()
                .find(|menu| menu.name == group)
                .with_context(|| format!("Missing {group} menu"))?;
            let action = menu
                .items
                .into_iter()
                .find_map(|item| match item {
                    OwnedMenuItem::Action {
                        name,
                        action,
                        disabled: false,
                        ..
                    } if name == label => Some(action),
                    _ => None,
                })
                .with_context(|| format!("Missing {group} → {label}"))?;
            ensure!(
                w.is_action_available(action.as_ref(), cx),
                "Disabled {group} → {label}"
            );
            w.dispatch_action(action, cx);
            Ok(())
        })??;
        self.frame().await
    }
    /// A close accelerator removes the window, so do not request another frame.
    pub fn dispatch_key(&mut self, key: &str) -> Result<()> {
        let k = Keystroke::parse_with_os(key, OperatingSystem::Mac)?;
        self.cx
            .update(|w, cx| {
                w.dispatch_keystroke(k, cx);
            })
            .context("dispatch key in GUI test window")?;
        Ok(())
    }
    pub async fn type_text(&mut self, text: &str) -> Result<()> {
        for ch in text.chars() {
            let key = match ch {
                ' ' => "space".into(),
                _ => ch.to_string(),
            };
            let k = Keystroke::parse_with_os(&key, OperatingSystem::Mac)?;
            self.cx.update(|w, cx| {
                w.dispatch_keystroke(k, cx);
            })?;
        }
        self.frame().await
    }
    pub async fn motion(
        &mut self,
        x: f32,
        y: f32,
        pressed_button: Option<MouseButton>,
    ) -> Result<()> {
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button,
                    modifiers: Default::default(),
                }),
                cx,
            );
        })?;
        self.frame().await
    }
    pub async fn down(&mut self, x: f32, y: f32, button: MouseButton, count: usize) -> Result<()> {
        self.motion(x, y, None).await?;
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position: point(px(x), px(y)),
                    button,
                    click_count: count,
                    first_mouse: false,
                    modifiers: Default::default(),
                }),
                cx,
            );
        })?;
        self.frame().await
    }
    pub fn up(&mut self, x: f32, y: f32, button: MouseButton, count: usize) -> Result<()> {
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: point(px(x), px(y)),
                    button,
                    click_count: count,
                    modifiers: Default::default(),
                }),
                cx,
            );
        })?;
        Ok(())
    }
    pub async fn click(&mut self, x: f32, y: f32) -> Result<()> {
        self.down(x, y, MouseButton::Left, 1).await?;
        self.up(x, y, MouseButton::Left, 1)?;
        self.frame().await
    }
    pub async fn drag(&mut self, from: (f32, f32), to: (f32, f32)) -> Result<()> {
        self.down(from.0, from.1, MouseButton::Left, 1).await?;
        self.motion(to.0, to.1, Some(MouseButton::Left)).await?;
        self.up(to.0, to.1, MouseButton::Left, 1)?;
        self.frame().await
    }
    pub fn finish(&mut self, result: Result<()>) {
        if let Err(e) = result {
            eprintln!("GUI test failed: {e:#}");
            let _ = self.shot("failure");
        } else if let Ok(dir) = sandbox() {
            std::fs::write(dir.join("passed"), b"ok\n").unwrap();
        }
        let _ = self.cx.update(|_, cx| cx.quit());
    }
}
