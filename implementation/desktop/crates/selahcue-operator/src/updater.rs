//! Signed application updates with anti-rollback (FR-155, ClickUp 86ak0qmza, threat T14).
//!
//! # Shape
//!
//! ```text
//!  update.json (next to releases/current.json)          this module
//!  { format, key_id, payload: b64, signature: b64 } ──▶ verify_feed ──▶ SignedRelease
//!                                                       admit (versions)    │
//!                                                                           ▼
//!  installer at the SIGNED url ──(streamed, capped)──▶ stage_download: SHA-256 + size against
//!                                                     the SIGNED values, `.part` then rename
//!                                                                           │
//!  operator clicks Install ──▶ live_blocker(view) == None ──▶ re-hash ──▶ launch_installer
//! ```
//!
//! # What the signature covers, and why not just the file
//!
//! The Ed25519 signature is over `SIGNING_DOMAIN || payload`, where `payload` is the exact bytes
//! of a small JSON document naming the version, the minimum safe version and, per platform, the
//! installer's URL, size and SHA-256. Nothing outside `payload` is trusted: the envelope's other
//! fields only select the key and carry the bytes. Signing the metadata (rather than only the
//! installer, as minisign-per-file does) means the VERSION the anti-rollback check reads is
//! signed too, so a tampered feed cannot pair a new version number with an old installer, which is
//! the Sparkle CVE-2025-0509 class: an update whose content is not bound to what was validated.
//! The installer is then bound to the signature through its SHA-256.
//!
//! Verification order is fixed: size cap, envelope shape, format, key selection by `key_id`,
//! signature (`verify_strict`), and only THEN is the payload parsed. An unsigned payload is never
//! parsed, so a parser bug cannot be reached by an unsigned feed.
//!
//! # Anti-rollback
//!
//! An offered version is admitted only if it is strictly greater than the installed version AND
//! at least the floor, where the floor is the highest of: the compiled [`MIN_ACCEPTED_VERSION`],
//! the signed `min_version` of this feed, and the persisted ratchet (the highest `version` /
//! `min_version` of any feed this install has verified). The ratchet means a replayed, older but
//! validly signed feed is refused as a rollback instead of being offered.
//!
//! # What never happens
//!
//! * No network request at startup. Checks run only when the operator asks, off the UI thread.
//! * No apply or restart while anything is live ([`live_blocker`]), checked against host truth at
//!   the moment of Install, failing closed when the host cannot be asked.
//! * No partially downloaded file is ever treated as an update: bytes go to `*.part`, are hashed as
//!   they arrive, and are renamed into place only after size and hash match the signed values.
//!   The installed app is not touched until the operator-approved installer runs.
//! * No update state on audience outputs: this module only talks to the operator webview.

pub mod commands;
pub mod trust;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub use trust::UpdateTrust;

/// The feed envelope's `format` value; also the start of the signed message.
pub const FEED_FORMAT: &str = "selahcue-update-feed/1";
/// Domain separation: the signature is over `SIGNING_DOMAIN || payload`, so an updater signature
/// can never be replayed as an entitlement signature or vice versa, even under one key.
pub const SIGNING_DOMAIN: &[u8] = b"selahcue-update-feed/1\n";
/// Largest feed the client reads (the transport refuses anything bigger at the socket).
pub const MAX_FEED_BYTES: usize = 64 * 1024;
/// Largest decoded payload.
pub const MAX_PAYLOAD_BYTES: usize = 32 * 1024;
/// Largest installer the client will download, whatever the signed size says.
pub const MAX_UPDATE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Most platform targets a payload may list.
pub const MAX_TARGETS: usize = 8;
/// Compiled minimum: no update below this is ever admitted. Raise it in a release that must
/// never be downgraded past (docs/ops/UPDATER-KEY-CUSTODY.md, "minimum-version bump").
pub const MIN_ACCEPTED_VERSION: &str = "0.1.0";

