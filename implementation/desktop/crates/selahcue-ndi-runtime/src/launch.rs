//! Open NDI's verified installer **visibly** (never with a silent flag). Always compiled, with no
//! network crate, so every target type-checks it.

use std::fmt;
use std::path::Path;

/// The installer could not be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchError(pub String);

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not open NDI's installer: {}", self.0)
    }
}

impl std::error::Error for LaunchError {}

/// Open the verified installer so the user sees it. Windows: `ShellExecuteW("open")`, so the
/// installer's own manifest raises the UAC prompt. macOS: `/usr/bin/open`, which hands the
/// package to Installer.app (licence, then the administrator prompt).
pub fn launch_installer(path: &Path) -> Result<(), LaunchError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        // SAFETY: NUL-terminated wide strings that outlive the call; null parameters and
        // directory are allowed. No arguments: the installer runs its normal, visible wizard.
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if rc > 32 {
            Ok(())
        } else {
            Err(LaunchError(format!("ShellExecute returned {rc}")))
        }
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open")
            .arg(path)
            .status()
            .map_err(|e| LaunchError(e.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(LaunchError(format!("open exited with {status}")))
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Err(LaunchError(
            "NDI publishes no runtime installer for this operating system".into(),
        ))
    }
}
