//! Code-signature checks: the runtime library before it is loaded, and NDI's installer before
//! it is launched. Both fail closed: anything other than a positive, NDI-signed verdict is an
//! error, and the caller keeps NDI off.
//!
//! * macOS runtime: `SecStaticCodeCheckValidity` with [`crate::MACOS_DYLIB_REQUIREMENT`] (Apple
//!   anchor, Developer ID Application, NDI's Team ID) and strict validation, plus a file that is
//!   owned by root and not writable by group or others (how NDI's pkg installs it).
//! * macOS installer: `/usr/sbin/pkgutil --check-signature` must report an Apple-issued
//!   distribution signature whose leaf is `Developer ID Installer: … (W8U66ET244)`.
//!   SecStaticCode cannot assess a flat package. Installer.app checks the signature again when
//!   it opens the package.
//! * Windows runtime and installer: `WinVerifyTrust` (Authenticode, chain to a trusted root),
//!   then the leaf certificate's organisation must be in
//!   [`crate::WINDOWS_SIGNER_ORGANIZATIONS`].
//!
//! Known limits, accepted and documented:
//!
//! * Verification and loading are two steps on one path. On Windows the path is under Program
//!   Files (admin-only). On macOS `/usr/local/lib` can be user-writable (Homebrew on Intel), so a
//!   process running as the same user could swap the file between the check and `dlopen`. Such
//!   a process can already run code as that user, so this crate does not defend against it.
//! * Windows revocation is not checked for the installed runtime (`WTD_REVOKE_NONE`, with
//!   `WTD_CACHE_ONLY_URL_RETRIEVAL` so the check never waits on the network): church booth PCs
//!   are often offline, and an online-only revocation check would refuse NDI there. The
//!   installer the user just downloaded is checked with whole-chain revocation, since the
//!   machine is online at that moment.

use std::fmt;
use std::path::Path;

/// Why a signature check refused a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    /// The file is signed, or unsigned, in a way that is not NDI's.
    Rejected(String),
    /// The check itself could not run (OS API error, tool missing).
    Unavailable(String),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifyError::Rejected(why) => write!(f, "{why}"),
            VerifyError::Unavailable(why) => write!(f, "signature check unavailable: {why}"),
        }
    }
}

impl std::error::Error for VerifyError {}

/// Verify NDI's runtime library at `path` before it is loaded.
pub fn verify_runtime(path: &Path) -> Result<(), VerifyError> {
    #[cfg(target_os = "macos")]
    {
        mac::verify_dylib(path)
    }
    #[cfg(windows)]
    {
        win::verify_authenticode(
            path,
            crate::WINDOWS_SIGNER_ORGANIZATIONS,
            win::Revocation::Offline,
        )
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Err(VerifyError::Unavailable(
            "no NDI signature scheme on this operating system".into(),
        ))
    }
}

/// Verify a downloaded NDI runtime installer at `path` before it is launched.
pub fn verify_installer(path: &Path) -> Result<(), VerifyError> {
    #[cfg(target_os = "macos")]
    {
        mac::verify_pkg(path)
    }
    #[cfg(windows)]
    {
        win::verify_authenticode(
            path,
            crate::WINDOWS_SIGNER_ORGANIZATIONS,
            win::Revocation::Online,
        )
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Err(VerifyError::Unavailable(
            "NDI publishes no runtime installer for this operating system".into(),
        ))
    }
}

/// The cheap part of [`verify_runtime`], re-run on every cached "trusted" verdict: on macOS a
/// regular file (not a symlink) owned by root and not group/world-writable; elsewhere nothing
/// beyond the cache's own file stamp.
pub fn recheck_cheap(path: &Path) -> Result<(), VerifyError> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| VerifyError::Unavailable(format!("cannot read the file: {e}")))?;
        if !meta.file_type().is_file() {
            return Err(VerifyError::Rejected("not a regular file".into()));
        }
        judge_owner_and_mode(meta.uid(), meta.mode())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Ok(())
    }
}

/// The leaf certificate line `pkgutil --check-signature` must print for NDI's installer.
pub fn expected_pkg_leaf_suffix() -> String {
    format!("({})", crate::MACOS_TEAM_ID)
}