/// Why an update was refused. `code()` is stable for the UI and tests; `message()` never quotes
/// feed bytes (only parsed versions, which the semver grammar restricts to `[0-9A-Za-z.-]`).
#[derive(Debug, Clone, PartialEq, Eq)]
// `Offline`/`DownloadFailed` are built by the network adapter, which `auto-update` compiles in.
#[cfg_attr(not(feature = "auto-update"), allow(dead_code))]
pub enum UpdateError {
    NotConfigured,
    NotInBuild,
    Offline,
    FeedTooLarge,
    FeedMalformed,
    UnsupportedFormat,
    SignatureMissing,
    UnknownKey,
    BadSignature,
    PayloadMalformed,
    VersionMalformed,
    NotNewer { offered: String, installed: String },
    BelowFloor { offered: String, floor: String },
    NoTargetForPlatform,
    TargetInvalid,
    PackageTooLarge,
    DownloadFailed,
    SizeMismatch,
    HashMismatch,
    Storage,
    Live(&'static str),
    LiveUnknown,
    WrongState,
    LaunchFailed,
}

impl UpdateError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::NotInBuild => "not_in_build",
            Self::Offline => "offline",
            Self::FeedTooLarge => "feed_too_large",
            Self::FeedMalformed => "feed_malformed",
            Self::UnsupportedFormat => "unsupported_format",
            Self::SignatureMissing => "signature_missing",
            Self::UnknownKey => "unknown_key",
            Self::BadSignature => "bad_signature",
            Self::PayloadMalformed => "payload_malformed",
            Self::VersionMalformed => "version_malformed",
            Self::NotNewer { .. } => "not_newer",
            Self::BelowFloor { .. } => "below_floor",
            Self::NoTargetForPlatform => "no_target",
            Self::TargetInvalid => "target_invalid",
            Self::PackageTooLarge => "package_too_large",
            Self::DownloadFailed => "download_failed",
            Self::SizeMismatch => "size_mismatch",
            Self::HashMismatch => "hash_mismatch",
            Self::Storage => "storage",
            Self::Live(_) => "live",
            Self::LiveUnknown => "live_unknown",
            Self::WrongState => "wrong_state",
            Self::LaunchFailed => "launch_failed",
        }
    }

    /// `true` for the refusals that mean "this update is not authentic or not acceptable", as
    /// opposed to "could not be fetched" or "not now". The UI shows these as a security failure.
    pub fn is_rejection(&self) -> bool {
        matches!(
            self,
            Self::FeedTooLarge
                | Self::FeedMalformed
                | Self::UnsupportedFormat
                | Self::SignatureMissing
                | Self::UnknownKey
                | Self::BadSignature
                | Self::PayloadMalformed
                | Self::VersionMalformed
                | Self::NotNewer { .. }
                | Self::BelowFloor { .. }
                | Self::TargetInvalid
                | Self::PackageTooLarge
                | Self::SizeMismatch
                | Self::HashMismatch
        )
    }

    pub fn message(&self) -> String {
        match self {
            Self::NotConfigured => "Updates are not configured in this build.".into(),
            Self::NotInBuild => "This build does not include the updater.".into(),
            Self::Offline => "Couldn't reach the update service. SelahCue works normally offline.".into(),
            Self::FeedTooLarge | Self::FeedMalformed | Self::UnsupportedFormat => {
                "The update information was not in a format this version accepts. Nothing was installed.".into()
            }
            Self::SignatureMissing => "The update is not signed. Nothing was installed.".into(),
            Self::UnknownKey => "The update is signed by a key this copy of SelahCue does not trust. Nothing was installed.".into(),
            Self::BadSignature => "The update's signature did not verify. Nothing was installed.".into(),
            Self::PayloadMalformed | Self::VersionMalformed | Self::TargetInvalid => {
                "The signed update information is invalid. Nothing was installed.".into()
            }
            Self::NotNewer { offered, installed } => format!(
                "Refused version {offered}: it is not newer than the installed {installed}."
            ),
            Self::BelowFloor { offered, floor } => format!(
                "Refused version {offered}: it is below the minimum safe version {floor} (downgrade protection)."
            ),
            Self::NoTargetForPlatform => "There is no update for this platform yet.".into(),
            Self::PackageTooLarge => "The update package is larger than this version allows. Nothing was installed.".into(),
            Self::DownloadFailed => "The download did not complete. The installed app is unchanged; try again.".into(),
            Self::SizeMismatch | Self::HashMismatch => {
                "The downloaded file does not match the signed update and was deleted. Nothing was installed.".into()
            }
            Self::Storage => "The update could not be saved on this computer. The installed app is unchanged.".into(),
            Self::Live(what) => format!("Not while live: {what}. Clear the output to install."),
            Self::LiveUnknown => "Couldn't confirm that nothing is live, so the update was not installed.".into(),
            Self::WrongState => "That update step isn't available right now.".into(),
            Self::LaunchFailed => "The installer could not be started. The installed app is unchanged.".into(),
        }
    }
}

