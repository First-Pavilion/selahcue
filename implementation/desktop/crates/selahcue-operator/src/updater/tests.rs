//! FR-155 updater tests. Every key here is generated at test time; the development key's private
//! half is never needed (or held).
#![allow(clippy::unwrap_used)]

use super::trust::{self, trusted_keys, UpdateTrust, DEV_UPDATE_PUBLIC_KEY};
use super::*;
use ed25519_dalek::{Signer, SigningKey};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The one platform that installs in-app. macOS and Linux are notify-only (see below).
const TARGET: &str = "windows-x64";

fn fresh_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    SigningKey::from_bytes(&seed)
}

fn trust_of(keys: &[&SigningKey]) -> UpdateTrust {
    let raw: Vec<([u8; 32], bool)> = keys
        .iter()
        .map(|k| (k.verifying_key().to_bytes(), false))
        .collect();
    UpdateTrust::from_keys(&raw)
}

fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Unix seconds -> `YYYY-MM-DDTHH:MM:SSZ` (civil-from-days), the inverse of `parse_utc`.
fn format_utc(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

fn payload(version: &str, min_version: &str, installer: &[u8]) -> Vec<u8> {
    payload_at(version, min_version, installer, system_now())
}

fn payload_at(version: &str, min_version: &str, installer: &[u8], issued_at: i64) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "channel": "beta",
        "version": version,
        "min_version": min_version,
        "release_id": format!("r-{version}"),
        "issued_at": format_utc(issued_at),
        "targets": {
            TARGET: {
                "url": "https://downloads.selahcue.example/selahcue.exe",
                "filename": "SelahCue.exe",
                "size_bytes": installer.len(),
                "sha256": sha_hex(installer),
            }
        }
    }))
    .unwrap()
}

fn b64e(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A feed whose `payload` is signed by `signer` but which names `key_id_of`'s id.
fn feed_named(payload: &[u8], signer: &SigningKey, key_id_of: &SigningKey) -> Vec<u8> {
    let mut msg = SIGNING_DOMAIN.to_vec();
    msg.extend_from_slice(payload);
    let sig = signer.sign(&msg).to_bytes();
    serde_json::to_vec(&serde_json::json!({
        "format": FEED_FORMAT,
        "key_id": trust::derive_key_id(&key_id_of.verifying_key().to_bytes()),
        "payload": b64e(payload),
        "signature": b64e(&sig),
    }))
    .unwrap()
}

fn feed(payload: &[u8], key: &SigningKey) -> Vec<u8> {
    feed_named(payload, key, key)
}

fn v(s: &str) -> semver::Version {
    semver::Version::parse(s).unwrap()
}

// --- signatures ---------------------------------------------------------------------------

#[test]
fn a_correctly_signed_feed_verifies_and_carries_the_signed_values() {
    let key = fresh_key();
    let installer = b"installer bytes";
    let r = verify_feed(
        &feed(&payload("0.2.0", "0.1.0", installer), &key),
        &trust_of(&[&key]),
        TARGET,
    )
    .unwrap();
    assert_eq!(r.version, v("0.2.0"));
    assert_eq!(r.min_version, v("0.1.0"));
    assert_eq!(r.size_bytes, installer.len() as u64);
    assert_eq!(r.sha256, <[u8; 32]>::from(Sha256::digest(installer)));
    assert!(!r.development_key);
}

#[test]
fn an_invalid_signature_is_rejected() {
    let key = fresh_key();
    let mut env: serde_json::Value =
        serde_json::from_slice(&feed(&payload("0.2.0", "0.1.0", b"x"), &key)).unwrap();
    env["signature"] = b64e(&[0u8; 64]).into();
    let raw = serde_json::to_vec(&env).unwrap();
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::BadSignature)
    );
    env["signature"] = b64e(&[1u8; 12]).into(); // wrong length
    let raw = serde_json::to_vec(&env).unwrap();
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::BadSignature)
    );
}

#[test]
fn a_missing_signature_is_rejected() {
    let key = fresh_key();
    let mut env: serde_json::Value =
        serde_json::from_slice(&feed(&payload("0.2.0", "0.1.0", b"x"), &key)).unwrap();
    env["signature"] = "".into();
    let raw = serde_json::to_vec(&env).unwrap();
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::SignatureMissing)
    );
    env.as_object_mut().unwrap().remove("signature");
    let raw = serde_json::to_vec(&env).unwrap();
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::SignatureMissing)
    );
}

#[test]
fn a_feed_signed_by_a_non_pinned_key_is_rejected() {
    let trusted = fresh_key();
    let attacker = fresh_key();
    let p = payload("0.2.0", "0.1.0", b"x");
    // Honest about its key: the key is simply not trusted.
    assert_eq!(
        verify_feed(&feed(&p, &attacker), &trust_of(&[&trusted]), TARGET),
        Err(UpdateError::UnknownKey)
    );
    // Lies about its key: names the trusted key's id, signs with its own.
    assert_eq!(
        verify_feed(
            &feed_named(&p, &attacker, &trusted),
            &trust_of(&[&trusted]),
            TARGET
        ),
        Err(UpdateError::BadSignature)
    );
}

#[test]
fn a_bit_flipped_payload_fails_verification_at_every_byte() {
    let key = fresh_key();
    let p = payload("0.2.0", "0.1.0", b"x");
    let good = feed(&p, &key);
    let env: serde_json::Value = serde_json::from_slice(&good).unwrap();
    // Positive control first: the unmodified feed verifies.
    assert!(verify_feed(&good, &trust_of(&[&key]), TARGET).is_ok());
    for i in 0..p.len() {
        let mut flipped = p.clone();
        flipped[i] ^= 0x01;
        let mut e = env.clone();
        e["payload"] = b64e(&flipped).into();
        let raw = serde_json::to_vec(&e).unwrap();
        assert_eq!(
            verify_feed(&raw, &trust_of(&[&key]), TARGET),
            Err(UpdateError::BadSignature),
            "byte {i}"
        );
    }
}

#[test]
fn a_signature_without_the_domain_prefix_is_rejected() {
    let key = fresh_key();
    let p = payload("0.2.0", "0.1.0", b"x");
    let sig = key.sign(&p).to_bytes();
    let raw = serde_json::to_vec(&serde_json::json!({
        "format": FEED_FORMAT,
        "key_id": trust::derive_key_id(&key.verifying_key().to_bytes()),
        "payload": b64e(&p),
        "signature": b64e(&sig),
    }))
    .unwrap();
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::BadSignature)
    );
}

