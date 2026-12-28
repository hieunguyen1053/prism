//! Exercise the real menu and notification without contacting GitHub or
//! replacing the binary that is running the GUI fixture.
use super::*;
use crate::{exercise::Driver, workspace::Workspace};

fn available() -> Result<Release> {
    Ok(Release {
        version: Version::new(42, 10, 0),
        installer: Some(Installer {
            size: 64,
            sha256: "a".repeat(64),
        }),
    })
}

pub(crate) async fn notification(d: &mut Driver<'_, Workspace>) -> Result<()> {
    let sandbox = crate::exercise::sandbox()?;
    let width = d.cx.update(|window, cx| -> Result<f32> {
        let paths = save_projects(cx)?;
        ensure!(
            paths == [sandbox.join("projects/sample/main.tex")],
            "Restart should reopen the active source"
        );
        let state = cx.global_mut::<Updates>();
        state.lookup = available;
        state.installed = true;
        automatic(cx);
        Ok(window.viewport_size().width.into())
    })??;
    d.until("automatic release notice", |_, cx| {
        matches!(cx.global::<Updates>().notice, Some(Notice::Available(_)))
    })
    .await?;
    d.shot("update-available")?;
    let close = (width - 45., NOTICE_TOP + 25. + crate::menus::height());
    d.click(close.0, close.1).await?;
    d.cx.update(|_, cx| {
        automatic(cx);
        let state = cx.global::<Updates>();
        ensure!(
            state.notice.is_none() && state.cache.dismissed == Some(available()?.version),
            "Dismissing a release must suppress automatic reminders"
        );
        Ok::<_, anyhow::Error>(())
    })??;
    d.menu(tr!("menu.help"), tr!("updates.check")).await?;
    d.until("manual release notice", |_, cx| {
        matches!(cx.global::<Updates>().notice, Some(Notice::Available(_)))
    })
    .await?;
    Ok(())
}

pub(crate) async fn busy_and_cancel(d: &mut Driver<'_, Workspace>) -> Result<()> {
    let width = d.cx.update(|window, cx| -> Result<f32> {
        ensure!(
            save_projects(cx).is_err(),
            "An unsent draft must block restart"
        );
        Ok(window.viewport_size().width.into())
    })??;
    d.frame().await?;
    d.click(width - 110., NOTICE_TOP + 65. + crate::menus::height())
        .await?;
    ensure!(
        d.read(|_, cx| matches!(cx.global::<Updates>().notice, Some(Notice::Busy)))?,
        "An update cannot discard a draft"
    );
    d.shot("update-busy")?;
    let cancel = Arc::<AtomicBool>::default();
    d.cx.update(|_, cx| {
        show(Notice::Downloading(57, cancel.clone()), cx);
        check(cx);
    })?;
    d.frame().await?;
    d.shot("update-progress")?;
    d.click(width - 45., NOTICE_TOP + 25. + crate::menus::height())
        .await?;
    ensure!(
        cancel.load(Ordering::Relaxed),
        "Closing a download must cancel it"
    );
    Ok(())
}
