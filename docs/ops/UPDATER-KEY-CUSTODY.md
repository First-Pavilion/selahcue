# Updater signing key: custody, rotation and the minimum-version bump

FR-155, ClickUp 86ak0qmza, threat T14. This covers the Ed25519 key that signs the application
update feed, and how the operator decides whether to install an update. It is a separate key from
the entitlement signing key (`c75d9ded`). Never use one key for both.

## How an update is accepted

1. The operator downloads `update.json` (at most 64 KiB) over HTTPS. The client does not follow
   redirects, uses `ring` as its only crypto provider and trusts the operating system's certificate
   store (DEC-019). The file is published next to `releases/current.json`.
2. The envelope names a `key_id`. The key has to be one this build trusts:
   - a release build trusts only `RELEASE_UPDATE_PUBLIC_KEYS`;
   - a debug build also trusts the development key.
3. The Ed25519 signature (`verify_strict`) has to verify over
   `b"selahcue-update-feed/1\n" || payload`. The payload is parsed only after it verifies.
4. The signed payload gives:
   - the channel;
   - the version and the minimum safe version;
   - `issued_at`, and optionally `expires_at`, both in the form `YYYY-MM-DDTHH:MM:SSZ`;
   - for each platform, the installer URL (HTTPS only), its size and its SHA-256.
5. Channel. The signed `channel` has to equal `UPDATE_CHANNEL` in `trust.rs` (`beta`). A feed for
   any other channel is refused and never raises the ratchet.
6. Freshness, which protects against a freeze attack. The feed is refused as "out of date" if:
   - it was issued more than `MAX_FEED_AGE_SECS` (14 days) ago;
   - it is past its `expires_at`;
   - it claims to be issued in the future.

   One day of clock skew is tolerated each way. A feed issued before the newest feed this install
   has already verified is also refused. Without this check, an attacker could keep serving an old,
   validly signed feed forever. The client would never learn of a security release, and a fresh
   install could be steered to an old version.
7. Anti-rollback. The offered version has to be **strictly newer** than the installed version. It
   also has to be **at least the floor**, which is the highest of:
   - `MIN_ACCEPTED_VERSION`, compiled in;
   - the feed's signed `min_version`;
   - the persisted ratchet. This is the highest version, or `min_version`, of any feed this install
     has verified, together with the newest `issued_at` it has seen. It is kept in
     `<app data>/updates/ratchet.json`.

   The ratchet is written durably: the temporary file is fsynced, and on Unix so is the directory,
   before and after the rename. If the ratchet cannot be written, the update is **not offered** and
   the page says why. A missing `ratchet.json` means "no floor yet". A `ratchet.json` that exists
   but cannot be read, is oversized or does not parse **fails closed**: nothing is fetched and
   nothing is offered. A feed verified with the **development** key (debug builds only) never
   writes the ratchet, because debug and release builds share the app-data directory.
8. **Windows only:** the installer is streamed to `<app data>/updates/*.part`, hashed as it arrives
   and capped at its signed size. It is renamed into place only if the size and the SHA-256 match.
   Any other staged `selahcue-update-*` file is then deleted. **macOS and Linux never stage or
   open a package** (see "What applying an update does on each platform").
9. Install happens in two steps:
   1. When the operator clicks, the phase moves to Installing under one lock, so a second click is
      refused.
   2. Moments later, liveness is read again. The staged file is then opened once and hashed again
      through that same descriptor. Liveness is read **a third time after that hash**, immediately
      before the launch, because hashing up to 2 GiB takes a while. If anything went live at any
      of these points, the install is cancelled: no installer starts and the app does not exit.

   On Unix the staged file is opened with `O_NOFOLLOW`. On Windows it is opened with a share mode
   that denies writes and deletes, and that handle stays open until the installer process has been
   spawned.
10. Download and install are refused while anything is live. The check reads host truth: a live
    item, scripture, a slide, a free slide, a blackout, any timer with a countdown, or a stage
    message. Running transcription (an open listening session, or a pending partial transcript)
    also counts. Download and install are also refused when the host cannot be asked.

    **Owner decision, not yet made:** outputs that are idle but assigned do **not** block. That
    covers a screen still showing a theme background or a church logo, with nothing staged live,
    no blackout and no timer, because the view has no field for it. If an update should also wait
    whenever an output shows anything at all, that coverage has to be added deliberately.

