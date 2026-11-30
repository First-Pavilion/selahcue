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
    NotNewer {
        offered: String,
        installed: String,
    },
    BelowFloor {
        offered: String,
        floor: String,
    },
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
    /// The signed `issued_at` is older than [`MAX_FEED_AGE_SECS`], past its `expires_at`, or
    /// implausibly far in the future (freeze-attack protection).
    FeedStale,
    /// The signed `issued_at` is older than one this install has already verified.
    FeedOlderThanSeen,
    /// The signed `channel` is not this build's [`trust::UPDATE_CHANNEL`].
    ChannelMismatch,
    /// The anti-rollback record could not be written, so the update is not offered.
    RatchetUnwritable,
    /// The anti-rollback record exists but cannot be read or is damaged: fail closed.
    RatchetUnreadable,
    /// This platform is notify-only (macOS, Linux): the app never stages or opens the package.
    NotifyOnly,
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
            Self::FeedStale => "feed_stale",
            Self::FeedOlderThanSeen => "feed_older_than_seen",
            Self::ChannelMismatch => "channel_mismatch",
            Self::RatchetUnwritable => "ratchet_unwritable",
            Self::RatchetUnreadable => "ratchet_unreadable",
            Self::NotifyOnly => "notify_only",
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
                | Self::FeedStale
                | Self::FeedOlderThanSeen
                | Self::ChannelMismatch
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
            Self::FeedStale => "The update information is out of date (or this computer's clock is wrong), so it was not trusted. Check again later.".into(),
            Self::FeedOlderThanSeen => "The update information is older than information this computer has already seen, so it was refused (rollback protection).".into(),
            Self::ChannelMismatch => "The update is for a different release channel than this copy of SelahCue. Nothing was installed.".into(),
            Self::RatchetUnwritable => "SelahCue couldn't save its downgrade protection record on this computer, so the update was not offered. Check the disk, then try again.".into(),
            Self::RatchetUnreadable => "SelahCue's downgrade protection record on this computer is damaged, so no update was offered. Contact SelahCue support.".into(),
            Self::NotifyOnly => "On this platform SelahCue tells you about updates but doesn't install them. Download the new version from the SelahCue download page.".into(),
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
    /// When the publisher signed this feed, `YYYY-MM-DDTHH:MM:SSZ`.
    issued_at: String,
    /// Optional hard expiry, same format.
    #[serde(default)]
    expires_at: Option<String>,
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
    /// Signed issue time, Unix seconds.
    pub issued_at: i64,
    /// Signed expiry, Unix seconds.
    pub expires_at: Option<i64>,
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

/// Only Windows installs from inside the app. On macOS and Linux the updater is NOTIFY-ONLY:
/// it verifies the signed feed and shows that a newer version exists, but never stages or opens
/// the package. A `.deb` is reopened BY PATH by the system package installer, as root, minutes
/// later, so a same-user attacker could swap it after any re-hash: a root code-execution hand-off
/// this app cannot make safe. A DMG is reopened by Finder and Gatekeeper the same way. The
/// operator downloads those from the website, where the browser marks the file for Gatekeeper.
pub fn installs_in_app(target: &str) -> bool {
    target == "windows-x64"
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

/// Verify a raw feed against `trust` and select `target`, WITHOUT the freshness rule (tests and
/// the cross-language fixture; production uses [`verify_feed_at`]).
#[cfg(test)]
pub fn verify_feed(
    raw: &[u8],
    trust: &UpdateTrust,
    target: &str,
) -> Result<SignedRelease, UpdateError> {
    verify_inner(raw, trust, target, None)
}

/// Verify a raw feed against `trust`, apply the freshness rule at `now` (against the ratchet's
/// `last_issued`) BEFORE selecting `target`, then select it. So a stale feed is refused even
/// when it has no entry for this platform, instead of reading as "up to date".
pub fn verify_feed_at(
    raw: &[u8],
    trust: &UpdateTrust,
    target: &str,
    now: i64,
    last_issued: Option<i64>,
) -> Result<SignedRelease, UpdateError> {
    verify_inner(raw, trust, target, Some((now, last_issued)))
}

fn verify_inner(
    raw: &[u8],
    trust: &UpdateTrust,
    target: &str,
    fresh_at: Option<(i64, Option<i64>)>,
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
    // Only a matching channel is acted on (and only then can it raise the ratchet).
    if payload.channel != trust::UPDATE_CHANNEL {
        return Err(UpdateError::ChannelMismatch);
    }
    let version = parse_version(&payload.version)?;
    let min_version = parse_version(&payload.min_version)?;
    if min_version > version {
        return Err(UpdateError::PayloadMalformed);
    }
    let issued_at = parse_utc(&payload.issued_at).ok_or(UpdateError::PayloadMalformed)?;
    let expires_at = match payload.expires_at.as_deref() {
        None => None,
        Some(t) => Some(parse_utc(t).ok_or(UpdateError::PayloadMalformed)?),
    };
    if expires_at.is_some_and(|e| e <= issued_at) {
        return Err(UpdateError::PayloadMalformed);
    }
    if let Some((now, last_issued)) = fresh_at {
        freshness(issued_at, expires_at, now, last_issued)?;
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
        issued_at,
        expires_at,
    })
}

