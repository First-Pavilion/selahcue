# Public beta installed-app checklist: macOS (Apple Silicon and Intel)

ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (Public Beta W8; go/no-go 12 Dec 2026).
The owner runs this by hand on a **clean** Mac, using the DMG **downloaded in a browser** from the
public download page. Run it once per row of the coverage table in section K. Fill in every row. A
row that cannot be run is **Blocked**, with the reason in Notes; it is never left empty.

How to read this:

- **Expected** is what the source and docs say should happen. Each step cites where that comes
  from, so a mismatch can be traced.
- Points the source alone did not settle were resolved in review; they are listed, with sources, at
  the end. Where a row says the source predicts a Fail, still run it and record what you saw.
- **OWNER PLACEHOLDER** marks an input only the owner can provide (an account, a phone build, a
  second published release).
- Labels in **bold** are copied from the operator UI source
  (`implementation/desktop/crates/selahcue-operator/dist`). If the screen says something else,
  record the exact wording as a Fail. macOS system dialogs are Apple's wording and change between
  releases: record them exactly.

Keep account emails, passwords, enrollment keys, transcripts and audio out of this file. Record
request IDs and test data only, as in `DEPLOYMENT.md` › Free account and activation acceptance.

Results column: **P** pass, **F** fail, **B** blocked, **N/A** not applicable (say why).

The Windows checklist (`beta-installed-app-checklist-windows.md`) has the same sections. Differences
on the Mac: Gatekeeper instead of SmartScreen, **notify-only updates**, Keychain instead of
Credential Manager, ⌘ instead of Ctrl, and section K (architecture coverage).

## 0. Run record

| Field | Value |
|---|---|
| Tester | |
| Date and time (UTC) | |
| Mac model and chip (Apple menu › About This Mac) | |
| `uname -m` (`arm64` or `x86_64`) | |
| macOS version and build (`sw_vers`) | |
| Coverage row from section K (native Apple Silicon / native Intel / Rosetta) | |
| Clean? (fresh user or machine, no prior SelahCue, no NDI) | |
| Displays (count, how connected, resolution) | |
| Network (Wi-Fi/Ethernet; same LAN as the phone?) | |
| Download page URL used | |
| Package filename | |
| Version shown on the download page | |
| SHA-256 shown on the download page | |
| Signature state shown on the download page | |
| Source SHA / release tag of the candidate | |

## A. Download, verify and open (DEC-022: ad-hoc signed, not notarised)

Source: `DEPLOYMENT.md` › Final packages (macOS row), `docs/ops/DEPLOYMENT.md` §1, DEC-022,
`docs/delivery/evidence/public-release-macos-20261114.md`.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-A1 | In Safari (or the default browser), download the macOS package from the public download page. | One universal DMG serves both `macos-arm64` and `macos-x64` (`DEPLOYMENT.md` step 5). The page shows its SHA-256 and the disclosure **ad-hoc signed application, unsigned DMG, no Apple Developer ID signature or notarization**. | | |
| M-A2 | `shasum -a 256 ~/Downloads/<file>.dmg` | Equals the SHA-256 on the download page, character for character. A mismatch is a **stop**: do not open it. | | Hash: |
| M-A3 | `xattr -p com.apple.quarantine ~/Downloads/<file>.dmg` | A quarantine value is present. This proves the browser download path, which is the one Gatekeeper is designed for. | | |
| M-A4 | Open the DMG. | It mounts and shows **SelahCue Operator** and an Applications shortcut (`public-release-macos-20261114.md`). | | |
| M-A5 | Drag **SelahCue Operator** to Applications. Eject the DMG. | Copy completes. | | |
| M-A6 | `codesign -dv --verbose=2 "/Applications/SelahCue Operator.app" 2>&1 \| grep -E 'Signature\|TeamIdentifier'` | `Signature=adhoc` and `TeamIdentifier=not set` (DEC-022). | | |
| M-A7 | `spctl -a -vv "/Applications/SelahCue Operator.app"` | **Rejected** (`DEPLOYMENT.md`: "Record that `spctl -a -vv` rejects the mounted app"). | | |
| M-A8 | Double-click **SelahCue Operator** in Applications. | Gatekeeper blocks the first open. On macOS 15 and later the dialog offers no Open button (for example "Apple could not verify … is free of malware…", with **Done** / **Move to Bin**). Press **Done**. Do **not** move it to the Bin. | | Exact text: |
| M-A9 | Control-click › **Open** (record only). | On macOS 15 and later this **no longer bypasses** Gatekeeper (`DEPLOYMENT.md`). Record what happens on this macOS version. | | |
| M-A10 | System Settings › **Privacy & Security** › scroll to Security. | A line saying **SelahCue Operator** was blocked, with **Open Anyway**. | | |
| M-A11 | Press **Open Anyway**, confirm in the next dialog, and enter an administrator password. | The app opens (`DEPLOYMENT.md`: "with a confirmation and an administrator password"). Later launches open normally, with no prompt. | | |
| M-A12 | Record any macOS prompt for **local network** access or **incoming connections** (the LAN control server is always on). | Expected from **`selahcue-output`**, which hosts the LAN pairing and control service (`dist/remote.js` header): the macOS **Local Network** prompt, and an incoming-connections prompt if the firewall is on. Allow both, and record the wording. | | |
| M-A13 | `ls "/Applications/SelahCue Operator.app/Contents/Frameworks"` | **No `libndi.dylib`** (DEC-021: no installer ships an NDI runtime; this supersedes the 2026-11-14 baseline, which bundled it). A bundled `libndi.dylib` is a Fail. | | |