/// Decide from `pkgutil --check-signature` output. Pure, so the parser is tested on every OS.
///
/// Requires, in this order of the output: the `Status:` line saying Apple issued the
/// certificate for distribution, the `Notarization:` line saying Apple's notary service trusts
/// it (a file this app downloads carries no quarantine flag, so Gatekeeper would not assess it),
/// and a certificate chain whose first entry is a
/// `Developer ID Installer:` certificate ending in NDI's Team ID, whose last entry is
/// `Apple Root CA`.
pub fn judge_pkgutil_output(exit_ok: bool, stdout: &str) -> Result<(), VerifyError> {
    if !exit_ok {
        return Err(VerifyError::Rejected(
            "the installer package is not validly signed".into(),
        ));
    }
    let status_ok = stdout.lines().any(|l| {
        l.trim() == "Status: signed by a developer certificate issued by Apple for distribution"
    });
    if !status_ok {
        return Err(VerifyError::Rejected(
            "the installer package is not signed with an Apple-issued distribution certificate"
                .into(),
        ));
    }
    let notarized = stdout
        .lines()
        .any(|l| l.trim() == "Notarization: trusted by the Apple notary service");
    if !notarized {
        return Err(VerifyError::Rejected(
            "the installer package is not notarized by Apple".into(),
        ));
    }
    // Chain entries look like "    1. Developer ID Installer: NewTek, Inc. (W8U66ET244)".
    let chain: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter_map(|l| {
            let (n, rest) = l.split_once(". ")?;
            n.parse::<u32>().ok().map(|_| rest)
        })
        .collect();
    let leaf_ok = chain.first().is_some_and(|leaf| {
        leaf.starts_with("Developer ID Installer: ") && leaf.ends_with(&expected_pkg_leaf_suffix())
    });
    if !leaf_ok {
        return Err(VerifyError::Rejected(format!(
            "the installer package is signed by {:?}, not NDI's Developer ID {}",
            chain.first().copied().unwrap_or("nobody"),
            crate::MACOS_TEAM_ID
        )));
    }
    if chain.last() != Some(&"Apple Root CA") {
        return Err(VerifyError::Rejected(
            "the installer package's certificate chain does not end at Apple Root CA".into(),
        ));
    }
    Ok(())
}

/// The file mode/owner rule for the macOS runtime: owned by root, not writable by group or
/// others. Pure over `(uid, mode)`.
pub fn judge_owner_and_mode(uid: u32, mode: u32) -> Result<(), VerifyError> {
    if uid != 0 {
        return Err(VerifyError::Rejected(format!(
            "the file is owned by uid {uid}, not root (NDI's installer installs it as root)"
        )));
    }
    if mode & 0o022 != 0 {
        return Err(VerifyError::Rejected(format!(
            "the file is writable by group or others (mode {:o})",
            mode & 0o7777
        )));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::VerifyError;
    use core_foundation::url::CFURL;
    use security_framework::os::macos::code_signing::{Flags, SecRequirement, SecStaticCode};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::str::FromStr;

    pub fn verify_dylib(path: &Path) -> Result<(), VerifyError> {
        // lstat: a symlink at the official location is refused outright.
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| VerifyError::Unavailable(format!("cannot read the file: {e}")))?;
        if !meta.file_type().is_file() {
            return Err(VerifyError::Rejected("not a regular file".into()));
        }
        super::judge_owner_and_mode(meta.uid(), meta.mode())?;
        check_requirement(path, crate::MACOS_DYLIB_REQUIREMENT)
    }

    /// Validate `path` against a designated-requirement string. Public within the crate so
    /// the tests can run a known-good and a known-bad requirement against real files.
    pub(crate) fn check_requirement(path: &Path, requirement: &str) -> Result<(), VerifyError> {
        let url = CFURL::from_path(path, false)
            .ok_or_else(|| VerifyError::Unavailable("path is not representable".into()))?;
        let code = SecStaticCode::from_path(&url, Flags::NONE)
            .map_err(|e| VerifyError::Rejected(format!("no code signature ({e})")))?;
        let req = SecRequirement::from_str(requirement)
            .map_err(|e| VerifyError::Unavailable(format!("bad requirement ({e})")))?;
        code.check_validity(
            Flags::STRICT_VALIDATE | Flags::CHECK_ALL_ARCHITECTURES,
            &req,
        )
        .map_err(|e| VerifyError::Rejected(format!("not signed by NDI's Developer ID ({e})")))
    }

    pub fn verify_pkg(path: &Path) -> Result<(), VerifyError> {
        let out = std::process::Command::new("/usr/sbin/pkgutil")
            .arg("--check-signature")
            .arg(path)
            .env_clear()
            .output()
            .map_err(|e| VerifyError::Unavailable(format!("cannot run pkgutil: {e}")))?;
        super::judge_pkgutil_output(out.status.success(), &String::from_utf8_lossy(&out.stdout))
    }
}