// --- the feed -------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedEnvelope {
    format: String,
    key_id: String,
    payload: String,
    #[serde(default)]
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedPayload {
    schema: u32,
    channel: String,
    version: String,
    min_version: String,
    release_id: String,
    targets: BTreeMap<String, TargetEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetEntry {
    url: String,
    filename: String,
    size_bytes: u64,
    sha256: String,
}

/// A release whose metadata verified against a trusted key, for one platform target. Every field
/// came from the SIGNED payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedRelease {
    pub version: semver::Version,
    pub min_version: semver::Version,
    pub channel: String,
    pub release_id: String,
    pub target: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    pub key_id: String,
    pub development_key: bool,
}

/// Strict version grammar: `MAJOR.MINOR.PATCH[-pre]`, no build metadata (semver ignores it for
/// precedence, which would let two different builds compare equal).
pub fn parse_version(text: &str) -> Result<semver::Version, UpdateError> {
    let v = semver::Version::parse(text).map_err(|_| UpdateError::VersionMalformed)?;
    if !v.build.is_empty() || text.len() > 64 {
        return Err(UpdateError::VersionMalformed);
    }
    Ok(v)
}

fn b64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

fn hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// The publisher target name for the platform this binary was built for, matching
/// `scripts/installer_publication/manifest.py`'s `_TARGETS`.
pub fn current_target() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("macos-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("ubuntu-24.04-x64")
    } else {
        None
    }
}

/// The installer extension each target must carry.
fn extension_for(target: &str) -> Option<&'static str> {
    match target {
        "windows-x64" => Some("exe"),
        "macos-arm64" | "macos-x64" => Some("dmg"),
        "ubuntu-24.04-x64" => Some("deb"),
        _ => None,
    }
}

/// Verify a raw feed against `trust` and select `target`. See the module docs for the order.
pub fn verify_feed(
    raw: &[u8],
    trust: &UpdateTrust,
    target: &str,
) -> Result<SignedRelease, UpdateError> {
    use ed25519_dalek::{Signature, VerifyingKey};

    if raw.len() > MAX_FEED_BYTES {
        return Err(UpdateError::FeedTooLarge);
    }
    let envelope: FeedEnvelope =
        serde_json::from_slice(raw).map_err(|_| UpdateError::FeedMalformed)?;
    if envelope.format != FEED_FORMAT {
        return Err(UpdateError::UnsupportedFormat);
    }
    if envelope.signature.is_empty() {
        return Err(UpdateError::SignatureMissing);
    }
    let key = trust
        .by_key_id(&envelope.key_id)
        .ok_or(UpdateError::UnknownKey)?;
    let payload = b64(&envelope.payload).ok_or(UpdateError::FeedMalformed)?;
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(UpdateError::FeedTooLarge);
    }
    let sig_bytes: [u8; 64] = b64(&envelope.signature)
        .and_then(|s| s.try_into().ok())
        .ok_or(UpdateError::BadSignature)?;
    let verifying =
        VerifyingKey::from_bytes(&key.public_key).map_err(|_| UpdateError::BadSignature)?;
    let mut message = Vec::with_capacity(SIGNING_DOMAIN.len() + payload.len());
    message.extend_from_slice(SIGNING_DOMAIN);
    message.extend_from_slice(&payload);
    verifying
        .verify_strict(&message, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| UpdateError::BadSignature)?;

    // Signed from here on.
    let payload: FeedPayload =
        serde_json::from_slice(&payload).map_err(|_| UpdateError::PayloadMalformed)?;
    if payload.schema != 1
        || payload.targets.len() > MAX_TARGETS
        || payload.channel.is_empty()
        || payload.channel.len() > 32
        || payload.release_id.is_empty()
        || payload.release_id.len() > 128
    {
        return Err(UpdateError::PayloadMalformed);
    }
    let version = parse_version(&payload.version)?;
    let min_version = parse_version(&payload.min_version)?;
    if min_version > version {
        return Err(UpdateError::PayloadMalformed);
    }
    let entry = payload
        .targets
        .get(target)
        .ok_or(UpdateError::NoTargetForPlatform)?;
    let ext = extension_for(target).ok_or(UpdateError::NoTargetForPlatform)?;
    let sha256 = hex32(&entry.sha256).ok_or(UpdateError::TargetInvalid)?;
    let name_ok = entry.filename.len() <= 255
        && !entry.filename.contains(['/', '\\'])
        && entry
            .filename
            .rsplit_once('.')
            .is_some_and(|(_, e)| e == ext);
    if !name_ok || selahcue_cloud::transport::require_https_base_url(&entry.url).is_err() {
        return Err(UpdateError::TargetInvalid);
    }
    if entry.size_bytes == 0 || entry.size_bytes > MAX_UPDATE_BYTES {
        return Err(UpdateError::PackageTooLarge);
    }
    Ok(SignedRelease {
        version,
        min_version,
        channel: payload.channel,
        release_id: payload.release_id,
        target: target.to_owned(),
        url: entry.url.clone(),
        size_bytes: entry.size_bytes,
        sha256,
        key_id: key.key_id.clone(),
        development_key: key.development,
    })
}

