# Updater signing key: custody, rotation and the minimum-version bump

FR-155, ClickUp 86ak0qmza, threat T14. This covers the Ed25519 key that signs the application
update feed, and how the operator decides whether to install an update. It is a separate key from
the entitlement signing key (`e506b735`). Never use one key for both.

## How an update is accepted

1. The operator downloads `update.json` (at most 64 KiB) over HTTPS. The client does not follow
   redirects, uses `ring` as its only crypto provider and trusts the operating system's certificate
   store (DEC-019). The file is published next to `releases/current.json`.
2. The envelope names a `key_id`. The key has to be one this build trusts:
   - a release build trusts only `RELEASE_UPDATE_PUBLIC_KEYS`;
   - a debug build also trusts the development key.
3. The Ed25519 signature (`verify_strict`) has to verify over
   `b"selahcue-update-feed/1\n" || payload`. The payload is parsed only after it verifies.
4. The signed payload gives the version, the minimum safe version and, for each platform, the
   installer URL (HTTPS only), its size and its SHA-256.
5. Anti-rollback. The offered version has to be **strictly newer** than the installed version. It
   also has to be **at least the floor**, which is the highest of:
   - `MIN_ACCEPTED_VERSION`, compiled in;
   - the feed's signed `min_version`;
   - the persisted ratchet. This is the highest version, or `min_version`, of any feed this install
     has verified. It is kept in `<app data>/updates/ratchet.json`.
6. The installer is streamed to `<app data>/updates/*.part`, hashed as it arrives and capped at its
   signed size. It is renamed into place only if the size and the SHA-256 match. It is hashed again
   immediately before it is handed to the OS installer.
7. Download and install are refused while anything is live. The check reads host truth: a live
   item, scripture, a slide, a free slide, a blackout or a timer. Install is also refused when the
   host cannot be asked.

The code is in `implementation/desktop/crates/selahcue-operator/src/updater.rs` and
`src/updater/trust.rs`. The publisher is `scripts/installer_publication/update_feed.py`.

## The development key (current state)

`DEV_UPDATE_PUBLIC_KEY` (key_id `79bca3a3`) was generated on 2026-11-29 as a throwaway, so that
FR-155 could be built before the real key existed. Its private half was not committed and is not a
release credential. A release build never trusts it, for four reasons:

- the `#[cfg(debug_assertions)]` in `trusted_keys()`;
- a compile-time assertion that it is not in the release list;
- the `release_build_never_trusts_the_development_key` test, which runs in the release test pass;
- `scripts/dev_key_not_in_release.sh --operator`, run by CI's operator job, which byte-scans the
  release operator binary for it.

The publisher also refuses to sign with it.

To walk an update through by hand in a debug build:

1. Generate your own development key pair.
2. Put its public half in `DEV_UPDATE_PUBLIC_KEY`. Do this locally and do not commit it.
3. Point `SELAHCUE_UPDATE_FEED_URL` at an HTTPS feed. A release build ignores this variable.

## Generating the release key (owner, once, before the 5 Dec freeze)

Do this on an offline or otherwise trusted machine with OpenSSL 3:

```sh
umask 077
openssl genpkey -algorithm ed25519 -out selahcue-updater-release.pem
# The raw 32-byte public key, as the Rust array to paste:
openssl pkey -in selahcue-updater-release.pem -pubout -outform DER | tail -c 32 \
  | python3 -c "import sys; b=sys.stdin.buffer.read(); print(', '.join(f'0x{x:02x}' for x in b))"
```

Then, in one reviewed pull request:

1. Add the array to `RELEASE_UPDATE_PUBLIC_KEYS` in `src/updater/trust.rs`, as
   `&[[0x.., ...]]`.
2. Set `RELEASE_UPDATE_FEED_URL` to the HTTPS URL of `update.json` next to
   `releases/current.json`.
3. Run `cargo test --bin selahcue-operator updater::` in both profiles. The compile-time
   assertion rejects the development key if it was pasted by mistake.

## Custody

- The private key **never** enters the repository, CI, a CI secret, a chat or a log. CI cannot
  sign updates, by design: a compromised workflow must not be able to ship code to every church.
- Keep the private key on encrypted storage that only the owner controls, for example a hardware
  token or an encrypted volume. Keep an offline backup in a second place, for example a sealed USB
  drive in a safe. The file should be mode `0600`. The publisher refuses a key file that its group
  or others can read, and refuses a symlink.
- Signing is a manual release step. It happens after `verify-public`, and the feed is produced
  from the same verified receipts as the website manifest:

```sh
python3 scripts/publish_installers.py emit-update-feed \
  --release-dir <prepared release dir> --verification <independent verification receipt> \
  --signing-key /path/to/selahcue-updater-release.pem --min-version <floor> \
  --out <candidate update.json>
```

  The command checks that the key's public half is a release key in `trust.rs`, signs with
  `openssl pkeyutl -rawin`, verifies the result, and writes the file atomically. An existing
  output is accepted only if it is byte-identical. Review the candidate, then publish it as
  `releases/update.json` next to `releases/current.json`.

## Rotation

The client trusts a set of up to four keys, selected by `key_id`. To rotate:

1. Generate the new key as above.
2. Add its public half to `RELEASE_UPDATE_PUBLIC_KEYS`, keeping the old key. Ship that release,
   signed with the **old** key.
3. Wait for adoption. Remember that church machines are often offline for weeks.
4. Start signing feeds with the new key.
5. After the overlap, remove the old key in a later release.

**If the private key leaks:**

1. Remove it from the list.
2. Raise `MIN_ACCEPTED_VERSION` (see the next section).
3. Ship an update signed with the new key, which must already be trusted.

Installs that never received the new key cannot be rescued by an update. They have to be
reinstalled from the website.

**If the private key is lost** (with no leak), the same applies: only builds that already trust a
second key can be updated. That is why a rotation always has an overlap.

## The minimum-version bump

Use this when a release must never be downgraded past, for example a fix for a vulnerability.

1. Publish the fixed release with `--min-version <fixed version>`. Every client that verifies this
   feed raises its ratchet. From then on it refuses any feed offering a lower version, including a
   replay of an older, validly signed feed.
2. In the next release, also raise `MIN_ACCEPTED_VERSION` in `src/updater.rs`. New installs then
   have the floor even if they have never seen a feed.

**Consequence: a published version can never be "un-published" by pointing the feed at an older
build.** Clients that saw the newer feed refuse the older one as a rollback. To withdraw a bad
release, publish a higher version that contains the fix or the revert.

## What applying an update does on each platform

| Platform | What happens after the operator clicks Install (nothing live) |
|---|---|
| Windows | Runs the verified NSIS installer with `/P /UPDATE /R` (passive, update, relaunch). The operator exits, the installer replaces it and relaunches the new version. |
| macOS | Opens the verified DMG with the system. The operator drags the new app into Applications, then reopens it. This is not automatic, because DMG distribution has no in-place updater. |
| Linux | Opens the verified `.deb` with the system package installer, which asks for administrator rights. |

On every platform, an interrupted download leaves only a `*.part` file. That file is deleted at the
next start and never installed. The installed app is untouched until the OS installer runs.

## Not done yet

- **No automatic background check.** Checks run when the operator clicks "Check for updates". The
  Settings toggles for automatic checking and downloading are still marked as coming soon.
- **macOS and Linux need a manual step**, as the table above shows.
- **Not yet tested on real hardware.** A walk on real packaged builds, installing N and updating to
  N+1, is still to do for each platform.