## Re-signing the feed at least every 14 days

Because of the freshness rule, a published `update.json` stops working 14 days after it was signed.
Clients then report "update information is out of date". **Re-run `emit-update-feed` and republish
at least every 14 days, even when there is no new release.** A weekly re-sign leaves margin. The
command stamps the signing time itself. Re-signing the same release gives a new `issued_at`. The
version and `min_version` stay the same, so installs that have already seen the feed accept it.

A **debug** build fetches a feed only when `SELAHCUE_UPDATE_FEED_URL` is set. It never falls back
to the release feed, so a development build cannot act on the production feed by accident.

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

## The release key (current state)

The public beta trusts two release keys, both generated by the owner:

- `d5b81bea` signs the feed.
- `5cdf2677` is a backup. Keep its private half offline, in a different place from the first.

If the first key is lost, sign with the backup: every installed copy already trusts it. If either key
leaks, ship a release signed with the other that removes the leaked one. Copies that do not install
that release still trust the leaked key.

The feed is `https://selahcueapp.com/releases/update.json`.

## Generating a release key (owner)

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

| Platform | What the updater does |
|---|---|
| Windows | After the operator clicks Install with nothing live, it runs the verified NSIS installer with `/P /UPDATE /R` (passive, update, relaunch). The operator exits, and the installer replaces it and relaunches the new version. |
| macOS | **Notify only.** It verifies the signed feed and shows that version X is available, with the download page (`DOWNLOAD_PAGE_URL` in `trust.rs`). It never downloads, stages or opens the DMG. |
| Linux | **Notify only**, as on macOS. It never downloads, stages or opens the `.deb`. |

**Why Linux is notify-only.** The `.deb` is installed system-wide by the package installer, which
runs **as root** and reopens the file **by path**, minutes after any check this app can make.
Same-user malware could rename a malicious `.deb` over the verified one in that gap and get it
installed as root. The app cannot hold the file through someone else's root process.

**Why macOS is notify-only, rather than setting `com.apple.quarantine` on the staged DMG.** Finder,
DiskImages and Gatekeeper also reopen the DMG by path after the hand-off, so the same swap window
exists. Setting the quarantine attribute would make Gatekeeper assess whatever is at that path when
it is opened, which closes the unsigned-swap case. But it leaves the app holding a file a same-user
process can replace, and it adds an xattr code path that has to be right on every macOS version. A
DMG the operator downloads in a browser gets quarantine from the browser, which is the path Apple
designed for.

On Windows, an interrupted download leaves only a `*.part` file. That file is deleted at the next
start and never installed. The installed app is untouched until the OS installer runs.

### Remaining time-of-check-to-time-of-use window, and why the NSIS install mode matters

Only Windows stages an installer. It sits in the user's app-data directory, and the handle denies
writes and deletes from the final re-hash until the installer has been spawned. After the spawn,
the OS loads the image itself.

Anyone who can write to that directory is the same user. With the current **per-user** Tauri NSIS
install (the default, with no elevation), that user can already change the installed app, so
winning the window gains them nothing. This is **not** true of a system-wide install, such as the
Linux `.deb`, which is why Linux does not stage at all. **If the NSIS install mode is ever changed to per-machine** (`installMode:
"perMachine"`, so the installer elevates through UAC), a same-user attacker who wins that window
would be running code with administrator rights. That is an elevation of privilege. Before making
that change, stage the installer in a directory only administrators can write to, or verify it
again inside the elevated installer.

The Windows installer workflow also byte-scans the exact operator exe it bundles for the
development updater key. That is `scripts/dev_key_scan.py --updater-release`, which runs right
after the developer-key secret scan.

## Not done yet

- **No automatic background check.** Checks run when the operator clicks "Check for updates". The
  Settings toggles for automatic checking and downloading are still marked as coming soon.
- **macOS and Linux are notify-only**, as the table above shows. The notice points to
  `https://selahcueapp.com/download` (`DOWNLOAD_PAGE_URL` in `trust.rs`).
- **Not yet tested on real hardware.** A walk on real packaged builds, installing N and updating to
  N+1, is still to do for each platform.
