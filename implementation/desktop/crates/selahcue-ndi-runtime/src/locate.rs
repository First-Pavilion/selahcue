//! Where NDI's official runtime installer puts the runtime library, per OS. No search: each OS
//! has exactly one candidate (Windows: one hint, accepted only under Program Files).

use std::ffi::OsStr;
use std::path::PathBuf;

/// The runtime file name NDI's Windows installer writes.
pub const WINDOWS_RUNTIME_FILE: &str = "Processing.NDI.Lib.x64.dll";

/// The directory, relative to Program Files, NDI's NDI 6 Runtime installer installs into.
pub const WINDOWS_RUNTIME_SUBDIR: &[&str] = &["NDI", "NDI 6 Runtime", "v6"];

/// NDI's macOS runtime, installed by `libNDI_for_Mac.pkg` (package `com.newtek.libndi`).
pub const MACOS_RUNTIME: &str = "/usr/local/lib/libndi.dylib";

/// The environment variable NDI's Windows installer sets to the runtime directory. A hint only.
pub const RUNTIME_DIR_VAR: &str = "NDI_RUNTIME_DIR_V6";

/// Where [`official_runtime_path`] says to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// The one official path to check.
    Path(PathBuf),
    /// The OS has an official location but it could not be resolved here (Windows: the shell
    /// did not answer for Program Files). The path is descriptive only and is never opened.
    Unknown(PathBuf),
    /// NDI publishes no runtime installer for this OS.
    Unsupported,
}

/// The one official runtime path for this OS.
pub fn official_runtime_path() -> Located {
    #[cfg(windows)]
    {
        let Some(program_files) = win::program_files() else {
            return Located::Unknown(PathBuf::from(
                "%ProgramFiles%\\NDI\\NDI 6 Runtime\\v6\\Processing.NDI.Lib.x64.dll",
            ));
        };
        let hint = std::env::var_os(RUNTIME_DIR_VAR);
        let candidates = windows_candidates(&program_files, hint.as_deref());
        // The hint wins only when it names an existing file; otherwise the installer default.
        match candidates
            .iter()
            .find(|p| p.is_file())
            .or_else(|| candidates.last())
        {
            Some(p) => Located::Path(p.clone()),
            None => Located::Unsupported,
        }
    }
    #[cfg(target_os = "macos")]
    {
        Located::Path(PathBuf::from(MACOS_RUNTIME))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Located::Unsupported
    }
}

/// Windows candidates, most specific first: the `NDI_RUNTIME_DIR_V6` hint (only if it is an
/// absolute directory strictly inside `program_files\NDI\` — NDI's own folder, not any folder
/// under Program Files — with no `.`/`..` components), then the
/// installer's default. The last entry is always the default. Pure and string-based (both `\`
/// and `/` separate, components compare case-insensitively, as Windows paths do), so it is
/// tested on every OS.
pub fn windows_candidates(program_files: &str, hint: Option<&OsStr>) -> Vec<PathBuf> {
    let pf = components(program_files);
    let mut default = pf.clone();
    default.extend(WINDOWS_RUNTIME_SUBDIR.iter().map(|s| s.to_string()));
    default.push(WINDOWS_RUNTIME_FILE.to_string());
    let mut out = Vec::with_capacity(2);
    if let Some(hint) = hint.and_then(|h| h.to_str()) {
        let parts = components(hint);
        let absolute = is_drive_absolute(hint);
        let clean = parts.iter().all(|c| c != "." && c != "..");
        // Strictly inside Program Files\NDI (review of PR #475): other Program Files
        // subfolders can carry weaker ACLs, and NDI's installer only ever uses its own folder.
        let mut ndi_root = pf.clone();
        ndi_root.push("NDI".to_string());
        let inside = parts.len() > ndi_root.len()
            && parts
                .iter()
                .zip(ndi_root.iter())
                .all(|(a, b)| a.eq_ignore_ascii_case(b));

        if !pf.is_empty() && absolute && clean && inside {
            let mut file = parts;
            file.push(WINDOWS_RUNTIME_FILE.to_string());
            let joined = file.join("\\");
            if joined != default.join("\\") {
                out.push(PathBuf::from(joined));
            }
        }
    }
    out.push(PathBuf::from(default.join("\\")));
    out
}

