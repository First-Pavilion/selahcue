//! Crash reporting in the operator (17tnw2bme8h): the panic hook, the start-up upload, and the
//! Settings → Security opt-in. The rules (what a report holds, how it is scrubbed, the bounds,
//! consent) live in `selahcue-crash`; this module only wires them to the operator.
//!
//! **OPT-IN, OFF BY DEFAULT (ADR-0011).** Nothing is collected or sent until the user turns
//! "Send crash reports" on in Settings → Security; the choice persists in the consent file in the
//! app data directory. No choice yet, or a stored "off", means off.
//!
//! **When anything is sent.** Only when ALL of these hold, decided by `selahcue_crash::send_gate`:
//! the `crash-reports` feature is compiled in (a default feature), a DSN was baked in at build time
//! from `SELAHCUE_SENTRY_DSN` (`option_env!`; unset means this build can never send), this is a
//! release build (`cfg!(debug_assertions)` is off: a dev build never sends), and the user has
//! opted in. Until then no HTTP client is even built. Turning reports off deletes waiting reports
//! at once.
//!
//! When sending is not allowed, start-up deletes the spool instead, so nothing written by either
//! process (the output window writes too, but only after opt-in) piles up for a later send.

use serde::Serialize;

/// The Sentry DSN baked into this build, if any. Read at COMPILE time, never from the runtime
/// environment, so nothing on the user's machine can redirect reports.
#[cfg(feature = "crash-reports")]
const BUILD_DSN: Option<&str> = option_env!("SELAHCUE_SENTRY_DSN");
#[cfg(not(feature = "crash-reports"))]
const BUILD_DSN: Option<&str> = None;

/// The Sentry environment tag: release builds are the only ones that can send.
const ENVIRONMENT: &str = "production";

fn data_dir() -> Option<std::path::PathBuf> {
    // The same per-OS directory the output window (`selahcue-desktop`'s `data_dir()`) uses, so
    // both processes share one spool and one consent file.
    super::transcript_data_dir()
}

/// Install the reporting panic hook. Call first thing in `main`.
pub(crate) fn install_hook() {
    if let Some(dir) = data_dir() {
        selahcue_crash::install_panic_hook(
            selahcue_crash::CrashSpool::in_data_dir(&dir),
            selahcue_crash::Process::Operator,
            env!("CARGO_PKG_VERSION"),
            selahcue_crash::ScrubContext::from_env(),
        );
    }
}

/// The gate for this build and this user, from the one shared predicate.
fn gate(dir: &std::path::Path) -> Result<selahcue_crash::Dsn, selahcue_crash::Off> {
    selahcue_crash::send_gate(
        BUILD_DSN,
        cfg!(debug_assertions),
        selahcue_crash::reports_enabled(dir),
    )
}

/// Send (or, when not allowed, delete) the reports waiting from earlier runs, on a background
/// thread so start-up never waits on the network.
pub(crate) fn upload_on_startup() {
    let Some(dir) = data_dir() else { return };
    let spawned = std::thread::Builder::new()
        .name("crash-report-upload".into())
        .spawn(move || match gate(&dir) {
            Err(_) => selahcue_crash::CrashSpool::in_data_dir(&dir).clear(),
            Ok(dsn) => {
                selahcue_crash::deliver_pending(&dir, &dsn, ENVIRONMENT, send);
            }
        });
    if spawned.is_err() {
        eprintln!("SelahCue: could not start the crash-report upload thread.");
    }
}

#[cfg(feature = "crash-reports")]
fn send(url: &str, body: &str) -> bool {
    use selahcue_cloud::transport::{HttpTransport, ReqwestTransport};
    match ReqwestTransport::new() {
        Ok(t) => t
            .post_json(url, body, None)
            .map(|r| (200..300).contains(&r.status))
            .unwrap_or(false),
        Err(_) => false,
    }
}

#[cfg(not(feature = "crash-reports"))]
fn send(_url: &str, _body: &str) -> bool {
    false
}

/// What Settings → Security shows.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct CrashReportsStatus {
    /// The user's choice: true only after an explicit opt-in (default false, ADR-0011).
    enabled: bool,
    /// Whether this build can send at all (DSN compiled in and a release build).
    in_build: bool,
    /// `on` (opted in; will send), `off` (no choice yet, or turned off) or `not_in_build`.
    state: &'static str,
}

fn status_for(
    dir: Option<&std::path::Path>,
    build_dsn: Option<&str>,
    debug_build: bool,
) -> CrashReportsStatus {
    let enabled = dir.is_some_and(selahcue_crash::reports_enabled);
    let in_build = !matches!(
        selahcue_crash::send_gate(build_dsn, debug_build, true),
        Err(selahcue_crash::Off::NotInBuild
            | selahcue_crash::Off::DebugBuild
            | selahcue_crash::Off::BadDsn)
    );
    let state = match (in_build, enabled) {
        (false, _) => "not_in_build",
        (true, true) => "on",
        (true, false) => "off",
    };
    CrashReportsStatus {
        enabled,
        in_build,
        state,
    }
}

#[tauri::command]
pub(crate) fn crash_reports_status() -> CrashReportsStatus {
    status_for(data_dir().as_deref(), BUILD_DSN, cfg!(debug_assertions))
}

#[tauri::command]
pub(crate) fn set_crash_reports_enabled(enabled: bool) -> Result<CrashReportsStatus, String> {
    let dir = data_dir().ok_or_else(|| "No app data directory on this machine.".to_string())?;
    selahcue_crash::set_reports_enabled(&dir, enabled)
        .map_err(|_| "Could not save the crash-report setting.".to_string())?;
    Ok(status_for(Some(&dir), BUILD_DSN, cfg!(debug_assertions)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DSN: Option<&str> = Some("https://abc@o1.ingest.example.invalid/1");

    #[test]
    fn a_dev_build_or_a_build_without_a_dsn_reports_not_in_build() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(
            status_for(Some(dir.path()), None, false).state,
            "not_in_build"
        );
        assert_eq!(
            status_for(Some(dir.path()), DSN, true).state,
            "not_in_build"
        );
        assert_eq!(
            status_for(Some(dir.path()), Some("http://abc@h/1"), false).state,
            "not_in_build"
        );
    }

    #[test]
    fn a_release_build_with_a_dsn_is_off_until_the_user_opts_in() {
        let dir = tempfile::tempdir().expect("temp dir");
        let default = status_for(Some(dir.path()), DSN, false);
        assert_eq!(
            (default.enabled, default.in_build, default.state),
            (false, true, "off"),
            "ADR-0011: no choice yet must read OFF"
        );
        selahcue_crash::set_reports_enabled(dir.path(), true).expect("opt in");
        let on = status_for(Some(dir.path()), DSN, false);
        assert_eq!((on.enabled, on.in_build, on.state), (true, true, "on"));
        selahcue_crash::set_reports_enabled(dir.path(), false).expect("opt out");
        let off = status_for(Some(dir.path()), DSN, false);
        assert_eq!((off.enabled, off.in_build, off.state), (false, true, "off"));
    }

    #[test]
    fn a_test_build_without_a_baked_dsn_can_never_send() {
        // The real wiring, not a copy: `gate` is what `upload_on_startup` consumes.
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(
            gate(dir.path()).is_err(),
            "a debug or DSN-less build must never pass the gate"
        );
    }
}
