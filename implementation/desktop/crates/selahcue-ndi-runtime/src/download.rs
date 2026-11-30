//! The bounded half of the installer download: a size-capped, fixed-buffer copy into a private
//! directory. Always compiled (no network crate), so its bounded-memory tests run in every
//! workspace test; the HTTP fetch that feeds it lives behind the `install` feature.

use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Largest installer accepted. NDI's NDI 6 Runtime.exe was 11.3 MB and libNDI_for_Mac.pkg
/// 4.8 MB on 2026-11-30; 64 MiB leaves room for growth and still refuses a runaway body.
pub const MAX_INSTALLER_BYTES: u64 = 64 * 1024 * 1024;

/// The copy buffer. Memory use of a download is this buffer, never the body size.
pub const COPY_BUFFER_BYTES: usize = 64 * 1024;

// The cap must leave room for at least one whole buffer, or the test's premise below is void.
const _: () = assert!(MAX_INSTALLER_BYTES > COPY_BUFFER_BYTES as u64);

/// Why a download was refused.
#[derive(Debug)]
pub enum DownloadError {
    /// The body (or its declared length) exceeds the cap.
    TooLarge { cap: u64 },
    /// The body was empty.
    Empty,
    /// Reading or writing failed.
    Io(io::Error),
    /// The request failed or was refused before any body arrived.
    Http(String),
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DownloadError::TooLarge { cap } => {
                write!(
                    f,
                    "the installer is larger than the {} MiB limit",
                    cap / (1024 * 1024)
                )
            }
            DownloadError::Empty => write!(f, "the download was empty"),
            DownloadError::Io(e) => write!(f, "could not save the installer: {e}"),
            DownloadError::Http(e) => write!(f, "could not download the installer: {e}"),
        }
    }
}

impl std::error::Error for DownloadError {}

/// Copy at most `cap` bytes from `reader` to `writer` through one fixed buffer. A body longer
/// than `cap` is refused after reading at most `cap + 1` bytes (it is never drained), and an
/// empty body is refused. Returns the byte count.
pub fn copy_capped(
    reader: impl Read,
    mut writer: impl Write,
    cap: u64,
) -> Result<u64, DownloadError> {
    let mut limited = reader.take(cap.saturating_add(1));
    let mut buf = vec![0u8; COPY_BUFFER_BYTES];
    let mut total: u64 = 0;
    loop {
        let n = match limited.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(DownloadError::Io(e)),
        };
        total += n as u64;
        if total > cap {
            return Err(DownloadError::TooLarge { cap });
        }
        writer.write_all(&buf[..n]).map_err(DownloadError::Io)?;
    }
    if total == 0 {
        return Err(DownloadError::Empty);
    }
    writer.flush().map_err(DownloadError::Io)?;
    Ok(total)
}

/// Refuse a declared `Content-Length` over the cap before reading any body.
pub fn check_declared_length(declared: Option<u64>, cap: u64) -> Result<(), DownloadError> {
    match declared {
        Some(n) if n > cap => Err(DownloadError::TooLarge { cap }),
        _ => Ok(()),
    }
}

/// Hosts the installer download may touch: NDI's documented redirector and its download CDN.
pub const ALLOWED_HOSTS: &[&str] = &["ndi.link", "downloads.ndi.tv"];

/// Most redirects followed (ndi.link → downloads.ndi.tv is one).
pub const MAX_REDIRECTS: usize = 3;

/// Whether `url` may be requested: `https://`, an allowlisted host (exact, case-insensitive),
/// no userinfo, no explicit port. Every hop, including the first, is checked before it is sent.
pub fn allowed_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') || authority.contains(':') {
        return false;
    }
    ALLOWED_HOSTS
        .iter()
        .any(|h| h.eq_ignore_ascii_case(authority))
}

/// The scheme and host of `url`, for error text: never the path or query (review of PR #475).
pub fn host_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let shown: String = host.chars().take(100).collect();
    if scheme.is_empty() {
        shown
    } else {
        format!("{scheme}://{shown}")
    }
}

/// The prefix of every directory [`private_download_dir`] creates.
pub const DOWNLOAD_DIR_PREFIX: &str = "selahcue-ndi-installer-";

