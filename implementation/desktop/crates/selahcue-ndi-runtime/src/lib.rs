//! NDI's official runtime, found where NDI's own installer puts it and trusted only after its
//! code signature is verified as NDI's (17tnw2bmc7j).
//!
//! SelahCue no longer ships an NDI runtime in any installer. The owner's decision (2026-11-30,
//! "option 3") is that the app uses NDI's **official** runtime, which the user installs on
//! first use from the Screens page (or from [`DOWNLOAD_PAGE`] on an offline machine). This
//! crate is the one place both processes agree on what "the official runtime" is:
//!
//! * the output host (`selahcue-desktop`, feature `ndi`) asks [`status`] for a verified path and
//!   hands exactly that path to `grafton_ndi::Runtime::select`, so no search path is ever used
//!   in a release build;
//! * the operator asks [`status`] to tell the user whether the runtime is installed, and (feature
//!   `install`) downloads, verifies and visibly launches NDI's own installer.
//!
//! # Where the official runtime lives (verified 2026-11-30)
//!
//! * **Windows:** `%ProgramFiles%\NDI\NDI 6 Runtime\v6\Processing.NDI.Lib.x64.dll`. The NDI 6
//!   Runtime installer (`ndi.link/NDIRedistV6`, an Inno Setup machine-scope installer) writes it
//!   there and sets `NDI_RUNTIME_DIR_V6`. The variable is used only as a hint, and only when it
//!   names a directory under Program Files (see [`locate`]).
//! * **macOS:** `/usr/local/lib/libndi.dylib`, installed by NDI's `libNDI_for_Mac.pkg`
//!   (`ndi.link/NDIRedistV6Apple`, package id `com.newtek.libndi`). NDI's dynamic-loading
//!   documentation names this directory because macOS has no global environment variables.
//! * **Linux:** NDI publishes no runtime installer (the SDK header's redistributable URL is
//!   empty), so there is no official, signature-checkable location: [`status`] reports
//!   [`RuntimeStatus::Unsupported`] and NDI stays off in release builds.
//!
//! # Who signs it (verified 2026-11-30)
//!
//! * macOS dylib: `Developer ID Application: NewTek, Inc. (W8U66ET244)` (read with `codesign -dv`
//!   from NDI's runtime 6.3.2.0 installed by `com.newtek.libndi`); the pkg is
//!   `Developer ID Installer: NewTek, Inc. (W8U66ET244)`, notarized. [`MACOS_TEAM_ID`] pins it.
//! * Windows installer: Authenticode `O=Vizrt AG` (DigiCert Trusted G4 Code Signing CA). The DLL
//!   inside could not be read without unpacking the Inno Setup payload, so
//!   [`WINDOWS_SIGNER_ORGANIZATIONS`] also admits the two NDI-family names PR #463 allowlisted.
//!   See that constant for the evidence behind each name.

pub mod download;
pub mod launch;
pub mod locate;
pub mod verify;

#[cfg(feature = "install")]
pub mod install;

use std::path::PathBuf;

/// NDI's page for a person on an offline or locked-down machine to fetch the runtime by hand.
pub const DOWNLOAD_PAGE: &str = "https://ndi.video/tools/";

/// NDI's documented redistributable link for this OS, or `None` where NDI publishes none.
/// Each redirects (HTTPS) to `downloads.ndi.tv`; the link always serves NDI's latest build, so
/// nothing pins a hash — the signature check is the trust anchor.
pub const fn installer_url() -> Option<&'static str> {
    if cfg!(windows) {
        Some("https://ndi.link/NDIRedistV6")
    } else if cfg!(target_os = "macos") {
        Some("https://ndi.link/NDIRedistV6Apple")
    } else {
        None
    }
}

/// Apple Developer Team ID that signs NDI's official macOS runtime and its installer package.
pub const MACOS_TEAM_ID: &str = "W8U66ET244";

/// The code-signing identifier of NDI's macOS runtime dylib.
pub const MACOS_DYLIB_IDENTIFIER: &str = "libndi";

/// The designated requirement the macOS dylib must satisfy: an Apple-anchored Developer ID
/// Application certificate (intermediate marker `1.2.840.113635.100.6.2.6`, leaf marker
/// `1.2.840.113635.100.6.1.13`) issued to NDI's team, for code identified as `libndi`. The
/// vendored dev SDK copy (re-signed by another team) fails it, which is intended.
pub const MACOS_DYLIB_REQUIREMENT: &str = concat!(
    "anchor apple generic and identifier \"libndi\"",
    " and certificate 1[field.1.2.840.113635.100.6.2.6] exists",
    " and certificate leaf[field.1.2.840.113635.100.6.1.13] exists",
    " and certificate leaf[subject.OU] = \"W8U66ET244\""
);