#[test]
fn malformed_and_foreign_envelopes_are_rejected_before_any_key_use() {
    let key = fresh_key();
    let t = trust_of(&[&key]);
    assert_eq!(
        verify_feed(b"not json", &t, TARGET),
        Err(UpdateError::FeedMalformed)
    );
    assert_eq!(
        verify_feed(&vec![b' '; MAX_FEED_BYTES + 1], &t, TARGET),
        Err(UpdateError::FeedTooLarge)
    );
    let mut env: serde_json::Value =
        serde_json::from_slice(&feed(&payload("0.2.0", "0.1.0", b"x"), &key)).unwrap();
    env["format"] = "selahcue-update-feed/2".into();
    assert_eq!(
        verify_feed(&serde_json::to_vec(&env).unwrap(), &t, TARGET),
        Err(UpdateError::UnsupportedFormat)
    );
    env["format"] = FEED_FORMAT.into();
    env["extra"] = "x".into();
    assert_eq!(
        verify_feed(&serde_json::to_vec(&env).unwrap(), &t, TARGET),
        Err(UpdateError::FeedMalformed)
    );
}

#[test]
fn signed_but_invalid_targets_are_rejected() {
    let key = fresh_key();
    let t = trust_of(&[&key]);
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("0.2.0", "0.1.0", b"x")).unwrap();
    p["targets"][TARGET]["url"] = "http://downloads.selahcue.example/x.deb".into();
    assert_eq!(
        verify_feed(&feed(&serde_json::to_vec(&p).unwrap(), &key), &t, TARGET),
        Err(UpdateError::TargetInvalid)
    );
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("0.2.0", "0.1.0", b"x")).unwrap();
    p["targets"][TARGET]["filename"] = "SelahCue.deb".into();
    assert_eq!(
        verify_feed(&feed(&serde_json::to_vec(&p).unwrap(), &key), &t, TARGET),
        Err(UpdateError::TargetInvalid)
    );
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("0.2.0", "0.1.0", b"x")).unwrap();
    p["targets"][TARGET]["size_bytes"] = (MAX_UPDATE_BYTES + 1).into();
    assert_eq!(
        verify_feed(&feed(&serde_json::to_vec(&p).unwrap(), &key), &t, TARGET),
        Err(UpdateError::PackageTooLarge)
    );
    assert_eq!(
        verify_feed(
            &feed(&payload("0.2.0", "0.1.0", b"x"), &key),
            &t,
            "ubuntu-24.04-x64"
        ),
        Err(UpdateError::NoTargetForPlatform)
    );
}

// --- versions -----------------------------------------------------------------------------

fn release(version: &str, min: &str) -> SignedRelease {
    let key = fresh_key();
    verify_feed(
        &feed(&payload(version, min, b"x"), &key),
        &trust_of(&[&key]),
        TARGET,
    )
    .unwrap()
}

#[test]
fn version_comparison_equal_lower_higher() {
    let installed = v("0.2.0");
    let floor = v("0.1.0");
    assert!(matches!(
        admit(&release("0.2.0", "0.1.0"), &installed, &floor),
        Err(UpdateError::NotNewer { .. })
    ));
    assert!(matches!(
        admit(&release("0.1.9", "0.1.0"), &installed, &floor),
        Err(UpdateError::NotNewer { .. })
    ));
    assert_eq!(
        admit(&release("0.2.1", "0.1.0"), &installed, &floor),
        Ok(())
    );
    // Pre-release precedence: 0.3.0-beta.1 < 0.3.0.
    assert!(matches!(
        admit(&release("0.3.0-beta.1", "0.1.0"), &v("0.3.0"), &floor),
        Err(UpdateError::NotNewer { .. })
    ));
}

#[test]
fn malformed_versions_are_rejected() {
    for bad in [
        "",
        "1.2",
        "v1.2.3",
        "1.2.3.4",
        "01.2.3",
        "1.2.3+build.5",
        " 1.2.3",
        "1.2.-3",
    ] {
        assert_eq!(
            parse_version(bad),
            Err(UpdateError::VersionMalformed),
            "{bad:?}"
        );
    }
    let key = fresh_key();
    let raw = feed(&payload("1.2", "0.1.0", b"x"), &key);
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::VersionMalformed)
    );
    let raw = feed(&payload("0.2.0", "0.3.0", b"x"), &key); // min above version: incoherent
    assert_eq!(
        verify_feed(&raw, &trust_of(&[&key]), TARGET),
        Err(UpdateError::PayloadMalformed)
    );
}

#[test]
fn the_floor_is_the_highest_of_compiled_minimum_ratchet_and_signed_minimum() {
    let r = release("0.4.0", "0.2.5");
    assert_eq!(effective_floor(None, &r), v("0.2.5"));
    assert_eq!(effective_floor(Some(&v("0.3.0")), &r), v("0.3.0"));
    let low = release("0.4.0", "0.0.1");
    assert_eq!(effective_floor(None, &low), v(MIN_ACCEPTED_VERSION));
    // Below the compiled minimum is refused even when newer than installed.
    let ancient = release("0.0.5", "0.0.1");
    assert!(matches!(
        admit(&ancient, &v("0.0.1"), &effective_floor(None, &ancient)),
        Err(UpdateError::BelowFloor { .. })
    ));
}

// --- the state machine --------------------------------------------------------------------

#[derive(Clone)]
struct FakeFetch {
    feed: Arc<Mutex<Result<Vec<u8>, UpdateError>>>,
    body: Arc<Mutex<Vec<u8>>>,
    /// Write this many bytes, then fail (an interrupted download).
    fail_after: Arc<Mutex<Option<usize>>>,
    feed_calls: Arc<AtomicUsize>,
    download_calls: Arc<AtomicUsize>,
}