/// The floor an offered version must reach: the highest of the compiled minimum, the persisted
/// ratchet and this feed's own signed `min_version`.
pub fn effective_floor(
    ratchet: Option<&semver::Version>,
    release: &SignedRelease,
) -> semver::Version {
    let mut floor =
        parse_version(MIN_ACCEPTED_VERSION).unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    for candidate in [ratchet, Some(&release.min_version)].into_iter().flatten() {
        if *candidate > floor {
            floor = candidate.clone();
        }
    }
    floor
}

/// Anti-rollback admission: strictly newer than installed, and at least `floor`.
pub fn admit(
    release: &SignedRelease,
    installed: &semver::Version,
    floor: &semver::Version,
) -> Result<(), UpdateError> {
    if release.version <= *installed {
        return Err(UpdateError::NotNewer {
            offered: release.version.to_string(),
            installed: installed.to_string(),
        });
    }
    if release.version < *floor {
        return Err(UpdateError::BelowFloor {
            offered: release.version.to_string(),
            floor: floor.to_string(),
        });
    }
    Ok(())
}

/// The ratchet value to persist after verifying `release`: never lower than `previous`.
pub fn next_ratchet(
    previous: Option<&semver::Version>,
    release: &SignedRelease,
) -> semver::Version {
    let mut out = release.version.clone();
    if let Some(p) = previous {
        if *p > out {
            out = p.clone();
        }
    }
    out
}

// --- the live guard -------------------------------------------------------------------------

/// Why an update must not be applied right now, or `None` when nothing is live. Reads HOST truth
/// (the same `OperatorView` the console renders from). Conservative on purpose: anything that
/// could be on an audience screen or running for a service blocks, including a blackout (the
/// operator deliberately holding a black screen mid-service) and any timer.
pub fn live_blocker(view: &selahcue_app::OperatorView) -> Option<&'static str> {
    if view.live_index.is_some() || view.live_free_text.is_some() {
        Some("a plan item is on the audience output")
    } else if view.live_scripture.is_some() {
        Some("scripture is on the audience output")
    } else if view.live_authored_id.is_some() {
        Some("a presentation slide is on the audience output")
    } else if view.blackout {
        Some("the output is blacked out")
    } else if view.timer.is_some() {
        Some("a timer is running")
    } else {
        None
    }
}

/// The live guard as a refusal: `None` only when host truth says nothing is live. Used by both
/// download and install, so the two cannot disagree about what "live" means.
pub fn download_refusal(live: Result<Option<&'static str>, ()>) -> Option<UpdateError> {
    match live {
        Ok(None) => None,
        Ok(Some(what)) => Some(UpdateError::Live(what)),
        Err(()) => Some(UpdateError::LiveUnknown),
    }
}

// --- staging --------------------------------------------------------------------------------

/// The network side, injected so tests can drive every failure without a socket.
pub trait UpdateFetch: Send + Sync {
    /// GET the feed (at most [`MAX_FEED_BYTES`]). `Err` means no response was obtained.
    fn fetch_feed(&self, url: &str) -> Result<Vec<u8>, UpdateError>;
    /// Stream `url` into `sink`, refusing more than `max_bytes`.
    fn download(&self, url: &str, sink: &mut dyn Write, max_bytes: u64)
        -> Result<u64, UpdateError>;
}

