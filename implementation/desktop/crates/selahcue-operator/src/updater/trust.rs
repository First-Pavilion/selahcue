//! The updater's pinned Ed25519 public keys and its release configuration (FR-155, 86ak0qmza).
//!
//! # The two keys, and which builds trust which
//!
//! | key                               | debug build | release build |
//! |-----------------------------------|-------------|---------------|
//! | [`RELEASE_UPDATE_PUBLIC_KEYS`]    | trusted     | trusted       |
//! | [`DEV_UPDATE_PUBLIC_KEY`]         | trusted     | **never**     |
//!
//! The development key is a throwaway generated for building and testing this feature (owner
//! decision 2026-11-29 on 86ak0qmza). Its private half was never committed and is not held by
//! anyone as a release credential, so a release build must never trust it. Four controls say so,
//! each closing a different route:
//!
//! 1. **The `#[cfg(debug_assertions)]` on the code that adds it to the trust set** in
//!    [`trusted_keys`]. A release build has no code path that can return it.
//! 2. **The compile-time assertion below** that [`RELEASE_UPDATE_PUBLIC_KEYS`] does not contain
//!    it. Pasting the dev key into the release list (the realistic mistake when the owner adds the
//!    real key at the freeze) fails to compile in EVERY profile.
//! 3. **`release_build_never_trusts_the_development_key`** (tests.rs), which runs in the existing
//!    `cargo test --release` pass of this crate and asserts the dev key is trusted `iff`
//!    `debug_assertions`, through the same [`trusted_keys`] production calls.
//! 4. **The byte scan** (`scripts/dev_key_not_in_release.sh --operator`, run by CI's operator
//!    job): it parses [`DEV_UPDATE_PUBLIC_KEY`] out of this file and fails if those 32 bytes are in
//!    the linked RELEASE operator executable, with the debug executable as its positive control.
//!    That is the effect-level gate: it also catches `debug-assertions = true` in a release profile
//!    or `RUSTFLAGS`, which (1) and (3) cannot see.
//!
//! # What the owner sets for a release (see docs/ops/UPDATER-KEY-CUSTODY.md)
//!
//! * [`RELEASE_UPDATE_PUBLIC_KEYS`]: the raw 32-byte public half of the owner-held updater key.
//! * [`RELEASE_UPDATE_FEED_URL`]: the HTTPS URL of `update.json` next to `releases/current.json`.
//!
//! If either is missing, a release build reports updates as "not configured" and never makes a
//! network request for them. Nothing else changes.

/// Length of a raw Ed25519 public key.
pub const PUBLIC_KEY_BYTES: usize = 32;

/// The most updater keys this build trusts at once. Rotation needs two (outgoing and incoming);
/// the bound keeps the set from growing without limit.
pub const MAX_TRUSTED_UPDATE_KEYS: usize = 4;

/// The RELEASE updater public keys, in owner custody. `d5b81bea` signs the feed. `5cdf2677`
/// is an offline backup, trusted from the first public build so that losing the first key does not
/// strand installed copies. To rotate, add the new key and keep the outgoing one for the overlap
/// (docs/ops/UPDATER-KEY-CUSTODY.md). ClickUp 17tnw2bwh3e.
pub const RELEASE_UPDATE_PUBLIC_KEYS: &[[u8; PUBLIC_KEY_BYTES]] = &[
    // d5b81bea, signs the feed.
    [
        0x84, 0x32, 0x7e, 0x05, 0x26, 0x39, 0xeb, 0x72, 0x72, 0x21, 0xfa, 0x78, 0x51, 0x7a, 0xe8,
        0xf4, 0x7e, 0x48, 0x05, 0x5a, 0x95, 0x33, 0x7d, 0x5b, 0x63, 0xd9, 0x00, 0xd4, 0xbf, 0xbd,
        0xa4, 0x20,
    ],
    // 5cdf2677, offline backup.
    [
        0x04, 0x7e, 0x94, 0x67, 0x18, 0xf2, 0x58, 0xdc, 0x62, 0x16, 0x05, 0x85, 0x4c, 0xdd, 0x91,
        0x19, 0x31, 0x37, 0x0c, 0xb5, 0x6d, 0x3a, 0x3f, 0xf0, 0x80, 0x9d, 0xa4, 0x98, 0x89, 0xec,
        0x57, 0x4d,
    ],
];