#[cfg(windows)]
mod win {
    use super::VerifyError;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Security::Cryptography::{
        szOID_ORGANIZATION_NAME, CertGetNameStringW, CERT_NAME_ATTR_TYPE,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
        WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    /// How much of the network the check may use.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Revocation {
        /// The installed runtime: no revocation, cached URLs only, never waits on the network.
        Offline,
        /// A just-downloaded installer: whole-chain revocation (the machine is online now).
        Online,
    }

    pub fn verify_authenticode(
        path: &Path,
        allowed: &[&str],
        revocation: Revocation,
    ) -> Result<(), VerifyError> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: wide.as_ptr(),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: match revocation {
                Revocation::Offline => WTD_REVOKE_NONE,
                Revocation::Online => WTD_REVOKE_WHOLECHAIN,
            },
            dwProvFlags: match revocation {
                Revocation::Offline => WTD_CACHE_ONLY_URL_RETRIEVAL,
                Revocation::Online => 0,
            },
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `data` and `file` outlive both calls; INVALID_HANDLE_VALUE means "no UI".
        let verdict = unsafe {
            WinVerifyTrust(
                INVALID_HANDLE_VALUE as _,
                &mut action,
                &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
            )
        };
        let result = if verdict != 0 {
            Err(VerifyError::Rejected(format!(
                "Authenticode signature is not valid (WinVerifyTrust 0x{:08X})",
                verdict as u32
            )))
        } else {
            // SAFETY: after a successful VERIFY the state handle owns provider data; each
            // helper returns null on failure, checked before use.
            let org = unsafe { signer_organization(&data) };
            match org {
                Some(org) if allowed.iter().any(|a| *a == org) => Ok(()),
                Some(org) => Err(VerifyError::Rejected(format!(
                    "signed by {org:?}, which is not an NDI publisher"
                ))),
                None => Err(VerifyError::Rejected(
                    "the signing certificate names no organisation".into(),
                )),
            }
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        // SAFETY: closes the state opened by the VERIFY call above (required even on failure).
        unsafe {
            WinVerifyTrust(
                INVALID_HANDLE_VALUE as _,
                &mut action,
                &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
            );
        }
        result
    }