/// Hashes and counts what passes through, refusing a byte beyond `cap`.
struct HashingSink<'a, W: Write> {
    inner: W,
    hasher: Sha256,
    written: u64,
    cap: u64,
    progress: &'a dyn Fn(u64),
}

impl<W: Write> Write for HashingSink<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written.saturating_add(buf.len() as u64) > self.cap {
            return Err(std::io::Error::other("update exceeds its signed size"));
        }
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.written += n as u64;
        (self.progress)(self.written);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Create `dir` private to this user (0700 on Unix).
pub fn ensure_private_dir(dir: &Path) -> Result<(), UpdateError> {
    std::fs::create_dir_all(dir).map_err(|_| UpdateError::Storage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| UpdateError::Storage)?;
    }
    Ok(())
}

/// The local name of a staged installer: fixed by version and platform, never by the feed's
/// filename, so no feed field can choose a path.
pub fn staged_name(release: &SignedRelease) -> Option<String> {
    Some(format!(
        "selahcue-update-{}.{}",
        release.version,
        extension_for(&release.target)?
    ))
}

/// Remove leftovers of an interrupted download (`*.part`). Called when the updater is created.
pub fn sweep_partials(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(256) {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "part") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Download `release` into `dir`, verifying size and SHA-256 against the SIGNED values as bytes
/// arrive. On any failure the partial file is removed and no staged installer exists for this
/// version; the installed app is untouched throughout.
pub fn stage_download(
    dir: &Path,
    release: &SignedRelease,
    fetch: &dyn UpdateFetch,
    progress: &dyn Fn(u64),
) -> Result<PathBuf, UpdateError> {
    if release.size_bytes == 0 || release.size_bytes > MAX_UPDATE_BYTES {
        return Err(UpdateError::PackageTooLarge);
    }
    ensure_private_dir(dir)?;
    let name = staged_name(release).ok_or(UpdateError::NoTargetForPlatform)?;
    let part = dir.join(format!("{name}.part"));
    let finished = dir.join(&name);
    let _ = std::fs::remove_file(&finished);
    let result = (|| {
        let file = std::fs::File::create(&part).map_err(|_| UpdateError::Storage)?;
        let mut sink = HashingSink {
            inner: std::io::BufWriter::new(file),
            hasher: Sha256::new(),
            written: 0,
            cap: release.size_bytes,
            progress,
        };
        fetch.download(&release.url, &mut sink, release.size_bytes)?;
        sink.flush().map_err(|_| UpdateError::Storage)?;
        if sink.written != release.size_bytes {
            return Err(UpdateError::SizeMismatch);
        }
        let digest: [u8; 32] = sink.hasher.finalize().into();
        if digest != release.sha256 {
            return Err(UpdateError::HashMismatch);
        }
        let file = sink.inner.into_inner().map_err(|_| UpdateError::Storage)?;
        file.sync_all().map_err(|_| UpdateError::Storage)?;
        drop(file);
        std::fs::rename(&part, &finished).map_err(|_| UpdateError::Storage)
    })();
    match result {
        Ok(()) => Ok(finished),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Re-hash a staged installer immediately before handing it to the OS, so a file changed on disk
/// after the download verified is refused rather than run.
pub fn verify_staged(path: &Path, release: &SignedRelease) -> Result<(), UpdateError> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| UpdateError::Storage)?;
    if !meta.is_file() {
        return Err(UpdateError::Storage);
    }
    if meta.len() != release.size_bytes {
        return Err(UpdateError::SizeMismatch);
    }
    let mut file = std::fs::File::open(path).map_err(|_| UpdateError::Storage)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|_| UpdateError::Storage)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    if digest != release.sha256 {
        return Err(UpdateError::HashMismatch);
    }
    Ok(())
}

// --- persisted ratchet ----------------------------------------------------------------------

const RATCHET_FILE: &str = "ratchet.json";

#[derive(Serialize, Deserialize)]
struct RatchetRecord {
    floor: String,
}

pub fn load_ratchet(dir: &Path) -> Option<semver::Version> {
    let raw = std::fs::read(dir.join(RATCHET_FILE)).ok()?;
    if raw.len() > 1024 {
        return None;
    }
    let rec: RatchetRecord = serde_json::from_slice(&raw).ok()?;
    parse_version(&rec.floor).ok()
}

