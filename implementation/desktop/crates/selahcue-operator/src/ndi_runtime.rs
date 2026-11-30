//! Screens page → NDI OUTPUT: is NDI's official runtime installed, and the user-started
//! **Install NDI Runtime** flow (17tnw2bmc7j).
//!
//! The operator and the output host run on the same machine (the operator connects only over
//! the loopback endpoint), so the operator checks the same official location, with the same
//! signature check, that the host loads from (`selahcue_ndi_runtime`). Installing never happens
//! on its own: only the button starts it, and it opens NDI's own installer visibly (licence,
//! then the OS administrator prompt). The host retries NDI every few seconds and grafton-ndi
//! allows a failed selection to be retried, so once NDI's installer finishes, the page's poll
//! sees `ready` and the host starts broadcasting without a restart.

use selahcue_ndi_runtime::RuntimeStatus;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the Screens page renders for the runtime.
#[derive(serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct NdiRuntimeReply {
    /// `ready` | `not_installed` | `untrusted` | `unsupported`.
    pub state: &'static str,
    /// One plain sentence for the status line.
    pub detail: String,
    /// NDI's download page, shown as selectable text and a link for offline machines.
    pub download_page: &'static str,
    /// Whether this OS has an installer the button can fetch (Windows, macOS).
    pub can_install: bool,
    /// An install is downloading/verifying right now (the button shows progress).
    pub installing: bool,
}

/// Map a runtime status to the page's reply. Pure, so every state is tested without an OS.
pub fn reply_for(status: &RuntimeStatus, installing: bool) -> NdiRuntimeReply {
    let can_install = selahcue_ndi_runtime::installer_url().is_some();
    let (state, detail) = match status {
        RuntimeStatus::Ready(_) => ("ready", "NDI Runtime installed".to_string()),
        RuntimeStatus::NotInstalled { .. } => {
            ("not_installed", "NDI Runtime not installed".to_string())
        }
        RuntimeStatus::Untrusted { .. } => (
            "untrusted",
            // The technical reason stays out of the page (final review F5); the output host's
            // one log line carries it.
            "The NDI Runtime on this computer isn't signed by NDI, so SelahCue won't use it."
                .to_string(),
        ),
        RuntimeStatus::Unsupported => (
            "unsupported",
            "NDI publishes no runtime installer for this operating system".to_string(),
        ),
    };
    NdiRuntimeReply {
        state,
        detail,
        download_page: selahcue_ndi_runtime::DOWNLOAD_PAGE,
        can_install: can_install
            && !matches!(status, RuntimeStatus::Ready(_) | RuntimeStatus::Unsupported),
        installing,
    }
}

/// One install at a time: a second click while one runs is refused, so at most one download
/// (and one temp directory) exists per process.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// Clears [`INSTALLING`] however the install ends (error, panic in the worker).
struct InstallGuard;

impl InstallGuard {
    fn try_acquire() -> Option<Self> {
        INSTALLING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| InstallGuard)
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub async fn ndi_runtime_status() -> Result<NdiRuntimeReply, String> {
    // The signature check reads the whole library; keep it off the async runtime's threads.
    let status = tauri::async_runtime::spawn_blocking(selahcue_ndi_runtime::status)
        .await
        .map_err(|e| e.to_string())?;
    Ok(reply_for(&status, INSTALLING.load(Ordering::Acquire)))
}

/// The button: download NDI's official installer (size-capped, NDI hosts only), verify NDI's
/// signature, and open it visibly. Returns the sentence the page shows next.
#[tauri::command]
pub async fn install_ndi_runtime() -> Result<String, String> {
    let Some(guard) = InstallGuard::try_acquire() else {
        return Err("NDI's installer is already being downloaded".into());
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        selahcue_ndi_runtime::install::download_verify_launch(&std::env::temp_dir())
    })
    .await
    .map_err(|e| e.to_string())?;
    match result {
        Ok(_) => Ok(
            "NDI's installer is open. Follow its steps (licence, then your administrator password); \
             NDI turns on here when it finishes."
                .into(),
        ),
        Err(e) => {
            eprintln!("[ndi] install NDI Runtime: {e}");
            Err(user_message(&e).to_string())
        }
    }
}