/// Oldest signed feed this client accepts (freeze-attack protection): the publisher must re-sign
/// the feed at least this often (docs/ops/UPDATER-KEY-CUSTODY.md, "Re-signing").
pub const MAX_FEED_AGE_SECS: i64 = 14 * 24 * 60 * 60;
/// Tolerance for a wrong local clock, applied to every time comparison.
pub const CLOCK_SKEW_SECS: i64 = 24 * 60 * 60;

/// Parse the strict UTC form `YYYY-MM-DDTHH:MM:SSZ` (RFC 3339, no fraction, no offset) into Unix
/// seconds. Anything else is `None`.
pub fn parse_utc(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = &text[r];
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days_in = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&mo)
        || d < 1
        || d > days_in[(mo - 1) as usize]
        || h > 23
        || mi > 59
        || se > 59
    {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let (yy, m) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
}

/// Seconds since the Unix epoch, from the system clock.
pub fn system_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Freshness (freeze-attack protection): refuse a feed signed more than [`MAX_FEED_AGE_SECS`]
/// ago, past its signed expiry, implausibly in the future, or older than the newest feed this
/// install has already verified (`last_issued`, from the ratchet).
#[cfg(test)]
pub fn check_fresh(
    release: &SignedRelease,
    now: i64,
    last_issued: Option<i64>,
) -> Result<(), UpdateError> {
    freshness(release.issued_at, release.expires_at, now, last_issued)
}

fn freshness(
    issued_at: i64,
    expires_at: Option<i64>,
    now: i64,
    last_issued: Option<i64>,
) -> Result<(), UpdateError> {
    if issued_at > now + CLOCK_SKEW_SECS
        || now - issued_at > MAX_FEED_AGE_SECS + CLOCK_SKEW_SECS
        || expires_at.is_some_and(|e| now > e + CLOCK_SKEW_SECS)
    {
        return Err(UpdateError::FeedStale);
    }
    if last_issued.is_some_and(|l| issued_at < l) {
        return Err(UpdateError::FeedOlderThanSeen);
    }
    Ok(())
}

/// The persisted anti-rollback record: the highest version and the newest `issued_at` of any
/// verified feed on this install's channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ratchet {
    pub floor: semver::Version,
    pub issued_at: i64,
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

/// The ratchet to persist after verifying `release`: never lower than `previous` in either field.
pub fn next_ratchet(previous: Option<&Ratchet>, release: &SignedRelease) -> Ratchet {
    let mut out = Ratchet {
        floor: release.version.clone(),
        issued_at: release.issued_at,
    };
    if let Some(p) = previous {
        if p.floor > out.floor {
            out.floor = p.floor.clone();
        }
        out.issued_at = out.issued_at.max(p.issued_at);
    }
    out
}

// --- the live guard -------------------------------------------------------------------------