pub fn store_ratchet(dir: &Path, floor: &semver::Version) -> Result<(), UpdateError> {
    ensure_private_dir(dir)?;
    let raw = serde_json::to_vec(&RatchetRecord {
        floor: floor.to_string(),
    })
    .map_err(|_| UpdateError::Storage)?;
    let tmp = dir.join(format!("{RATCHET_FILE}.tmp"));
    std::fs::write(&tmp, raw).map_err(|_| UpdateError::Storage)?;
    std::fs::rename(&tmp, dir.join(RATCHET_FILE)).map_err(|_| UpdateError::Storage)
}

// --- handing the verified installer to the OS -------------------------------------------------

/// Starts the platform installer. Injected so the end-to-end test can observe the hand-off.
pub trait InstallerLauncher: Send + Sync {
    /// Start the installer for `path`. Returns `true` when the app should exit so the installer
    /// can replace it (Windows NSIS relaunches the new version itself).
    fn launch(&self, path: &Path, target: &str) -> Result<bool, UpdateError>;
}

/// The real launcher.
///
/// * Windows: the Tauri NSIS installer in passive mode (`/P`), told it is an update (`/UPDATE`)
///   and to relaunch the app afterwards (`/R`); the operator then exits so its files can be
///   replaced. This is the relaunch-on-new-version path of AC1.
/// * macOS: opens the verified DMG with the system (`open`); the operator drags the app in.
/// * Linux: opens the verified `.deb` with the system package installer (`xdg-open`), which asks
///   for the administrator password itself.
pub struct SystemLauncher;

impl InstallerLauncher for SystemLauncher {
    fn launch(&self, path: &Path, target: &str) -> Result<bool, UpdateError> {
        use std::process::{Command, Stdio};
        let mut command = match target {
            "windows-x64" => {
                let mut c = Command::new(path);
                c.args(["/P", "/UPDATE", "/R"]);
                c
            }
            "macos-arm64" | "macos-x64" => {
                let mut c = Command::new("/usr/bin/open");
                c.arg(path);
                c
            }
            "ubuntu-24.04-x64" => {
                let mut c = Command::new("xdg-open");
                c.arg(path);
                c
            }
            _ => return Err(UpdateError::NoTargetForPlatform),
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| UpdateError::LaunchFailed)?;
        Ok(target == "windows-x64")
    }
}

// --- the state machine the commands drive ---------------------------------------------------

/// What the About page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verified,
    Installing,
    Failed,
    Unavailable,
}

/// The `update_status` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateStatus {
    pub phase: Phase,
    pub installed_version: String,
    pub offered_version: Option<String>,
    pub size_bytes: Option<u64>,
    pub received_bytes: u64,
    pub error_code: Option<&'static str>,
    /// `true` when the failure is an authenticity/rollback rejection (shown as a security failure).
    pub rejected: bool,
    pub message: String,
    /// Why Install is refused right now, from host truth; `None` when nothing is live.
    pub live_blocker: Option<String>,
    /// This build trusts the development updater key (debug builds only).
    pub development_key: bool,
}

struct Inner {
    phase: Phase,
    release: Option<SignedRelease>,
    staged: Option<PathBuf>,
    received: u64,
    error: Option<UpdateError>,
    message: String,
}

/// The updater for one running operator. All network work happens in the caller's background
/// task; methods only lock briefly around state changes.
pub struct Updater {
    inner: std::sync::Mutex<Inner>,
    installed: semver::Version,
    trust: UpdateTrust,
    feed_url: Option<String>,
    target: Option<&'static str>,
    dir: Option<PathBuf>,
    fetch: Option<Box<dyn UpdateFetch>>,
    launcher: Box<dyn InstallerLauncher>,
}