    unsafe fn signer_organization(data: &WINTRUST_DATA) -> Option<String> {
        let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
        if prov.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let cert = WTHelperGetProvCertFromChain(signer, 0);
        if cert.is_null() || (*cert).pCert.is_null() {
            return None;
        }
        let mut buf = [0u16; 256];
        let n = CertGetNameStringW(
            (*cert).pCert,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME as *const core::ffi::c_void,
            buf.as_mut_ptr(),
            buf.len() as u32,
        );
        // n counts the terminating NUL; 1 means an empty name.
        if n <= 1 {
            return None;
        }
        String::from_utf16(&buf[..(n as usize - 1)]).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD_PKGUTIL: &str = "Package \"libndi.pkg\":
   Status: signed by a developer certificate issued by Apple for distribution
   Notarization: trusted by the Apple notary service
   Signed with a trusted timestamp on: 2026-11-17 8:15:34 PM +0000
   Certificate Chain:
    1. Developer ID Installer: NewTek, Inc. (W8U66ET244)
       Expires: 2028-01-04 9:27:55 PM +0000
       SHA256 Fingerprint:
           05 C6 8A 92 F4 B4 B3 AF AF EA 29 32 36 DE CF DD 91 49 55 70 1D 5F
       ------------------------------------------------------------------------
    2. Developer ID Certification Authority
       Expires: 2031-09-17 12:00:00 AM +0000
       ------------------------------------------------------------------------
    3. Apple Root CA
       Expires: 2035-02-09 9:40:36 PM +0000
";

    #[test]
    fn ndis_real_pkgutil_report_passes() {
        // Captured from NDI's libNDI_for_Mac.pkg on 2026-11-30 (fingerprint rows trimmed).
        assert_eq!(judge_pkgutil_output(true, GOOD_PKGUTIL), Ok(()));
    }

    #[test]
    fn every_pkgutil_condition_bites() {
        let cases = [
            (false, GOOD_PKGUTIL.to_string(), "not validly signed"),
            (
                true,
                GOOD_PKGUTIL.replace("issued by Apple for distribution", "self-signed"),
                "Apple-issued",
            ),
            (
                true,
                GOOD_PKGUTIL.replace("(W8U66ET244)", "(5VL25VW7J2)"),
                "not NDI's",
            ),
            (
                true,
                GOOD_PKGUTIL.replace("Developer ID Installer:", "Developer ID Application:"),
                "not NDI's",
            ),
            (
                true,
                GOOD_PKGUTIL.replace("3. Apple Root CA", "3. Evil Root"),
                "Apple Root CA",
            ),
            (true, String::new(), "Apple-issued"),
            (
                true,
                GOOD_PKGUTIL.replace(
                    "Notarization: trusted by the Apple notary service",
                    "Notarization: none",
                ),
                "not notarized",
            ),
        ];
        for (ok, text, want) in cases {
            let got = judge_pkgutil_output(ok, &text);
            assert!(
                matches!(&got, Err(VerifyError::Rejected(m)) if m.contains(want)),
                "expected a refusal mentioning {want:?}, got {got:?}"
            );
        }
    }

    #[test]
    fn the_runtime_must_be_root_owned_and_not_group_or_world_writable() {
        assert_eq!(judge_owner_and_mode(0, 0o100755), Ok(()));
        assert_eq!(judge_owner_and_mode(0, 0o100644), Ok(()));
        for (uid, mode) in [(501, 0o100755), (0, 0o100775), (0, 0o100757), (0, 0o100777)] {
            assert!(
                judge_owner_and_mode(uid, mode).is_err(),
                "uid {uid} mode {mode:o}"
            );
        }
    }

    /// Positive and negative control on real files with the real Security framework: a
    /// system binary satisfies an Apple-anchored requirement, an ad-hoc-signed copy does not,
    /// and NDI's requirement refuses the system binary (wrong identifier and team).
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_requirement_check_accepts_and_refuses() {
        let bash = Path::new("/bin/bash");
        assert_eq!(mac::check_requirement(bash, "anchor apple"), Ok(()));
        assert!(matches!(
            mac::check_requirement(bash, crate::MACOS_DYLIB_REQUIREMENT),
            Err(VerifyError::Rejected(_))
        ));
        let dir = std::env::temp_dir().join(format!("selahcue-ndi-adhoc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let copy = dir.join("bash-copy");
        std::fs::copy(bash, &copy).expect("copy");
        let signed = std::process::Command::new("/usr/bin/codesign")
            .args(["--force", "-s", "-", "-i", "libndi"])
            .arg(&copy)
            .output()
            .expect("codesign");
        assert!(
            signed.status.success(),
            "{}",
            String::from_utf8_lossy(&signed.stderr)
        );
        assert!(mac::check_requirement(&copy, "anchor apple").is_err());
        assert!(mac::check_requirement(&copy, crate::MACOS_DYLIB_REQUIREMENT).is_err());
        // An unsigned file is refused too.
        let plain = dir.join("plain");
        std::fs::write(&plain, b"not code").expect("write");
        assert!(mac::check_requirement(&plain, crate::MACOS_DYLIB_REQUIREMENT).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs on the Windows CI legs: the unsigned test binary itself must be refused by the real
    /// WinVerifyTrust path (in both revocation modes), never accepted.
    #[cfg(windows)]
    #[test]
    fn an_unsigned_windows_binary_is_refused() {
        let me = std::env::current_exe().expect("current exe");
        for mode in [win::Revocation::Offline, win::Revocation::Online] {
            assert!(
                matches!(
                    win::verify_authenticode(&me, &["Vizrt AG"], mode),
                    Err(VerifyError::Rejected(_))
                ),
                "an unsigned test binary must be refused"
            );
        }
        assert!(verify_runtime(&me).is_err());
    }

    /// `verify_dylib`'s requirement is wired in: /bin/bash passes the owner/mode rule (root,
    /// 0555) and is validly Apple-signed, so only the NDI requirement can refuse it.
    #[cfg(target_os = "macos")]
    #[test]
    fn verify_dylib_refuses_a_root_owned_file_signed_by_someone_else() {
        let got = mac::verify_dylib(Path::new("/bin/bash"));
        assert!(
            matches!(&got, Err(VerifyError::Rejected(m)) if m.contains("NDI")),
            "{got:?}"
        );
    }

    /// `verify_dylib`'s owner rule is wired in: a user-owned copy of NDI's real, validly signed
    /// dylib must be refused (only the owner check can refuse it). Needs NDI's runtime installed.
    #[cfg(target_os = "macos")]
    #[test]
    fn verify_dylib_refuses_ndis_own_dylib_when_it_is_not_root_owned() {
        let real = Path::new(crate::locate::MACOS_RUNTIME);
        if !real.is_file() {
            eprintln!("SKIP: NDI runtime not installed at {}", real.display());
            return;
        }
        let dir = std::env::temp_dir().join(format!("selahcue-ndi-owner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let copy = dir.join("libndi.dylib");
        std::fs::copy(real, &copy).expect("copy");
        assert!(
            mac::check_requirement(&copy, crate::MACOS_DYLIB_REQUIREMENT).is_ok(),
            "premise: the copy keeps NDI's valid signature"
        );
        let got = mac::verify_dylib(&copy);
        assert!(
            matches!(&got, Err(VerifyError::Rejected(m)) if m.contains("not root")),
            "{got:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `recheck_cheap` (run on every cached "trusted" hit) really applies the owner/mode rule:
    /// a root-owned 0555 system file passes, a user-owned file is refused (final QA).
    #[cfg(target_os = "macos")]
    #[test]
    fn the_cheap_recheck_refuses_a_user_owned_file() {
        assert_eq!(recheck_cheap(Path::new("/bin/bash")), Ok(()));
        let dir = std::env::temp_dir().join(format!("selahcue-ndi-recheck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mine = dir.join("libndi.dylib");
        std::fs::write(&mine, b"x").expect("file");
        assert!(
            matches!(recheck_cheap(&mine), Err(VerifyError::Rejected(m)) if m.contains("not root"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `verify_pkg` is wired to the real pkgutil verdict: an unsigned package is refused.
    #[cfg(target_os = "macos")]
    #[test]
    fn verify_pkg_refuses_an_unsigned_package() {
        let dir = std::env::temp_dir().join(format!("selahcue-ndi-pkg-{}", std::process::id()));
        let root = dir.join("root");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::write(root.join("file.txt"), b"payload").expect("payload");
        let pkg = dir.join("unsigned.pkg");
        let built = std::process::Command::new("/usr/bin/pkgbuild")
            .args(["--root"])
            .arg(&root)
            .args([
                "--identifier",
                "app.selahcue.test.unsigned",
                "--version",
                "1",
                "--install-location",
                "/tmp/selahcue-never",
            ])
            .arg(&pkg)
            .output()
            .expect("pkgbuild");
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(matches!(
            verify_installer(&pkg),
            Err(VerifyError::Rejected(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// When NDI's official runtime is installed on this Mac (as on the reference machine),
    /// the full runtime check must accept it. Skipped, loudly, where it is absent.
    #[cfg(target_os = "macos")]
    #[test]
    fn ndis_installed_runtime_passes_when_present() {
        let path = Path::new(crate::locate::MACOS_RUNTIME);
        if !path.is_file() {
            eprintln!("SKIP: NDI runtime not installed at {}", path.display());
            return;
        }
        assert_eq!(verify_runtime(path), Ok(()));
    }
}