/// The sentence the page shows for a failed install: plain language, no URLs or OS error text
/// (those go to the log). Review of PR #475.
pub fn user_message(e: &selahcue_ndi_runtime::install::InstallError) -> &'static str {
    use selahcue_ndi_runtime::download::DownloadError;
    use selahcue_ndi_runtime::install::InstallError;
    match e {
        InstallError::Unsupported => "NDI publishes no runtime installer for this computer.",
        InstallError::Download(DownloadError::Http(_)) => {
            "Couldn't reach NDI to download the installer. Check the internet connection, or use NDI's download page below."
        }
        InstallError::Download(DownloadError::TooLarge { .. }) | InstallError::Download(DownloadError::Empty) => {
            "The download from NDI wasn't what SelahCue expected, so it was discarded. Try again later, or use NDI's download page below."
        }
        InstallError::Download(DownloadError::Io(_)) => {
            "The installer couldn't be saved on this computer. Check there is free disk space, then try again."
        }
        InstallError::Untrusted(_) => {
            "The downloaded file isn't signed by NDI, so SelahCue deleted it and didn't open it. Use NDI's download page below."
        }
        InstallError::Launch(_) => {
            "NDI's installer downloaded but couldn't be opened. Try again, or use NDI's download page below."
        }
    }
}

/// Open NDI's download page in the default browser. The URL is a constant here, never taken
/// from the webview.
#[tauri::command]
pub fn open_ndi_download_page() -> Result<(), String> {
    #[cfg(feature = "native-account")]
    {
        tauri_plugin_opener::open_url(selahcue_ndi_runtime::DOWNLOAD_PAGE, None::<&str>)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(feature = "native-account"))]
    {
        Err("This build cannot open a browser; copy the address instead".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn each_runtime_status_renders_its_own_state() {
        let p = PathBuf::from("/usr/local/lib/libndi.dylib");
        let ready = reply_for(&RuntimeStatus::Ready(p.clone()), false);
        assert_eq!((ready.state, ready.can_install), ("ready", false));
        let missing = reply_for(
            &RuntimeStatus::NotInstalled {
                expected: p.clone(),
            },
            false,
        );
        assert_eq!(missing.state, "not_installed");
        assert_eq!(missing.detail, "NDI Runtime not installed");
        assert_eq!(
            missing.can_install,
            selahcue_ndi_runtime::installer_url().is_some()
        );
        let bad = reply_for(
            &RuntimeStatus::Untrusted {
                path: p,
                reason: "wrong team".into(),
            },
            true,
        );
        assert_eq!(bad.state, "untrusted");
        assert!(
            !bad.detail.contains("wrong team")
                && bad.detail.contains("isn't signed by NDI")
                && bad.installing,
            "the page shows no technical reason: {}",
            bad.detail
        );
        let unsupported = reply_for(&RuntimeStatus::Unsupported, false);
        assert_eq!(
            (unsupported.state, unsupported.can_install),
            ("unsupported", false)
        );
        for r in [ready, missing, bad, unsupported] {
            assert_eq!(r.download_page, "https://ndi.video/tools/");
        }
    }

    #[test]
    fn install_failures_read_as_plain_sentences_without_technical_text() {
        use selahcue_ndi_runtime::download::DownloadError;
        use selahcue_ndi_runtime::install::InstallError;
        use selahcue_ndi_runtime::verify::VerifyError;
        let cases = [
            InstallError::Download(DownloadError::Http(
                "https://downloads.ndi.tv (dns error)".into(),
            )),
            InstallError::Download(DownloadError::TooLarge { cap: 1 }),
            InstallError::Download(DownloadError::Empty),
            InstallError::Download(DownloadError::Io(std::io::Error::other("os error 28"))),
            InstallError::Untrusted(VerifyError::Rejected("signed by \"Evil\"".into())),
            InstallError::Launch(selahcue_ndi_runtime::launch::LaunchError(
                "ShellExecute returned 2".into(),
            )),
            InstallError::Unsupported,
        ];
        for e in cases {
            let m = user_message(&e);
            assert!(m.ends_with('.'), "{m}");
            for leak in ["http", "os error", "Evil", "ShellExecute", "dns"] {
                assert!(!m.contains(leak), "{m:?} leaks {leak:?}");
            }
        }
    }

    #[test]
    fn only_one_install_runs_at_a_time_and_the_slot_frees_on_drop() {
        let first = InstallGuard::try_acquire().expect("free at start");
        assert!(
            InstallGuard::try_acquire().is_none(),
            "a second install must be refused"
        );
        drop(first);
        let again = InstallGuard::try_acquire();
        assert!(again.is_some(), "the slot must free when the install ends");
    }
}