/// Authenticode signer organisations (`O=` of the leaf certificate) accepted for NDI's Windows
/// runtime DLL and its installer, compared exactly.
///
/// * `Vizrt AG` — **verified**: the leaf of `NDI 6 Runtime.exe` served by `ndi.link/NDIRedistV6`
///   on 2026-11-30 (`C=CH, L=Zürich, O=Vizrt AG, CN=Vizrt AG`, DigiCert Trusted G4 Code Signing
///   RSA4096 SHA384 2021 CA1, valid 2026-05-20..2027-05-26).
///
/// Only the verified name is listed (review of PR #475): NDI's other corporate names (`Vizrt NDI
/// AB`, `NewTek, Inc.`) were never seen on a Windows signature. The DLL inside the installer could
/// not be read here; if NDI signs it under another name, the check refuses it, NDI stays off, and
/// the log line names the organisation found, which is then added here in review.
///
/// WinVerifyTrust must also accept the chain, so a name alone, on a certificate no trusted CA
/// issued, never passes.
pub const WINDOWS_SIGNER_ORGANIZATIONS: &[&str] = &["Vizrt AG"];

/// What [`status`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeStatus {
    /// NDI's official runtime is at this absolute path and its signature verified as NDI's.
    Ready(PathBuf),
    /// No runtime at the official location (`expected` is where it was looked for).
    NotInstalled { expected: PathBuf },
    /// A file is at the official location but its signature is not NDI's (or is broken).
    Untrusted { path: PathBuf, reason: String },
    /// This OS has no official, verifiable NDI runtime install (Linux, other targets).
    Unsupported,
}

impl RuntimeStatus {
    /// One plain sentence for a log line or the UI.
    pub fn describe(&self) -> String {
        match self {
            RuntimeStatus::Ready(path) => format!("NDI runtime verified at {}", path.display()),
            RuntimeStatus::NotInstalled { expected } => {
                format!(
                    "NDI Runtime not installed (looked for {})",
                    expected.display()
                )
            }
            RuntimeStatus::Untrusted { path, reason } => format!(
                "the NDI runtime at {} was refused: its signature is not NDI's ({reason})",
                path.display()
            ),
            RuntimeStatus::Unsupported => {
                "NDI publishes no runtime installer for this operating system".to_string()
            }
        }
    }
}

/// Find NDI's official runtime for this OS and verify its signature. Never searches: the only
/// candidate is [`locate::official_runtime_path`]. A verdict is reused while the file's path,
/// size and modification time are unchanged ([`VERDICT_CACHE`]), so the host's retry loop and
/// the operator's poll do not re-hash a 30 MB library each time.
pub fn status() -> RuntimeStatus {
    status_at(locate::official_runtime_path())
}

/// [`status`] for an already-located candidate, with the real verifier and cache. Split out so
/// the wiring (not just the parts) is tested: a file that is not NDI-signed must come back
/// `Untrusted` through this exact function.
pub fn status_at(located: locate::Located) -> RuntimeStatus {
    match located {
        locate::Located::Path(path) => classify_cached(
            path,
            &VERDICT_CACHE,
            verify::verify_runtime,
            verify::recheck_cheap,
        ),
        locate::Located::Unknown(expected) => RuntimeStatus::NotInstalled { expected },
        locate::Located::Unsupported => RuntimeStatus::Unsupported,
    }
}

/// The pure half of [`status`] without the cache: decide from a candidate path and a verifier.
pub fn classify(
    path: PathBuf,
    verifier: impl FnOnce(&std::path::Path) -> Result<(), verify::VerifyError>,
) -> RuntimeStatus {
    if !path.is_file() {
        return RuntimeStatus::NotInstalled { expected: path };
    }
    match verifier(&path) {
        Ok(()) => RuntimeStatus::Ready(path),
        Err(e) => RuntimeStatus::Untrusted {
            path,
            reason: e.to_string(),
        },
    }
}

/// The last signature verdict: one entry, so it is bounded by construction.
#[derive(Debug, Clone)]
pub struct CachedVerdict {
    path: PathBuf,
    stamp: FileStamp,
    verdict: Result<(), String>,
}

/// What identifies "the same file, unchanged" for the cache. Read with `lstat` (a symlink is
/// never followed). On Unix: device, inode, size and the change time, which a file's owner
/// cannot set (unlike the modification time). On Windows: size, creation and last-write time
/// (Program Files is admin-only there). Review round 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    len: u64,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
}

impl FileStamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            FileStamp {
                len: meta.len(),
                a: meta.dev() as i64,
                b: meta.ino() as i64,
                c: meta.ctime(),
                d: meta.ctime_nsec(),
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            FileStamp {
                len: meta.len(),
                a: meta.creation_time() as i64,
                b: meta.last_write_time() as i64,
                c: 0,
                d: 0,
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            FileStamp {
                len: meta.len(),
                a: 0,
                b: 0,
                c: 0,
                d: 0,
            }
        }
    }
}