impl FakeFetch {
    fn new(feed: Vec<u8>, body: Vec<u8>) -> Self {
        FakeFetch {
            feed: Arc::new(Mutex::new(Ok(feed))),
            body: Arc::new(Mutex::new(body)),
            fail_after: Arc::new(Mutex::new(None)),
            feed_calls: Arc::new(AtomicUsize::new(0)),
            download_calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl UpdateFetch for FakeFetch {
    fn fetch_feed(&self, _url: &str) -> Result<Vec<u8>, UpdateError> {
        self.feed_calls.fetch_add(1, Ordering::SeqCst);
        self.feed.lock().unwrap().clone()
    }
    fn download(&self, _url: &str, sink: &mut dyn Write, max: u64) -> Result<u64, UpdateError> {
        self.download_calls.fetch_add(1, Ordering::SeqCst);
        let body = self.body.lock().unwrap().clone();
        let cut = *self.fail_after.lock().unwrap();
        let n = cut.unwrap_or(body.len());
        selahcue_cloud::transport::copy_capped(&body[..n], sink, max, None)
            .map_err(|_| UpdateError::DownloadFailed)?;
        if cut.is_some() {
            return Err(UpdateError::DownloadFailed);
        }
        Ok(n as u64)
    }
}

/// Each launch: the path handed to the OS and the bytes it held at that moment.
type Launches = Arc<Mutex<Vec<(PathBuf, Vec<u8>)>>>;

#[derive(Clone, Default)]
struct FakeLauncher {
    launched: Launches,
}

impl InstallerLauncher for FakeLauncher {
    fn launch(
        &self,
        path: &Path,
        _target: &str,
        _held: &std::fs::File,
    ) -> Result<bool, UpdateError> {
        self.launched
            .lock()
            .unwrap()
            .push((path.to_path_buf(), std::fs::read(path).unwrap()));
        Ok(true)
    }
}

struct Rig {
    updater: Updater,
    fetch: FakeFetch,
    launcher: FakeLauncher,
    dir: tempfile::TempDir,
}

fn rig(installed: &str, feed_bytes: Vec<u8>, body: Vec<u8>, key: &SigningKey) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    rig_in(dir, installed, feed_bytes, body, key)
}

fn rig_in(
    dir: tempfile::TempDir,
    installed: &str,
    feed_bytes: Vec<u8>,
    body: Vec<u8>,
    key: &SigningKey,
) -> Rig {
    let fetch = FakeFetch::new(feed_bytes, body);
    let launcher = FakeLauncher::default();
    let updater = Updater::new(
        v(installed),
        trust_of(&[key]),
        Some("https://downloads.selahcue.example/update.json".into()),
        Some(TARGET),
        Some(dir.path().to_path_buf()),
        Some(Box::new(fetch.clone())),
        Box::new(launcher.clone()),
    );
    Rig {
        updater,
        fetch,
        launcher,
        dir,
    }
}

const NOTHING_LIVE: Result<Option<&'static str>, ()> = Ok(None);

#[test]
fn end_to_end_a_signed_newer_update_is_checked_downloaded_verified_and_handed_to_the_installer() {
    let key = fresh_key();
    let installer = b"a real signed test artefact".repeat(1000);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer.clone(),
        &key,
    );
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Idle);
    assert_eq!(r.updater.check(), Ok(Some(v("0.2.0"))));
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Available);
    r.updater.download().unwrap();
    let st = r.updater.status(NOTHING_LIVE);
    assert_eq!(st.phase, Phase::Verified);
    assert_eq!(st.received_bytes, installer.len() as u64);
    assert_eq!(r.updater.install(NOTHING_LIVE), Ok(true));
    let launched = r.launcher.launched.lock().unwrap().clone();
    assert_eq!(
        launched.len(),
        1,
        "the installer was handed to the OS exactly once"
    );
    assert_eq!(
        launched[0].1, installer,
        "the handed-off file is byte-identical to the signed artefact"
    );
    assert!(launched[0].0.starts_with(r.dir.path()));
}

#[test]
fn a_bit_flipped_installer_is_deleted_and_never_handed_off() {
    let key = fresh_key();
    let installer = b"installer".repeat(100);
    let mut tampered = installer.clone();
    tampered[17] ^= 0x80;
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        tampered,
        &key,
    );
    r.updater.check().unwrap();
    assert_eq!(r.updater.download(), Err(UpdateError::HashMismatch));
    assert_eq!(
        std::fs::read_dir(r.dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "exe" || x == "part")
            })
            .count(),
        0,
        "no staged or partial file remains"
    );
    assert_eq!(
        r.updater.install(NOTHING_LIVE),
        Err(UpdateError::WrongState)
    );
    assert!(r.launcher.launched.lock().unwrap().is_empty());
    let st = r.updater.status(NOTHING_LIVE);
    assert!(
        st.rejected && st.error_code == Some("hash_mismatch"),
        "surfaced, not silent: {st:?}"
    );
}

#[test]
fn a_file_changed_after_verification_is_refused_at_install() {
    let key = fresh_key();
    let installer = b"installer".repeat(100);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer.clone(),
        &key,
    );
    r.updater.check().unwrap();
    r.updater.download().unwrap();
    let staged = r
        .dir
        .path()
        .join(staged_name(&release("0.2.0", "0.1.0")).unwrap());
    let mut swapped = installer.clone();
    swapped[0] ^= 1;
    std::fs::write(&staged, swapped).unwrap();
    assert_eq!(
        r.updater.install(NOTHING_LIVE),
        Err(UpdateError::HashMismatch)
    );
    assert!(r.launcher.launched.lock().unwrap().is_empty());
}

#[test]
fn a_short_or_long_body_is_refused() {
    let key = fresh_key();
    let installer = b"installer".repeat(100);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer[..10].to_vec(),
        &key,
    );
    r.updater.check().unwrap();
    assert_eq!(r.updater.download(), Err(UpdateError::SizeMismatch));
    let mut long = installer.clone();
    long.push(0);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        long,
        &key,
    );
    r.updater.check().unwrap();
    assert_eq!(r.updater.download(), Err(UpdateError::DownloadFailed));
}

#[test]
fn rejected_feeds_are_surfaced_and_offer_nothing() {
    let key = fresh_key();
    let other = fresh_key();
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &other),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Err(UpdateError::UnknownKey));
    let st = r.updater.status(NOTHING_LIVE);
    assert_eq!(st.phase, Phase::Failed);
    assert!(st.rejected && st.offered_version.is_none(), "{st:?}");
    assert_eq!(r.updater.download(), Err(UpdateError::WrongState));
    assert_eq!(
        r.fetch.download_calls.load(Ordering::SeqCst),
        0,
        "nothing was downloaded for a rejected feed"
    );
}