## B. First launch and Account Setup

Source: `dist/account.js`, `dist/index.html` (`#account-first-run`, Settings › Account),
`DEPLOYMENT.md` › Beta account and activation acceptance, DEC-020.

**Precondition for M-B9:** production runs the beta (`SELAHCUE_BETA_PLAN_CODE` and
`SELAHCUE_BETA_ENDS_AT` set, migration `0011_beta_plan_reference_data` applied). Without it a new
church gets plain Free.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-B1 | (After M-A11) Watch the first launch. | The operator window opens and starts the output process itself. The Audience and Stage output windows open on their own. | | Seconds to window: |
| M-B2 | Look at the first-run dialog. | A dialog titled **Activate SelahCue**, with **Sign in to your SelahCue account** (Recommended), **Enter an organisation enrollment key** (Optional), the note **SelahCue works offline** ("Set up later from Settings › Account. Live presentation works without activation.") and **Skip — set up later**. A badge reads **Works offline**. | | |
| M-B3 | **Set up later path.** Press **Skip — set up later**. Open Settings (app menu **SelahCue ▾** › **Settings**, or ⌘,) › **Account**. | The console is usable. Settings › Account shows **Device not activated** and **Set up this device**. | | |
| M-B4 | Quit (⌘Q) and relaunch. | The first-run dialog does not come back: the skip choice is saved (`dist/account.js`). | | |
| M-B5 | Settings › Account › **Set up this device** › **Sign in to your SelahCue account** › **Create account**. | The default browser opens the website's sign-up page (record the URL). The dialog says "Finish in your browser, then return here to sign in." | | URL: |
| M-B6 | Sign up with a new mailbox (OWNER PLACEHOLDER) and confirm the email link. | Exactly one verification email; its link confirms the account. | | |
| M-B7 | Enter the email and password in the app; press **Continue**. | **Activating this device…**; on success the dialog **closes by itself** (`dist/account.js` `resolveOperation` → `close`) and Settings › Account shows the device as activated (M-B9). **Can't reach SelahCue right now** with **You're ready to present** is the **offline failure** view (`dist/index.html`), not success: record it as F. | | |
| M-B8 | Record any Keychain prompt. | **A Keychain access prompt is likely.** The operator and the output are two separately ad-hoc-signed binaries that share Keychain service **SelahCue** (item `database-key`; `selahcue-operator/src/keys.rs`, `selahcue-licensing` `KEYRING_SERVICE`), so the second one to read the item asks. Expect it again after an update, because a new ad-hoc signature is a new identity. Record each prompt and the button pressed (**Always Allow**). | | |
| M-B9 | Settings › **Account**. | **Device activated** / **Signed entitlement verified**. **Plan**: **Beta until 5 May 2027**. **Device instances**: **1 of 10 used**, or 2 of 10 if the Windows run used the same church. **Licence status**: **Licence active**. **Licence valid through** shows a date. | | Plan line: |
| M-B10 | Press **Check licence status**. | It refreshes, with no error. | | |
| M-B11 | Quit and relaunch. | Activation persists, with no sign-in prompt. | | |
| M-B12 | Turn Wi-Fi off and relaunch. | It presents normally; account status never blocks live output. Record what Settings › Account shows. Turn Wi-Fi back on. | | |