/// The process-wide verdict cache [`status`] uses.
pub static VERDICT_CACHE: std::sync::Mutex<Option<CachedVerdict>> = std::sync::Mutex::new(None);

/// [`classify`], reusing `cache`'s verdict while the file at `path` has the same [`FileStamp`]
/// as when it was verified. Any change (a new install, a replaced or re-permissioned file)
/// verifies again. A cached "trusted" verdict is still re-checked cheaply on every use
/// ([`verify::recheck_cheap`]: regular file, owner and mode), so it never outlives those rules.
/// A file that cannot be stat'ed is verified uncached.
pub fn classify_cached(
    path: PathBuf,
    cache: &std::sync::Mutex<Option<CachedVerdict>>,
    verifier: impl FnOnce(&std::path::Path) -> Result<(), verify::VerifyError>,
    recheck: impl FnOnce(&std::path::Path) -> Result<(), verify::VerifyError>,
) -> RuntimeStatus {
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return classify(path, verifier);
    };
    // A symlink (or a Windows symlink reparse point) at the official path is refused outright,
    // on every OS: NDI's installers write a regular file, and the cache stamp below describes
    // the link, not whatever it points at (final security review).
    if meta.file_type().is_symlink() {
        return RuntimeStatus::Untrusted {
            path,
            reason: "the runtime path is a symbolic link, not NDI's installed file".into(),
        };
    }
    if !meta.is_file() {
        return RuntimeStatus::NotInstalled { expected: path };
    }
    let stamp = FileStamp::of(&meta);
    let mut slot = cache.lock().unwrap_or_else(|p| p.into_inner());
    let hit = slot
        .as_ref()
        .filter(|c| c.path == path && c.stamp == stamp)
        .map(|c| match &c.verdict {
            Ok(()) => recheck(&path).map_err(|e| e.to_string()),
            Err(e) => Err(e.clone()),
        });
    let verdict = match hit {
        Some(v) => v,
        None => {
            let raw = verifier(&path);
            // Cache a real verdict only. "The check could not run" (a transient OS error) is
            // retried next time instead of sticking for the life of the process (final QA).
            let transient = matches!(raw, Err(verify::VerifyError::Unavailable(_)));
            let v = raw.map_err(|e| e.to_string());
            if transient {
                *slot = None;
            } else {
                *slot = Some(CachedVerdict {
                    path: path.clone(),
                    stamp,
                    verdict: v.clone(),
                });
            }
            v
        }
    };
    match verdict {
        Ok(()) => RuntimeStatus::Ready(path),
        Err(reason) => RuntimeStatus::Untrusted { path, reason },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "selahcue-ndi-classify-{}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("libndi.dylib");
        std::fs::File::create(&path)
            .and_then(|mut f| f.write_all(b"not really a library"))
            .expect("temp file");
        path
    }

    #[test]
    fn a_missing_file_is_not_installed_and_the_verifier_never_runs() {
        let missing = std::env::temp_dir().join("selahcue-ndi-definitely-missing/libndi.dylib");
        let status = classify(missing.clone(), |_| {
            panic!("must not verify a missing file")
        });
        assert_eq!(status, RuntimeStatus::NotInstalled { expected: missing });
    }

    #[test]
    fn a_present_file_is_ready_only_when_the_verifier_accepts_it() {
        let path = temp_file("ready");
        assert_eq!(
            classify(path.clone(), |_| Ok(())),
            RuntimeStatus::Ready(path.clone())
        );
        let refused = classify(path.clone(), |_| {
            Err(verify::VerifyError::Rejected("wrong team".into()))
        });
        assert!(
            matches!(&refused, RuntimeStatus::Untrusted { path: p, reason } if p == &path && reason.contains("wrong team")),
            "{refused:?}"
        );
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn an_unchanged_file_is_verified_once_and_a_changed_one_again() {
        let path = temp_file("cache");
        let cache = std::sync::Mutex::new(None);
        let calls = std::cell::Cell::new(0);
        let count = |_: &std::path::Path| {
            calls.set(calls.get() + 1);
            Ok(())
        };
        // Every cache hit on a trusted verdict must re-run the cheap owner/mode check.
        let rechecks = std::cell::Cell::new(0);
        let recheck = |_: &std::path::Path| {
            rechecks.set(rechecks.get() + 1);
            Ok(())
        };
        assert_eq!(
            classify_cached(path.clone(), &cache, count, recheck),
            RuntimeStatus::Ready(path.clone())
        );
        assert_eq!(
            classify_cached(path.clone(), &cache, count, recheck),
            RuntimeStatus::Ready(path.clone())
        );
        assert_eq!(
            calls.get(),
            1,
            "an unchanged file must reuse the cached verdict"
        );
        assert_eq!(
            rechecks.get(),
            1,
            "a cached trusted verdict must still re-run the cheap owner/mode check"
        );
        // A refusal is cached too, and a different file (new size) is verified afresh.
        std::fs::write(&path, b"a different, longer file at the same path").expect("rewrite");
        let refuse = |_: &std::path::Path| {
            calls.set(calls.get() + 1);
            Err(verify::VerifyError::Rejected("wrong team".into()))
        };
        assert!(matches!(
            classify_cached(path.clone(), &cache, refuse, recheck),
            RuntimeStatus::Untrusted { .. }
        ));
        assert_eq!(calls.get(), 2, "a changed file must be verified again");
        assert!(matches!(
            classify_cached(path.clone(), &cache, count, recheck),
            RuntimeStatus::Untrusted { .. }
        ));
        assert_eq!(
            calls.get(),
            2,
            "the cached refusal must be reused, not re-verified"
        );
        // A permission change alone (same size and content) changes the stamp on Unix.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
            assert!(matches!(
                classify_cached(path.clone(), &cache, refuse, recheck),
                RuntimeStatus::Untrusted { .. }
            ));
            assert_eq!(calls.get(), 3, "a chmod must invalidate the cached verdict");
        }
        // A missing file never consults the verifier or the cache.
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
        assert!(matches!(
            classify_cached(
                path.clone(),
                &cache,
                |_: &std::path::Path| panic!("must not verify"),
                |_: &std::path::Path| panic!("must not re-check"),
            ),
            RuntimeStatus::NotInstalled { .. }
        ));
    }

    /// A check that could not run is not cached: the next call verifies again.
    #[test]
    fn an_unavailable_check_is_retried_not_cached() {
        let path = temp_file("transient");
        let cache = std::sync::Mutex::new(None);
        let calls = std::cell::Cell::new(0);
        let flaky = |_: &std::path::Path| {
            calls.set(calls.get() + 1);
            Err(verify::VerifyError::Unavailable("EIO".into()))
        };
        let ok = |_: &std::path::Path| Ok(());
        assert!(matches!(
            classify_cached(path.clone(), &cache, flaky, ok),
            RuntimeStatus::Untrusted { .. }
        ));
        let fine = |_: &std::path::Path| {
            calls.set(calls.get() + 1);
            Ok(())
        };
        assert_eq!(
            classify_cached(path.clone(), &cache, fine, ok),
            RuntimeStatus::Ready(path.clone())
        );
        assert_eq!(
            calls.get(),
            2,
            "a transient failure must not be served from the cache"
        );
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    /// A symlink at the runtime path is refused before any verifier or cache is consulted.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_runtime_path_is_refused_without_verifying() {
        let target = temp_file("symlink-target");
        let link = target.with_file_name("libndi-link.dylib");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        let cache = std::sync::Mutex::new(None);
        let got = classify_cached(
            link.clone(),
            &cache,
            |_: &std::path::Path| panic!("must not verify a symlink"),
            |_: &std::path::Path| panic!("must not re-check a symlink"),
        );
        assert!(
            matches!(&got, RuntimeStatus::Untrusted { reason, .. } if reason.contains("symbolic link")),
            "{got:?}"
        );
        let _ = std::fs::remove_dir_all(target.parent().expect("parent"));
    }

    /// The wiring, with the real verifier: this test binary is not signed by NDI on any OS, so
    /// it must come back `Untrusted` through `status_at` (fails if `status_at` stops verifying).
    #[test]
    fn a_file_not_signed_by_ndi_is_untrusted_through_the_real_status_path() {
        let me = std::env::current_exe().expect("current exe");
        let got = status_at(locate::Located::Path(me.clone()));
        assert!(
            matches!(&got, RuntimeStatus::Untrusted { path, .. } if path == &me),
            "an unsigned file must never be Ready: {got:?}"
        );
        assert_eq!(
            status_at(locate::Located::Unsupported),
            RuntimeStatus::Unsupported
        );
    }

    #[test]
    fn the_macos_requirement_pins_the_team_and_the_identifier() {
        assert!(MACOS_DYLIB_REQUIREMENT.contains(&format!("\"{MACOS_TEAM_ID}\"")));
        assert!(
            MACOS_DYLIB_REQUIREMENT.contains(&format!("identifier \"{MACOS_DYLIB_IDENTIFIER}\""))
        );
        assert!(MACOS_DYLIB_REQUIREMENT.starts_with("anchor apple generic"));
    }

    #[test]
    fn installer_links_are_https_on_the_ndi_link_redirector() {
        if let Some(url) = installer_url() {
            assert!(url.starts_with("https://ndi.link/"), "{url}");
        }
        assert!(DOWNLOAD_PAGE.starts_with("https://ndi.video/"));
    }
}