#[test]
fn equal_version_reports_up_to_date_and_lower_is_a_rollback_refusal() {
    let key = fresh_key();
    let r = rig(
        "0.2.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Ok(None));
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::UpToDate);
    let r = rig(
        "0.2.0",
        feed(&payload("0.1.5", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    assert!(matches!(
        r.updater.check(),
        Err(UpdateError::NotNewer { .. })
    ));
    assert!(r.updater.status(NOTHING_LIVE).rejected);
}

#[test]
fn a_replayed_older_signed_feed_is_refused_as_a_downgrade_below_the_ratchet() {
    // Installed 0.1.0. The owner shipped 0.3.0 with min_version 0.2.5 because 0.2.0 is known
    // vulnerable. An attacker later replays the old, validly signed 0.2.0 feed.
    let key = fresh_key();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let r = rig_in(
        dir,
        "0.1.0",
        feed(&payload("0.3.0", "0.2.5", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Ok(Some(v("0.3.0"))));
    assert_eq!(
        load_ratchet(&path).unwrap().map(|r| r.floor),
        Some(v("0.3.0"))
    );
    *r.fetch.feed.lock().unwrap() = Ok(feed(&payload("0.2.0", "0.1.0", b"x"), &key));
    match r.updater.check() {
        Err(UpdateError::BelowFloor { offered, floor }) => {
            assert_eq!((offered.as_str(), floor.as_str()), ("0.2.0", "0.3.0"));
        }
        other => panic!("expected a rollback refusal, got {other:?}"),
    }
    // A fresh process reads the persisted ratchet: still refused.
    let r2 = rig_in(
        r.dir,
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    assert!(matches!(
        r2.updater.check(),
        Err(UpdateError::BelowFloor { .. })
    ));
}

#[test]
fn the_signed_minimum_alone_refuses_a_known_vulnerable_release() {
    let key = fresh_key();
    // A feed that offers 0.2.0 but says nothing below 0.2.5 is safe is incoherent and refused;
    // the reachable case is the ratchet above, and the compiled floor test.
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.2.5", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Err(UpdateError::PayloadMalformed));
}

// --- offline-first ------------------------------------------------------------------------

#[test]
fn creating_the_updater_makes_no_network_request_and_offline_is_not_fatal() {
    let key = fresh_key();
    let r = rig("0.1.0", Vec::new(), Vec::new(), &key);
    assert_eq!(
        r.fetch.feed_calls.load(Ordering::SeqCst),
        0,
        "startup never checks for updates"
    );
    *r.fetch.feed.lock().unwrap() = Err(UpdateError::Offline);
    assert_eq!(r.updater.check(), Err(UpdateError::Offline));
    let st = r.updater.status(NOTHING_LIVE);
    assert_eq!(
        (st.phase, st.error_code, st.rejected),
        (Phase::Failed, Some("offline"), false)
    );
    // It can be retried, and nothing was staged.
    *r.fetch.feed.lock().unwrap() = Ok(feed(&payload("0.2.0", "0.1.0", b"x"), &key));
    assert_eq!(r.updater.check(), Ok(Some(v("0.2.0"))));
}

#[test]
fn an_unconfigured_build_is_unavailable_and_never_fetches() {
    let fetch = FakeFetch::new(Vec::new(), Vec::new());
    let u = Updater::new(
        v("0.1.0"),
        UpdateTrust::default(),
        Some("https://x.example/update.json".into()),
        Some(TARGET),
        Some(std::env::temp_dir()),
        Some(Box::new(fetch.clone())),
        Box::new(FakeLauncher::default()),
    );
    assert_eq!(u.status(NOTHING_LIVE).phase, Phase::Unavailable);
    assert_eq!(u.check(), Err(UpdateError::WrongState));
    assert_eq!(fetch.feed_calls.load(Ordering::SeqCst), 0);
    let u = Updater::new(
        v("0.1.0"),
        UpdateTrust::default(),
        None,
        None,
        None,
        None,
        Box::new(SystemLauncher),
    );
    assert_eq!(u.status(NOTHING_LIVE).error_code, Some("not_in_build"));
}

// --- interrupted downloads ----------------------------------------------------------------

#[test]
fn an_interrupted_download_leaves_no_partial_file_and_can_be_retried() {
    let key = fresh_key();
    let installer = b"installer".repeat(1000);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer.clone(),
        &key,
    );
    r.updater.check().unwrap();
    *r.fetch.fail_after.lock().unwrap() = Some(installer.len() / 2);
    assert_eq!(r.updater.download(), Err(UpdateError::DownloadFailed));
    let leftovers: Vec<_> = std::fs::read_dir(r.dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        leftovers.iter().all(|n| n == "ratchet.json"),
        "{leftovers:?}"
    );
    assert_eq!(
        r.updater.install(NOTHING_LIVE),
        Err(UpdateError::WrongState)
    );
    *r.fetch.fail_after.lock().unwrap() = None;
    r.updater.download().unwrap();
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Verified);
}

#[test]
fn a_partial_file_from_a_crashed_run_is_swept_and_never_installed() {
    let dir = tempfile::tempdir().unwrap();
    let crashed = dir.path().join("selahcue-update-0.2.0.deb.part");
    std::fs::write(&crashed, b"half").unwrap();
    let key = fresh_key();
    let r = rig_in(dir, "0.1.0", Vec::new(), Vec::new(), &key);
    assert!(!crashed.exists());
    assert_eq!(
        r.updater.install(NOTHING_LIVE),
        Err(UpdateError::WrongState)
    );
}

// --- the live guard -----------------------------------------------------------------------

fn demo_view() -> selahcue_app::OperatorView {
    crate::demo_shell().view()
}

#[test]
fn nothing_live_in_a_fresh_demo_and_each_live_signal_blocks() {
    let idle = demo_view();
    assert_eq!(
        live_blocker(&idle, false),
        None,
        "positive control: a fresh console is not live"
    );
    let mut cases: Vec<(&str, selahcue_app::OperatorView)> = Vec::new();
    let mut x = idle.clone();
    x.live_index = Some(0);
    cases.push(("live_index", x));
    let mut x = idle.clone();
    x.live_free_text = Some("t".into());
    cases.push(("live_free_text", x));
    let mut x = idle.clone();
    x.live_scripture = Some("John 3:16".into());
    cases.push(("live_scripture", x));
    let mut x = idle.clone();
    x.live_authored_id = Some(7);
    cases.push(("live_authored_id", x));
    let mut x = idle.clone();
    x.blackout = true;
    cases.push(("blackout", x));
    let shell = crate::demo_shell();
    cases.push(("timer", shell.start_timer(300)));
    for (name, view) in cases {
        assert!(
            live_blocker(&view, false).is_some(),
            "{name} must block an update"
        );
    }
}

#[test]
fn going_live_for_real_blocks_install_and_clearing_allows_it() {
    let shell = crate::demo_shell();
    let id = shell.view().items[0].id;
    shell.select(id);
    let live = shell.go_live();
    assert!(
        live.live_index.is_some(),
        "premise: the demo really went live"
    );
    let key = fresh_key();
    let installer = b"i".repeat(64);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer,
        &key,
    );
    r.updater.check().unwrap();
    r.updater.download().unwrap();
    let blocked = r.updater.install(Ok(live_blocker(&live, false)));
    assert!(matches!(blocked, Err(UpdateError::Live(_))), "{blocked:?}");
    assert_eq!(
        r.updater.install(Err(())),
        Err(UpdateError::LiveUnknown),
        "fails closed when the host can't be asked"
    );
    assert!(
        r.launcher.launched.lock().unwrap().is_empty(),
        "never applied while live"
    );
    assert_eq!(
        r.updater.status(Ok(live_blocker(&live, false))).phase,
        Phase::Verified,
        "still installable later"
    );
    let cleared = demo_view();
    assert_eq!(
        r.updater.install(Ok(live_blocker(&cleared, false))),
        Ok(true)
    );
}

// --- trust configuration ------------------------------------------------------------------

#[test]
fn release_build_never_trusts_the_development_key() {
    let t = trusted_keys();
    assert_eq!(
        t.contains(&DEV_UPDATE_PUBLIC_KEY),
        cfg!(debug_assertions),
        "the development updater key is trusted iff this is a debug build"
    );
    assert_eq!(t.trusts_development_key(), cfg!(debug_assertions));
    for k in trust::RELEASE_UPDATE_PUBLIC_KEYS {
        assert!(
            t.contains(k),
            "every release key is trusted in every profile"
        );
    }
}

#[test]
fn the_development_key_id_is_stable() {
    assert_eq!(trust::derive_key_id(&DEV_UPDATE_PUBLIC_KEY), "79bca3a3");
    assert!(!trust::contains_key(
        trust::RELEASE_UPDATE_PUBLIC_KEYS,
        &DEV_UPDATE_PUBLIC_KEY
    ));
    assert!(
        trust::contains_key(&[DEV_UPDATE_PUBLIC_KEY], &DEV_UPDATE_PUBLIC_KEY),
        "positive control"
    );
}

#[test]
fn the_release_keys_are_the_owner_key_and_its_backup() {
    let ids: Vec<String> = trust::RELEASE_UPDATE_PUBLIC_KEYS
        .iter()
        .map(trust::derive_key_id)
        .collect();
    assert_eq!(ids, ["d5b81bea", "5cdf2677"]);
    for key in trust::RELEASE_UPDATE_PUBLIC_KEYS {
        assert!(ed25519_dalek::VerifyingKey::from_bytes(key).is_ok_and(|k| !k.is_weak()));
    }
}

#[test]
fn the_release_feed_and_download_page_are_the_production_website() {
    assert_eq!(
        trust::RELEASE_UPDATE_FEED_URL,
        Some("https://selahcueapp.com/releases/update.json")
    );
    assert_eq!(
        trust::DOWNLOAD_PAGE_URL,
        Some("https://selahcueapp.com/download")
    );
}

#[test]
fn a_release_build_ignores_the_development_feed_override() {
    let env = |name: &str| {
        (name == trust::DEV_FEED_URL_ENV).then(|| "https://dev.example/update.json".to_string())
    };
    assert_eq!(
        trust::feed_url_for(false, env),
        trust::RELEASE_UPDATE_FEED_URL.map(str::to_owned)
    );
    assert_eq!(
        trust::feed_url_for(true, |_| None),
        None,
        "a debug build never falls back to the release feed"
    );
    assert_eq!(
        trust::feed_url_for(true, env).as_deref(),
        Some("https://dev.example/update.json")
    );
    assert_eq!(
        trust::feed_url(env).is_some_and(|u| u.contains("dev.example")),
        cfg!(debug_assertions)
    );
}

#[test]
fn the_trust_set_is_bounded_and_deduplicated() {
    let keys: Vec<([u8; 32], bool)> = (0..10u8)
        .map(|i| ([i; 32], false))
        .chain([([0; 32], false)])
        .collect();
    let t = UpdateTrust::from_keys(&keys);
    assert_eq!(t.len(), trust::MAX_TRUSTED_UPDATE_KEYS);
}

#[test]
fn a_debug_build_accepts_a_feed_signed_by_the_development_key_id_only_with_its_real_signature() {
    // We do not hold the dev private key, so a feed naming its id can only fail verification.
    let attacker = fresh_key();
    let p = payload("0.2.0", "0.1.0", b"x");
    let mut env: serde_json::Value = serde_json::from_slice(&feed(&p, &attacker)).unwrap();
    env["key_id"] = trust::derive_key_id(&DEV_UPDATE_PUBLIC_KEY).into();
    let raw = serde_json::to_vec(&env).unwrap();
    let expected = if cfg!(debug_assertions) {
        UpdateError::BadSignature
    } else {
        UpdateError::UnknownKey
    };
    assert_eq!(verify_feed(&raw, &trusted_keys(), TARGET), Err(expected));
}

// --- cross-language contract --------------------------------------------------------------

/// The Python publisher (`update_feed.py`, openssl Ed25519) and this verifier agree on the wire
/// format: a feed it signed verifies here and names the installer by its SHA-256.
#[test]
fn a_feed_signed_by_the_python_publisher_verifies_here() {
    let fx: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/python_signed_feed.json")).unwrap();
    let pk = hex32(fx["public_key_hex"].as_str().unwrap()).unwrap();
    let t = UpdateTrust::from_keys(&[(pk, false)]);
    let raw = fx["feed"].as_str().unwrap().as_bytes();
    let r = verify_feed(raw, &t, "ubuntu-24.04-x64").unwrap();
    assert_eq!(
        (r.version.to_string(), r.min_version.to_string()),
        ("0.2.0".into(), "0.1.0".into())
    );
    let installer = fx["installer_text"].as_str().unwrap().as_bytes().to_vec();
    assert_eq!(r.sha256, <[u8; 32]>::from(Sha256::digest(&installer)));
    // And it is rejected by this build's real trust set (the fixture key is test only).
    assert_eq!(
        verify_feed(raw, &trusted_keys(), "ubuntu-24.04-x64"),
        Err(UpdateError::UnknownKey)
    );
}

// --- security review round 1 (freshness, channel, ratchet write, live, TOCTOU, races) --------

#[test]
fn parse_utc_is_strict_and_correct() {
    assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_utc("2026-11-30T12:00:00Z"), Some(1_796_040_000));
    assert_eq!(parse_utc("2024-02-29T23:59:59Z"), Some(1_709_251_199));
    for bad in [
        "2026-02-29T00:00:00Z",
        "2026-11-30 12:00:00Z",
        "2026-11-30T12:00:00+00:00",
        "2026-11-30T12:00:00.5Z",
        "2026-13-01T00:00:00Z",
        "2026-11-30T24:00:00Z",
        "",
        "+026-11-30T12:00:00Z",
    ] {
        assert_eq!(parse_utc(bad), None, "{bad:?}");
    }
    let t = system_now();
    assert_eq!(parse_utc(&format_utc(t)), Some(t), "round trip");
}

fn feed_issued(key: &SigningKey, version: &str, issued_at: i64, installer: &[u8]) -> Vec<u8> {
    feed(&payload_at(version, "0.1.0", installer, issued_at), key)
}

#[test]
fn a_feed_older_than_the_maximum_age_is_refused_as_out_of_date() {
    let key = fresh_key();
    let now = 1_796_040_000;
    let fresh_enough = now - MAX_FEED_AGE_SECS + 60;
    let r = rig(
        "0.1.0",
        feed_issued(&key, "0.2.0", fresh_enough, b"x"),
        b"x".to_vec(),
        &key,
    );
    let r = Rig {
        updater: r.updater.with_clock(move || now),
        ..r
    };
    assert_eq!(
        r.updater.check(),
        Ok(Some(v("0.2.0"))),
        "positive control: 13 days 23 hours old is accepted"
    );

    let stale = now - MAX_FEED_AGE_SECS - CLOCK_SKEW_SECS - 1;
    let r = rig(
        "0.1.0",
        feed_issued(&key, "0.2.0", stale, b"x"),
        b"x".to_vec(),
        &key,
    );
    let dir = r.dir.path().to_path_buf();
    let r = Rig {
        updater: r.updater.with_clock(move || now),
        ..r
    };
    assert_eq!(r.updater.check(), Err(UpdateError::FeedStale));
    let st = r.updater.status(NOTHING_LIVE);
    assert!(
        st.rejected && st.offered_version.is_none() && st.message.contains("out of date"),
        "{st:?}"
    );
    assert_eq!(
        load_ratchet(&dir),
        Ok(None),
        "a stale feed never raises the ratchet"
    );

    let future = now + CLOCK_SKEW_SECS + 60;
    let r = rig(
        "0.1.0",
        feed_issued(&key, "0.2.0", future, b"x"),
        b"x".to_vec(),
        &key,
    );
    let r = Rig {
        updater: r.updater.with_clock(move || now),
        ..r
    };
    assert_eq!(
        r.updater.check(),
        Err(UpdateError::FeedStale),
        "a feed from the future is refused too"
    );
}

#[test]
fn a_signed_expiry_is_enforced_and_must_follow_issue() {
    let key = fresh_key();
    let now = 1_796_040_000;
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload_at("0.2.0", "0.1.0", b"x", now - 3 * 86_400)).unwrap();
    p["expires_at"] = format_utc(now - CLOCK_SKEW_SECS - 1).into();
    let raw = feed(&serde_json::to_vec(&p).unwrap(), &key);
    let release = verify_feed(&raw, &trust_of(&[&key]), TARGET).unwrap();
    assert_eq!(
        check_fresh(&release, now, None),
        Err(UpdateError::FeedStale)
    );
    p["expires_at"] = format_utc(now + 3600).into();
    let release = verify_feed(
        &feed(&serde_json::to_vec(&p).unwrap(), &key),
        &trust_of(&[&key]),
        TARGET,
    )
    .unwrap();
    assert_eq!(check_fresh(&release, now, None), Ok(()), "positive control");
    p["expires_at"] = format_utc(now - 3 * 86_400).into(); // equal to issued_at
    assert_eq!(
        verify_feed(
            &feed(&serde_json::to_vec(&p).unwrap(), &key),
            &trust_of(&[&key]),
            TARGET
        ),
        Err(UpdateError::PayloadMalformed)
    );
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("0.2.0", "0.1.0", b"x")).unwrap();
    p["issued_at"] = "yesterday".into();
    assert_eq!(
        verify_feed(
            &feed(&serde_json::to_vec(&p).unwrap(), &key),
            &trust_of(&[&key]),
            TARGET
        ),
        Err(UpdateError::PayloadMalformed)
    );
    p.as_object_mut().unwrap().remove("issued_at");
    assert_eq!(
        verify_feed(
            &feed(&serde_json::to_vec(&p).unwrap(), &key),
            &trust_of(&[&key]),
            TARGET
        ),
        Err(UpdateError::PayloadMalformed),
        "issued_at is required"
    );
}