## C. Build and present a service plan

Source: as the Windows checklist section C. The same song note applies: this build has no lyrics
editor and only **Scripture** and **Presentation** plan items carry content, so a song is a
presentation (deck) of lyric slides (`dist/app.js`: only `scripture` and `slide_group` items link).
Use public-domain words. Known gap FR-019/020/021/024 (see the index). A clean start shows the
seeded **Sunday Service** demo plan (`selahcue-desktop/src/main.rs`); build alongside it.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-C1 | **Service Plan** (⌘5). | **ADD ITEM** palette: **＋ Song**, **＋ Scripture**, **＋ Presentation**, **＋ Media**, **＋ Announcement**, **＋ Timer**, **＋ Section**. | | |
| M-C2 | **Song.** **Presentation** (⌘2) › **＋ New Presentation** "Amazing Grace" › **Edit ▸** › **+ Add slide** › **T Text** (two verse slides) › **‹ Done** › **Add to plan**. | A **Presentation** run-sheet item linked to the deck (**LINKED PRESENTATION**). | | |
| M-C3 | **＋ Song** (record only). | A Song row, with no way to attach content (no link control, `dist/app.js`). | | |
| M-C4 | **＋ Scripture** › **Link a scripture…** › `John 3:16`. | The reference chip shows; it works offline (bundled translation). | | |
| M-C5 | **Text slide.** Presentation "Welcome" with one **T Text** slide › **Add to plan**. | Linked Presentation item. | | |
| M-C6 | **＋ Timer**. | A Timer row. | | |
| M-C7 | **Open in Live ▶** › select Welcome › check **PREVIEW · STAGED** › **GO LIVE** (Return). | On the audience display; the stage display shows current/next. | | |
| M-C8 | Song item › **Slides** tab › **Next ▶** (→). | Slides advance in order on the audience display. | | |
| M-C9 | **Scriptures** tab › `John 3:16` › Return. | The verse is live. | | |
| M-C10 | **Lower third.** **Screens & Outputs** (⌘4) › **Audience — Main** › **APPEARANCE › Theme** = built-in **`lower-third`** (listed by stable name, `selahcue-present/src/theme.rs`) › put the scripture live, then set back to **◈ Follow global**. | The text draws in a lower band. No lower-third plan item exists (known gap FR-049). | | |
| M-C11 | **Service Timer** tab › **Timer** segment › **SET A CUSTOM TIME** 0:00:15 › **Start**; also **⏱ 5:00**, **+ 1:00**, **Pause**/**Resume**, **Reset**. | The countdown runs on the topbar ⏱, the console and the stage display. | | |
| M-C12 | **Service Timer** tab › **Stage** segment › **STAGE THEME** › **Worship**; let the timer reach 0:00. | The **stage** display shows TIME UP (timer region), solid, not flashing. The **audience** display never shows it (LOCKED · STAGE ONLY). | | |
| M-C13 | Repeat with **Scripture** and **Timer-only**. | Panel region; full screen. Stage display only. | | |
| M-C14 | **WRAP UP · 2 MIN LEFT** › **Send to stage** › **Clear**. | The stage display only, never the audience. | | |

## D. Outputs on a second display

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-D1 | System Settings › Displays: arrange the second display as **extended**, not mirrored. **Screens & Outputs**. | **Audience — Main** (MAIN) and **Stage Display** (STAGE) cards. | | |
| M-D2 | **Identify** (Screens topbar), then Settings › **Outputs & Displays** › **Identify displays** › **Identify**. | Each display flashes its name and number. | | |
| M-D3 | **DISPLAY** › **Monitor**: assign Audience to the external display and Stage to the built-in one. | Each window moves to and fills its display. Record whether either window goes into its own macOS Space. | | |
| M-D4 | With a slide live, unplug the external display. | The operator UI keeps working and the stage display keeps its content. **SIGNAL LOST** appears **only if** the window ends up on no monitor (`current_monitor()` is None: `selahcue-desktop/src/main.rs` `signal_label`). macOS usually moves the window to the remaining display, so no card may appear. Record where the audience window went; it must not cover the operator UI. | | |
| M-D5 | Replug it. | **The source predicts a Fail of FR-041:** the app has no hot-plug restore (ADR-0004 spike S4 open). Any restore comes from macOS. Record what happened, then re-assign with **DISPLAY › Monitor** and record whether that recovers it. This manual step is the only macOS evidence (ARCH-UX-REVIEW m12). | | Seconds: |
| M-D6 | **BLACKOUT** (B). | The audience goes black. **BLACKOUT — OUTPUT DARK**; "Output is black — the audience sees nothing. Press B or click to restore."; **↺ Restore output** appears; the stage display is not blacked out. | | |
| M-D7 | **↺ Restore output**. | The same content returns. | | |
| M-D8 | **Clear Output** (Esc, Esc), then each **CLEAR ▾** layer. | Clears as labelled. | | |
| M-D9 | Focus a text field and press **⌘⇧B**, then **⌘⇧.** | Blackout toggles and clear-all fires, even from a text field. | | |
| M-D10 | Close the Audience window with its close button; turn it back on in Screens. | The toggle follows the window; the window is re-created on its display. | | |

## E. Pair the phone controller

**Getting the phone app (OWNER PLACEHOLDER):** see the Windows checklist section E. There is no
store or TestFlight build yet. An Android debug APK can be built and sideloaded; iOS has no
installable build documented.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-E0 | Record the phone, OS and how the build was installed. | — | | |
| M-E1 | Settings › **Network & Mobile** (⌘⇧R) › **Manage devices ▶**. | **Remote Control** page with **Pair a device**: QR, **Host fingerprint**, "Single-use · expires in m:ss", **↻ New code**. | | |
| M-E2 | Phone: **Connect to a host** › **Scan the pairing QR** (or **DISCOVERED ON YOUR NETWORK**). | **Pair with <host>**; its **Host fingerprint** matches the desktop's. Record whether discovery found the Mac (needs the local-network permission from M-A12). | | |
| M-E2b | **Discovered route.** Pick the host under **DISCOVERED ON YOUR NETWORK**, tick **This matches the fingerprint the host shows**, and type into **Pairing code (on the host: press P)** the code shown on the host when P is pressed. Record where the code appears in the installed app. | **Pair** enables (`pairing_view.dart`). | | |
| M-E3 | **Pair** on the phone. | Phone: **Waiting for the host to allow this device**. Desktop: **Pending request** with a **Role** select. | | |
| M-E4 | Role **Producer** › **Approve**. Only **Producer**, **Assistant** and **Viewer** are offered; the host refuses Operator for a remote device (`dist/remote.js`). | Listed under **Paired devices**, **Online**. | | |
| M-E5 | Advance slides and trigger blackout from the phone. | The desktop follows each command. | | |
| M-E6 | **Revoke** and confirm. | The phone is disconnected at once. | | |

## F. Crash reporting (opt-in, off by default)

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-F1 | Settings › **Security** › **CRASH REPORTS**. | **Send crash reports** off; "Off (the default): nothing is collected or sent. Turn on to help us fix crashes." | | |
| M-F2 | Turn it on. | "This build does not send crash reports (development build, or no reporting address). Your choice is still saved." The release pipeline sets no `SELAHCUE_SENTRY_DSN` (`docs/ops/DEPLOYMENT.md` §6e). If it says "On: …", record that a DSN was added. | | Status text: |
| M-F3 | Relaunch and recheck. | The choice is remembered. | | |
| M-F4 | **N/A while the build has no DSN.** (Only if M-F2 said "On") Trip the crash-loop breaker (M-H5); the owner checks Sentry. | One scrubbed crash-loop report (OWNER PLACEHOLDER: Sentry access). | | |
| M-F5 | Turn it off. | Back to "Off (the default)…"; waiting reports are deleted. | | |

## G. Updates (macOS is notify-only)

Source: `src/updater.rs` (`NotifyOnly`), `dist/settings-about.js`,
`docs/ops/UPDATER-KEY-CUSTODY.md` › What applying an update does on each platform.

**Precondition 1 (owner action, before the beta build):** the `trust.rs` release key, feed URL and
`DOWNLOAD_PAGE_URL` are configured (`UPDATER-KEY-CUSTODY.md`). On current source none is:
`src/updater/trust.rs` has `RELEASE_UPDATE_PUBLIC_KEYS = &[]`, `RELEASE_UPDATE_FEED_URL = None` and
`DOWNLOAD_PAGE_URL = None`. **If not met, run M-G0 only and mark M-G1 to M-G5 N/A.**

**Precondition 2 (OWNER PLACEHOLDER):** a signed beta-channel `update.json`, less than 14 days old,
offering a newer version.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-G0 | Settings › **About & Licensing** › **Update status**; record whether precondition 1 was met. | **Not met:** **UNAVAILABLE**, "Updates are not configured in this build." (`updater.rs` `NotConfigured`); rest of section G N/A. **Met:** continue. | | |
| M-G1 | Settings › **About & Licensing** › **Update status**. | **NOT CHECKED**; **no DEVELOPMENT KEY** badge. | | |
| M-G2 | **Check for updates**. | "Checking for updates…", then **UP TO DATE** or **AVAILABLE**. Nothing was checked at startup. | | |
| M-G3 | (Newer version offered) Read the message. | **AVAILABLE**, the version, and the download page address as text. There is **no Download and no Install button**: the Mac never downloads, stages or opens the DMG. | | Download page shown: |
| M-G4 | With a slide live, check again. | It still only notifies; nothing is applied while live (and nothing is applied on the Mac at all). | | |
| M-G5 | Update by hand: download the new DMG in the browser, check its SHA-256, replace the app in Applications, open it. | Gatekeeper may block again (new ad-hoc signature): record whether **Open Anyway** is needed again. Data and activation are kept. | | |

## H. Recovery: autosave, crash recovery, crash-loop breaker

Kill both processes: `pkill -9 -f selahcue-operator; pkill -9 -f selahcue-output` (or Activity
Monitor › Force Quit). Record whether killing only the operator also ends the output process.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-H1 | Settings › **Storage & Backups** › **RELIABILITY**. | **Autosave** "Always on. At most 5 seconds of work is lost on a forced shutdown."; **Crash-loop protection** **ALWAYS ON**. | | |
| M-H2 | Rename a plan item, wait 10 s, put a slide live, force-kill both. | — | | Orphan? |
| M-H3 | Relaunch. | **Session restored** ("Your plan, themes, slides and edits were restored from the last autosave."). The rename is present; the live state is restored (METRIC-008). | | |
| M-H4 | Repeat, killing within 2 s of the edit. | Record whether it survived (METRIC-005: up to 5 s loss allowed). | | |
| M-H5 | Inside 60 s: launch and kill both processes within 10 s, twice; then launch a third time and watch. | That launch starts clean, showing the seeded **Sunday Service** demo plan instead of your plan, with **Started clean after repeated restarts**, with the "Your previous session is preserved — relaunch once this run is stable to resume it." text. | | |
| M-H6 | Let that run pass 10 s, quit normally, relaunch. | The preserved session resumes. | | |
| M-H7 | Compare with Storage & Backups. | Expect the notice text, with no choice. Storage & Backups now says the app starts clean and keeps the previous session (DEC-024), which matches. The missing choice is a known gap against FR-075 (index; DEC-024). | | |

## I. NDI (DEC-021)

macOS verifies NDI's installer and runtime against NDI's Team ID `W8U66ET244` (DEC-021). Needs
internet, an administrator password and an NDI receiver on the LAN.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-I1 | Screens & Outputs › **Audience — Main** › **NDI OUTPUT**. | **NDI Runtime not installed** with **Install NDI Runtime**, "The download needs an internet connection." and NDI's download page. If M-A13 found a bundled `libndi.dylib`, record what this section says instead. | | |
| M-I2 | Wi-Fi off › **Install NDI Runtime**. | Fails without hanging; the download page stays visible. Wi-Fi on. | | |
| M-I3 | **Install NDI Runtime**. | **Downloading NDI Runtime…** › **Waiting for NDI's installer…** › NDI's installer opens visibly with its licence and an administrator prompt. | | |
| M-I4 | Quit NDI's installer without installing. | "If NDI's installer is still open, finish it there. If it closed without installing, press Install NDI Runtime again, or use NDI's download page below." | | |
| M-I5 | Install it fully. | Without restarting SelahCue the section turns ready with **Broadcast as NDI**. | | |
| M-I6 | **Broadcast as NDI** on, slide live. | The source appears on the NDI receiver. | | Source name: |
| M-I7 | **+ Add virtual output** › **Lower Third**, NDI on. | An **L3 · ALPHA** feed on the receiver; record whether its background is transparent. | | |

## J. Uninstall and what is left behind

Quit the app first. macOS has no uninstaller: you remove the app bundle.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-J1 | Drag `/Applications/SelahCue Operator.app` to the Bin and empty it. | Removed. | | |
| M-J2 | `ls ~/Library/Application\ Support/SelahCue` | The shared data directory (`selahcue-desktop` `data_dir()`): service database, transcripts, and the crash-report spool and consent. Expected **left behind**; record size. | | |
| M-J3 | `ls ~/Library/Application\ Support/com.selahcue.operator ~/Library/Caches/com.selahcue.operator ~/Library/WebKit/com.selahcue.operator 2>&1` | Operator Tauri app data (deck DB, account state) and WebView data. Expected left behind; record which exist. | | |
| M-J4 | Keychain Access › login › search "SelahCue" (or `security find-generic-password -s SelahCue`). | Items under service **SelahCue** (device token, session, database key). Expected left behind; record. | | |
| M-J5 | Search for anything else: `mdfind -name selahcue` and `ls ~/Library/Preferences \| grep -i selahcue`. | Record. | | |
| M-J6 | NDI runtime (if section I ran). | Stays installed: it is NDI's product, removed with NDI's own uninstaller. | | |
| M-J7 | Reinstall from the DMG and launch. | Record whether old plan, decks and activation come back (the leftovers above). | | |

## K. Architecture coverage (record as observed)

The DMG is universal: both the operator and the output have `arm64` and `x86_64` slices, minimum
macOS 13.0 (`public-release-macos-20261114.md`). `DEPLOYMENT.md`: "Record native Apple Silicon,
native Intel and any Rosetta coverage as observed." Run sections A–J (at least A, B, C7–C12, D and
H) in each row you can.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| M-K1 | `lipo -archs "/Applications/SelahCue Operator.app/Contents/MacOS/selahcue-operator"` and the same for `selahcue-output`. | `x86_64 arm64` for both. | | |
| M-K2 | **Native Apple Silicon.** With the app running, open Activity Monitor › CPU, and show the **Kind** column. | **Apple** for both `selahcue-operator` and `selahcue-output`. | | |
| M-K3 | **Rosetta (Apple Silicon).** Install Rosetta if needed (`softwareupdate --install-rosetta`). Quit the app; Finder › Applications › **SelahCue Operator** › Get Info › tick **Open using Rosetta**. Launch. | Activity Monitor **Kind** reads **Intel** for the operator. The output process, started by the operator, **likely** also reads **Intel** (a child launched from a translated process prefers the same architecture); this needs a real machine, so record its Kind. Run the core sections. Untick afterwards. | | Kinds: |
| M-K4 | **Native Intel** (an Intel Mac). | `uname -m` is `x86_64`; the app runs. Record the CPU model, because local transcription was built without host-specific CPU flags (`public-release-macos-20261114.md` portable baseline). | | CPU: |
| M-K5 | Fill in the coverage table. | — | | |

| Coverage | Mac model / chip | macOS | Sections run | Result |
|---|---|---|---|---|
| Native Apple Silicon | | | | |
| Native Intel | | | | |
| Rosetta on Apple Silicon | | | | |

## Sign-off

| Field | Value |
|---|---|
| Overall result (Go / No-go / Go with known issues) | |
| Failures (row IDs) | |
| Blocked rows and why | |
| Issues raised (ClickUp links) | |
| Screenshots and logs location (private) | |

### Points resolved in review (PR #483), with their source

1. M-A12: `selahcue-output` triggers the Local Network (and firewall) prompts; it hosts the LAN
   service (`dist/remote.js`).
2. M-A13: no `libndi.dylib` in the DMG (DEC-021).
3. M-B4: the skip choice persists (`dist/account.js`).
4. M-B8: a Keychain prompt is likely (two ad-hoc-signed binaries share service `SelahCue` /
   `database-key`), and again after an update.
5. Section C: songs are lyric-slide decks (`dist/app.js`). Known gap FR-019/020/021/024.
6. M-C10: the theme is listed as `lower-third` (`selahcue-present/src/theme.rs`).
7. M-D4, M-D5: no auto-restore on replug; expected Fail of FR-041 (`selahcue-desktop/src/main.rs`
   `signal_label`).
8. M-F2, M-F4: no DSN (`docs/ops/DEPLOYMENT.md` §6e); M-F4 N/A.
9. Section G: updater not configured and `DOWNLOAD_PAGE_URL` is None (`src/updater/trust.rs`); M-G0
   shows UNAVAILABLE unless the owner configures it before the beta build.
10. M-H7: notice text expected; defect against FR-075.
11. M-K3: the output likely also runs under Rosetta; needs a real machine.

Still open: Section E, how the owner gets a phone test build (OWNER PLACEHOLDER).