/// Where a notify-only platform (macOS, Linux) sends the operator for the new version. Shown as
/// text on the About page.
pub const DOWNLOAD_PAGE_URL: Option<&str> = Some("https://selahcueapp.com/download");

/// The release update feed (`update.json`, published next to `releases/current.json`). HTTPS only
/// (checked at use). The client never follows a redirect, so this exact URL must serve the file.
pub const RELEASE_UPDATE_FEED_URL: Option<&str> =
    Some("https://selahcueapp.com/releases/update.json");

/// DEVELOPMENT updater public key (key_id `79bca3a3`). **Development only, never trusted by a
/// release build** (see the module documentation for the four controls). Throwaway: generated on
/// 2026-11-29 for building FR-155 before the owner's real key exists. The private half was not
/// committed and is not a release credential. Tests generate their own keys at run time and never
/// need this one's private half.
///
/// This constant is unconditionally DEFINED (so the compile-time assertion below can name it in
/// every profile), but only `#[cfg(debug_assertions)]` code USES it, so a release build emits no
/// copy of it. The byte scan checks exactly that.
pub const DEV_UPDATE_PUBLIC_KEY: [u8; PUBLIC_KEY_BYTES] = [
    0x67, 0xb9, 0xe0, 0x1a, 0xaf, 0xe0, 0x7d, 0xb2, 0x24, 0xfd, 0xd0, 0x46, 0x2c, 0x6c, 0x75, 0xb4,
    0x8e, 0x5a, 0xbd, 0x27, 0xdc, 0x75, 0xf2, 0x84, 0xba, 0x35, 0x1b, 0x82, 0xee, 0x11, 0x00, 0x6d,
];

/// The one place the development key is materialised in a binary: debug builds only.
#[cfg(debug_assertions)]
static DEV_UPDATE_PUBLIC_KEY_IN_IMAGE: [u8; PUBLIC_KEY_BYTES] = DEV_UPDATE_PUBLIC_KEY;

/// The development feed override is read from this variable in DEBUG builds only.
pub const DEV_FEED_URL_ENV: &str = "SELAHCUE_UPDATE_FEED_URL";

/// The release channel this build follows. A signed feed for any other channel is refused and
/// never raises the anti-rollback ratchet. The publisher reads this constant from this file
/// (`scripts/installer_publication/update_feed.py`), so the two cannot drift.
pub const UPDATE_CHANNEL: &str = "beta";

