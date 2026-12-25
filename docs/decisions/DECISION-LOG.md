# SelahCue — Cross-Functional Decision Log

Durable record of material product/scope/architecture decisions, with traceability. Newest first.

---

## DEC-025 - The public beta replaces the pilot entitlement signing key with a new production key

- **Date:** 2026-12-25
- **Stage:** Public beta release, ClickUp [17tnw2bwh33](https://app.clickup.com/t/17tnw2bwh33)
- **Decided by:** User (product owner), "New key"
- **Type:** Security / release
- **Status:** DECIDED

**Decision.** The production API signs offline entitlements with a new Ed25519 key, `c75d9ded`. Desktop release builds trust that key and no longer trust the pilot key `e506b735`. The owner generated the private seed and holds it outside the repository.

**Why replace the key instead of trusting both.** The rotation procedure (`docs/ops/DEPLOYMENT.md` section 6a) keeps the old key trusted while installed copies move over. No public installer has been released, so there is no public installation to carry over.

**Consequences.** Installers built before this change reject entitlements from the production API. Any pilot install has to be replaced with a public-beta installer. The constant `PILOT_PUBLIC_KEY` keeps its name because the installer publisher requires it.

**Affected items.** `selahcue-licensing/src/trust.rs` and its tests, `DEPLOYMENT.md`, `docs/ops/DEPLOYMENT.md`, `docs/ops/UPDATER-KEY-CUSTODY.md`, `implementation/deploy/production.env.example`.

**Reversibility.** Reversible only with a new desktop release: the key is compiled into every installed copy.

---

## DEC-024 - The public beta launches without four PRD MVP features; they are disclosed and built as post-launch beta updates

- **Date:** 2026-11-30
- **Stage:** Public Beta W8, ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (installed-app acceptance, PR #483); follow-ups [17tnw2bmy97](https://app.clickup.com/t/17tnw2bmy97), [17tnw2bmy98](https://app.clickup.com/t/17tnw2bmy98), [17tnw2bmy99](https://app.clickup.com/t/17tnw2bmy99), [17tnw2bmy9a](https://app.clickup.com/t/17tnw2bmy9a)
- **Decided by:** User (product owner), "Launch, disclose, build after"
- **Type:** Product scope
- **Status:** DECIDED

**Decision.**

The 15 Dec 2026 public beta launches without these PRD MVP features. The beta support page discloses them, and they are built as beta updates after launch, song editor first:
- **Songs (FR-019, FR-020, FR-021, FR-024).** There is no song or lyrics editor, public-domain hymn bundle, CCLI fields or lyric-part navigation. Workaround: a presentation with one slide per verse or chorus.
- **Lower-third items (FR-049).** Only the built-in `lower-third` theme and the per-layer clear of its band exist.
- **Crash-loop choice (FR-075).** The crash-loop breaker shows a notice to relaunch, with no "Resume last live state" or "Start clean" choice. The Storage & Backups settings copy promised that choice; this change corrects it to match the notice.
- **Display reconnection restore (FR-041).** Nothing re-applies an output's display assignment when a monitor comes back. The operator reassigns it on the Screens & Outputs page; the output-lost card in the operator now says so instead of promising an automatic reattach.

**Why.** These features are not in the public-beta design's W3 list (`docs/superpowers/specs/2026-11-19-public-beta-design.md`, draft PR #436), and the release-candidate freeze is 5 Dec 2026. Building them before the freeze would put the live render path and recovery at risk, and the 12-hour soak would have to be re-run.

**Consequences.** PRD §32 "all MVP-priority FR acceptance criteria pass" is not met for these items in the beta. The general MVP launch still requires them. The installed-app checklists record them as expected Fails (`docs/delivery/evidence/public-beta-w8-acceptance-index.md`).

**Affected items.** the operator's Storage & Backups copy and output-lost card (`selahcue-operator/dist/index.html`, pinned in `scripts/operator_headless.py`), `implementation/marketing/src/lib/content/support.ts` (beta quick start, "Not in the beta yet"), the W8 acceptance index and checklists, and the PRD §32 launch criteria for the general MVP release.

**Reversibility.** Reversible: each feature ships when it is ready.

## DEC-023 - Cloud AI has a server-side switch: a database flag, default off, global off wins over any org

- **Date:** 2026-11-30
- **Stage:** Public beta, W2 "Cloud AI to production", ClickUp [17tnw2bmdc9](https://app.clickup.com/t/17tnw2bmdc9)
- **Decided by:** Owner brief for the ticket (global default off, per-org off, staff-only and audited; "global off wins" was the brief's suggestion), implemented as below. **Awaiting owner review of the PR.**
- **Type:** Architecture / operations
- **Status:** PROPOSED (in review)

**Decision.**
- The switch is a **database row**, not an environment variable. The use cases (turn cloud AI on after the 15 Dec installer launch; turn it off for abuse, cost or a provider outage) need a change in minutes without a redeploy, and only a database flag does that. The deployment flags (`SELAHCUE_CLOUD_STT_ENABLED` and the rest) stay as they are: they say whether a deployment *can* run cloud AI; the switch says whether churches *may*.
- **Default off.** No migration creates the global row, and a missing row reads as off, so a fresh production database has cloud AI off until staff turn it on.
- **Precedence: global off wins.** A per-org row can only turn cloud AI off for that org, or return it to the global state. There is no per-org force-on while the global switch is off, which keeps the global switch a kill switch nothing overrides. A per-org pilot ahead of a general launch is therefore not possible with this switch; it would need a separate, reviewed decision.
- **Who can change it.** Staff only, through `manage.py set_cloud_ai` (the repo's existing staff-action pattern, as the catalogue commands), under a new `StaffPermission.MANAGE_CLOUD_AI`. Every change needs an actor and a reason and writes an `AuditEvent` with the state before and after.
- **What "off" does.** STT session admission and renewal refuse with the new code `CLOUD_AI_DISABLED` (HTTP 403 like `POLICY_DENIED`, so the launch default is not 5xx noise; "Cloud transcription is switched off for now."), create no reservation, mint no credential and provision nothing: admission refuses before provisioning, and the provisioning worker defers a demand queued while the switch was on. The switch write serialises with in-flight session decisions (FOR SHARE against FOR UPDATE on the global row), so after `--global off` returns nothing more is sent; a credential minted while it ran is discarded. `/v1/quota` reports `status: "cloud_ai_disabled"` and `remaining: 0` on both meters, with no policy versions. The predicate is defined once and guards the only function that creates a usage reservation, which covers notes as soon as a notes route exists.

**Rejected.** An environment variable through `settings.py` (needs a redeploy, which is the slowest step in an incident). A per-org force-on (it would let a single org row defeat the kill switch).

**Known limits.** The server cannot close a Deepgram socket that is already open; a refused renewal ends it within at most two slices (about ten minutes) only if the client honours `authorized_until`. The desktop does not call `/v1/stt/session` or the platform `/v1/quota` yet (Phase 2), so it has no refusal-code mapping to extend; the Phase 2 client must map `CLOUD_AI_DISABLED` to "Cloud transcription is switched off for now." The account page's allowance (`/graphql/account`) does not show the switch state.

**Affected items.** `apps/usage/cloud_ai.py`, `apps/usage/models.py` (migration `selahcue_usage.0004_cloud_ai_switch`), `apps/usage/services.py`, `apps/providers/sessions.py`, `platform/cloud_views.py`, the error enums, `docs/contracts/native-cloud-v1/`, DEPLOYMENT.md, ADR-0028 (amended).

**Reversibility.** Reversible. Dropping the switch needs a migration and code removal; turning cloud AI on is one command.

---

## DEC-022 - The public beta ships unsigned installers; Windows code signing and Apple Developer ID are deferred

- **Date:** 2026-11-30
- **Stage:** Public Beta W4 (Installers and signing), ClickUp [17tnw2bhkd5](https://app.clickup.com/t/17tnw2bhkd5)
- **Decided by:** User (product owner): "Let's leave Windows code signing and the Apple developer ID. Let's make it unsigned for now"
- **Type:** Release / packaging
- **Status:** DECIDED

**Decision.**
- The 15 Dec 2026 public beta installers are unsigned. Windows: no Authenticode signature. macOS: the ad-hoc-signed app in an unsigned, not-notarised DMG (the existing waiver continues).
- The installer publisher's existing contract already accepts exactly this, so no publisher change is needed. The download page shows each package's signature state and SHA-256. The support page's SmartScreen and Gatekeeper steps and a Windows note on the download page are W7 work ([17tnw2bme8j](https://app.clickup.com/t/17tnw2bme8j)), required before the manifest is published.
- The in-app updater is unaffected: update feeds are verified with the Ed25519 updater key, not OS code signing. The real updater key is still required before release.
- Not changed: iOS distribution certificates and the Play upload keystore (W6, mobile store release), which the stores require.

**Supersedes.** The public-beta design (`docs/superpowers/specs/2026-11-19-public-beta-design.md`, draft PR #436) section W4 requirement for Authenticode signing and Developer ID signing, notarisation and stapling, and its verification line for `signtool verify` and `spctl`/`stapler`.

**Consequences.** Users see SmartScreen ("Windows protected your PC") and Gatekeeper warnings on first run. Some church IT policies, and Windows 11 Smart App Control in enforcement mode, may block unsigned software outright. W4 at go/no-go means unsigned packages built, inspected, scanned and published with their warnings disclosed.

**Affected items.** `DEPLOYMENT.md` (Final packages), `docs/ops/DEPLOYMENT.md` sections 1 and 5, `docs/superpowers/plans/2026-11-15-installer-publication-design.md`, `docs/delivery/evidence/installer-publisher-source.md`, the website support page (`implementation/marketing/src/lib/content/support.ts`).

**Reversibility.** Reversible: signing can be added for a later release; the publisher's contract and the website manifest then need the signed states.

## DEC-021 - NDI: use NDI's official runtime, installed by the user on first use; no installer bundles it

- **Date:** 2026-11-30
- **Stage:** Desktop packaging, ClickUp [17tnw2bmc7j](https://app.clickup.com/t/17tnw2bmc7j) (follows 17tnw2bm4c4 / PR #463)
- **Decided by:** User (product owner), "option 3"
- **Type:** Architecture / packaging / security
- **Status:** DECIDED

**Decision.**
- No SelahCue installer (Windows, macOS, Linux) ships an NDI runtime.
- A release build loads NDI only from the location NDI's official runtime installer uses, and only after the file's code signature verifies as NDI's (Windows: WinVerifyTrust plus a signer-organisation allowlist; macOS: a designated requirement pinning NDI's Team ID W8U66ET244). There is no search-path fallback in release builds.
- The Screens page offers **Install NDI Runtime** when the runtime is missing. It runs only when the user presses it, verifies NDI's installer the same way, and opens it visibly (NDI's licence, the OS admin prompt). NDI then turns on without a restart. Offline machines get NDI's download page as text and a link.

**Rejected.** Installing the runtime automatically during setup: church booth PCs are often offline or locked down, and silent elevation is a risk.

**Why.** The security review of PR #463 left three open items: the Windows workflow could silently run NDI's installer on the build machine, the version floor was only 6.0.0.0, and the vendored macOS dylib was signed by a third party (Pewbeam Inc), not NDI.

**Affected items.** ADR-0013 (amended), `implementation/desktop/vendor/ndi/README.md`, the Windows/macOS/Linux packaging checks, `crates/selahcue-ndi-runtime`.

**Reversibility.** Reversible: re-adding the bundled resource and its checks restores the old model.

## DEC-020 - Public beta licensing is a time-boxed BETA OrgPlanGrant; FREE stays the fallback; after the beta only the oldest device keeps working

- **Date:** 2026-11-20
- **Stage:** Public beta, W1 beta licensing, ClickUp [17tnw2bhkd2](https://app.clickup.com/t/17tnw2bhkd2)
- **Decided by:** User (product owner)
- **Type:** Licensing / product
- **Status:** DECIDED

**Decision.**
- The public beta is delivered as a time-boxed BETA `OrgPlanGrant`, given to every self-service church on top of its ordinary Free licence.
  - The grant is created at registration, or at the first activation for orgs that registered earlier.
  - It runs `[at, 2027-05-06T00:00:00Z)`, so it ends at the end of 5 May 2027 UTC.
  - BETA has rank 4 and unlocks: no watermark, unlimited outputs, 10 devices, and 180 min of cloud transcription plus 5 notes a week.
- FREE stays the fallback. Free licence issuance and its 365-day renewal are unchanged.
- The switch is `SELAHCUE_BETA_PLAN_CODE` / `SELAHCUE_BETA_ENDS_AT`. Leaving either empty turns the beta off.

**Owner rulings.**
- The end date was moved from 31 Mar 2027 to 5 May 2027.
- After the beta, only the oldest device keeps working:
  - The church's first-activated device stays connected.
  - Every other device is refused at its next authenticated request (refresh, manifest, cloud) and on re-mint, and new devices are refused.
  - No device is deactivated, and a later paid plan restores them.
  - This settles the re-mint "assumption awaiting an owner ruling", and records how DEC-009's "downgrade never deactivates surplus devices" applies.

**Why.** Making BETA the fallback plan would have stopped Free renewal (`_may_renew` needs a fallback assignment). Renewal also adds 365 days, which runs past the beta end. Expanding DEC-014's permissive fallback was the risk DEC-014 itself warned about.

**Consequences accepted.**
- The device limit comes from the winning org grant, through `effective_device_limit`. A non-beta staff grant raises seats too.
- When the grant ends mid-week, the cloud allowance drops to Free limits at once. This is the existing usage behaviour.
- At device auth, a catalogue read fault fails open (NFR-024). Activation and re-mint fail closed to the key's own limit.
- Devices over a staff-lowered key limit now lose service on their next call instead of when their token expires.
- A beta-era signed manifest stays verifiable offline until licence expiry. The desktop never blanks the output (never-blank rule), so after the beta, "refused" means losing refresh and cloud features, not the projector output.
  - Today the desktop does not enforce the watermark or output grants, so there is no effect.
  - **When the desktop starts enforcing grants, it must treat grants as Free once trusted time reaches `plan_ends_at`.** Otherwise devices 2..N would keep Beta offline. Ship that rule in the same change that first enforces grants.
- The off switch is not a full revert. With the env empty, device auth still runs the oldest-device check, which refuses devices over a staff-lowered key limit, and a non-beta staff grant still raises seats and emits `plan_ends_at`.
- Churches that registered and activated before the switch was set get their grant on their next self-service activation. No backfill was built, because production has no self-service churches before launch.
- The legal Terms still quote the old Free numbers. That is left for the legal workstream (W7).
- **Cloud-cost exposure accepted (owner, 2026-11-30).** Each verified sign-up gets 180 cloud transcription minutes and 5 notes a week, 9 times Free for minutes (180 against 20) and 5 times Free for notes (5 against 1). Only the existing per-IP and global registration throttles limit sign-up farming. This is accepted because the beta is time-boxed (ends 5 May 2027). Raised by the four-reviewer gate on PR #438 (ClickUp 17tnw2bhkd2); see its review report.

**Enforcement.** The switch is the two environment variables above; the grant window, rank and limits live in `apps/catalogue/beta.py` (migration 0011), and the device-limit rules in `apps/devices/limits.py` and `services.py`, covered by the API test suite run in `make ci`.

**Release obligation.** The marketing beta copy must go out in the same release that sets the beta env in production (15 Dec). The legal Terms update (W7) blocks that release.

**Supersedes.** This entry replaces the "fallback becomes BETA" line of the public-beta design section W1.

**Affected items.**
- `apps/catalogue/beta.py` and migration 0011.
- `apps/devices/limits.py` and `services.py`.
- `apps/entitlements/services.py` (`plan_ends_at`).
- `account_overview`.
- The `selahcue-licensing` display, the operator account view and `account.js`.
- The marketing Account page and `betaOffer`.
- Exact list: `git diff --stat 300859fc..HEAD`.

**Reversibility.** Reversible: leaving `SELAHCUE_BETA_PLAN_CODE` or `SELAHCUE_BETA_ENDS_AT` empty turns the beta off for new grants; existing grants end on their own date.
- Emptying the env stops new grants only. Changing `SELAHCUE_BETA_ENDS_AT` later does not move existing grants.
- No production code path sets `OrgPlanGrant.ended_at`, and the admin catalogue is dev-only, so ending a church's grant early needs an ops or database step. **Follow-up:** build a staff action for ending a grant early.

---

## DEC-019 - The cloud client trusts the operating-system certificate store; ring stays the only crypto provider (reqwest 0.13)

- **Date:** 2026-10-24
- **Stage:** Dependency maintenance - Dependabot PR #190 (reqwest 0.12.28 to 0.13.5), ClickUp [17tnw2b9ax2](https://app.clickup.com/t/17tnw2b9ax2)
- **Decided by:** User (product owner)
- **Type:** Security posture / architecture
- **Status:** DECIDED

**Decision.** `selahcue-cloud`'s HTTP transport (`ReqwestTransport`, feature `http`) trusts the **operating system's certificate store**, through `rustls-platform-verifier`, which is reqwest 0.13's own default. It no longer carries a bundled Mozilla root set. `ring` remains the **only** rustls crypto provider in the workspace: reqwest is built with `rustls-no-provider` and the transport installs ring itself, once per process, before the first client is built. The owner chose this over keeping the bundled `webpki-roots` set (reqwest 0.13 `tls_backend_preconfigured`), which was built and tested as the alternative.

**Why it was needed at all.** reqwest 0.13 renamed the `rustls-tls` feature to `rustls`, removed the bundled-roots features, and made aws-lc-rs the default provider. Dependabot's PR #190 asked for the old feature name, so `cargo metadata` failed in the workspace and in `selahcue-operator`. Keeping ring needed `rustls-no-provider`; keeping the bundled roots needed extra code.

**Consequences accepted.**
- **A root the operating system trusts for this user is trusted by this client, including a TLS-inspecting (man-in-the-middle) root.** Trust depends on the machine, and getting a root in needs no administrator rights: on macOS a standard user can mark a root "Always Trust" in their own login keychain (user-domain trust settings); on Windows a user can add a root to the current-user store (after a confirmation dialog); on Linux and the BSDs `SSL_CERT_FILE` and `SSL_CERT_DIR` REPLACE the system bundle for the process (rustls-native-certs 0.8.4, `lib.rs` lines 118-125: when either is set it is used exclusively). It is a same-user vector, not a privilege escalation, and the Linux test (`tests/test_tls_system_store_linux.rs`) uses exactly this mechanism. The macOS and Windows mechanisms are the platforms' documented behaviour and were not exercised. The previous bundled-roots model did not have this property.
- **What a trusted inspecting proxy can now read.** Before this change an inspecting proxy broke the handshake, because its root was not in the bundled set. Now it can read: the `Authorization: Bearer <account token>` on the quota and generate calls and the full sermon transcript (`selahcue-cloud/src/client.rs` lines 102 and 147); on `openai-notes` developer builds the OpenAI developer key and the transcript (`openai.rs` line 1118); and, because `selahcue-licensing` is written to receive this same `ReqwestTransport` (`selahcue-licensing/Cargo.toml` line 22), whatever it sends when it is wired in: email and password (`POST /v1/sessions`), enrollment and licence keys and device tokens. Not affected: entitlement signatures (the trusted keys are compiled in). A plain CONNECT proxy still sees only host and port, before and after.
- **Revocation is now checked, where the bundled-roots client checked none.** Observed (QA run, reproduced by the author with the same probe against 0.12.28 and this build): `revoked.badssl.com` is refused on macOS by this build (cause "Revoked"; QA measured about 0.9 s) and was accepted by reqwest 0.12.28; Linux accepts it on both (QA run). The OS verifier's checks mean OCSP/CRL requests from the user's machine to the certificate authority's responder (the authority learns which certificate is being checked; no user data is sent) and an extra source of handshake latency. On Windows, from the verifier's source (`windows.rs` around lines 461-469, not run): the end certificate is checked online with a 10 s URL-retrieval budget in total and is accepted if no answer arrives; whether a network that silently drops port 80 pushes a handshake past reqwest's 10 s connect timeout is unverified.
- **Linux, macOS and Windows verification.** Run: the macOS host (the full suite, a live GET to a public host) and a Debian bookworm arm64 container (the full selahcue-cloud suite plus the system-store test: an empty CA bundle makes `new()` fail closed with "No CA certificates were loaded from the system"). Not run: Windows, and the ubuntu CI runner. Windows is the open item (ticket follow-up).
- **Bundled-root exposure goes down, with a Linux residue.** `main` bundled the emSign root affected by RUSTSEC-2026-0381 on every operating system. Now macOS and Windows defer to the operating system's own distrust decisions, and only a Linux machine whose CA bundle still carries that root is exposed (rustls-webpki 0.103.15, RUSTSEC-2026-0382, is still the chain validator there; the fixed 0.103.16 was published 2026-10-20, so under the 14-day rule the bump is on or after 2026-11-03).
- The workspace gains the `rustls-platform-verifier` family of crates and the lock files lose reqwest 0.12's `quinn` entries (five advisories reported by `cargo audit`; `cargo tree` shows the crate was not in the resolved build graph for any target). No aws-lc crate is added.
- Unchanged and still open: a redirect replays a 307/308 request body to another host (17tnw2b9aaz). Resolved by 17tnw2b9aaz (`ReqwestTransport` never follows a redirect).

**Enforcement.** `scripts/import_guards.sh` fails the build if aws-lc, a webpki-roots bundle (`webpki-roots`, `webpki-root-certs`), a native-tls backend (`native-tls`, `hyper-tls`, `tokio-native-tls`) or OpenSSL enters `selahcue-cloud --features http`'s resolved graph for three target triples, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin` and `x86_64-unknown-linux-gnu` (a `cfg(windows)` dependency is invisible to a host-only walk), or if any committed `Cargo.lock` contains aws-lc or a native-tls backend. Known limits of the guard: a dependency gated to another architecture (for example `webpki-roots` on aarch64 Linux, or `webpki-root-certs` on Intel macOS) is not walked; the lock-level checks (aws-lc and the native-tls family) cover any architecture, but they match the canonical `name = "x"` line only, so a hand-respaced lock entry would pass until cargo rewrites it on the next unlocked resolve. The three triples match the platforms CI (ubuntu x86_64), the Windows installer build and the macOS arm64 developer machines use. `selahcue-cloud/src/transport/tls_tests.rs` pins that an unknown signer, a wrong name and an expired certificate are refused before any request byte is sent. Known gap: no automated test on macOS or Windows shows the OS store is consulted at all (a client that trusts nothing from the OS passes the macOS suite); the Linux test and the `#[ignore]`d live probe (`tests/test_tls_live_probe.rs`, run by hand before a release) are the pins.

**Affected items.**
- `implementation/desktop/crates/selahcue-cloud` (Cargo.toml, `transport.rs`, tests), both `deny.toml` files (comments), `scripts/import_guards.sh`.
- Dependabot PR #190, superseded by the PR that records this decision.

**Reversibility.** Reversible: the bundled-roots alternative is about ten lines (`tls_backend_preconfigured` with `webpki-roots` and ring); switching back changes only which roots are trusted.

---

## DEC-018 — The media panel's Import copies images into app storage (OVERRIDES the in-place reference of design §8.5)

- **Date:** 2026-10-01
- **Stage:** Presentation & Media — media library fix (imports vanished on restart and never drew a picture)
- **Decided by:** User (product owner)
- **Type:** Architecture / data ownership
- **Status:** DECIDED

**Decision.** `deck_import_images` (the Presentation media panel's **+ Import**) **copies** each picked PNG/JPEG into the app's own media store, `<app_data>/media/import-<n>.<ext>`, and registers the copy. It no longer records the picked path in place. The registry is saved to the existing `media_asset` table and reloaded at launch.

**What it overrides.** `IMPORT-presentation-design.md` §8.5 and ADR-0024 left `deck_import_image` reference-in-place and only copied on the `.pptx` route. The owner chose copy-on-import for both: an imported picture then survives the original being moved, renamed or deleted (a USB stick, a cleaned-up Downloads folder), which is the ordinary church workflow.

**Why it was needed at all.** Two independent defects made imports unusable: the launch workspace was built from the demo's eight fake `demo://` assets and **nothing loaded a saved registry** (`media_store::load` and `media_repo` had no production caller), and an image tile never drew its picture (no thumbnail path existed). Persistence is the prerequisite step 3a of the import design.

**Consequences accepted.**
- Disk use grows by the size of each imported picture (≤64 MiB per file, ≤1000 assets). Removing an asset **deletes the app-owned copy** — and only an app-owned one (`is_app_owned`); a legacy asset that points at the operator's own file is unregistered and the file is never touched.
- The operator's own file name is kept separately (schema v24, `media_asset.name`), since the stored name is generated.
- Re-importing the same file adds a second copy: there is no content-hash de-duplication (it would need a new dependency).
- Generated file names are never reused within a session, because the render engine caches decodes by path.

**Affected items.**
- `IMPORT-presentation-design.md` §8.5 (first bullet) and ADR-0024 decision 8 — updated to match.
- Schema **v24** (`ALTER TABLE media_asset ADD COLUMN name TEXT`, forward-only; NULL for every existing row).
- The remove-from-library confirmation no longer says "You can undo it": removal is not undoable and now deletes the copy.

**Reversibility.** Reversible for new imports by returning the command to in-place registration; copies already made would remain valid library assets. Schema v24 is additive and need not be undone.

---

## DEC-017 — `PASSWORD_INVALID` on password-reset confirm: a second sanctioned exception to the FR-529 collapse (AMENDS DEC-012)

- **Date:** 2026-08-30
- **Stage:** Platform licensing / customer auth — FR-551, ticket [86ak5p9aq](https://app.clickup.com/t/86ak5p9aq), PR #16
- **Decided by:** User (product owner)
- **Type:** Security posture — accepted risk, with a named follow-up
- **Status:** DECIDED

**Decision.** `confirmPasswordReset` may return the distinct code `PASSWORD_INVALID` when a **valid, live** reset token is presented with a password that fails policy, instead of collapsing to `VALIDATION_FAILED`. This is the **second** sanctioned exception to the FR-529 error collapse, after FR-523's `EXPIRED`. The owner accepts the residual risk described below, **paired with a required follow-up to throttle `confirm_password_reset`**.

**What this fixes.** FR-551 also reorders the function so the token is fully validated — presence, lookup, `compare_digest`, purpose, consumed, expiry — **before** the password is examined. Previously the password was validated first, which was an enumeration oracle: an attacker submitting a deliberately weak password learned from the error code whether a token was real. Closing that oracle is not the subject of this decision; it is unambiguously correct and needs no exception.

What *does* need an exception is the user-facing half. Under the absolute collapse, a user holding a **good** link who chooses a policy-failing password is told the link is broken — permanently, with no way through, because the client cannot distinguish the two cases unless the server splits the code. That is the DEC-012(a) loop this decision closes.

**Accepted risk.** The split gives any caller already holding a live reset token a **repeatable, non-destructive liveness oracle**: submit any policy-failing password, and `PASSWORD_INVALID` rather than `VALIDATION_FAILED` confirms the token is live *without consuming it*. Before the change, testing liveness required submitting a valid password, which consumed the token — probing was destructive and self-limiting. It is now silent and repeatable.

**Why this is accepted rather than blocking** — three reviewers converged on it independently and all graded it Low:

- The capability delta is **stealth only**. Anyone holding a live token can already do the strictly worse thing: complete the reset and take the account.
- The 2^256 token space makes the oracle useless for *finding* tokens; it only confirms one already held.
- Timing adds nothing beyond the sanctioned code — consumed-vs-live measured at **+7 µs** (d=0.036 at ~20,000 samples/class). For scale, the DEC-013 email-existence gap next door is **+437 µs**, 15–20× larger and already accepted.

**Required follow-up (not optional).** `confirm_password_reset` is throttled by **nothing** — verified by measurement at the service, view and URL layers; only `resend_email_verification` spends a budget. The DEC-013 throttling follow-up must be extended to name `confirm_password_reset`, which bounds the probe's repeatability without touching the fix. Until it lands, the oracle repeats indefinitely and alerts no one.

**Evidence.** Sana (security): oracle closed on all five error exits, wire layer rebuilds errors from `SAFE_MESSAGES`, residual reported as accepted-by-design. Vera (performance): the reorder neither introduced nor narrowed the timing channel (+18–34 µs unknown-vs-dead on *both* trees); cost ceiling unchanged; no throttle at any layer. Cody (code): flagged that the paper trail did not grant what the code does. Quinn (QA): the collapse is caught by exactly one test in the repository, re-derived independently.

**Affected items.**
- **DEC-012** — its reversibility note reads "additive error code **on authenticated surfaces only**". A password-reset link is not an authenticated surface. That constraint is **amended here** for this one surface; it otherwise stands.
- **FR-529** and **CON-P6** — both currently name FR-523's `EXPIRED` as the *only* sanctioned exception. Both must be updated to name `PASSWORD_INVALID` on reset-confirm as the second.
- `selahcue_api/graphql/errors.py` — its in-code claim that this is "the ONLY sanctioned split" now has a record behind it.
- Marketing client — `SERVER_ERROR_CODES` does not list `PASSWORD_INVALID`, so it degrades to a generic server error; and `passwordPolicy.ts:6-17` documents the **pre-FR-551** ordering as its rationale, which this decision falsifies. Tracked as a follow-up (see below); no security property rests on either.

**Interim record note.** ClickUp was unreachable when this landed (no MCP tooling in any session that day), so the marketing follow-up ticket — client `PASSWORD_INVALID` handling, the falsified `passwordPolicy.ts` rationale, and a `strip()`/`trim()` whitespace divergence on U+001C–U+001F/U+0085 — exists only in PR #16's body and this entry. The owner accepted that as the interim record and the ticket is to be created when ClickUp returns.

**A contradiction this resolves, which predates the change.** FR-551's own acceptance criterion already required the split — *"valid token + weak password produces a **password** error, not a token error"* — while FR-529, in the same PRD, called FR-523's `EXPIRED` "the only sanctioned exception". The two requirements contradicted each other as written, before any code was touched. The review finding that the paper trail did not authorise the behaviour was correct; what it had found was this pre-existing inconsistency, not a new carve-out invented by the implementation. CON-P6, FR-529 and §14's threat summary are amended here to name both exceptions and stay consistent with FR-551.

**Reversibility.** Reversible: revert the surface to the collapsed code. Doing so reopens the DEC-012(a) loop in full — a user with a valid link and a policy-failing password is again told the link is broken, forever. There is no third option; the client cannot separate the cases unless the server splits the code.

---

## DEC-016 — ProPresenter UI adoption posture: adopt/adapt/reject per the Operator UI PRD (DECIDED)

- **Date:** 2026-08-28 (proposed) · 2026-10-04 (decided)
- **Stage:** Owner-commissioned ProPresenter UI report + PRD (pre-ticket; Diego cuts ClickUp tickets only after the owner gate)
- **Decided by:** User (product owner). Proposed by Product Manager (Priya) on 2026-08-28. The answers to OQ-1…OQ-9 are the owner's: written in the owner's comment on the gate ticket [86ak7kgja](https://app.clickup.com/t/86ak7kgja) on 2026-10-04 ("all questions has the default as the answer"; OQ-3 amended) and confirmed by the owner in chat the same day. Accepting the posture below and the two ticket-level rulings were drafted by Claude at the owner's instruction in chat and approved by the owner with that plan.
- **Type:** Product scope posture (operator console UI)
- **Status:** DECIDED

**Proposal.** SelahCue selectively imports ProPresenter interaction patterns per `docs/product/prds/SelahCue-Operator-UI-PRD.md` §13: **8 adopt · 15 adapt · 14 reject · 5 already-ship**, grounded in the cited evidence report `docs/research/PROPRESENTER-UI-RESEARCH.md` (Rowan, 2026-08-28) and the owner's two annotated screenshots. First slice = the owner-flagged slide-grid view-density cluster + thumbnail-size slider, plan section groups + durations, attention badges, song group colours + hotkeys, and re-semanticised per-screen status.

**Rejections that are already structurally decided elsewhere** (restated, not re-decided): click-to-live slide firing (violates the FR-012 staging invariant), audience rendering in the operator WebView (ADR-0002/0003), per-slide style painting (content⟂theme, THEME-MODEL spec), Looks/edge-blend/mirror screen types (NAV-IA §3 deferral stands).

**Recorded facts from the research that future work must honour:**
1. **Version house rule** — Renewed Vision abandoned `7.x`; current is **ProPresenter 21.4.2 (2026-07-01)**. Repo docs framed on "ProPresenter 7" (`COMPETITOR-MATRIX.md`, `LIBRARY-ORGANISATION-RESEARCH.md`) carry stale labels, and `renewedvision.com/propresenter7/whats-new7/` (cited five times in the matrix) is now HTTP 404. Write "ProPresenter (v21.x)" or "7.x-era", never bare "ProPresenter 7".
2. **Colour-semantics guard** — ProPresenter's screen indicators use red=off; SelahCue's UX-CANONICAL uses red=live. No imported pattern may carry the reference product's colour semantics.
3. **Evidence grades** — the stacked "Show" view, per-presentation header icon roster, countdown badges and preview audio meter are owner-screenshot-derived and vendor-undocumented; group hotkeys are Pro6-documented only. Each is adopted on SelahCue's own merits and designed from SelahCue's model, not cloned.

**Decision (2026-10-04).** The posture above stands as proposed: PRD §13, **8 adopt · 15 adapt · 14 reject · 5 already-ship**. Every ProPresenter pattern is adopted on SelahCue's own model, never cloned, and no imported pattern may carry the reference product's colour semantics.

**Answers to the open questions (PRD §28).** The owner's answer for every question still open on 2026-10-04 is the PRD's stated default.

| OQ | Question | Answer | Recorded |
|---|---|---|---|
| OQ-1 | Default view density | Grid at the middle tier (step 7, 6 columns); a one-constant change per surface if it is revisited | owner, 2026-10-04 (default) |
| OQ-2 | Arrangements priority | FR-212 stays LATER | owner, 2026-10-04 (default) |
| OQ-3 | Content marketplace | **Yes, wanted, in V2.** The owner asked on 2026-10-04 for a low-priority "SelahContent" ticket ([17tnw2b2k21](https://app.clickup.com/t/17tnw2b2k21)). Not in this epic's scope and not sequenced into its MVP | owner, 2026-08-28 and 2026-10-04 |
| OQ-4 | Audio bin | Stays out until the DEC-003 media engine lands | owner, 2026-10-04 (default) |
| OQ-5 | Screen-status semantics | The PRD mapping as written: red dot = the screen is rendering live content, struck through = disabled | owner, 2026-10-04 (default) |
| OQ-6 | Stacked view default | Opt-in first | owner, 2026-10-04 (default) |
| OQ-7 | Group hotkey letters | Auto-assigned only in v1 (the Proclaim model) | owner, 2026-10-04 (default) |
| OQ-8 | Staging invariant vs click-to-live | Keep the staging invariant and add a double-click accelerator | owner, 2026-08-28 |
| OQ-9 | "Presenter One" identity | The WorshipTools Presenter substitution stands | owner, 2026-10-04 (default) |

**Ticket-level rulings (drafted by Claude at the owner's instruction, approved with the plan, 2026-10-04):**
- **Attention badges (UI-A2, [86ak7kgnm](https://app.clickup.com/t/86ak7kgnm)):** the "over-long text" badge is descoped from the first slice, because no detection for it exists on main. The three attention types that have real detection ship (missing media, missing presentation, unassigned output). A later ticket would ask the engine for a ShrinkToFit-floor signal. The badge stays specified.
- **Wording:** keep the labels operators already see in the shipped console; do not introduce a second PREVIEW/LIVE versus STAGED/ON AIR vocabulary.

**Implementation conditions carried from the specs (not decisions):**
- FR-214 (OQ-5): `SCREEN-STATUS-spec.md` §7 F2 asks that the per-screen live signal be verified against [86ak4xxwm](https://app.clickup.com/t/86ak4xxwm) before the build is sized. The shipped status pill (`dist/app.js`, `statusPillFor`) uses "LIVE" to mean the output is healthy and assigned, not that on-air content is playing, so the new meaning needs a different word or the old pill needs re-labelling. If the signal does not exist, the spec's own fallback is enabled / closed / disabled / fault with LIVE added when the signal arrives.
- FR-211 (OQ-7): `B` can never mean Bridge, because it is Blackout.

**Flag for Product (not decided here).** `DOUBLE-CLICK-GO-LIVE-proposal.md` found the double-click accelerator already ships three different ways. Two of them, the console Slides tab and the Presentations Library grid, write straight to Live without verifying the commit. Only the scripture list is hardened. This bears on the staging invariant and needs an FR of its own.

**Gate state.** Scope note from 2026-08-29: FR-202 (duration roll-ups) shipped under epic 86ajxxqtp (PRs #12 and #13), outside this gate. FR-201, FR-204, FR-205, FR-206, FR-210, FR-211 and FR-214 have specs and Figma frames and no implementation on main as of 2026-10-04. The five design specs still say "DEC-016 remains PROPOSED"; they have not been edited and should be refreshed when each ticket is next touched.

**Reversibility.** Reversible: this is a scope posture. The work it gates is design-only so far, and the one slice that shipped (FR-202) did so independently of it.

---

## DEC-015 — Development builds mint a dev-signed entitlement; `make` never requires activation

- **Date:** 2026-08-26
- **Stage:** Platform licensing implementation (EPIC-PL-C desktop enforcement client, [86ak5mn11](https://app.clickup.com/t/86ak5mn11))
- **Decided by:** User (product owner)
- **Type:** Developer experience + security boundary
- **Status:** DECIDED

**Decision.** `make launch`, `make output`, `make operator` and `make mobile` must run without activation or an account. The owner offered "bypass or mint"; **mint is taken**, realised through the key-set mechanism DEC-011 already requires:

1. **Debug builds** carry a **dev public key** in the trusted key set alongside production's; **release builds must not**.
2. `make` supplies an entitlement signed by the matching dev private key, carrying its own `key_id`.
3. **No bypass branch exists in the enforcement path.** Signature verification, expiry handling and cache behaviour all run for real; only the trusted-key set differs by build profile.

**User rationale.** "Running via `make` should either bypass license/account verification or mint a new license for now until when I want to QA it." Enforcement QA is to be opted into deliberately, later — development must not be gated on the licensing stack in the meantime.

**Why mint rather than bypass.** A bypass is a branch that skips verification, and it is the highest-value target in the product: whatever flips it — an env var, a config file, a flag visible in `strings` — grants unlimited entitlement. It also means the shipped path is not the developed path, so the first real QA would be the first execution. Minting keeps one code path.

**Required control.** A test asserting the dev `key_id` is **absent** from the trusted set under release configuration, with a **positive control** asserting it is present in debug — otherwise "absent" is indistinguishable from a mechanism that adds no keys at all. Mutation-verified per the repo bar (make the dev key unconditional → RED → restore, siblings running, never `--exact`). The dev **private** key is deliberately committed and named as non-production: a secret that is intentionally public cannot be mistaken for one that leaked.

**Affected items.** `selahcue-licensing` trusted-key set and `key_id` handling; root `Makefile` run targets; the dev entitlement's grants stated explicitly rather than relying on client defaults (see DEC-014's restrictive-default requirement).

**Reversibility.** Fully reversible — removing the dev key from the debug set restores unconditional production verification with no schema, wire or API change.

---

## DEC-014 — Entitlement fallback plan: gated before client enforcement, and new issuance must name a plan

- **Date:** 2026-08-26
- **Stage:** Platform licensing implementation (entitlement catalogue, [86ak10abc](https://app.clickup.com/t/86ak10abc)); raised as Finding F1 by independent security review
- **Decided by:** User (product owner)
- **Type:** Product + security posture (entitlement resolution)
- **Status:** DECIDED

**Decision.** Both halves adopted:

1. **A hard gate:** plan assignment (or alias repointing) must be complete **before** the desktop enforcement client (EPIC-PL-C) ships, recorded as a blocking dependency on the enforcement work rather than only as a note on the catalogue ticket.
2. **New issuance must name an explicit plan**, so licences stop inheriting `LEGACY`.

**Supporting evidence.** Migration `0002` seeds `LEGACY` as the sole `is_fallback=True` plan with `screen_outputs: unlimited`, `ndi_outputs: unlimited`, `watermark: false`; migration `0003` maps every existing `feature_scope` to it; and `resolve_plan_for_license` (`catalogue/services.py:240-249`) routes any licence with no assignment and no alias there — **including every future licence issued with a novel scope**, since issuance takes `feature_scope` as free staff text and requires no plan. The fallback is therefore the most permissive plan in the catalogue.

**Why this is a sequencing decision, not a bug.** It is a deliberate no-regression bridge: nothing enforces these limits client-side today, so the manifests issued during the bridge grant exactly what the client already does, and the one dimension with per-use serving cost (STT) is held at `0`. The risk is timing — the day enforcement begins honouring these values, every unassigned licence holds a signed better-than-Platinum entitlement **cached offline until licence expiry** (DEC-004), and Free orgs left on the fallback never show the FR-548 watermark.

**Related client-side requirements** (cannot be enforced server-side; pinned on 86ak5mn11): an **absent** grant key must fall back to a **restrictive**, Free-shaped client default, since removing signed data is far cheaper for an attacker than forging it; and a **valid** degraded manifest (900 s expiry) must not evict a longer cached entitlement, which FR-518's keep-prior-cache rule does not currently cover.

**Reversibility.** The gate is procedural. Requiring a plan at issuance is a validation change, reversible by relaxing it; existing licences are unaffected until assigned.

---

## DEC-013 — Password-reset / verification token mint drops PBKDF2 (`86ak66r5c`)

- **Date:** 2026-08-26
- **Stage:** Platform licensing / red-`main` remediation ([86ak66r5c](https://app.clickup.com/t/86ak66r5c))
- **Decided by:** User (product owner), on unanimous review (security, performance, code)
- **Type:** Security posture + performance
- **Status:** DECIDED

**Decision.** Remedy B, with three conditions **in a single commit**:

1. The token mint stores a **cheap hash** instead of `make_password`. **The `token_hash` column is retained** — it is parked by documented convention (ADR-0023 specifies `CustomerSession` as a structural clone of `DeviceToken`), so there is no migration.
2. The dummy timing equalisers are removed **with it**. **These line numbers are branch-relative.** On `fix/86ak643rc-api-red-main` (1169 lines) they are `apps/accounts/services.py:882`, `:893` and `:1111`; on `main` (1016 lines) there are only **two** equivalents — `:740` (resend) and `:958` (reset) — because the second resend equaliser exists only on the branch. Anyone applying this to a different base must re-locate them by the marker string `timing-equalizer-not-a-real-token`, not by line number.
3. **ADR-0023 is amended at line 24**, where `CredentialToken` is described as "(same storage shape)" as `CustomerSession` and so inherits that entry's `token_hash = make_password(token)` claim. **Line 22 (`CustomerSession`) is unchanged by this decision, and line 20 (`CustomerUser.password_hash`) must not be swept up** — passwords keep PBKDF2.

**Supporting evidence.** Key-stretching compensates for **low-entropy** secrets; these have no deficit to compensate — `_generate_token` is `secrets.token_urlsafe(32)`, 256 bits of CSPRNG output, and NIST SP 800-63B draws the same line. `token_hash` is **write-only**: production writes it at mint and never reads it, proved live by `tests/test_revocation_cascade.py:213,227` creating tokens with `token_hash="hash-{tag}"` — a value no hasher produced — while every authentication in that suite still works. The verification path is `token_fingerprint`, an **HMAC-SHA256 keyed by `SECRET_KEY`**: in a database-only leak an attacker cannot even *test* a candidate without that key, whereas the PBKDF2 column stores its salt beside the hash and is offline-testable from the DB alone. For this input class the keyed fast hash is **strictly stronger at rest** than the unkeyed slow one. Tokens live 1 hour (reset) / 24 hours (verify), single-use, with all sessions revoked on password change.

**Why the equalisers move in the same commit.** The constant-time floor pads any branch finishing *under* it and only exposes one that *overruns*. Removing PBKDF2 from the mint alone drops that branch to ~1.4 ms (padded to the 400 ms floor) while the dummy branches keep burning ~450 ms — so the **non-existent-account** branches overrun and the existing-account ones do not, and a fast response comes to mean "account exists". The account-existence oracle would not merely survive: it would **return reversed**.

**Measured effect.** Eligible branch 114.6 → **1.4 ms**, unknown 111.5 → **0.3 ms**; the existing 0.4 s floor retains **≥25× headroom** on the slowest observed runner; endpoint CPU −99%; caller latency and thread parking unchanged. Remedy A (raising the floor to 0.75–0.8 s) was rejected: it doubles caller latency, doubles the burst worker-pool saturation window, keeps the full CPU burn, and re-opens on every faster runner.

**Explicitly unchanged — and note a grep finds four PBKDF2 sites, not three.** The login equaliser `_DUMMY_PASSWORD_HASH` — defined `main:295`, consumed by `check_password` at `main:792` (branch `:410`/`:945`) — and `password_hash` itself — passwords are low-entropy and keep PBKDF2 unconditionally. `AppLicenseKey.secret_hash` is out of scope: it **is** read back via `check_password`. `DeviceToken.token_hash` (`devices/services.py:150`) shares the write-only pattern but has no timing floor and therefore no oracle to invert; tracked separately.

**Amendment (86ak69u8u, PR #96 security review — Sana).** The `DeviceToken.token_hash` item this entry "tracked separately" was closed on the same reasoning recorded above: high-entropy CSPRNG input (`_generate_full_token`, 160 bits), a genuinely write-only column (`authenticate_device_token` never reads it, verified by tracing the call site), and no user/wire-supplied value can ever reach it — the exact conditions under which a keyed fast hash is strictly stronger at rest than PBKDF2. `token_hash` now stores `HMAC-SHA256(SECRET_KEY, "device-token-hash:" + token)` in place of `make_password(token)`. This amendment records that closure; it did not itself go through a fresh product-owner review the way DEC-013's own mint change did — the review round (Sana, security; Quinn, QA) is the record of unanimous technical agreement, ADR-0022 is amended to match, and `CustomerSession.token_hash` (the one other column DEC-013's own condition 3 named as unchanged) remains on `make_password` by that same, still-standing, condition.

**Reversibility.** Reversible by restoring `make_password` at the mint **and** the three equalisers together. Reverting either alone reintroduces the inverted oracle.

---

## DEC-012 — EXPIRED error code: split by surface — explicit on licence/entitlement, collapsed on auth tokens (D6)

- **Date:** 2026-08-25
- **Stage:** Platform licensing decision round (Platform PRD v1.2 amendment; decision ticket D6 [86ak120fz](https://app.clickup.com/t/86ak120fz))
- **Decided by:** User (product owner)
- **Type:** Product + security posture (API error-surface design)
- **Status:** DECIDED

**Decision.** The "distinct EXPIRED error code?" question is split by surface rather than answered once:

1. **Licence/entitlement state → expose `EXPIRED` explicitly** (Platform PRD FR-523): a distinct coded error on the authenticated licence/entitlement surfaces (refresh, manifest issuance, activation).
2. **Auth tokens (`verify_email`, `confirm_password_reset`) → keep the collapse** (FR-529): unknown / consumed / expired / wrong-purpose token failures stay indistinguishable.
3. **Two fixes that leak nothing**, decided alongside: **(a)** `confirm_password_reset` must validate the token **before** the new password — a live defect verified in the tree (`apps/accounts/services.py:968` calls `_validate_password()` before the token lookup at 973–987, both raising the same `_validation_error()`, so a valid link plus a weak password is indistinguishable from a dead link and the user loops forever); reorder plus a regression test pinning the order (FR-551). **(b)** The `/verify` and `/reset` landing pages always offer "request a new link", whatever the error, since the API deliberately cannot say why a token failed (FR-552; `resendVerificationEmail` already ships, 86ak120ac).

**User rationale.** No enumeration oracle exists on the licence surfaces — a church told "your licence expired" learns nothing about anyone else's account, and collapsing it into VALIDATION_FAILED only generates support load. On auth tokens the anti-enumeration stance of the independent security review stands. The two fixes remove the user-visible dead end (a verification email in spam past its 24h TTL; a reset link clicked after its 1h TTL) without telling an attacker anything: reordering converts "your link is broken" into "your password is too short", and the unconditional resend affordance is the entire remedy when a link expired.

**Affected items.** Platform PRD v1.2: FR-523 and FR-529 finalised, FR-551/552 added, CON-P6's sanctioned exception recorded. Delivery: a defect ticket for (a) — a user-visible loop, not a nice-to-have.

**Reversibility.** Additive error code on authenticated surfaces only; the public-surface collapse is untouched, so the anti-enumeration posture cannot regress by this decision.

---

## DEC-011 — Entitlement signing keys: no KMS at MVP (accepted risk, named revisit trigger); client trusts a key SET + `key_id` from the first build; both activation paths retained (D5)

- **Date:** 2026-08-25
- **Stage:** Platform licensing decision round (Platform PRD v1.2 amendment; decision ticket D5 [86ak10gb9](https://app.clickup.com/t/86ak10gb9))
- **Decided by:** User (product owner)
- **Type:** Security architecture (entitlement signing custody + rotation), deliberately split by cost and reversibility
- **Status:** DECIDED

**Decision.** Three parts:

1. **Custody: NO KMS at MVP.** The Ed25519 entitlement signing key stays in the hosting platform's encrypted secret store, with a single documented holder. **Accepted risk, recorded explicitly:** whoever obtains the private key can mint unlimited entitlements at any tier, valid for any duration, entirely offline — no server call to rate-limit, no login to detect, no audit row, no way to know it happened; rotation is the only remedy. **Revisit trigger: first revenue, or the first N paying orgs — whichever comes first.** A deferral with a named end, not a permanent position. It enters the launch security review (86ak11w10) as an accepted-risk item rather than being discovered there as a finding.
2. **Rotation: the client trusts a KEY SET from the first shipped build — not deferrable.** The public key is compiled into every installed desktop copy; a single-key client means any future key change rejects every new entitlement everywhere at once, unfixable by shipping an update because the machines that matter are deliberately offline. Required in the first build that verifies an entitlement: the client holds a **set** of trusted public keys; the manifest carries a **`key_id`**; the rotation procedure is documented (add new key to the client set → ship → wait for adoption → start signing with the new key → retire the old after the overlap window). Cost: an array instead of a constant, plus one field — and it is what makes part 1 a safe deferral.
3. **Activation: account login is the primary path; the enrolment key is retained as delegation. No code change** — this is already DEC-004's model and both paths ship. Removing the key path was considered and rejected: it deletes tested code, and it costs the volunteer-installer case (a volunteer setting up sound-booth machines would otherwise need the admin's account password on each one).

**Scope bar (recorded with the decision).** Signing raises the attack cost from "edit a JSON file" to "patch and re-sign a binary". It does not defeat an attacker who controls the machine, and no custody scheme would — build to that bar and no further.

**Affected items.** Platform PRD v1.2: FR-518 (trust-set shape + `key_id`) and FR-538 (custody, accepted risk, revisit trigger, rotation procedure, runbook) finalised; RISK-502 mitigation updated. Launch security review 86ak11w10 gains the accepted-risk item.

**Reversibility.** Part 2 is the reversibility mechanism itself: once the key set + `key_id` ship, custody can be upgraded (or a leaked key rotated out) at any time without touching an installed copy. Part 1 is explicitly temporary with a named trigger.

---

## DEC-010 — SUSPENDED is a soft, reversible licence state; REVOKED remains the terminal, token-killing act (D3)

- **Date:** 2026-08-25
- **Stage:** Platform licensing decision round (Platform PRD v1.2 amendment; decision ticket D3 [86ak10g8q](https://app.clickup.com/t/86ak10g8q))
- **Decided by:** User (product owner)
- **Type:** Product policy (licence lifecycle severity)
- **Status:** DECIDED

**Decision.** `SUSPENDED` is softer than `REVOKED`, and reversible. Suspended: running devices keep working (existing device tokens stay valid), new activations are refused, cloud/AI features stop, and reinstatement returns the licence to its **prior status**. Revoked: tokens killed by the hourly cascade, terminal. Today the two are operationally identical — both sit outside `ACTIVATABLE_KEY_STATUSES` (`apps/devices/services.py:40`), so the cascade (`apps/devices/tasks.py`) kills device tokens for both, making SUSPENDED a status with no distinct meaning.

**User rationale.** A commercial problem degrades commercial surfaces, not the show. A suspension is a lever for a billing situation that is expected to resolve; killing a church's presentation tokens over a failed card is disproportionate and hits during a service. Revocation is the deliberate, terminal act and keeps its teeth.

**Implementation notes (recorded with the decision).**
- `SUSPENDED → prior status` requires the **prior status to be recorded at suspension time** — a schema implication, not just a service one — or reinstatement cannot know where to return.
- The revocation cascade must be **scoped so SUSPENDED is not a token-killing state** — the actual code change, landing with cascade correctness (86ak1099u); reachability of SUSPENDED is the state-machine ticket's job (86ak5mn00).
- A suspended licence's already-cached offline entitlement keeps working until its own expiry, consistent with the PRD's RISK-501 — intended behaviour, not a hole.

**Affected items.** Platform PRD v1.2: FR-504, FR-510, FR-522 finalised (plus FLOW-506, the SUSPENDED state-machine row, and the FR-520 enforcement ladder); FR-535's deferral narrows to D2 only.

**Reversibility.** The severity split is policy over an existing state machine; tightening SUSPENDED later (e.g. a tiered abuse-suspension) is additive and does not invalidate the recorded-prior-status schema.

---

## DEC-009 — Renewal grace: 7-day grace period, then fallback to the Free tier at the next session start (D4 — AMENDS DEC-005)

- **Date:** 2026-08-25
- **Stage:** Platform licensing decision round (Platform PRD v1.2 amendment; decision ticket D4 [86ak10ga1](https://app.clickup.com/t/86ak10ga1))
- **Decided by:** User (product owner)
- **Type:** Product policy (renewal/lapse behaviour) — **amendment to DEC-005**, not a free-standing decision
- **Status:** DECIDED
- **Amends:** DEC-005 point 2 (offline entitlement = full licence window, **no separate grace**). That rule is reopened and amended; DEC-005 point 1 and everything else stand.

**Decision.** A lapsed subscription gets a **7-day grace period, after which it falls back to the FREE TIER** — not a shutdown. A lapsed licence never stops the app: for 7 days after `expires_at` the entitlement keeps the full tier grants with renewal notices; after day 7 it degrades to Free (watermark, 1 device, 2 outputs, no NDI, 30 min STT).

**Two rules are the substance of the decision, both normative:**

1. **The Free-tier fallback takes effect at the NEXT SESSION START; a session already running finishes on the entitlement it began with** (PRD FR-549). Falling to Free is a downgrade that changes four things a congregation can see — the watermark appears, NDI feeds stop, outputs drop to 2, the device allowance drops to 1 — and if day 7 elapses at 10:40 on a Sunday, all four would land mid-service. FR-548 already forbade exactly this for the watermark ("never applied, removed or altered mid-session as an enforcement reaction"); the identical rule now extends to the **whole** downgrade. Grace expiry is a state change the operator console reflects immediately and the output path honours only at a session boundary. Without this rule, a 7-day grace merely delays a mid-service degradation by a week.
2. **A downgrade must not deactivate or revoke surplus devices** (PRD FR-550). When a 3-seat Pro org drops to Free's 1 device, all device records and tokens stay intact; the limit is enforced at **session start** — the first device to start a session gets it, the others are told why and offered the upgrade path. Re-subscribing restores the org exactly as it was, with no re-activation and no burnt instance slots. The rejected alternative — deactivating surplus devices on downgrade — destroys state on a billing event and forces every device through re-activation on renewal.

**Affected items.** Platform PRD v1.2: FR-521 finalised; FLOW-505 (the hard case) resolved; FR-549/550 added to carry the two rules; FR-516, the EXPIRED state-machine row, AS-P5, §18 and §24 updated. DEC-005's status annotated with this amendment.

**Reversibility.** The grace length (7 days) is policy data; the two rules are invariants of the never-blank posture (NFR-024/NG-P2) and should survive any future change to the grace length or fallback tier.

---

## DEC-008 — D1 partial closure: tier structure and entitlement limits (Free/Pro/Platinum), seat unit, STT quota period and scope; pricing and affiliate terms stay open

- **Date:** 2026-08-25
- **Stage:** Platform licensing decision round (Platform PRD v1.1 amendment, same day as the PRD's first issue; decision ticket D1 [86ak10gph](https://app.clickup.com/t/86ak10gph))
- **Decided by:** User (product owner)
- **Type:** Product / commercial model — **partial closure of D1**; the remainder stays open
- **Status:** PARTIALLY DECIDED

**Decision.** The plan/tier structure and entitlement limits:

| | Free | Pro | Platinum |
|---|---|---|---|
| Seats | 1 device | 3 seats, each with its own licence | 7 seats, each with its own licence |
| Screens/outputs | 2 | 5 | 10 |
| NDI outputs | none | 5 | 10 |
| STT | 30 minutes | 5 hours | 10 hours |
| Watermark | on all output | none | none |

Owner, verbatim: "the names can change in the nearest future, the hrs for STT can also change as this is dependent on the AI subscription we start using" — hence the PRD makes the catalogue data-driven (FR-544) and keeps tier names out of the manifest's semantics (FR-545). **Same-day follow-up decisions:** a **seat** is a device instance/activation under the org's **single** licence key — "each with its own license" means its own activation/device token, not its own `AppLicenseKey` (AS-P8; DEC-004 unchanged, matches the shipped code, no migration); the **STT quota period** is per calendar month, resetting on the billing anniversary (AS-P6); the **STT quota scope** is pooled per org across all seats (AS-P7).

**Affected items.** Platform PRD v1.1 (2026-08-25 amendment): FR-515/516/533/546 released; EPIC-PL-I (FR-544–548: data-driven catalogue, value-carrying manifest, org-pooled monthly STT metering, exhaustion degrade, Free watermark) added; OQ-P1 reframed as a defect finding (sum-of-key-limits capacity contradicts the one-key-per-org seat model).

**Still open in D1.** Pricing/price points; affiliate terms (the portal stays NOT-V1, 86ak11w7g); AS-P9 (what a screen/output counts); final STT hour values (tied to the AI-subscription choice); tier naming. These continue to gate FR-506, FR-509 (automation facet), FR-534, catalogue pricing content, and METRIC-505's baseline.

**Reversibility.** The volatile values (names, STT hours) are data by design (FR-544/545), so revising them is a data change, not a release; the seat-unit and quota-scope decisions match the shipped code and require no migration to hold.

---

## DEC-007 — Customer identity: traditional email/password auth (SelahCue-owned), superseding self-hosted Logto/OIDC

- **Date:** 2026-08-11
- **Stage:** Customer-identity workstream (Platform API account surface + desktop sign-in) — revises the DEC-006 technology direction
- **Decided by:** User (product owner)
- **Type:** Architecture (identity)
- **Status:** DECIDED
- **Supersedes:** DEC-006 (self-hosted Logto/OIDC). ADR-0022 (customer-identity via OIDC/Logto) → **Superseded**.

**Decision.** Customer sign-in / identity is built as **traditional email + password authentication owned by SelahCue**, on the existing Django 5.2 + Strawberry Platform API — **not** a self-hosted IdP and **not** OIDC. Concretely: a new `CustomerUser` login principal (email + Django-hashed password + email-verified state) FK'd to the existing tenant `CustomerOrg`; an **opaque, server-side, hashed session token** modelled on the shipped `DeviceToken` (no JWT/JWKS); and email/password mutations on the account GraphQL surface. **Email verification is IN SCOPE now; 2FA is explicitly DEFERRED** (forward-compatible seam left, no second factor built). The org **enrollment key remains the secondary/OPTIONAL activation path** and account sign-in becomes the **primary** activation path (DEC-004/DEC-005 unchanged).

**User rationale.** "Too much hassle for Logto — let's just use the authentication mode you recommended; we would handle email verification, 2FA later." Self-hosting/operating an IdP (container + its own Postgres + backups + upgrades + data residency) was judged not worth the operational cost for the current stage; building on Django's already-present password hashing and the repo's existing hashed-credential conventions is simpler to ship and operate while preserving the privacy-first, offline-first posture.

**Implications.**
- **Platform API** gains a greenfield identity layer reusing existing seams: `make_password`/`check_password` for passwords (as `AppLicenseKey.secret_hash` / `DeviceToken.token_hash` already do), HMAC-SHA256(SECRET_KEY) fingerprints for deterministic lookup, the `transaction.atomic` + `UniqueConstraint` + IntegrityError-savepoint idempotency pattern, `SafeAPIError`/`ErrorCode` with **no user-enumeration oracle**, and `record_audit_event` on every mutation. Login mints `ActorContext(kind=ActorKind.CUSTOMER, actor_id=<CustomerUser id>, org_id=<CustomerOrg id>)`, making the already-present `require_customer_org()` choke point live and **retiring `SELAHCUE_TRUST_ACTOR_HEADERS` for customers in prod**.
- **Session model** = opaque hashed token (device-token pattern) delivered as an HttpOnly/Secure/SameSite=Strict cookie (satisfying the already-declared `customer_session_with_csrf` route contract) and/or a keychain-stored `account_token` on desktop; instantly revocable (logout, password change, seat removal). Password change revokes all sessions.
- **Account-based device activation** (DEC-005) adds a session-authenticated path that resolves the caller's org → its active `AppLicenseKey` → the **unchanged** `activate_device` instance-limit + show-once `DeviceToken` logic, running **alongside** the untouched enrollment-key `POST /v1/activations`.
- **Devops** DROPS the entire Logto/OIDC operational surface: no IdP container/Postgres/backups/upgrades/KMS, no JWKS/introspection, no PKCE native client, no RP-initiated logout. All `SELAHCUE_OIDC_*` / `LOGTO_*` env keys (marked PLANNED, never WIRED) are removed from `deployments.md`; new keys are `SESSION_TTL`, credential-token TTLs, and an `EMAIL_*` delivery backend (injectable seam; no SMTP creds yet).
- **Never-blank / offline-first UNCHANGED:** offline entitlement = full license window (DEC-005); account session expiry/logout never revokes the device token or blanks live output (NFR-024).

**Still open (routed to product).** Exact `SESSION_TTL` value; self-serve web signup vs invite-only org provisioning (and where the first Admin is created); email-verify/reset token TTLs; email delivery provider; whether `seat_limit` is enforced per-user; multi-org-per-person (v1 = one email → one org via FK).

**Product answers (2026-08-11).** (1) **Self-serve signup** — `registerCustomerUser` creates a **new `CustomerOrg`** (status/plan TRIAL, `created_by_actor_id='self_signup'`) and its **first Admin** in one atomic op; the desktop A0/A1 design (which assumed the org exists) gains a companion sign-*up* path (FE follow-up). (2) **`SESSION_TTL` = 30 days** (refresh rotates; never shortens the offline device-entitlement window). Defaulted (not blocking, revisable): email-verify token TTL **24h**, password-reset token TTL **1h**, email delivery = injectable no-op/console seam (no SMTP creds yet), `seat_limit` enforcement **dormant**, email uniqueness **global** (one email → one org).

**Reversibility.** SelahCue owns the auth crypto and UI now (the trade-off the owner accepted). The opaque-token session and `CustomerUser` schema are additive/forward-only; a future move to an IdP or to 2FA is a new workstream and does not invalidate the shipped enrollment-key or device-activation paths.

---

## DEC-006 — Customer identity: self-hosted open-source IdP (Logto) via OIDC

- **Date:** 2026-08-10
- **Stage:** Customer-identity workstream (resolves the DEC-005 open IdP-technology sub-decision)
- **Decided by:** User (product owner)
- **Type:** Architecture (identity)
- **Status:** DECIDED (technology direction) — implementation approach to be detailed in an ADR

**Decision.** Customer sign-in / identity uses a **self-hostable open-source IdP** — **Logto** as the leading candidate (or a comparable OSS self-hostable IdP, e.g. Zitadel/Keycloak/Authentik/Ory) — integrated via **OIDC**. SelahCue self-hosts the IdP rather than adopting a paid managed provider or building auth from scratch.

**User rationale.** "Use free alternatives… like Logto or something we can even host ourselves." Keeps church identities self-hosted (consistent with the privacy-first, offline-first, no-vendor-lock-in posture and DEC-004's self-hosted model), avoids per-user managed-IdP cost, and avoids owning/hardening bespoke auth code.

**Implications (to be detailed in an ADR + decomposed into tasks).**
- **Desktop** is a native OIDC client → Authorization Code + **PKCE** flow for account sign-in; the org **enrollment key** remains the secondary/offline-friendly activation path (DEC-004).
- **Platform API** becomes an OIDC relying party / resource server: validate Logto-issued tokens, map the IdP subject → a SelahCue **CustomerOrg**/account; account-based device activation runs **alongside** the existing enrollment-key `/v1/activations`.
- **Devops:** self-host + operate Logto (deployment, backup, upgrades, data-residency); auth is one-time online (activation), so offline-first still holds (offline entitlement = license window, DEC-005).
- Session/token/refresh model, MFA/password-reset (provided by the IdP), and account↔org mapping to be specified in the ADR.

**Still open (for the ADR/architecture).** Final IdP product choice (Logto vs alternatives) after a short evaluation; token-validation model (JWKS/introspection); account↔CustomerOrg mapping + multi-user-per-org roles; self-hosting topology + data residency; migration/coexistence with the enrollment-key path.

**Reversibility.** OIDC is a standard interface, so the specific IdP product is swappable; the enrollment-key activation path already shipped remains valid regardless.

---

## DEC-005 — Account setup: build real customer sign-in / IdP now; offline entitlement = full license window (no separate grace)

- **Date:** 2026-08-09
- **Stage:** Account-setup / Platform API (post-DEC-004 licensing build)
- **Decided by:** User (product owner)
- **Type:** Product + architecture scope (builds on DEC-004)
- **Status:** DECIDED — **point 2 amended by DEC-009 (2026-08-25):** a 7-day renewal grace now follows the licence window, after which the subscription falls back to the Free tier at the next session start

**Decision.** For the Desktop **Account setup** flow:

1. **Build real customer sign-in / IdP now** (not deferred). Account sign-in is the primary, shipped activation path; the org **enrollment key stays the secondary/OPTIONAL** bootstrap (per DEC-004). This adds a customer-identity workstream: customer accounts, authentication, sessions, and account-based device activation on the Platform API + a real sign-in on the desktop. (The design already leads with "Sign in to your SelahCue account" as primary; enrollment key is OPTIONAL.)
2. **Offline entitlement = the full license validity window; no separate offline-grace timer/nudge.** The cached entitlement (device token) is valid until the license itself expires — the token-lifetime==license-window behaviour already built in the device-activation slice. Simplest model; never blocks presentation (NFR-024).

**User rationale.** Chose "build real IdP now" over enrollment-key-first-defer, and "match full license window" over a 30-day/7-day grace, in the account-setup PM decision round.

**Affected items.**
- Reverses the enrollment-key-first *recommendation* — real sign-in/IdP is now in-scope (previously an open item in the Platform API README + account-setup handoff open-question #1).
- Offline-grace open question (account-setup handoff #2) → RESOLVED: no separate grace; = license window.
- New workstream (to be created): **customer identity / account authentication** (Platform API account surfaces + desktop sign-in) under the Platform API epic 86ajy5v6k — this is a substantial addition.
- Desktop account-setup implementation now integrates a real sign-in path, not a "coming soon" affordance.

**Still open (sub-decisions).** The **IdP technology** (build on Django auth for customer accounts vs adopt a managed IdP — Auth0/Clerk/Cognito/etc.), session/token model, password-reset/MFA, and pricing tiers (OD-04) — route to software-architect + product before building the customer-identity workstream.

**Reversibility.** Reversible before the customer-identity workstream is built; the enrollment-key activation path already shipped remains valid as the secondary path regardless.

---

## DEC-004 — Licensing model: account-identity spine + activation-cached offline entitlement (hybrid)

- **Date:** 2026-08-09
- **Stage:** Platform API / licensing design (post-MVP monetisation track)
- **Decided by:** User (product owner)
- **Type:** Product / monetisation model (resolves a facet of OD-04 and the Platform API "Customer identity model" open decision)
- **Status:** DECIDED

**Decision.** SelahCue licensing uses an **account-identity spine with account-bound device *instances***, hardened for offline-first:

1. **Account is the identity spine.** A church/org holds a SelahCue account; the plan defines a **device/instance limit**. Cloud features (AI sermon notes, cloud transcription, quota, billing, entitlements) are authenticated and metered against the account — consistent with [DEC-…/Providers & Privacy] "users go through SelahCue, no user keys".
2. **Each install activates once (online) → the server registers a counted device instance and returns a signed, time-boxed entitlement policy cached on the device.** The app then runs **fully offline within an offline-grace window**, re-validating opportunistically when online. This preserves the offline-first guarantee (NFR-015, CON-2) and the never-blank-live-output invariant (NFR-024): a lapsed network or expired session must never block presentation at service time.
3. **The app license key is demoted to an *optional org enrollment/bootstrap token*** (offline/bulk/reseller enrollment), **not** the primary licensed unit. The canonical unit is the account-bound device instance; `AppLicenseKey.device_limit` is reinterpreted as the plan's **instance limit**.

**User rationale.** Chose the hybrid explicitly over pure key-only and pure sign-in-only. Account identity is needed for the cloud AI/quota/billing surfaces (already chosen for Providers & Privacy), but pure sign-in would break offline/air-gapped/low-connectivity church booths; the cached signed entitlement + offline grace reconciles the two.

**Supporting evidence.** Offline-first + never-blank guarantees (PRD NFR-015, CON-2, NFR-024); volunteer-first, cross-platform incl. Linux, Global-South positioning (PRD §competitive, OD-04); the Platform API scaffold already models `activation → device token → entitlement manifest → license:refresh` and flags "policy envelope cryptographic suite" + "offline grace" as open owner decisions (`implementation/api/README.md`).

**Affected items.**
- OD-04 (pricing/positioning) → licensing *model* facet now DECIDED (hybrid); tier/price points still open.
- Platform API "Customer identity model" open decision → resolved to account-spine + device-instance.
- Device-activation slice (`POST /v1/activations`) → built as **account-instance registration issuing a device token** (+ a basic entitlement now; the *signed* offline policy-envelope crypto + real account sign-in/IdP remain open owner decisions, built as follow-ups).
- `AppLicenseKey` reframed as an enrollment/bootstrap token; `device_limit` → instance limit.

**Still open (owner/next):** account sign-in / customer IdP; policy-envelope cryptographic suite + key rotation; offline-grace duration; plan tiers + price points (OD-04 pricing facet).

**Reversibility.** The activation mechanism (device token + cached entitlement) is model-agnostic; if the model changed, the enrollment path (key vs account session) and the instance-limit source would change, not the device-token/entitlement machinery.

---

## DEC-003 — Slides & Media engine: build the authored-deck + media library, defer live video/audio render

- **Date:** 2026-08-03
- **Stage:** Stage 8 (Presentation & Slides epic 86ajp07ce)
- **Decided by:** User (product owner), scoping the /backend-engineer build of the Design-2.0 "Presentation & Media" surface (Figma node 329:124)
- **Type:** Scope boundary (architecture)
- **Status:** DECIDED

**Decision.** The Slides/presentations engine is built as **two subsystems this pass** — the authored slide-deck engine (domain model where slides own layered elements + compose + Preview→Live playback + persistence) and the **media library** engine (a bounded registry of image/video/audio assets with import, missing-file and used/unused detection, and storage accounting) — with a **new forward-only SQLite `deck` + `media_asset` schema**. **Live video/audio playback on the audience output is explicitly deferred** to its own story + ADR: the media library *lists* video/audio assets now, but they cannot yet go live.

**User rationale.** Selected "Deck engine + media library" scope with "new deck/document repo" persistence when the engine was scoped; live video-on-output was surfaced as the largest, highest-risk slice and held back.

**Supporting evidence.** Video-on-wgpu is a heavy new subsystem (decode pipeline + frame-clock sync + preserving the NFR-024 never-blank guarantee with a *live* decoder that can stall), out of proportion to a slide-engine slice and interacting with ADR-0016 decode isolation. Per ADR-0002/0003 it renders in the native compositor, never the WebView. See **ADR-0020** for the full realisation + non-goals.

**Affected items.** New: `selahcue-present::deck` (`SlideDeck`/`AuthoredSlide`/`DeckSession`/`crossfade`/`media_usage`), `compose_authored_slide`; `selahcue-core::media` (`MediaLibrary`/`MediaAsset`/`MediaKind`); `selahcue-data` migrations v16 (`deck`) + v17 (`media_asset`) with `deck_repo`/`media_repo`. Deferred (own follow-ups): live video/audio render; the S8-4 in-webview editor + undo/redo; new LAN wire commands to drive decks; FR-029 auto-pagination.

**Reversibility.** Additive throughout (new modules + additive `CREATE TABLE` migrations); no wire or existing-schema change. Video render can be added later without reworking the model (assets already carry kind/duration/dimensions).

---

## DEC-002 — RBAC: `Clear` (wipe live output) tightened to Producer+ (revised)

- **Date:** 2026-07-23 (original) · **Revised:** 2026-07-24
- **Stage:** Stage 7 gate (batch 7d original; batch 7k revision)
- **Decided by:** User (product owner)
- **Type:** RBAC policy
- **Status:** REVISED — `Clear` is now Producer+ (superseding the 7d "keep as-is")

**Revision (2026-07-24, batch 7k).** When the LAN control was wired to the presenter (7k), `Clear` gained teeth: the batch-7k independent review confirmed a **HIGH** consequence — an **Assistant** (a role that "cannot push to the live output") could `Clear` the live audience output *and* lift an operator-set blackout over the wire. Presented at the 7k gate, the user chose to **tighten it** ("refine: tighten it").

**Decision (revised).** `Command::Clear` now requires a dedicated **`Permission::ClearLive`**, held only by **Operator** and **Producer**. Assistant retains `Navigate` (Next/Previous/SelectItem — which stage *Preview* and do not change Live) plus SearchScripture and Monitor, but **cannot wipe the live output**. `GoLive`, `Blackout`, `Timer` remain Producer+ as before.

**User rationale.** Original (7d): "keep as is; revisit later if there's a need." Revision (7k): "tighten it" — an emergency wipe of the congregation screen must not be available to the lowest control role, especially once it can also lift a blackout.

**Affected items.** `selahcue-lan::rbac` — added `Permission::ClearLive`; `required_permission(Clear)` now maps to it; granted to Operator + Producer. `test_rbac.rs` updated (Clear removed from the navigate set; Assistant/Viewer `Clear` denials asserted; `Clear` added to the Producer+ matrix). The `LiveController` is unchanged — RBAC is enforced by the server before the handler.

**Reversibility.** Trivially reversible by re-mapping `Clear` to `Navigate`.

---

## DEC-001 — Text-to-Speech (TTS) removed from the product roadmap (de-scoped)

- **Date:** 2026-07-23
- **Stage:** Stage 2 gate (refine)
- **Decided by:** User (product owner)
- **Type:** Scope reduction (authorized at gate)
- **Status:** DECIDED

**Decision.** TTS is **not** a requirement for SelahCue's MVP or its planned roadmap. It is reclassified from "later release" to a **non-goal / on-hold** feature, revisited only if the user explicitly requests it in future.

**User rationale.** "Let's hold off on TTS. I don't see it as a major requirement in the long run."

**Supporting evidence (discovery).** Independent research already assessed TTS as the **lowest-value** of the four AI features (a presentation app's congregation reads the screen) and the **highest live-room risk** (audio feedback, mic bleed / self-re-transcription, accidental routing to the house system). See [../research/PROVIDER-TRADEOFFS.md](../research/PROVIDER-TRADEOFFS.md) §3, [../research/CAPABILITY-ASSESSMENT.md](../research/CAPABILITY-ASSESSMENT.md), and open decision OD-02. Discovery already recommended deferring it; the user's decision goes further and removes it from the roadmap.

**Affected items.**
- Product brief `product/PRODUCT-BRIEF.md` §"Text-to-speech requirements" → now a documented non-goal (brief remains the historical source; PRD will mark TTS as an explicit non-goal with this decision cited).
- Open decision **OD-02** → DECIDED (hold off).
- Risk **RISK-008** (TTS audio routing / feedback) → no longer active roadmap risk; retained as conditional (re-activates only if TTS is reconsidered).
- **Stage 11** ("Sermon intelligence and TTS") → becomes **"Sermon intelligence"** only; TTS deliverables dropped.
- Build Goal Contract `BUILD-selahcue.md` → TTS added to Non-goals; TTS-specific sub-clauses of completion predicates C-013/C-018/C-019/C-021 become NOT_APPLICABLE.
- Voice-selection/routing/pronunciation/audio-export TTS work → removed from scope.

**Impact.** Reduces scope and live-service risk; simplifies the audio path (no TTS output-routing/feedback-safety subsystem). No negative impact on core presentation, transcription, scripture detection, or sermon notes. Accessibility use cases that TTS might have served are noted for the PRD's accessibility section to address by other means (e.g. screen-reader compatibility, large-text/high-contrast) rather than built-in TTS.

**Reversibility.** Fully reversible before implementation; TTS research artifacts are retained. Re-scoping TTS back in would return to Stage 2/3 for that feature only.