#[test]
fn a_feed_issued_before_one_already_seen_is_refused_even_if_newer() {
    let key = fresh_key();
    let now = system_now();
    let r = rig(
        "0.1.0",
        feed_issued(&key, "0.2.0", now - 60, b"x"),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Ok(Some(v("0.2.0"))));
    assert_eq!(
        load_ratchet(r.dir.path()).unwrap().map(|x| x.issued_at),
        Some(now - 60)
    );
    // Re-fetching the same feed is fine (equal issue time).
    assert_eq!(r.updater.check(), Ok(Some(v("0.2.0"))));
    *r.fetch.feed.lock().unwrap() = Ok(feed_issued(&key, "0.3.0", now - 3600, b"x"));
    assert_eq!(r.updater.check(), Err(UpdateError::FeedOlderThanSeen));
}

#[test]
fn a_feed_for_another_channel_is_refused_and_never_raises_the_ratchet() {
    let key = fresh_key();
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("9.0.0", "9.0.0", b"x")).unwrap();
    p["channel"] = "nightly".into();
    let r = rig(
        "0.1.0",
        feed(&serde_json::to_vec(&p).unwrap(), &key),
        b"x".to_vec(),
        &key,
    );
    assert_eq!(r.updater.check(), Err(UpdateError::ChannelMismatch));
    assert_eq!(
        load_ratchet(r.dir.path()),
        Ok(None),
        "a foreign channel must not raise the floor"
    );
    assert_eq!(trust::UPDATE_CHANNEL, "beta");
}

