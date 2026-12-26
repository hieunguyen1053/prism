//! GitHub Sync has its own review, separate from the editor's Git staging state.
#[cfg(feature = "visual-tests")]
mod exercise;
mod view;

use super::*;
use crate::{
    github::{Account, NewRepository},
    review::EditPreview,
    vcs::{
        guided::{self, Review},
        sync,
    },
};
use gpui_component::{Disableable as _, checkbox::Checkbox};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Connect,
    Checking,
    Create,
    Overview,
    Send,
    Receive,
    Differences,
    Failed,
}

pub(super) struct Hub {
    previous: Option<FocusHandle>,
    account: Option<Account>,
    screen: Screen,
    review: Option<Arc<Review>>,
    owners: Vec<String>,
    owner: String,
    name: Entity<InputState>,
    private: bool,
    author: Entity<InputState>,
    email: Entity<InputState>,
    description: Entity<InputState>,
    selected: HashSet<String>,
    checked: Option<chrono::DateTime<chrono::Local>>,
    error: String,
    pub(super) busy: Option<&'static str>,
    preview: Option<(usize, Arc<EditPreview>, ListState)>,
    preview_request: usize,
    scroll: ScrollHandle,
}

impl Hub {
    fn new(root: &Path, account: Option<Account>, w: &mut Window, cx: &mut App) -> Self {
        let name = input("input.repository", w, cx);
        let suggested = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .replace(
                |c: char| !c.is_ascii_alphanumeric() && !"-._".contains(c),
                "-",
            );
        set_input(&name, suggested, w, cx);
        let owner = account
            .as_ref()
            .map(|a| a.login.clone())
            .unwrap_or_default();
        Self {
            previous: w.focused(cx),
            account,
            screen: Screen::Connect,
            review: None,
            owners: vec![owner.clone()],
            owner,
            name,
            private: true,
            author: input("input.name", w, cx),
            email: input("input.email", w, cx),
            description: input("input.description", w, cx),
            selected: HashSet::new(),
            checked: None,
            error: String::new(),
            busy: None,
            preview: None,
            preview_request: 0,
            scroll: ScrollHandle::new(),
        }
    }
    fn creating(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.destination.is_none())
    }
    fn project(&self, cx: &App) -> NewRepository {
        NewRepository {
            owner: self.owner.clone(),
            name: value(&self.name, cx).trim().into(),
            description: String::new(),
            private: self.private,
        }
    }
    fn navigate(&mut self, next: Screen) {
        self.screen = next;
        self.error.clear();
        self.preview = None;
        self.preview_request += 1;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    fn accept(&mut self, review: Review, w: &mut Window, cx: &mut App) {
        self.checked = Some(chrono::Local::now());
        self.selected = review.files.iter().map(|f| f.path.clone()).collect();
        let next = if review.destination.is_none() {
            Screen::Create
        } else {
            Screen::Overview
        };
        if let Some((name, email)) = &review.identity {
            set_input(&self.author, name.clone(), w, cx);
            set_input(&self.email, email.clone(), w, cx);
        } else if let Some(account) = &self.account {
            set_input(&self.author, account.login.clone(), w, cx);
            set_input(&self.email, account.noreply(), w, cx);
        }
        self.review = Some(Arc::new(review));
        self.navigate(next);
    }
}

#[derive(Clone)]
enum Inspect {
    Local(guided::Item),
    Committed(sync::File),
}

