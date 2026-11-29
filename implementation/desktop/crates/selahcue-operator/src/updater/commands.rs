//! Tauri commands for the signed updater (FR-155). Thin: every decision is in `updater.rs` and is
//! tested there. Network work runs on the blocking pool, never on the UI or render path.

use super::{live_blocker, trust, UpdateStatus, Updater};
use std::sync::Arc;
use tauri::{Manager, State};

/// The managed updater handle.
pub type UpdaterHandle = Arc<Updater>;

/// Build the updater for this app. Performs no network I/O.
pub fn build(app: &tauri::App) -> UpdaterHandle {
    // Build metadata has no SemVer precedence; the publisher strips it from the signed version
    // (update_feed.py), so it is compared without it here too.
    let mut installed = semver::Version::parse(&app.package_info().version.to_string())
        .unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    installed.build = semver::BuildMetadata::EMPTY;
    let dir = app.path().app_data_dir().ok().map(|d| d.join("updates"));
    #[cfg(feature = "auto-update")]
    let fetch: Option<Box<dyn super::UpdateFetch>> = Some(Box::new(super::CloudFetch));
    #[cfg(not(feature = "auto-update"))]
    let fetch: Option<Box<dyn super::UpdateFetch>> = None;
    Arc::new(Updater::new(
        installed,
        trust::trusted_keys(),
        trust::feed_url(|name| std::env::var(name).ok()),
        super::current_target(),
        dir,
        fetch,
        Box::new(super::SystemLauncher),
    ))
}

/// Host truth for the live guard, read the same way the console's own poll reads it. An error
/// (host unreachable) is reported as "unknown", which refuses an install.
async fn live_now(state: &crate::AppState) -> Result<Option<&'static str>, ()> {
    crate::view_body(state, crate::read_endpoint)
        .await
        .map(|v| live_blocker(&v))
        .map_err(|_| ())
}

#[tauri::command]
pub async fn update_status(
    state: State<'_, crate::AppState>,
    updater: State<'_, UpdaterHandle>,
) -> Result<UpdateStatus, String> {
    Ok(updater.status(live_now(&state).await))
}

#[tauri::command]
pub async fn update_check(
    state: State<'_, crate::AppState>,
    updater: State<'_, UpdaterHandle>,
) -> Result<UpdateStatus, String> {
    let u = Arc::clone(&updater);
    let _ = tauri::async_runtime::spawn_blocking(move || u.check()).await;
    Ok(updater.status(live_now(&state).await))
}

#[tauri::command]
pub async fn update_download(
    state: State<'_, crate::AppState>,
    updater: State<'_, UpdaterHandle>,
) -> Result<UpdateStatus, String> {
    // Not while live: a download competes with a livestream for the church's uplink, and
    // updates are offered only when nothing is live. Unknown liveness also refuses.
    let live = live_now(&state).await;
    if let Some(refusal) = super::download_refusal(live) {
        return Ok(UpdateStatus {
            error_code: Some(refusal.code()),
            message: refusal.message(),
            ..updater.status(live)
        });
    }
    let u = Arc::clone(&updater);
    let _ = tauri::async_runtime::spawn_blocking(move || u.download()).await;
    Ok(updater.status(live_now(&state).await))
}

#[tauri::command]
pub async fn update_install(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
    updater: State<'_, UpdaterHandle>,
) -> Result<UpdateStatus, String> {
    // Liveness is read at the moment of the click, from the host, and the install refuses when
    // it cannot be read.
    let live = live_now(&state).await;
    let outcome = updater.install(live);
    let status = updater.status(live);
    if matches!(outcome, Ok(true)) {
        // Windows: the NSIS installer replaces this app and relaunches it. Give the webview a
        // moment to render "Installing…", then exit (which also stops the output window).
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(600));
            app.exit(0);
        });
    }
    match outcome {
        Ok(_) => Ok(status),
        // A refusal (live, unknown, re-hash failure) is a normal reply the page renders.
        Err(e) => Ok(UpdateStatus {
            error_code: Some(e.code()),
            message: e.message(),
            ..status
        }),
    }
}