#[test]
fn an_unwritable_ratchet_means_the_update_is_not_offered() {
    let key = fresh_key();
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    // A directory where the temporary ratchet file must go makes the write fail.
    std::fs::create_dir(r.dir.path().join("ratchet.json.tmp")).unwrap();
    assert_eq!(r.updater.check(), Err(UpdateError::RatchetUnwritable));
    let st = r.updater.status(NOTHING_LIVE);
    assert!(
        st.offered_version.is_none() && st.error_code == Some("ratchet_unwritable"),
        "{st:?}"
    );
    assert_eq!(r.updater.download(), Err(UpdateError::WrongState));
}

#[test]
fn a_stage_message_and_transcription_also_block() {
    let idle = demo_view();
    let mut x = idle.clone();
    x.stage_message = Some("Wrap up".into());
    assert!(live_blocker(&x, false).is_some(), "stage message");
    let mut x = idle.clone();
    x.partial_transcript = Some("and so".into());
    assert!(live_blocker(&x, false).is_some(), "partial transcript");
    assert!(
        live_blocker(&idle, true).is_some(),
        "an open transcription session"
    );
    assert_eq!(live_blocker(&idle, false), None, "positive control");
}

fn verified_rig() -> Rig {
    let key = fresh_key();
    let installer = b"i".repeat(64);
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer,
        &key,
    );
    r.updater.check().unwrap();
    r.updater.download().unwrap();
    r
}