impl Workspace {
    pub(super) fn open_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy || self.hub.as_ref().is_some_and(|h| h.busy.is_some()) {
            self.msg(tr!("hub.wait"), true, cx);
            return;
        }
        if let Err(error) = self.save_all(cx) {
            self.error(error, cx);
            return;
        }
        self.menu = None;
        self.dismiss_selection(w, cx);
        let account = self.settings.github_user.clone();
        let mut hub = Hub::new(&self.root, account.clone(), w, cx);
        if let Some(previous) = self.hub.take() {
            hub.previous = previous.previous;
        }
        self.focus.focus(w, cx);
        self.hub = Some(hub);
        if account.is_some() {
            self.refresh_hub(w, cx);
        }
        cx.notify();
    }

    pub(super) fn close_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.hub.as_ref().is_some_and(|h| h.busy.is_some()) {
            return;
        }
        if let Some(hub) = self.hub.take() {
            hub.previous.as_ref().unwrap_or(&self.focus).focus(w, cx);
            self.refresh_git_view(w, cx);
        }
        cx.notify();
    }

    fn refresh_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hub else {
            return;
        };
        let Some(account) = h.account.clone() else {
            return;
        };
        if h.busy.is_some() {
            return;
        }
        h.navigate(Screen::Checking);
        h.review = None;
        let id = h.name.entity_id();
        let root = self.root.clone();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let review = guided::inspect(&root, Some(&account))?;
                    let owners = if review.destination.is_none() {
                        account.owners().ok()
                    } else {
                        None
                    };
                    Ok::<_, anyhow::Error>((review, owners))
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                let Some(h) = s.hub.as_mut().filter(|h| h.name.entity_id() == id) else {
                    return;
                };
                match result {
                    Ok((review, owners)) => {
                        if let Some(owners) = owners {
                            h.owners = owners;
                        }
                        h.accept(review, w, cx);
                    }
                    Err(e) => {
                        h.navigate(Screen::Failed);
                        h.error = format!("{e:#}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn hub_page(&mut self, next: Screen, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hub else {
            return;
        };
        if h.busy.is_some() {
            return;
        }
        if next == Screen::Send
            && h.creating()
            && let Err(e) = h.project(cx).validate()
        {
            h.error = e.to_string();
            cx.notify();
            return;
        }
        h.navigate(next);
        cx.notify();
    }

    fn hub_preview(&mut self, key: usize, item: Inspect, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hub else {
            return;
        };
        let id = h.name.entity_id();
        let root = self.root.clone();
        h.preview_request += 1;
        let req = h.preview_request;
        h.error.clear();
        if h.preview.take().is_some_and(|(i, ..)| i == key) {
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    match item {
                        Inspect::Local(file) => file.preview(&root),
                        Inspect::Committed(file) => file.preview(&root),
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let Some(h) = s
                    .hub
                    .as_mut()
                    .filter(|h| h.name.entity_id() == id && h.preview_request == req)
                else {
                    return;
                };
                match result {
                    Ok(diff) => {
                        let scroll = ListState::new(diff.lines.len(), ListAlignment::Top, px(120.));
                        h.preview = Some((key, Arc::new(diff), scroll));
                    }
                    Err(e) => h.error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.ready_for_checkout() {
            if let Some(h) = &mut self.hub {
                h.error = e.to_string();
            }
            cx.notify();
            return;
        }
        let Some(h) = self.hub.as_mut().filter(|h| h.busy.is_none()) else {
            return;
        };
        let Some(account) = h
            .account
            .clone()
            .filter(|a| Some(a) == self.settings.github_user.as_ref())
        else {
            return;
        };
        let Some(review) = h.review.clone() else {
            return;
        };
        if !matches!(h.screen, Screen::Send | Screen::Receive)
            || review.blocked.is_some()
            || review.diverged()
        {
            return;
        }
        let sending = h.screen == Screen::Send;
        let request = guided::Send {
            create: h.creating().then(|| h.project(cx)),
            paths: h.selected.clone(),
            message: value(&h.description, cx),
            identity: (
                value(&h.author, cx).trim().into(),
                value(&h.email, cx).trim().into(),
            ),
        };
        if sending && let Err(error) = request.validate(&review) {
            h.error = error.to_string();
            cx.notify();
            return;
        }
        let root = self.root.clone();
        let options = self.settings.local_history.clone();
        let id = h.name.entity_id();
        h.error.clear();
        h.busy = Some(if sending {
            tr!("hub.sending")
        } else {
            tr!("hub.latest")
        });
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if sending {
                        guided::send(&root, &review, &request, Some(&account)).map(|_| None)
                    } else {
                        let target = review.target.as_ref().context(tr!("hub.refresh"))?;
                        let ready = sync::prepare_pull(&root, target, Some(&account))?;
                        let archive = local_history::Archive::new(&root);
                        archive.capture(&options, "You", local_history::now())?;
                        Ok(Some(ready))
                    }
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                let Some(h) = s.hub.as_mut().filter(|h| h.name.entity_id() == id) else {
                    return;
                };
                h.busy = None;
                if h.account != s.settings.github_user {
                    s.open_hub(w, cx);
                    return;
                }
                let outcome = result.and_then(|ready| {
                    if let Some(ready) = ready {
                        s.ready_for_checkout()?;
                        let removed = ready.apply(&s.root)?;
                        s.capture_project("GitHub", cx);
                        s.after_checkout(&removed, w, cx);
                    }
                    Ok(())
                });
                match outcome {
                    Ok(()) => {
                        if let Some(h) = &s.hub {
                            set_input(&h.description, String::new(), w, cx);
                        }
                        s.refresh_git_rows(cx);
                        s.refresh_hub(w, cx);
                        s.msg(
                            if sending {
                                tr!("hub.sent")
                            } else {
                                tr!("hub.updated")
                            },
                            false,
                            cx,
                        );
                    }
                    Err(e) => {
                        if let Some(h) = &mut s.hub {
                            h.navigate(Screen::Failed);
                            h.error = format!("{e:#}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