/// Why an update must not be applied right now, or `None` when nothing is live. Reads HOST truth
/// (the same `OperatorView` the console renders from). Conservative on purpose: anything that
/// could be on an audience screen or running for a service blocks, including a blackout (the
/// operator deliberately holding a black screen mid-service) and any timer.
///
/// `transcribing` is the operator-local listening state (the STT session lives in this process,
/// not in the host's view); a pending `partial_transcript` in the view also counts.
pub fn live_blocker(view: &selahcue_app::OperatorView, transcribing: bool) -> Option<&'static str> {
    if view.live_index.is_some() || view.live_free_text.is_some() {
        Some("a plan item is on the audience output")
    } else if view.live_scripture.is_some() {
        Some("scripture is on the audience output")
    } else if view.live_authored_id.is_some() {
        Some("a presentation slide is on the audience output")
    } else if view.blackout {
        Some("the output is blacked out")
    // `timer` is the SELECTED timer's countdown; any other W3 timer with a countdown set
    // (running, paused or at TIME UP) counts too. An idle timer in the list does not.
    } else if view.timer.is_some() || view.timers.iter().any(|t| t.state.is_some()) {
        Some("a timer is running")
    } else if view.stage_message.is_some() {
        Some("a stage message is showing")
    } else if transcribing || view.partial_transcript.is_some() {
        Some("live transcription is running")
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
        Ok(()) => {
            remove_other_staged(dir, &name);
            Ok(finished)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// After a successful stage, delete every other `selahcue-update-*` file in `dir`, so older
/// verified installers do not accumulate (bounded disk use). The ratchet is never touched.
fn remove_other_staged(dir: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(256) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("selahcue-update-") && name != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Open a staged installer for the final re-hash: once, without following a symlink (Unix
/// `O_NOFOLLOW`), and on Windows with a share mode that denies writes and deletes for as long as
/// the returned handle lives. The caller keeps it open until the installer has been spawned.
fn open_staged(path: &Path) -> Result<std::fs::File, UpdateError> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ only: other opens may read (the installer's own image load) but no one
        // may write, rename or delete the file while we hold it.
        opts.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    opts.open(path).map_err(|_| UpdateError::Storage)
}

/// Re-hash a staged installer immediately before handing it to the OS, so a file changed on disk
/// after the download verified is refused rather than run. Hashes the SAME descriptor it opened
/// and returns it: the caller holds it through the spawn (see [`open_staged`]).
pub fn verify_staged(path: &Path, release: &SignedRelease) -> Result<std::fs::File, UpdateError> {
    let mut file = open_staged(path)?;
    let meta = file.metadata().map_err(|_| UpdateError::Storage)?;
    if !meta.is_file() {
        return Err(UpdateError::Storage);
    }
    if meta.len() != release.size_bytes {
        return Err(UpdateError::SizeMismatch);
    }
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
    Ok(file)
}

// --- persisted ratchet ----------------------------------------------------------------------

const RATCHET_FILE: &str = "ratchet.json";

#[derive(Serialize, Deserialize)]
struct RatchetRecord {
    floor: String,
    issued_at: i64,
}

/// The persisted ratchet. A MISSING file means no floor yet (`Ok(None)`). A file that exists but
/// cannot be read, is oversized or does not parse fails CLOSED (`RatchetUnreadable`): treating a
/// damaged record as absent would silently re-allow every rollback it was there to stop.
pub fn load_ratchet(dir: &Path) -> Result<Option<Ratchet>, UpdateError> {
    use std::io::Read as _;
    let file = match std::fs::File::open(dir.join(RATCHET_FILE)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UpdateError::RatchetUnreadable),
    };
    let mut raw = Vec::new();
    file.take(1025)
        .read_to_end(&mut raw)
        .map_err(|_| UpdateError::RatchetUnreadable)?;
    if raw.len() > 1024 {
        return Err(UpdateError::RatchetUnreadable);
    }
    let rec: RatchetRecord =
        serde_json::from_slice(&raw).map_err(|_| UpdateError::RatchetUnreadable)?;
    Ok(Some(Ratchet {
        floor: parse_version(&rec.floor).map_err(|_| UpdateError::RatchetUnreadable)?,
        issued_at: rec.issued_at,
    }))
}

/// fsync a directory so a rename inside it is durable (Unix; a no-op elsewhere).
fn sync_dir(dir: &Path) -> Result<(), UpdateError> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|_| UpdateError::Storage)?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub fn store_ratchet(dir: &Path, ratchet: &Ratchet) -> Result<(), UpdateError> {
    ensure_private_dir(dir)?;
    let raw = serde_json::to_vec(&RatchetRecord {
        floor: ratchet.floor.to_string(),
        issued_at: ratchet.issued_at,
    })
    .map_err(|_| UpdateError::Storage)?;
    let tmp = dir.join(format!("{RATCHET_FILE}.tmp"));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|_| UpdateError::Storage)?;
        f.write_all(&raw).map_err(|_| UpdateError::Storage)?;
        f.sync_all().map_err(|_| UpdateError::Storage)?;
    }
    sync_dir(dir)?;
    std::fs::rename(&tmp, dir.join(RATCHET_FILE)).map_err(|_| UpdateError::Storage)?;
    sync_dir(dir)
}