#[test]
fn a_second_concurrent_install_is_refused_and_only_one_installer_starts() {
    let r = verified_rig();
    assert_eq!(r.updater.begin_install(NOTHING_LIVE), Ok(()));
    assert_eq!(
        r.updater.begin_install(NOTHING_LIVE),
        Err(UpdateError::WrongState)
    );
    assert_eq!(r.updater.finish_install(|| NOTHING_LIVE), Ok(true));
    assert_eq!(
        r.updater.finish_install(|| NOTHING_LIVE),
        Err(UpdateError::WrongState)
    );
    assert_eq!(r.launcher.launched.lock().unwrap().len(), 1);
}

#[test]
fn going_live_between_click_and_launch_cancels_the_install_and_keeps_it_ready() {
    let r = verified_rig();
    r.updater.begin_install(NOTHING_LIVE).unwrap();
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Installing);
    let went_live = r
        .updater
        .finish_install(|| Ok(Some("scripture is on the audience output")));
    assert!(
        matches!(went_live, Err(UpdateError::Live(_))),
        "{went_live:?}"
    );
    assert!(
        r.launcher.launched.lock().unwrap().is_empty(),
        "nothing launched, so nothing exits"
    );
    let st = r.updater.status(NOTHING_LIVE);
    assert_eq!(st.phase, Phase::Verified);
    assert!(st.message.contains("not installed"), "{st:?}");
    r.updater.begin_install(NOTHING_LIVE).unwrap();
    assert_eq!(
        r.updater.finish_install(|| Err(())),
        Err(UpdateError::LiveUnknown)
    );
    r.updater.begin_install(NOTHING_LIVE).unwrap();
    assert_eq!(
        r.updater.finish_install(|| NOTHING_LIVE),
        Ok(true),
        "installable once clear"
    );
}

#[cfg(unix)]
#[test]
fn a_staged_file_swapped_for_a_symlink_is_never_followed() {
    let r = verified_rig();
    let staged = std::fs::read_dir(r.dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "exe"))
        .unwrap();
    // Identical bytes behind a symlink: only O_NOFOLLOW can tell.
    let elsewhere = r.dir.path().join("elsewhere");
    std::fs::copy(&staged, &elsewhere).unwrap();
    std::fs::remove_file(&staged).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &staged).unwrap();
    assert_eq!(r.updater.install(NOTHING_LIVE), Err(UpdateError::Storage));
    assert!(r.launcher.launched.lock().unwrap().is_empty());
}

#[test]
fn any_w3_timer_with_a_countdown_blocks_not_only_the_selected_one() {
    let started = crate::demo_shell().start_timer(300);
    let snapshot = started
        .timer
        .expect("premise: start_timer sets a countdown");
    let entry = |state| selahcue_lan::protocol::TimerEntryView {
        id: 9,
        name: "Sermon".into(),
        time_up_message: "TIME UP".into(),
        time_up_behaviour: selahcue_lan::protocol::TimeUpBehaviour::default(),
        selected: false,
        state,
    };
    let mut x = demo_view();
    x.timers = vec![entry(None)];
    assert_eq!(
        live_blocker(&x, false),
        None,
        "an idle timer in the list does not block"
    );
    x.timers = vec![entry(Some(snapshot))];
    assert!(
        x.timer.is_none(),
        "premise: the running timer is not the selected one"
    );
    assert!(
        live_blocker(&x, false).is_some(),
        "a running non-selected timer blocks"
    );
}

// --- security review round 2 -----------------------------------------------------------------

#[test]
fn begin_install_refuses_while_live_or_unknown_and_stays_verified() {
    let r = verified_rig();
    assert_eq!(
        r.updater.begin_install(Ok(Some("a timer is running"))),
        Err(UpdateError::Live("a timer is running"))
    );
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Verified);
    assert_eq!(
        r.updater.begin_install(Err(())),
        Err(UpdateError::LiveUnknown)
    );
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Verified);
    assert!(r.launcher.launched.lock().unwrap().is_empty());
    assert_eq!(
        r.updater.begin_install(NOTHING_LIVE),
        Ok(()),
        "positive control"
    );
}

#[test]
fn going_live_during_the_rehash_cancels_before_launch() {
    let r = verified_rig();
    r.updater.begin_install(NOTHING_LIVE).unwrap();
    // First read (before the re-hash): clear. Second read (after it): live.
    let reads = std::sync::atomic::AtomicUsize::new(0);
    let live = || {
        if reads.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(None)
        } else {
            Ok(Some("a plan item is on the audience output"))
        }
    };
    let outcome = r.updater.finish_install(live);
    assert!(matches!(outcome, Err(UpdateError::Live(_))), "{outcome:?}");
    assert_eq!(
        reads.load(Ordering::SeqCst),
        2,
        "liveness was read again after the re-hash"
    );
    assert!(
        r.launcher.launched.lock().unwrap().is_empty(),
        "nothing launched, so nothing exits"
    );
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::Verified);
}

fn notify_rig(target: &'static str) -> Rig {
    let key = fresh_key();
    let installer = b"pkg".to_vec();
    let ext = if target == "ubuntu-24.04-x64" {
        "deb"
    } else {
        "dmg"
    };
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload("0.2.0", "0.1.0", &installer)).unwrap();
    p["targets"] = serde_json::json!({ target: {
        "url": format!("https://downloads.selahcue.example/SelahCue.{ext}"),
        "filename": format!("SelahCue.{ext}"),
        "size_bytes": installer.len(),
        "sha256": sha_hex(&installer),
    }});
    let dir = tempfile::tempdir().unwrap();
    let fetch = FakeFetch::new(feed(&serde_json::to_vec(&p).unwrap(), &key), installer);
    let launcher = FakeLauncher::default();
    let updater = Updater::new(
        v("0.1.0"),
        trust_of(&[&key]),
        Some("https://downloads.selahcue.example/update.json".into()),
        Some(target),
        Some(dir.path().to_path_buf()),
        Some(Box::new(fetch.clone())),
        Box::new(launcher.clone()),
    );
    Rig {
        updater,
        fetch,
        launcher,
        dir,
    }
}

