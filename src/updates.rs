//! Application-wide stable updates, independent of GitHub Sync. Only a click
//! on Update and restart can begin a download or replace the installed app.
mod download;
#[cfg(feature = "visual-tests")]
pub(crate) mod exercise;
mod install;
use crate::{
    storage::{Settings, Store},
    ui::*,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/hieunguyen1053/prism/releases";
const LATEST: &str = "https://api.github.com/repos/hieunguyen1053/prism/releases/latest";
const DAY: i64 = 24 * 60 * 60;
const CACHE_KEY: &str = "desktop_updates";
const NOTICE_TOP: f32 = 68.;
const NOTICE_WIDTH: f32 = 370.;
const CONTENT_WIDTH: f32 = NOTICE_WIDTH - 2. * (12. + 1.);

fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("macOS-arm64.dmg"),
        ("windows", "x86_64") => Some("Windows-x64-Setup.exe"),
        ("linux", "x86_64") => Some("Ubuntu-24.04-amd64.deb"),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Installer {
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Release {
    version: Version,
    installer: Option<Installer>,
}

impl Release {
    fn parse(data: &[u8], target: Option<&str>) -> Result<Self> {
        #[derive(Deserialize)]
        struct Asset {
            name: String,
            state: String,
            size: u64,
            digest: Option<String>,
            browser_download_url: String,
        }
        #[derive(Deserialize)]
        struct Latest {
            tag_name: String,
            draft: bool,
            prerelease: bool,
            assets: Vec<Asset>,
        }
        let release: Latest = serde_json::from_slice(data)?;
        let tag = release
            .tag_name
            .strip_prefix('v')
            .context("Missing version tag")?;
        let version = Version::parse(tag)?;
        ensure!(
            !release.draft
                && !release.prerelease
                && version.pre.is_empty()
                && version.build.is_empty(),
            "Expected a stable Prism release"
        );
        let asset = |name: &str, max| {
            release.assets.iter().find(|a| {
                a.name == name
                    && a.state == "uploaded"
                    && (1..=max).contains(&a.size)
                    && a.browser_download_url == format!("{RELEASES}/download/v{version}/{name}")
            })
        };
        let installer = target.and_then(|suffix| {
            asset(download::MANIFEST, download::MAX_MANIFEST)?;
            let file = asset(&format!("Prism-{version}-{suffix}"), download::MAX_BYTES)?;
            let hash = file.digest.as_deref()?.strip_prefix("sha256:")?;
            download::valid_hash(hash).then(|| Installer {
                size: file.size,
                sha256: hash.to_ascii_lowercase(),
            })
        });
        Ok(Self { version, installer })
    }

    fn newer(&self) -> bool {
        self.version.pre.is_empty()
            && self.version.build.is_empty()
            && self.version > Version::parse(CURRENT).expect("package version")
    }

    fn notes(&self) -> String {
        format!("{RELEASES}/tag/v{}", self.version)
    }
}

fn fetch() -> Result<Release> {
    const LIMIT: u64 = 1024 * 1024;
    let response = crate::net::client()?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(12))
        .send()?;
    ensure!(response.status().is_success(), "Release lookup failed");
    let mut bytes = Vec::new();
    response.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Release metadata too large");
    Release::parse(&bytes, platform())
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    checked: i64,
    latest: Option<Release>,
    dismissed: Option<Version>,
}

impl Cache {
    fn fresh(&self, now: i64) -> bool {
        self.checked > 0 && (0..DAY).contains(&now.saturating_sub(self.checked))
    }

    fn available(&self, manual: bool) -> Option<Notice> {
        self.latest
            .as_ref()
            .filter(|r| r.newer() && (manual || self.dismissed.as_ref() != Some(&r.version)))
            .cloned()
            .map(Notice::Available)
    }
}

enum Notice {
    Checking,
    Available(Release),
    Current,
    Failed,
    Downloading(u8, Arc<AtomicBool>),
    Installing,
    Busy,
    Ready(install::Prepared),
    Unverified,
    InstallFailed,
}

impl Notice {
    fn updating(&self) -> bool {
        matches!(
            self,
            Self::Downloading(..) | Self::Installing | Self::Ready(_)
        )
    }
}

struct Updates {
    store: Store,
    cache: Cache,
    lookup: fn() -> Result<Release>,
    installed: bool,
    checking: bool,
    notice: Option<Notice>,
    pickers: Vec<WeakEntity<crate::picker::Picker>>,
}
impl Global for Updates {}

pub(crate) fn init(store: Store, cx: &mut App) {
    let cache = store.get(CACHE_KEY);
    cx.set_global(Updates {
        store,
        cache,
        lookup: fetch,
        installed: platform().is_some() && install::installed(),
        checking: false,
        notice: None,
        pickers: vec![],
    });
    #[cfg(feature = "visual-tests")]
    if std::env::var_os("PRISM_SCREENSHOT").is_some() {
        return;
    }
    #[cfg(target_os = "windows")]
    install::cleanup();
    automatic(cx);
    // One timer for the application, regardless of how many projects are open.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(3600))
                .await;
            cx.update(automatic);
        }
    })
    .detach();
}