const fn same_key(a: &[u8; PUBLIC_KEY_BYTES], b: &[u8; PUBLIC_KEY_BYTES]) -> bool {
    let mut i = 0;
    while i < PUBLIC_KEY_BYTES {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// `true` when `keys` contains `key`. A `const fn` so the release-list checks run at compile time.
pub const fn contains_key(keys: &[[u8; PUBLIC_KEY_BYTES]], key: &[u8; PUBLIC_KEY_BYTES]) -> bool {
    let mut i = 0;
    while i < keys.len() {
        if same_key(&keys[i], key) {
            return true;
        }
        i += 1;
    }
    false
}

// Control (2): the development key can never be listed as a release key, in any profile.
const _: () = assert!(
    !contains_key(RELEASE_UPDATE_PUBLIC_KEYS, &DEV_UPDATE_PUBLIC_KEY),
    "the DEVELOPMENT updater key must never be listed in RELEASE_UPDATE_PUBLIC_KEYS (86ak0qmza)"
);
// The release list must fit the trust set, leaving room for the debug-only dev key.
const _: () = assert!(
    RELEASE_UPDATE_PUBLIC_KEYS.len() < MAX_TRUSTED_UPDATE_KEYS,
    "RELEASE_UPDATE_PUBLIC_KEYS exceeds MAX_TRUSTED_UPDATE_KEYS - 1"
);
// Rotation needs an overlap of two keys; a cap below 2 would make rotation unshippable.
const _: () = assert!(
    MAX_TRUSTED_UPDATE_KEYS >= 2,
    "updater trust set must hold >= 2 keys"
);

/// `key_id`: the first 8 lowercase hex characters of SHA-256 over the raw public key, the same
/// derivation the entitlement trust store uses (`selahcue-licensing/src/trust.rs`).
pub fn derive_key_id(public_key: &[u8; PUBLIC_KEY_BYTES]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(public_key);
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// One trusted key and its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedUpdateKey {
    pub key_id: String,
    pub public_key: [u8; PUBLIC_KEY_BYTES],
    /// `true` only for [`DEV_UPDATE_PUBLIC_KEY`], so the UI can say "development key".
    pub development: bool,
}

/// The keys an update feed may be signed by in THIS build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateTrust {
    keys: Vec<TrustedUpdateKey>,
}

impl UpdateTrust {
    /// A trust set over explicit keys. Tests use this with keys generated at run time; production
    /// uses [`trusted_keys`]. Duplicates are ignored and the set is capped at
    /// [`MAX_TRUSTED_UPDATE_KEYS`].
    pub fn from_keys(keys: &[([u8; PUBLIC_KEY_BYTES], bool)]) -> Self {
        let mut out: Vec<TrustedUpdateKey> = Vec::new();
        for (key, development) in keys {
            if out.len() >= MAX_TRUSTED_UPDATE_KEYS || out.iter().any(|k| &k.public_key == key) {
                continue;
            }
            out.push(TrustedUpdateKey {
                key_id: derive_key_id(key),
                public_key: *key,
                development: *development,
            });
        }
        UpdateTrust { keys: out }
    }

    pub fn by_key_id(&self, key_id: &str) -> Option<&TrustedUpdateKey> {
        self.keys.iter().find(|k| k.key_id == key_id)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[cfg(test)]
    pub fn contains(&self, key: &[u8; PUBLIC_KEY_BYTES]) -> bool {
        self.keys.iter().any(|k| &k.public_key == key)
    }

    pub fn trusts_development_key(&self) -> bool {
        self.keys.iter().any(|k| k.development)
    }
}

/// The keys compiled into this build: the release keys always, plus the development key in a
/// DEBUG build only (control 1).
pub fn trusted_keys() -> UpdateTrust {
    #[allow(unused_mut)] // a release build adds nothing below
    let mut keys: Vec<([u8; PUBLIC_KEY_BYTES], bool)> = RELEASE_UPDATE_PUBLIC_KEYS
        .iter()
        .map(|k| (*k, false))
        .collect();
    #[cfg(debug_assertions)]
    {
        // Read through a `static` (not the `const`), so the 32 bytes exist contiguously in the
        // debug image. The byte scan's positive control depends on it: a `const` copied into
        // the Vec can be lowered to immediate stores that a byte search never sees.
        keys.push((*std::hint::black_box(&DEV_UPDATE_PUBLIC_KEY_IN_IMAGE), true));
    }
    UpdateTrust::from_keys(&keys)
}

/// Where this build looks for the feed. A release build reads only [`RELEASE_UPDATE_FEED_URL`];
/// a debug build reads ONLY [`DEV_FEED_URL_ENV`] (no fallback), so a developer must point it at a test
/// feed. `env` is injected so the release arm is testable without touching the process env.
pub fn feed_url(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    feed_url_for(cfg!(debug_assertions), env)
}

/// [`feed_url`]'s decision with the profile as an argument, so both arms are tested in one run.
pub fn feed_url_for(debug_build: bool, env: impl Fn(&str) -> Option<String>) -> Option<String> {
    if debug_build {
        // A debug build never falls back to the release feed: it fetches only when a developer
        // points it at a feed explicitly, so a dev build cannot act on (or ratchet from) the
        // production feed by accident.
        return env(DEV_FEED_URL_ENV).filter(|u| !u.trim().is_empty());
    }
    RELEASE_UPDATE_FEED_URL.map(str::to_owned)
}