#[test]
fn macos_and_linux_are_notify_only_and_never_stage_a_package() {
    assert!(
        installs_in_app("windows-x64"),
        "positive control: Windows installs in-app"
    );
    for target in ["ubuntu-24.04-x64", "macos-arm64", "macos-x64"] {
        assert!(!installs_in_app(target), "{target}");
        let r = notify_rig(target);
        assert_eq!(
            r.updater.check(),
            Ok(Some(v("0.2.0"))),
            "{target}: still verified and announced"
        );
        let st = r.updater.status(NOTHING_LIVE);
        assert!(
            st.notify_only && st.phase == Phase::Available,
            "{target}: {st:?}"
        );
        assert!(st.message.contains("download page"), "{target}: {st:?}");
        assert_eq!(
            r.updater.download(),
            Err(UpdateError::NotifyOnly),
            "{target}"
        );
        assert_eq!(
            r.fetch.download_calls.load(Ordering::SeqCst),
            0,
            "{target}: nothing downloaded"
        );
        let staged: Vec<_> = std::fs::read_dir(r.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("selahcue-update-"))
            .collect();
        assert!(staged.is_empty(), "{target}: {staged:?}");
        assert_eq!(
            r.updater.install(NOTHING_LIVE),
            Err(UpdateError::WrongState)
        );
        assert!(r.launcher.launched.lock().unwrap().is_empty());
        assert_eq!(
            SystemLauncher.launch(
                Path::new("/nonexistent"),
                target,
                &std::fs::File::open(r.dir.path().join("ratchet.json")).unwrap()
            ),
            Err(UpdateError::NotifyOnly),
            "{target}: the real launcher refuses too"
        );
    }
}

#[test]
fn the_ratchet_write_is_durable_and_a_damaged_ratchet_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load_ratchet(dir.path()), Ok(None), "missing file: no floor");
    let rec = Ratchet {
        floor: v("0.3.0"),
        issued_at: 1_796_040_000,
    };
    store_ratchet(dir.path(), &rec).unwrap();
    assert_eq!(load_ratchet(dir.path()), Ok(Some(rec)));
    assert!(
        !dir.path().join("ratchet.json.tmp").exists(),
        "temp file renamed into place"
    );
    for damaged in [
        b"not json".to_vec(),
        vec![b' '; 2000],
        br#"{"floor":"v1","issued_at":0}"#.to_vec(),
    ] {
        std::fs::write(dir.path().join("ratchet.json"), &damaged).unwrap();
        assert_eq!(
            load_ratchet(dir.path()),
            Err(UpdateError::RatchetUnreadable)
        );
    }
    // A ratchet that exists but cannot even be OPENED fails closed too, not "no floor". A
    // self-referencing symlink makes open() fail with ELOOP, as root as well (unlike a mode bit).
    #[cfg(unix)]
    {
        let looped = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("ratchet.json", looped.path().join("ratchet.json")).unwrap();
        assert_eq!(
            load_ratchet(looped.path()),
            Err(UpdateError::RatchetUnreadable),
            "an unopenable ratchet must not read as absent"
        );
    }
    // And through the state machine: no offer, and the feed is never fetched.
    let key = fresh_key();
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    std::fs::write(r.dir.path().join("ratchet.json"), b"{garbage").unwrap();
    assert_eq!(r.updater.check(), Err(UpdateError::RatchetUnreadable));
    assert!(r.updater.status(NOTHING_LIVE).offered_version.is_none());
    assert_eq!(r.fetch.feed_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_feed_verified_with_the_development_key_never_touches_the_ratchet() {
    let key = fresh_key();
    let dir = tempfile::tempdir().unwrap();
    let fetch = FakeFetch::new(feed(&payload("0.2.0", "0.1.0", b"x"), &key), b"x".to_vec());
    let updater = Updater::new(
        v("0.1.0"),
        UpdateTrust::from_keys(&[(key.verifying_key().to_bytes(), true)]),
        Some("https://downloads.selahcue.example/update.json".into()),
        Some(TARGET),
        Some(dir.path().to_path_buf()),
        Some(Box::new(fetch)),
        Box::new(FakeLauncher::default()),
    );
    assert_eq!(
        updater.check(),
        Ok(Some(v("0.2.0"))),
        "a dev feed is still usable in a debug build"
    );
    assert_eq!(
        load_ratchet(dir.path()),
        Ok(None),
        "but it never raises the shared ratchet"
    );
    // Positive control: the same feed under a release (non-development) key does write it.
    let r = rig(
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", b"x"), &key),
        b"x".to_vec(),
        &key,
    );
    r.updater.check().unwrap();
    assert!(load_ratchet(r.dir.path()).unwrap().is_some());
}

#[test]
fn a_stale_feed_without_this_platform_is_refused_not_reported_up_to_date() {
    let key = fresh_key();
    let now = 1_796_040_000;
    let stale = now - MAX_FEED_AGE_SECS - CLOCK_SKEW_SECS - 1;
    let mut p: serde_json::Value =
        serde_json::from_slice(&payload_at("0.2.0", "0.1.0", b"x", stale)).unwrap();
    p["targets"] = serde_json::json!({});
    let r = rig(
        "0.1.0",
        feed(&serde_json::to_vec(&p).unwrap(), &key),
        b"x".to_vec(),
        &key,
    );
    let r = Rig {
        updater: r.updater.with_clock(move || now),
        ..r
    };
    assert_eq!(r.updater.check(), Err(UpdateError::FeedStale));
    // Positive control: the same empty feed, fresh, is an ordinary "no build for you".
    p["issued_at"] = format_utc(now - 60).into();
    let r = rig(
        "0.1.0",
        feed(&serde_json::to_vec(&p).unwrap(), &key),
        b"x".to_vec(),
        &key,
    );
    let r = Rig {
        updater: r.updater.with_clock(move || now),
        ..r
    };
    assert_eq!(r.updater.check(), Ok(None));
    assert_eq!(r.updater.status(NOTHING_LIVE).phase, Phase::UpToDate);
}

#[test]
fn a_successful_stage_removes_older_staged_versions_but_not_the_ratchet() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("selahcue-update-0.1.5.exe"), b"old").unwrap();
    let key = fresh_key();
    let installer = b"new".to_vec();
    let r = rig_in(
        dir,
        "0.1.0",
        feed(&payload("0.2.0", "0.1.0", &installer), &key),
        installer,
        &key,
    );
    r.updater.check().unwrap();
    r.updater.download().unwrap();
    let mut names: Vec<_> = std::fs::read_dir(r.dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["ratchet.json", "selahcue-update-0.2.0.exe"]);
}