fn automatic(cx: &mut App) {
    let state = cx.global_mut::<Updates>();
    if !state
        .store
        .get::<Settings>("preferences")
        .automatic_update_checks
        || state.checking
        || state.notice.as_ref().is_some_and(Notice::updating)
    {
        return;
    }
    if state.cache.fresh(chrono::Utc::now().timestamp()) {
        if state.notice.is_none() {
            state.notice = state.cache.available(false);
            if state.notice.is_some() {
                cx.refresh_windows();
            }
        }
        return;
    }
    start(cx);
}

pub(crate) fn check(cx: &mut App) {
    if cx
        .global::<Updates>()
        .notice
        .as_ref()
        .is_some_and(Notice::updating)
    {
        return;
    }
    cx.global_mut::<Updates>().notice = Some(Notice::Checking);
    cx.refresh_windows();
    start(cx);
}

fn start(cx: &mut App) {
    let state = cx.global_mut::<Updates>();
    if state.checking {
        return;
    }
    state.checking = true;
    let lookup = state.lookup;
    let automatic = !matches!(state.notice, Some(Notice::Checking));
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async move { lookup() }).await;
        cx.update(|cx| {
            let state = cx.global_mut::<Updates>();
            state.checking = false;
            let manual = matches!(state.notice, Some(Notice::Checking));
            // Throttle unsuccessful background attempts too. A manual retry
            // always bypasses the cache, even after an offline launch.
            state.cache.checked = chrono::Utc::now().timestamp();
            state.cache.latest = result.as_ref().ok().cloned();
            let _ = state.store.set(CACHE_KEY, &state.cache);
            match result {
                Ok(_) => {
                    if manual
                        || automatic
                            && state
                                .store
                                .get::<Settings>("preferences")
                                .automatic_update_checks
                    {
                        state.notice = state
                            .cache
                            .available(manual)
                            .or(manual.then_some(Notice::Current));
                    }
                }
                Err(_) if manual => state.notice = Some(Notice::Failed),
                Err(_) => return,
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn dismiss(cx: &mut App) {
    let state = cx.global_mut::<Updates>();
    if matches!(state.notice, Some(Notice::Installing)) {
        return;
    }
    if let Some(Notice::Downloading(_, cancel)) = &state.notice {
        cancel.store(true, Ordering::Relaxed);
    }
    if let Some(Notice::Available(release)) = state.notice.take() {
        state.cache.dismissed = Some(release.version);
        let _ = state.store.set(CACHE_KEY, &state.cache);
    }
    cx.refresh_windows();
}

pub(crate) fn track_picker(picker: WeakEntity<crate::picker::Picker>, cx: &mut App) {
    let state = cx.global_mut::<Updates>();
    state.pickers.retain(|view| view.upgrade().is_some());
    state.pickers.push(picker);
}

fn save_projects(cx: &mut App) -> Result<Vec<PathBuf>> {
    ensure!(
        crate::workspace::settings::can_restart(cx)
            && cx
                .global::<Updates>()
                .pickers
                .iter()
                .filter_map(WeakEntity::upgrade)
                .all(|view| view.read(cx).can_restart()),
        "Unfinished setup"
    );
    let open = cx.default_global::<crate::OpenProjects>();
    ensure!(open.opening.is_empty(), "Opening a project");
    let views = open
        .ready
        .values()
        .filter_map(|(_, view)| view.upgrade())
        .collect::<Vec<_>>();
    let mut projects = Vec::new();
    for view in views {
        projects.push(view.update(cx, |workspace, cx| workspace.prepare_update(cx))?);
    }
    crate::local_history::worker::flush()?;
    Ok(projects)
}

fn show(notice: Notice, cx: &mut App) {
    cx.global_mut::<Updates>().notice = Some(notice);
    cx.refresh_windows();
}

fn restart(cx: &mut App) {
    if !matches!(cx.global::<Updates>().notice, Some(Notice::Ready(_))) {
        return;
    }
    // Changes, new projects or agent calls may have arrived during the download.
    let Ok(projects) = save_projects(cx) else {
        cx.refresh_windows();
        return;
    };
    let Some(Notice::Ready(prepared)) = cx.global_mut::<Updates>().notice.take() else {
        return;
    };
    match prepared.restart(&projects) {
        Ok(()) => cx.quit(),
        Err(_) => show(Notice::InstallFailed, cx),
    }
}

fn update(release: &Release, cx: &mut App) {
    let state = cx.global::<Updates>();
    if state.checking
        || !state.installed
        || !matches!(&state.notice, Some(Notice::Available(r))
        if r == release && r.newer() && r.installer.is_some())
    {
        return;
    }
    if save_projects(cx).is_err() {
        show(Notice::Busy, cx);
        return;
    }
    let cancel = Arc::<AtomicBool>::default();
    show(Notice::Downloading(0, cancel.clone()), cx);
    let accepted = release.clone();
    let (tx, rx) = async_channel::bounded(100);
    let stopped = cancel.clone();
    cx.spawn(async move |cx| {
        while let Ok(percent) = rx.recv().await {
            if stopped.load(Ordering::Relaxed) {
                break;
            }
            cx.update(|cx| {
                if let Some(Notice::Downloading(value, _)) = &mut cx.global_mut::<Updates>().notice
                {
                    *value = percent;
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let stop = cancel.clone();
        let package = cx
            .background_spawn(async move {
                download::get(&accepted, &stop, |percent| {
                    let _ = tx.try_send(percent);
                })
            })
            .await;
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let package = match package {
            Ok(package) => package,
            Err(error) => {
                let notice = if error.is::<download::Unverified>() {
                    Notice::Unverified
                } else {
                    Notice::InstallFailed
                };
                cx.update(|cx| show(notice, cx));
                return;
            }
        };
        cx.update(|cx| show(Notice::Installing, cx));
        let result = cx
            .background_spawn(async move { install::prepare(package) })
            .await;
        cx.update(|cx| match result {
            Ok(prepared) => {
                show(Notice::Ready(prepared), cx);
                restart(cx);
            }
            Err(_) => show(Notice::InstallFailed, cx),
        });
    })
    .detach();
}

pub(crate) fn notice(p: Palette, cx: &App) -> Option<Div> {
    let notice = cx.try_global::<Updates>()?.notice.as_ref()?;
    let (glyph, color, title) = match notice {
        Notice::Checking => ("refresh-cw", p.muted, tr!("hub.checking").to_owned()),
        Notice::Current => (
            "circle-check",
            p.success,
            tr!("updates.current", version = CURRENT),
        ),
        Notice::Failed => ("circle-alert", p.danger, tr!("updates.failed").to_owned()),
        Notice::Available(release) => (
            "download",
            p.accent,
            tr!("updates.available", version = release.version.to_string()),
        ),
        Notice::Downloading(progress, _) => (
            "download",
            p.accent,
            tr!("updates.downloading", percent = progress.to_string()),
        ),
        Notice::Installing => ("refresh-cw", p.accent, tr!("updates.installing").to_owned()),
        Notice::Busy | Notice::Ready(_) => {
            ("circle-alert", p.muted, tr!("updates.busy").to_owned())
        }
        Notice::Unverified => (
            "circle-alert",
            p.danger,
            tr!("updates.unverified").to_owned(),
        ),
        Notice::InstallFailed => (
            "circle-alert",
            p.danger,
            tr!("updates.install_failed").to_owned(),
        ),
    };
    let close_label = if matches!(notice, Notice::Downloading(..)) {
        tr!("common.cancel")
    } else {
        tr!("common.close")
    };
    let mut card = col()
        .absolute()
        .top(px(NOTICE_TOP + crate::menus::height()))
        .right(px(20.))
        .occlude()
        .w(px(NOTICE_WIDTH))
        .gap(px(10.))
        .p(px(12.))
        .bg(p.card)
        .text_color(p.text)
        .border_1()
        .border_color(p.border_heavy)
        .rounded(px(14.))
        .shadow(panel_shadows().to_vec())
        .child(
            row()
                .w(px(CONTENT_WIDTH))
                .gap(px(9.))
                .child(icon(glyph, 18.).text_color(color))
                .child(
                    label(title, 14., 20.)
                        .font_weight(FontWeight::MEDIUM)
                        // Leave space for the icon, both gaps and the close
                        // button even when a translation takes several lines.
                        .w(px(CONTENT_WIDTH - 18. - 2. * 9. - 24.))
                        .min_w_0()
                        .whitespace_normal(),
                )
                .when(!matches!(notice, Notice::Installing), |row| {
                    row.child(
                        icon_btn("dismiss-update", "x", p)
                            .size(px(24.))
                            .tooltip(close_label)
                            .accessibility_label(close_label)
                            .on_click(|_, _, cx| dismiss(cx)),
                    )
                }),
        );
    let mut buttons = row()
        .w(px(CONTENT_WIDTH))
        .justify_end()
        .gap(px(6.))
        .flex_wrap();
    match notice {
        Notice::Downloading(percent, _) => {
            return Some(
                card.child(
                    div().w_full().h(px(4.)).rounded_full().bg(p.border).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(p.accent)
                            .w(relative(f32::from(*percent) / 100.)),
                    ),
                ),
            );
        }
        Notice::Available(release) => {
            let notes = release.notes();
            buttons = buttons.child(
                button("release-notes")
                    .label(tr!("updates.notes"))
                    .tooltip(notes.clone())
                    .on_click(move |_, _, cx| cx.open_url(&notes)),
            );
            if release.installer.is_some() && cx.global::<Updates>().installed {
                let accepted = release.clone();
                buttons = buttons.child(
                    primary_button("install-update")
                        .label(tr!("updates.install"))
                        .on_click(move |_, _, cx| update(&accepted, cx)),
                );
            } else {
                card = card.child(
                    label(tr!("updates.unsupported"), 13., 18.)
                        .text_color(p.muted)
                        .w(px(CONTENT_WIDTH))
                        .whitespace_normal(),
                );
            }
        }
        Notice::Ready(_) => {
            buttons = buttons.child(
                primary_button("restart-update")
                    .label(tr!("updates.install"))
                    .on_click(|_, _, cx| restart(cx)),
            );
        }
        Notice::Failed | Notice::Unverified | Notice::InstallFailed | Notice::Busy => {
            buttons = buttons.child(
                secondary_button("retry-update", p)
                    .label(tr!("common.retry"))
                    .on_click(|_, _, cx| check(cx)),
            );
        }
        _ => return Some(card),
    }
    Some(card.child(buttons))
}

#[cfg(test)]
mod tests {
    use super::{CURRENT, Cache, DAY, RELEASES, Release, download};
    use anyhow::Result;
    use serde_json::{Value, json};

    const PLATFORM: &str = "macOS-arm64.dmg";

    fn metadata(version: &str) -> Value {
        let asset = |name: String| {
            json!({
                "browser_download_url": format!("{RELEASES}/download/v{version}/{name}"),
                "name": name, "size": 200, "state": "uploaded",
                "digest":format!("sha256:{}", "a".repeat(64))
            })
        };
        json!({
            "tag_name": format!("v{version}"), "prerelease":false, "draft":false,
            "assets":[asset(format!("Prism-{version}-{PLATFORM}")), asset(download::MANIFEST.to_owned())]
        })
    }

    fn parse(data: &Value, target: Option<&str>) -> Result<Release> {
        Release::parse(&serde_json::to_vec(data)?, target)
    }

    #[test]
    fn stable_release_comparison_and_platform() -> Result<()> {
        let data = metadata("42.10.0");
        let release = parse(&data, Some(PLATFORM))?;
        assert!(release.newer());
        assert_eq!(release.notes(), format!("{RELEASES}/tag/v42.10.0"));
        assert_eq!(release.installer.unwrap().size, 200);
        for target in [None, Some("Windows-x64-Setup.exe")] {
            assert!(parse(&data, target)?.installer.is_none());
        }
        for version in [CURRENT, "1.0.1", "0.9.99"] {
            assert!(!parse(&metadata(version), Some(PLATFORM))?.newer());
        }
        for tag in [
            "1.1.0",
            "v2.0",
            "v9.0.0-alpha.1",
            "v1.0.2+build",
            "v2.0.0/../other",
        ] {
            let mut data = data.clone();
            data["tag_name"] = json!(tag);
            assert!(parse(&data, Some(PLATFORM)).is_err());
        }
        for flag in ["prerelease", "draft"] {
            let mut data = data.clone();
            data[flag] = json!(true);
            assert!(parse(&data, Some(PLATFORM)).is_err());
        }
        Ok(())
    }

    #[test]
    fn untrusted_or_incomplete_assets_cannot_be_installed() -> Result<()> {
        for (key, value) in [
            (
                "browser_download_url",
                json!("https://other.example/Prism-2.1.0-macOS-arm64.dmg"),
            ),
            ("name", json!("../app.dmg")),
            ("size", json!(0)),
            ("size", json!(download::MAX_BYTES + 1)),
            ("digest", json!("sha256:bad")),
            ("digest", Value::Null),
            ("state", json!("open")),
        ] {
            let mut data = metadata("2.1.0");
            data["assets"][0][key] = value;
            assert!(parse(&data, Some(PLATFORM))?.installer.is_none(), "{key}");
        }
        let mut data = metadata("2.1.0");
        data["assets"].as_array_mut().unwrap().pop();
        assert!(parse(&data, Some(PLATFORM))?.installer.is_none());
        Ok(())
    }

    #[test]
    fn automatic_notices_respect_the_day_and_dismiss_only_one_version() -> Result<()> {
        let release = parse(&metadata("42.0.0"), Some(PLATFORM))?;
        let mut cache = Cache {
            checked: 100,
            latest: Some(release.clone()),
            dismissed: None,
        };
        assert!(cache.fresh(100 + DAY - 1));
        assert!(!cache.fresh(99));
        assert!(!cache.fresh(100 + DAY));
        assert!(cache.available(false).is_some());
        cache.dismissed = Some(release.version);
        let mut cache: Cache = serde_json::from_slice(&serde_json::to_vec(&cache)?)?;
        assert!(cache.available(false).is_none());
        assert!(cache.available(true).is_some());
        cache.latest = Some(parse(&metadata("42.0.1"), Some(PLATFORM))?);
        assert!(cache.available(false).is_some());
        Ok(())
    }
}
