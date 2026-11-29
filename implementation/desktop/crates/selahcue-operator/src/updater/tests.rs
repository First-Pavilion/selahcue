//! FR-155 updater tests. Every key here is generated at test time; the development key's private
//! half is never needed (or held).
#![allow(clippy::unwrap_used)]

use super::trust::{self, trusted_keys, UpdateTrust, DEV_UPDATE_PUBLIC_KEY};
use super::*;
use ed25519_dalek::{Signer, SigningKey};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const TARGET: &str = "ubuntu-24.04-x64";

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

fn payload(version: &str, min_version: &str, installer: &[u8]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "channel": "beta",
        "version": version,
        "min_version": min_version,
        "release_id": format!("r-{version}"),
        "targets": {
            TARGET: {
                "url": "https://downloads.selahcue.example/selahcue.deb",
                "filename": "SelahCue.deb",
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
    p["targets"][TARGET]["filename"] = "SelahCue.exe".into();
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
            "windows-x64"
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
    fn launch(&self, path: &Path, _target: &str) -> Result<bool, UpdateError> {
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
                    .is_some_and(|x| x == "deb" || x == "part")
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
    assert_eq!(load_ratchet(&path), Some(v("0.3.0")));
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
        live_blocker(&idle),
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
        assert!(live_blocker(&view).is_some(), "{name} must block an update");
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
    let blocked = r.updater.install(Ok(live_blocker(&live)));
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
        r.updater.status(Ok(live_blocker(&live))).phase,
        Phase::Verified,
        "still installable later"
    );
    let cleared = demo_view();
    assert_eq!(r.updater.install(Ok(live_blocker(&cleared))), Ok(true));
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
fn a_release_build_ignores_the_development_feed_override() {
    let env = |name: &str| {
        (name == trust::DEV_FEED_URL_ENV).then(|| "https://dev.example/update.json".to_string())
    };
    assert_eq!(
        trust::feed_url_for(false, env),
        trust::RELEASE_UPDATE_FEED_URL.map(str::to_owned)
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
    let r = verify_feed(raw, &t, TARGET).unwrap();
    assert_eq!(
        (r.version.to_string(), r.min_version.to_string()),
        ("0.2.0".into(), "0.1.0".into())
    );
    let installer = fx["installer_text"].as_str().unwrap().as_bytes().to_vec();
    assert_eq!(r.sha256, <[u8; 32]>::from(Sha256::digest(&installer)));
    // And it is rejected by this build's real trust set (the fixture key is test only).
    assert_eq!(
        verify_feed(raw, &trusted_keys(), TARGET),
        Err(UpdateError::UnknownKey)
    );
}
