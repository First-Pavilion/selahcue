//! Download NDI's official runtime installer, verify its signature, and launch it **visibly**
//! (feature `install`, operator only). Never silent: no `/SILENT`-style argument is ever passed,
//! so the user sees NDI's own licence and the operating system's administrator prompt.

use crate::download::{
    allowed_url, check_declared_length, copy_capped, private_download_dir, DownloadError,
    MAX_INSTALLER_BYTES, MAX_REDIRECTS,
};
use crate::launch::{launch_installer, LaunchError};
use crate::verify::{verify_installer, VerifyError};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Why the install flow stopped.
#[derive(Debug)]
pub enum InstallError {
    /// NDI publishes no installer for this OS.
    Unsupported,
    Download(DownloadError),
    /// The downloaded file is not signed by NDI; it was deleted and never launched.
    Untrusted(VerifyError),
    /// The installer could not be started.
    Launch(LaunchError),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstallError::Unsupported => {
                write!(f, "NDI publishes no runtime installer for this operating system")
            }
            InstallError::Download(e) => write!(f, "{e}"),
            InstallError::Untrusted(e) => write!(
                f,
                "the downloaded installer is not signed by NDI, so it was deleted and not opened ({e})"
            ),
            InstallError::Launch(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for InstallError {}

/// The file name NDI serves for this OS.
fn installer_file_name() -> Option<&'static str> {
    if cfg!(windows) {
        Some("NDI 6 Runtime.exe")
    } else if cfg!(target_os = "macos") {
        Some("libNDI_for_Mac.pkg")
    } else {
        None
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// The whole body at no less than 64 KiB/s.
const BODY_TIMEOUT: Duration = Duration::from_secs(MAX_INSTALLER_BYTES / (64 * 1024));

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT))
        .timeout_recv_body(Some(BODY_TIMEOUT))
        // Same posture as selahcue-scripture's downloads: no environment proxy. The offline
        // link on the Screens page covers networks that need one.
        .proxy(None)
        .https_only(true)
        // Followed by hand so every hop is checked against `allowed_url` before it is sent.
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

/// Download NDI's installer into a fresh private directory under `parent`. Returns its path.
/// The file is not yet verified.
pub fn download_installer(parent: &Path) -> Result<PathBuf, InstallError> {
    let (Some(mut url), Some(name)) = (
        crate::installer_url().map(str::to_string),
        installer_file_name(),
    ) else {
        return Err(InstallError::Unsupported);
    };
    let http = |m: String| InstallError::Download(DownloadError::Http(m));
    let agent = agent();
    for _ in 0..=MAX_REDIRECTS {
        if !allowed_url(&url) {
            return Err(http(format!("refused to contact {url}")));
        }
        let resp = agent.get(&url).call().map_err(|e| http(e.to_string()))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            url = resp
                .headers()
                .get("Location")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
                .ok_or_else(|| http("a redirect without a Location".into()))?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(http(format!("NDI's server answered HTTP {status}")));
        }
        let declared = resp
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        check_declared_length(declared, MAX_INSTALLER_BYTES).map_err(InstallError::Download)?;
        let dir = private_download_dir(parent)
            .map_err(|e| InstallError::Download(DownloadError::Io(e)))?;
        let path = dir.join(name);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| InstallError::Download(DownloadError::Io(e)))?;
        let reader = resp.into_body().into_reader();
        if let Err(e) = copy_capped(reader, std::io::BufWriter::new(file), MAX_INSTALLER_BYTES) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(InstallError::Download(e));
        }
        return Ok(path);
    }
    Err(http(format!("more than {MAX_REDIRECTS} redirects")))
}

/// The whole user-started flow: download (size-capped, NDI hosts only), verify NDI's signature,
/// then open the installer visibly. An untrusted download is deleted and never opened. Returns
/// the installer's path (it is left in place so the user's installer can finish reading it).
pub fn download_verify_launch(parent: &Path) -> Result<PathBuf, InstallError> {
    let path = download_installer(parent)?;
    if let Err(e) = verify_installer(&path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Err(InstallError::Untrusted(e));
    }
    launch_installer(&path).map_err(InstallError::Launch)?;
    Ok(path)
}