/// Remove earlier download directories under `parent` that are older than `min_age`: only
/// directories (never symlinks) named with [`DOWNLOAD_DIR_PREFIX`] and, on Unix, owned by this
/// user. Returns how many were removed. Best effort: a directory that cannot be read or removed
/// is left alone. Bounds the temp space installs can use to roughly one installer.
pub fn sweep_stale_download_dirs(parent: &Path, min_age: std::time::Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(DOWNLOAD_DIR_PREFIX)
        {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_dir() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no preconditions and cannot fail.
            if meta.uid() != unsafe { libc::geteuid() } {
                continue;
            }
        }
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && std::fs::remove_dir_all(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Create a new, empty directory only this user can read, under `parent`, for one download.
/// Fails rather than reuse an existing path. The name carries the process id, a per-process
/// sequence number and the time, so two calls in the same clock tick never collide.
pub fn private_download_dir(parent: &Path) -> io::Result<PathBuf> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = parent.join(format!(
        "{DOWNLOAD_DIR_PREFIX}{}-{seq}-{nonce}",
        std::process::id()
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    #[cfg(not(unix))]
    {
        // %TEMP% is per-user on Windows and inherits a per-user ACL.
        std::fs::DirBuilder::new().create(&dir)?;
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An endless body that counts what is read from it and FAILS the test (by returning an
    /// error the copy surfaces as `Io`) once more than `budget` bytes have been pulled. A copy
    /// without its cap keeps reading until it hits that error, so the test fails with the
    /// wrong outcome instead of hanging or allocating.
    struct Endless {
        served: u64,
        budget: u64,
    }

    impl Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.served >= self.budget {
                return Err(io::Error::other(
                    "read past the budget: the cap is not enforced",
                ));
            }
            let n = buf.len().min((self.budget - self.served) as usize);
            buf[..n].fill(0xAB);
            self.served += n as u64;
            Ok(n)
        }
    }

    /// Counts bytes written without keeping them, so the test holds no body in memory.
    #[derive(Default)]
    struct Sink {
        written: u64,
    }

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.written += buf.len() as u64;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn an_endless_body_is_refused_after_reading_at_most_cap_plus_one_bytes() {
        let cap: u64 = 1024 * 1024;
        // Premise: the budget leaves the uncapped copy several buffers to overrun into.
        const _: () = assert!(COPY_BUFFER_BYTES as u64 * 4 < 1024 * 1024);
        let mut body = Endless {
            served: 0,
            budget: cap + 4 * COPY_BUFFER_BYTES as u64,
        };
        let mut sink = Sink::default();
        let got = copy_capped(&mut body, &mut sink, cap);
        assert!(
            matches!(got, Err(DownloadError::TooLarge { cap: c }) if c == cap),
            "{got:?}"
        );
        assert!(
            body.served <= cap + 1,
            "read {} bytes for a {cap}-byte cap",
            body.served
        );
        assert!(
            sink.written <= cap,
            "wrote {} bytes past the cap",
            sink.written
        );
    }

    #[test]
    fn a_body_of_exactly_the_cap_is_accepted_whole() {
        // Positive control: the same mechanism passes a legal body through intact.
        let cap: u64 = 3 * COPY_BUFFER_BYTES as u64 + 17;
        let body = io::repeat(0xAB).take(cap);
        let mut sink = Sink::default();
        assert_eq!(copy_capped(body, &mut sink, cap).expect("accepted"), cap);
        assert_eq!(sink.written, cap);
    }

    #[test]
    fn an_empty_body_and_an_oversized_declared_length_are_refused() {
        let mut sink = Sink::default();
        assert!(matches!(
            copy_capped(io::empty(), &mut sink, 10),
            Err(DownloadError::Empty)
        ));
        assert!(check_declared_length(Some(MAX_INSTALLER_BYTES + 1), MAX_INSTALLER_BYTES).is_err());
        assert!(check_declared_length(Some(MAX_INSTALLER_BYTES), MAX_INSTALLER_BYTES).is_ok());
        assert!(check_declared_length(None, MAX_INSTALLER_BYTES).is_ok());
    }

    #[test]
    fn only_https_to_ndis_own_hosts_is_allowed() {
        for ok in [
            "https://ndi.link/NDIRedistV6",
            "https://downloads.ndi.tv/SDK/NDI_SDK/NDI%206%20Runtime.exe",
            "https://DOWNLOADS.ndi.tv/x",
        ] {
            assert!(allowed_url(ok), "{ok}");
        }
        for bad in [
            "http://ndi.link/NDIRedistV6",
            "https://ndi.link.evil.example/x",
            "https://evil.example/ndi.link",
            "https://user@ndi.link/x",
            "https://ndi.link:8443/x",
            "https://notndi.link/x",
            "ftp://downloads.ndi.tv/x",
            "",
        ] {
            assert!(!allowed_url(bad), "{bad}");
        }
        for url in [
            crate::installer_url(),
            Some("https://ndi.link/NDIRedistV6Apple"),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                allowed_url(url),
                "the shipped link {url} must pass its own policy"
            );
        }
    }

    #[test]
    fn errors_show_only_the_scheme_and_host() {
        assert_eq!(
            host_of("https://downloads.ndi.tv/SDK/x.exe?token=secret"),
            "https://downloads.ndi.tv"
        );
        assert_eq!(
            host_of("https://user:pw@evil.example/path"),
            "https://evil.example"
        );
        assert_eq!(host_of("relative/path?x=1"), "relative");
    }

    #[test]
    fn the_sweep_removes_only_old_download_dirs() {
        let parent =
            std::env::temp_dir().join(format!("selahcue-ndi-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).expect("parent");
        let ours = private_download_dir(&parent).expect("ours");
        std::fs::write(ours.join("NDI 6 Runtime.exe"), b"installer").expect("file");
        let other = parent.join("someone-elses-dir");
        std::fs::create_dir(&other).expect("other");
        let prefixed_file = parent.join(format!("{DOWNLOAD_DIR_PREFIX}not-a-dir"));
        std::fs::write(&prefixed_file, b"x").expect("file");
        // Positive control first: a fresh directory survives a one-hour threshold.
        assert_eq!(
            sweep_stale_download_dirs(&parent, std::time::Duration::from_secs(3600)),
            0
        );
        assert!(
            ours.is_dir(),
            "a fresh download (maybe still being installed) must be kept"
        );
        // With no age threshold, only our directory goes; other names and files stay.
        assert_eq!(
            sweep_stale_download_dirs(&parent, std::time::Duration::ZERO),
            1
        );
        assert!(!ours.exists() && other.is_dir() && prefixed_file.is_file());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn the_download_dir_is_new_and_private() {
        let dir = private_download_dir(&std::env::temp_dir()).expect("dir");
        assert!(dir.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dir).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