// --- handing the verified installer to the OS -------------------------------------------------

/// Starts the platform installer. Injected so the end-to-end test can observe the hand-off.
pub trait InstallerLauncher: Send + Sync {
    /// Start the installer for `path`. Returns `true` when the app should exit so the installer
    /// can replace it (Windows NSIS relaunches the new version itself).
    ///
    /// `held` is the verified, still-open handle from [`verify_staged`]; it stays open until this
    /// returns, so (on Windows) the file cannot be replaced between the re-hash and the spawn.
    fn launch(&self, path: &Path, target: &str, held: &std::fs::File) -> Result<bool, UpdateError>;
}

/// The real launcher.
///
/// * Windows: the Tauri NSIS installer in passive mode (`/P`), told it is an update (`/UPDATE`)
///   and to relaunch the app afterwards (`/R`); the operator then exits so its files can be
///   replaced. This is the relaunch-on-new-version path of AC1.
/// * macOS and Linux: nothing. Those platforms are notify-only ([`installs_in_app`]).
pub struct SystemLauncher;

impl InstallerLauncher for SystemLauncher {
    fn launch(
        &self,
        path: &Path,
        target: &str,
        _held: &std::fs::File,
    ) -> Result<bool, UpdateError> {
        use std::process::{Command, Stdio};
        let mut command = match target {
            "windows-x64" => {
                let mut c = Command::new(path);
                c.args(["/P", "/UPDATE", "/R"]);
                c
            }
            _ => return Err(UpdateError::NotifyOnly),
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
    /// This platform only announces updates (macOS, Linux); Download and Install never appear.
    pub notify_only: bool,
    /// Where to get the new version on a notify-only platform.
    pub download_page: Option<String>,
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
    /// Unix seconds; injected so freshness is testable (production: [`system_now`]).
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Updater {
    /// Replace the clock (tests).
    #[cfg(test)]
    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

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
            clock: Box::new(system_now),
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
            notify_only: self.target.is_some_and(|t| !installs_in_app(t)),
            download_page: trust::DOWNLOAD_PAGE_URL.map(str::to_owned),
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
        // A ratchet that exists but is damaged fails closed before anything is fetched.
        let ratchet = match load_ratchet(dir) {
            Ok(r) => r,
            Err(e) => return Err(self.fail(e)),
        };
        let raw = match fetch.fetch_feed(url) {
            Ok(raw) => raw,
            Err(e) => return Err(self.fail(e)),
        };
        // Freeze-attack protection runs inside, BEFORE target selection: a stale feed, or one
        // older than a feed already seen, is refused even when it lists no build for us.
        let release = match verify_feed_at(
            &raw,
            &self.trust,
            target,
            (self.clock)(),
            ratchet.as_ref().map(|r| r.issued_at),
        ) {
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
        let floor = effective_floor(ratchet.as_ref().map(|r| &r.floor), &release);
        let admitted = admit(&release, &self.installed, &floor);
        // The signature verified, the channel matched and the feed is fresh, so it is authentic:
        // raise the ratchet either way. A later replay of an older signed feed is then refused.
        // A feed verified with the DEVELOPMENT key (debug builds only) never touches the
        // persisted ratchet: it shares the app-data directory with release builds, and a dev feed
        // must not raise the floor a release install relies on.
        let stored = if release.development_key {
            Ok(())
        } else {
            store_ratchet(dir, &next_ratchet(ratchet.as_ref(), &release))
        };
        match admitted {
            // Offering an update the ratchet could not record would let the next run accept a
            // rollback this run refused; say why instead.
            Ok(()) if stored.is_err() => {
                self.lock().release = None;
                Err(self.fail(UpdateError::RatchetUnwritable))
            }
            Ok(()) => {
                let version = release.version.clone();
                let mut inner = self.lock();
                inner.message = if installs_in_app(&release.target) {
                    format!(
                        "Version {version} is available ({} MB).",
                        release.size_bytes.div_ceil(1_000_000)
                    )
                } else {
                    format!(
                        "Version {version} is available. Download it from the SelahCue download page and install it when nothing is live."
                    )
                };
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
        if !installs_in_app(&release.target) {
            // Notify-only platform: nothing is ever staged. Keep the notice offered.
            let mut inner = self.lock();
            inner.phase = Phase::Available;
            inner.message = UpdateError::NotifyOnly.message();
            return Err(UpdateError::NotifyOnly);
        }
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

    /// Install, step 1 (on the operator's click): refuse while live or when liveness is unknown,
    /// then move to `Installing` INSIDE the same lock, so a second concurrent click is refused
    /// (`WrongState`) instead of launching a second installer. Nothing is launched yet.
    pub fn begin_install(&self, live: Result<Option<&'static str>, ()>) -> Result<(), UpdateError> {
        let mut inner = self.lock();
        if inner.phase != Phase::Verified || inner.staged.is_none() || inner.release.is_none() {
            return Err(UpdateError::WrongState);
        }
        if let Some(refusal) = download_refusal(live) {
            return Err(refusal);
        }
        inner.phase = Phase::Installing;
        inner.error = None;
        inner.message = "Preparing to install…".into();
        Ok(())
    }

    /// Install, step 2 (moments later, after the page has shown "Installing"): re-check that
    /// nothing went live meanwhile, re-hash the held file, then hand it to the OS. Because the
    /// installer has not been started when liveness is re-checked, a service that started in the
    /// gap simply cancels the install: the app never exits, and the update stays installable.
    /// Returns whether the app should now exit.
    ///
    /// `live` is READ, not passed: it is called before the re-hash and again AFTER it, immediately
    /// before the launch, because hashing up to 2 GiB takes long enough for a service to start.
    pub fn finish_install(
        &self,
        live: impl Fn() -> Result<Option<&'static str>, ()>,
    ) -> Result<bool, UpdateError> {
        let (path, release) = {
            let inner = self.lock();
            if inner.phase != Phase::Installing {
                return Err(UpdateError::WrongState);
            }
            let (Some(path), Some(release)) = (inner.staged.clone(), inner.release.clone()) else {
                return Err(UpdateError::WrongState);
            };
            (path, release)
        };
        self.cancel_if_live(live())?;
        let held = match verify_staged(&path, &release) {
            Ok(file) => file,
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                let err = self.fail(e);
                self.lock().staged = None;
                return Err(err);
            }
        };
        // The last word before anything starts: read host truth again, after the re-hash.
        self.cancel_if_live(live())?;
        let launched = self.launcher.launch(&path, &release.target, &held);
        drop(held);
        match launched {
            Ok(exit) => {
                let mut inner = self.lock();
                // Handed off: the staged file is the installer's now. Clearing it makes any later
                // finish_install a WrongState, so one click launches at most one installer.
                inner.staged = None;
                inner.message = if exit {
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

    /// Cancel an `Installing` update because something is (or may be) live: back to Verified,
    /// still installable, with the reason. Nothing has been launched, so nothing exits.
    fn cancel_if_live(&self, live: Result<Option<&'static str>, ()>) -> Result<(), UpdateError> {
        let Some(refusal) = download_refusal(live) else {
            return Ok(());
        };
        let mut inner = self.lock();
        inner.phase = Phase::Verified;
        inner.message = format!(
            "The update was not installed: {}. It is still ready; install it when nothing is live.",
            match refusal {
                UpdateError::Live(what) => what,
                _ => "SelahCue couldn't confirm that nothing is live",
            }
        );
        inner.error = Some(refusal.clone());
        Err(refusal)
    }

    /// Both steps with one constant liveness reading (tests).
    #[cfg(test)]
    pub fn install(&self, live: Result<Option<&'static str>, ()>) -> Result<bool, UpdateError> {
        self.begin_install(live)?;
        self.finish_install(|| live)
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
