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

/// The real install step: verify NDI's signature on the downloaded installer with the real
/// verifier ([`crate::verify::verify_installer`]), then open it with `launch`. Always compiled
/// and tested with the real verifier, so the call site cannot quietly pass a no-op check
/// (review round 2).
///
/// Windows: the file is held open with read-only sharing from before the check until `launch`
/// has returned, so nothing can rewrite, rename or delete it in between; the handle is released
/// before a refused download is deleted (Windows cannot delete an open file).
pub fn verify_installer_then_launch(
    path: &Path,
    launch: impl FnOnce(&Path) -> Result<(), LaunchError>,
) -> Outcome<crate::verify::VerifyError> {
    #[cfg(windows)]
    let lock = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
        {
            Ok(f) => f,
            Err(e) => {
                return Outcome::Refused(crate::verify::VerifyError::Unavailable(format!(
                    "could not lock the installer for the check: {e}"
                )))
            }
        }
    };
    let outcome = verify_then_launch(path, crate::verify::verify_installer, launch);
    #[cfg(windows)]
    {
        drop(lock);
        if matches!(outcome, Outcome::Refused(_)) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
    outcome
}

/// What [`verify_then_launch`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome<E> {
    /// The signature verified and the installer was opened.
    Launched,
    /// The signature was refused: the download directory was deleted and nothing was opened.
    Refused(E),
    /// The signature verified but the installer could not be opened.
    LaunchFailed(LaunchError),
}

/// Verify `path` with `verify`, and only on success open it with `launch`. On a refusal the
/// file's directory (the private download directory) is deleted and `launch` is never called.
/// The verifier and launcher are parameters so this exact step is tested with fakes: deleting
/// the verify call, or launching before it, fails `a_refused_installer_is_deleted_and_never_launched`.
pub fn verify_then_launch<E>(
    path: &Path,
    verify: impl FnOnce(&Path) -> Result<(), E>,
    launch: impl FnOnce(&Path) -> Result<(), LaunchError>,
) -> Outcome<E> {
    if let Err(e) = verify(path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Outcome::Refused(e);
    }
    match launch(path) {
        Ok(()) => Outcome::Launched,
        Err(e) => Outcome::LaunchFailed(e),
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn download(tag: &str) -> std::path::PathBuf {
        let dir = crate::download::private_download_dir(&std::env::temp_dir()).expect("dir");
        let path = dir.join(format!("installer-{tag}"));
        std::fs::write(&path, b"installer bytes").expect("file");
        path
    }

    #[test]
    fn a_refused_installer_is_deleted_and_never_launched() {
        let path = download("refused");
        let launched = Cell::new(false);
        let got = verify_then_launch(
            &path,
            |_| Err("not signed by NDI"),
            |_| {
                launched.set(true);
                Ok(())
            },
        );
        assert_eq!(got, Outcome::Refused("not signed by NDI"));
        assert!(!launched.get(), "a refused installer must never be opened");
        assert!(
            !path.exists() && !path.parent().expect("dir").exists(),
            "and its download dir is deleted"
        );
    }

    /// The real composition with the real verifier: a file that is not NDI's signed installer
    /// (on every OS) is refused, deleted with its directory, and never opened.
    #[test]
    fn the_real_installer_check_refuses_an_unsigned_download() {
        let path = download("unsigned");
        let launched = Cell::new(false);
        let got = verify_installer_then_launch(&path, |_| {
            launched.set(true);
            Ok(())
        });
        assert!(matches!(got, Outcome::Refused(_)), "{got:?}");
        assert!(
            !launched.get(),
            "an unsigned installer must never be opened"
        );
        assert!(
            !path.parent().expect("dir").exists(),
            "and its download dir is deleted"
        );
    }

    /// install.rs (network code, compiled only with `install`) has no runtime test, so its one
    /// launch must be pinned by source: the only use of `launch_installer` there is as the
    /// launcher handed to `verify_installer_then_launch`, and nothing else opens a process. A
    /// text scan, so a launch assembled indirectly would get past it; that is a review rule.
    #[test]
    fn the_downloader_launches_only_through_the_verified_step() {
        let src = include_str!("install.rs");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//") && !l.trim_start().starts_with("use "))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            code.matches("launch_installer").count(),
            1,
            "one launch site only"
        );
        assert_eq!(
            code.matches("verify_installer_then_launch(&path, launch_installer)")
                .count(),
            1,
            "the launch must go through the verified step"
        );
        for forbidden in [
            "ShellExecute",
            "Command::new",
            "open::",
            "verify_then_launch(",
        ] {
            assert!(
                !code.contains(forbidden),
                "install.rs must not call {forbidden} directly"
            );
        }
    }

    #[test]
    fn a_verified_installer_is_launched_after_the_check() {
        let path = download("ok");
        let order = Cell::new(0u8);
        let got = verify_then_launch::<()>(
            &path,
            |_| {
                assert_eq!(order.get(), 0, "verify must run first");
                order.set(1);
                Ok(())
            },
            |_| {
                assert_eq!(order.get(), 1, "launch only after a passing verify");
                order.set(2);
                Ok(())
            },
        );
        assert_eq!(got, Outcome::Launched);
        assert_eq!(order.get(), 2);
        assert!(
            path.exists(),
            "a launched installer stays for the installer to read"
        );
        let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
    }
}