fn components(path: &str) -> Vec<String> {
    path.split(['\\', '/'])
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .collect()
}

/// `C:\...` or `C:/...` — a drive-absolute path. UNC (`\\server\share`) and relative paths are
/// refused: NDI's installer never sets either.
fn is_drive_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};

    /// The 64-bit Program Files directory from the shell's known-folder database, not from the
    /// `ProgramFiles` environment variable (which any parent process can set).
    pub fn program_files() -> Option<String> {
        let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
        // SAFETY: valid GUID pointer, null token (current user), out-pointer to a PWSTR that
        // the shell allocates with CoTaskMemAlloc; freed below on every path.
        let hr = unsafe {
            SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut raw)
        };
        let result = if hr >= 0 && !raw.is_null() {
            // SAFETY: on success `raw` is a NUL-terminated UTF-16 string.
            let len = (0..).take_while(|&i| unsafe { *raw.add(i) } != 0).count();
            let slice = unsafe { std::slice::from_raw_parts(raw, len) };
            String::from_utf16(slice).ok()
        } else {
            None
        };
        // SAFETY: CoTaskMemFree accepts null and the shell-allocated buffer.
        unsafe { CoTaskMemFree(raw as *const core::ffi::c_void) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    const PF: &str = "C:\\Program Files";
    const DEFAULT: &str = "C:\\Program Files\\NDI\\NDI 6 Runtime\\v6\\Processing.NDI.Lib.x64.dll";

    fn cands(hint: Option<&str>) -> Vec<PathBuf> {
        let hint = hint.map(OsString::from);
        windows_candidates(PF, hint.as_deref())
    }

    #[test]
    fn without_a_hint_the_only_candidate_is_the_installer_default() {
        assert_eq!(cands(None), vec![PathBuf::from(DEFAULT)]);
    }

    #[test]
    fn a_hint_under_program_files_is_tried_first_and_the_default_stays_last() {
        let got = cands(Some("c:\\program files\\NDI\\NDI 6 Runtime\\v6.1\\"));
        assert_eq!(
            got,
            vec![
                PathBuf::from(
                    "c:\\program files\\NDI\\NDI 6 Runtime\\v6.1\\Processing.NDI.Lib.x64.dll"
                ),
                PathBuf::from(DEFAULT)
            ]
        );
        // The installer's own value (the default directory) does not duplicate the default.
        assert_eq!(
            cands(Some("C:\\Program Files\\NDI\\NDI 6 Runtime\\v6")),
            vec![PathBuf::from(DEFAULT)]
        );
    }

    #[test]
    fn a_hint_outside_program_files_is_ignored() {
        for hint in [
            "C:\\Users\\Public\\ndi",                   // user-writable
            "C:\\Program Files (x86)\\NDI",             // prefix trick, not a component
            "C:\\Program Files\\..\\Users\\Public",     // traversal
            "C:\\Program Files\\.\\NDI",                // dot component
            "C:\\Program Files",                        // Program Files itself
            "C:\\Program Files\\Vendor\\NDI 6 Runtime", // another Program Files folder
            "C:\\Program Files\\NDI",                   // NDI's folder itself, not a runtime dir
            "\\\\attacker\\share\\Program Files\\NDI",  // UNC
            "Program Files\\NDI",                       // relative
            "D:\\Program Files\\NDI",                   // another drive
            "",
        ] {
            assert_eq!(
                cands(Some(hint)),
                vec![PathBuf::from(DEFAULT)],
                "hint {hint:?} must be ignored"
            );
        }
    }

    #[test]
    fn the_macos_runtime_is_the_pkg_install_location() {
        assert_eq!(MACOS_RUNTIME, "/usr/local/lib/libndi.dylib");
        #[cfg(target_os = "macos")]
        assert_eq!(
            official_runtime_path(),
            Located::Path(PathBuf::from(MACOS_RUNTIME))
        );
        #[cfg(not(any(windows, target_os = "macos")))]
        assert_eq!(official_runtime_path(), Located::Unsupported);
    }
}
