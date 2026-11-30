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
/// Transcription runs in this process (the STT session), so it is read here, not from the host.
async fn live_now(state: &crate::AppState) -> Result<Option<&'static str>, ()> {
    #[cfg(feature = "stt")]
    let transcribing = crate::listening::is_listening();
    #[cfg(not(feature = "stt"))]
    let transcribing = false;
    crate::view_body(state, crate::read_endpoint)
        .await
        .map(|v| live_blocker(&v, transcribing))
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
    // Step 1, at the click: host-truth liveness, refused when unknown, and the phase moves to
    // Installing under one lock so a second click cannot start a second installer.
    let live = live_now(&state).await;
    if let Err(e) = updater.begin_install(live) {
        // A refusal (live, unknown, wrong state) is a normal reply the page renders.
        return Ok(UpdateStatus {
            error_code: Some(e.code()),
            message: e.message(),
            ..updater.status(live)
        });
    }
    let status = updater.status(live);
    // Step 2, after the page has shown "Installing": liveness is read AGAIN before anything is
    // launched, so a service that started in between cancels the install and the app stays up.
    // Only after the installer has been handed off does the app exit (Windows), immediately.
    let u = Arc::clone(&updater);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        // Host truth is read twice inside finish_install: before the re-hash, and again after it,
        // immediately before the launch.
        let outcome = {
            let state = app.state::<crate::AppState>();
            u.finish_install(|| tauri::async_runtime::block_on(live_now(&state)))
        };
        if matches!(outcome, Ok(true)) {
            app.exit(0);
        }
    });
    Ok(status)
}