impl Updater {
    /// Build the updater. Performs no network I/O. Sweeps leftovers of an interrupted download.
    pub fn new(
        installed: semver::Version,
        trust: UpdateTrust,
        feed_url: Option<String>,
        target: Option<&'static str>,
        dir: Option<PathBuf>,
        fetch: Option<Box<dyn UpdateFetch>>,
        launcher: Box<dyn InstallerLauncher>,
    ) -> Self {
        if let Some(d) = &dir {
            sweep_partials(d);
        }
        let unavailable = if fetch.is_none() {
            Some(UpdateError::NotInBuild)
        } else if trust.is_empty() || feed_url.is_none() || target.is_none() || dir.is_none() {
            Some(UpdateError::NotConfigured)
        } else {
            None
        };
        let (phase, message, error) = match unavailable {
            Some(e) => (Phase::Unavailable, e.message(), Some(e)),
            None => (
                Phase::Idle,
                "Check for updates when you're ready.".to_string(),
                None,
            ),
        };
        Updater {
            inner: std::sync::Mutex::new(Inner {
                phase,
                release: None,
                staged: None,
                received: 0,
                error,
                message,
            }),
            installed,
            trust,
            feed_url,
            target,
            dir,
            fetch,
            launcher,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn fail(&self, error: UpdateError) -> UpdateError {
        let mut inner = self.lock();
        inner.phase = Phase::Failed;
        inner.message = error.message();
        inner.error = Some(error.clone());
        error
    }

    /// Current state, with `live` (host truth, or why it couldn't be read) folded in.
    pub fn status(&self, live: Result<Option<&'static str>, ()>) -> UpdateStatus {
        let inner = self.lock();
        UpdateStatus {
            phase: inner.phase.clone(),
            installed_version: self.installed.to_string(),
            offered_version: inner.release.as_ref().map(|r| r.version.to_string()),
            size_bytes: inner.release.as_ref().map(|r| r.size_bytes),
            received_bytes: inner.received,
            error_code: inner.error.as_ref().map(UpdateError::code),
            rejected: inner.error.as_ref().is_some_and(UpdateError::is_rejection),
            message: inner.message.clone(),
            live_blocker: match live {
                Ok(b) => b.map(str::to_owned),
                Err(()) => Some(UpdateError::LiveUnknown.message()),
            },
            development_key: self.trust.trusts_development_key(),
        }
    }

    fn begin(&self, allowed: &[Phase], next: Phase) -> Result<(), UpdateError> {
        let mut inner = self.lock();
        if !allowed.contains(&inner.phase) {
            return Err(UpdateError::WrongState);
        }
        inner.phase = next;
        inner.error = None;
        Ok(())
    }

    /// Fetch and verify the feed. Blocking: run it off the UI thread.
    pub fn check(&self) -> Result<Option<semver::Version>, UpdateError> {
        let (Some(fetch), Some(url), Some(target), Some(dir)) = (
            self.fetch.as_deref(),
            self.feed_url.as_deref(),
            self.target,
            self.dir.as_deref(),
        ) else {
            return Err(UpdateError::NotConfigured);
        };
        self.begin(
            &[
                Phase::Idle,
                Phase::UpToDate,
                Phase::Available,
                Phase::Failed,
            ],
            Phase::Checking,
        )?;
        self.lock().message = "Checking for updates…".into();
        let raw = match fetch.fetch_feed(url) {
            Ok(raw) => raw,
            Err(e) => return Err(self.fail(e)),
        };
        let release = match verify_feed(&raw, &self.trust, target) {
            Ok(r) => r,
            Err(UpdateError::NoTargetForPlatform) => {
                let mut inner = self.lock();
                inner.phase = Phase::UpToDate;
                inner.release = None;
                inner.message = UpdateError::NoTargetForPlatform.message();
                return Ok(None);
            }
            Err(e) => return Err(self.fail(e)),
        };
        let ratchet = load_ratchet(dir);
        let floor = effective_floor(ratchet.as_ref(), &release);
        let admitted = admit(&release, &self.installed, &floor);
        // The signature verified, so this feed is authentic: raise the ratchet either way. A
        // later replay of an older signed feed is then refused as a rollback.
        let _ = store_ratchet(dir, &next_ratchet(ratchet.as_ref(), &release));
        match admitted {
            Ok(()) => {
                let version = release.version.clone();
                let mut inner = self.lock();
                inner.message = format!(
                    "Version {version} is available ({} MB).",
                    release.size_bytes.div_ceil(1_000_000)
                );
                inner.phase = Phase::Available;
                inner.release = Some(release);
                inner.staged = None;
                inner.received = 0;
                Ok(Some(version))
            }
            Err(UpdateError::NotNewer { .. }) if release.version == self.installed => {
                let mut inner = self.lock();
                inner.phase = Phase::UpToDate;
                inner.release = None;
                inner.message = format!("SelahCue {} is up to date.", self.installed);
                Ok(None)
            }
            Err(e) => {
                self.lock().release = None;
                Err(self.fail(e))
            }
        }
    }

    /// Download and verify the offered installer. Blocking: run it off the UI thread.
    pub fn download(&self) -> Result<(), UpdateError> {
        let (Some(fetch), Some(dir)) = (self.fetch.as_deref(), self.dir.as_deref()) else {
            return Err(UpdateError::NotConfigured);
        };
        self.begin(&[Phase::Available, Phase::Failed], Phase::Downloading)?;
        let release = {
            let mut inner = self.lock();
            inner.received = 0;
            inner.message = "Downloading…".into();
            inner.release.clone()
        };
        let Some(release) = release else {
            return Err(self.fail(UpdateError::WrongState));
        };
        let progress = |n: u64| self.lock().received = n;
        match stage_download(dir, &release, fetch, &progress) {
            Ok(path) => {
                let mut inner = self.lock();
                inner.phase = Phase::Verified;
                inner.staged = Some(path);
                inner.message = format!(
                    "Version {} is downloaded and verified. Install when nothing is live.",
                    release.version
                );
                Ok(())
            }
            Err(e) => {
                let err = self.fail(e);
                // Leave the release offered so the operator can retry the download.
                let mut inner = self.lock();
                inner.phase = Phase::Failed;
                Err(err)
            }
        }
    }

    /// Install: refuse while live (or when liveness is unknown), re-verify the staged file, then
    /// hand it to the OS. Returns whether the app should now exit.
    pub fn install(&self, live: Result<Option<&'static str>, ()>) -> Result<bool, UpdateError> {
        let (path, release) = {
            let inner = self.lock();
            if inner.phase != Phase::Verified {
                return Err(UpdateError::WrongState);
            }
            match (inner.staged.clone(), inner.release.clone()) {
                (Some(p), Some(r)) => (p, r),
                _ => return Err(UpdateError::WrongState),
            }
        };
        if let Some(refusal) = download_refusal(live) {
            return Err(refusal);
        }
        if let Err(e) = verify_staged(&path, &release) {
            let _ = std::fs::remove_file(&path);
            let err = self.fail(e);
            self.lock().staged = None;
            return Err(err);
        }
        self.lock().phase = Phase::Installing;
        match self.launcher.launch(&path, &release.target) {
            Ok(exit) => {
                self.lock().message = if exit {
                    "Installing… SelahCue will restart on the new version.".into()
                } else {
                    "The verified installer is open. Follow it to finish, then reopen SelahCue."
                        .into()
                };
                Ok(exit)
            }
            Err(e) => {
                let err = self.fail(e);
                // The staged, verified file is still good: allow another attempt.
                self.lock().phase = Phase::Verified;
                Err(err)
            }
        }
    }
}

// --- production network adapter -------------------------------------------------------------

/// The real fetcher over `selahcue-cloud`'s transport: HTTPS only, ring only, never follows a
/// redirect, OS trust store (DEC-019).
#[cfg(feature = "auto-update")]
pub struct CloudFetch;

#[cfg(feature = "auto-update")]
impl UpdateFetch for CloudFetch {
    fn fetch_feed(&self, url: &str) -> Result<Vec<u8>, UpdateError> {
        use selahcue_cloud::transport::{HttpTransport, ReqwestTransport};
        let transport = ReqwestTransport::new_with_response_limit(MAX_FEED_BYTES)
            .map_err(|_| UpdateError::Offline)?;
        let resp = transport.get(url, None).map_err(|_| UpdateError::Offline)?;
        if resp.status != 200 {
            return Err(UpdateError::Offline);
        }
        Ok(resp.body.into_bytes())
    }

    fn download(
        &self,
        url: &str,
        sink: &mut dyn Write,
        max_bytes: u64,
    ) -> Result<u64, UpdateError> {
        use selahcue_cloud::transport::ReqwestTransport;
        let transport = ReqwestTransport::new().map_err(|_| UpdateError::DownloadFailed)?;
        transport
            .download_to(
                url,
                sink,
                max_bytes,
                std::time::Duration::from_secs(DOWNLOAD_BUDGET_SECS),
            )
            .map_err(|_| UpdateError::DownloadFailed)
    }
}

#[cfg(feature = "auto-update")]
/// Whole-download budget. Generous for a slow church uplink (500 MB at ~1 MB/s); a stalled
/// download fails at this bound and leaves the installed app untouched.
pub const DOWNLOAD_BUDGET_SECS: u64 = 30 * 60;
