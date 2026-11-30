# Public beta installed-app checklist: Windows 11 x64

ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (Public Beta W8; go/no-go 12 Dec 2026).
The owner runs this by hand on a **clean** Windows machine, using the package **downloaded in a
browser** from the public download page. Fill in every row. A row that cannot be run is
**Blocked**, with the reason in Notes; it is never left empty.

How to read this:

- **Expected** is what the source and docs say should happen. Each step cites where that comes
  from, so a mismatch can be traced.
- Points the source alone did not settle were resolved in review; they are listed, with sources, at
  the end. Where a row says the source predicts a Fail, still run it and record what you saw.
- **OWNER PLACEHOLDER** marks an input only the owner can provide (an account, a phone build, a
  second published release).
- Labels in **bold** are copied from the operator UI source
  (`implementation/desktop/crates/selahcue-operator/dist`). If the screen says something else,
  record the exact wording as a Fail. The label may be wrong, or this checklist may be.

Keep account emails, passwords, enrollment keys, transcripts and audio out of this file. Record
request IDs and test data only, as in `DEPLOYMENT.md` › Free account and activation acceptance.

Results column: **P** pass, **F** fail, **B** blocked, **N/A** not applicable (say why).

## 0. Run record

| Field | Value |
|---|---|
| Tester | |
| Date and time (UTC) | |
| Machine (make/model, CPU) | |
| Windows edition, version and build (`winver`) | |
| Clean install? (fresh image or reset, no prior SelahCue, no NDI) | |
| Smart App Control state (Windows Security › App & browser control › Smart App Control settings: On / Evaluation / Off) | |
| Displays (count, how connected, resolution) | |
| Network (Wi-Fi/Ethernet; same LAN as the phone?) | |
| Download page URL used | |
| Package filename | |
| Version shown on the download page | |
| SHA-256 shown on the download page | |
| Signature state shown on the download page | |
| Source SHA / release tag of the candidate | |

## A. Download and install (DEC-022: unsigned beta)

Source: `DEPLOYMENT.md` › Final packages (Windows row), `docs/ops/DEPLOYMENT.md` §5,
`docs/ops/WINDOWS-INSTALLER.md`, DEC-022.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-A1 | In Edge (or the default browser), open the public download page and download the Windows package. | The page names the package, its SHA-256 and its signature state (unsigned), with a Windows SmartScreen note (DEC-022; the support-page wording is W7 work, 17tnw2bme8j). Download finishes. | | |
| W-A2 | In PowerShell: `Get-FileHash "$env:USERPROFILE\Downloads\<file>-setup.exe" -Algorithm SHA256` | The hash equals the SHA-256 on the download page, character for character. A mismatch is a **stop**: do not install. | | Hash: |
| W-A3 | `Get-Content "$env:USERPROFILE\Downloads\<file>-setup.exe" -Stream Zone.Identifier` | The stream exists and contains `ZoneId=3`. This proves it is a browser-downloaded copy, so SmartScreen is really exercised. | | |
| W-A4 | `Get-AuthenticodeSignature "$env:USERPROFILE\Downloads\<file>-setup.exe" \| Format-List` | `Status : NotSigned` (DEC-022). Any other status is a mismatch with the disclosure; record it. | | |
| W-A5 | Double-click the installer. | **If Smart App Control is On:** Windows blocks the unsigned installer outright, with no override (`DEPLOYMENT.md`). Record the exact message and a screenshot, mark W-A5 F/B as observed, and continue on a machine where Smart App Control is Off or in Evaluation. Do not turn Smart App Control off on this machine to get past it: Windows cannot turn it back on without a reset. | | |
| W-A6 | (Smart App Control not blocking) Observe the SmartScreen dialog. | "Windows protected your PC". The publisher shows as unknown. That warning is expected and is not a failure (`DEPLOYMENT.md`). | | Exact text: |
| W-A7 | Click **More info**, then **Run anyway**. | The NSIS installer starts. | | |
| W-A8 | Go through the installer. Record every page and whether a UAC (administrator) prompt appears. | Per-user install: `tauri.conf.json` sets no `installMode`, so the Tauri NSIS default `currentUser` applies (`docs/ops/UPDATER-KEY-CUSTODY.md` › "NSIS install mode"). **No UAC prompt is expected.** The WebView2 bootstrapper runs automatically if WebView2 is missing (`WINDOWS-INSTALLER.md` › What's inside); on Windows 11 it is normally already present. | | UAC prompt? |
| W-A9 | Note the install folder the installer reports, then open it. | Contains `selahcue-operator.exe` and `selahcue-output.exe` side by side. **No NDI runtime DLL** is shipped (DEC-021). Expected folder: `%LOCALAPPDATA%\SelahCue Operator` (the per-user NSIS default, `$LOCALAPPDATA\<productName>`; product name from `tauri.conf.json`). | | Path: |
| W-A10 | `Get-AuthenticodeSignature` on both installed `.exe` files. | `NotSigned` for both (DEC-022). | | |
| W-A11 | Check the Start menu. | A **SelahCue Operator** entry exists (product name in `tauri.conf.json`). Record any desktop shortcut. | | |

## B. First launch and Account Setup

Source: `dist/account.js`, `dist/index.html` (`#account-first-run`, Settings › Account),
`DEPLOYMENT.md` › Beta account and activation acceptance, DEC-020.

**Precondition for B5:** production runs the beta (`SELAHCUE_BETA_PLAN_CODE` and
`SELAHCUE_BETA_ENDS_AT` set, migration `0011_beta_plan_reference_data` applied). Without it a new
church gets plain Free and B5 cannot pass. Confirm with whoever ran the `DEPLOYMENT.md` preflight.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-B1 | Launch **SelahCue Operator** from the Start menu. | The operator window opens and starts the output process itself. The **Audience** and **Stage** output windows open on their own, and the Screens page names a real monitor for each (`WINDOWS-INSTALLER.md` › First-run verification 4). Record how long it took. | | Seconds to window: |
| W-B2 | Record any Windows Defender Firewall prompt (the LAN control server is always on: Settings › Network & Mobile, "the server is always on when the app runs"). | A prompt is expected for **`selahcue-output.exe`**: the output process hosts the LAN pairing and control service (`dist/remote.js` header: "Tauri commands to the host output window's pairing/session/RBAC service"). Allow **Private networks** only, and record the wording. | | |
| W-B3 | Look at the first-run dialog. | A dialog titled **Activate SelahCue** ("Connect this computer to your organisation's SelahCue account and register it on your plan."), with **Sign in to your SelahCue account** ("Recommended for managing your SelahCue plan."), **Enter an organisation enrollment key** (Optional), the note **SelahCue works offline** ("Set up later from Settings › Account. Live presentation works without activation.") and a **Skip — set up later** button. A badge reads **Works offline**. | | |
| W-B4 | **Set up later path.** Press **Skip — set up later**. Then open Settings (app menu **SelahCue ▾** › **Settings**, or Ctrl+,) › **Account**. | The dialog closes and the console is usable. Settings › Account shows **Device not activated** and a **Set up this device** button. Live presentation works (section C can run with no account). | | |
| W-B5 | Quit and relaunch the app. | The first-run dialog does not come back: the skip choice is saved (`dist/account.js` skip path; only if the save failed does it say "Setup was closed, but SelahCue couldn't remember your choice."). | | |
| W-B6 | **Create an account.** Settings › Account › **Set up this device** › **Sign in to your SelahCue account** › **Create account**. | The default browser opens the website's sign-up page (record the URL; expected under `https://selahcueapp.com`). The dialog says "Finish in your browser, then return here to sign in." | | URL: |
| W-B7 | Sign up with a new, operator-controlled mailbox (OWNER PLACEHOLDER). Open the verification email and confirm. | Exactly one verification email arrives and its single-use link confirms the account (`DEPLOYMENT.md` › Free account and activation acceptance, step 1). | | Arrival time: |
| W-B8 | Back in the app, enter the email and password and press **Continue**. | **Activating this device…** ("Contacting SelahCue and registering this install on your plan."). On success the dialog **closes by itself** (`dist/account.js` `resolveOperation`: setup completed with the credential present → `close`), and Settings › Account shows the device as activated (W-B9). If instead the card says **Can't reach SelahCue right now** with **You're ready to present**, that is the **offline failure** view (`dist/index.html` offline view), not success: record it as F. | | |
| W-B9 | Settings › **Account**. | Banner **Device activated** / **Signed entitlement verified**. **Activated** chip under **This device**. Under **Plan & licence**: **Plan** reads **Beta until 5 May 2027**; **Device instances** reads **1 of 10 used**; **Licence status** reads **Licence active**; **Licence valid through** shows a date; **Verified** chip. This is the DEPLOYMENT.md "Grant at sign-up" check. | | Plan line: |
| W-B10 | Press **Check licence status**. | Status refreshes with no error. **Last checked** updates. | | |
| W-B11 | Quit and relaunch. | The activated state persists, with no sign-in prompt (`DEPLOYMENT.md` step 2: "restart and verify the persisted identity"). | | |
| W-B12 | Disconnect the network and relaunch. | The app opens and presents normally. Account status never blocks live output ("Account status never interrupts live output."). Record what Settings › Account shows offline. Reconnect afterwards. | | |

## C. Build and present a service plan

Source: `dist/index.html` (`#surface-plan`, `#surface-presentation`, console timers), `dist/app.js`
(`PLAN_ADD_KINDS`, link modal), Settings › Outputs & Displays › TIME UP SAFETY.

Songs: this build has no lyrics or song editor (About & Licensing › SONG COPYRIGHT & CCLI: "SelahCue
bundles no copyrighted lyrics"), and only **Scripture** and **Presentation** plan items can carry
content (`dist/app.js`: the link control exists only for `scripture` and `slide_group` items). A
song is therefore a presentation (deck) of lyric slides. Use public-domain words (for example
"Amazing Grace"). This is a known gap against PRD FR-019/020/021/024 (see the index).

When the app starts clean it shows a seeded demo plan, **Sunday Service** (`selahcue-desktop/src/main.rs`
`ServicePlan::new("Sunday Service")`). Build your own items alongside it.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-C1 | Open **Service Plan** (Ctrl+5). | Heading **Service Plan**, with columns **ADD ITEM**, **RUN SHEET** and **PLAN SUMMARY**. The palette lists **＋ Song**, **＋ Scripture**, **＋ Presentation**, **＋ Media**, **＋ Announcement**, **＋ Timer**, **＋ Section**. | | |
| W-C2 | **Song.** Open **Presentation** (Ctrl+2) › **＋ New Presentation**. Name it "Amazing Grace". **Edit ▸** › **+ Add slide** › **T Text**, type verse 1; add a second slide with verse 2. **‹ Done**. Then **Add to plan**. | The deck shows 2 slides. **Add to plan** adds a **Presentation** item to the run sheet, linked to the deck (the inspector shows **LINKED PRESENTATION** with the deck name). | | |
| W-C3 | **Song item (record only).** In Service Plan, press **＋ Song**. | A Song row is added, with no way to attach content (no link control for Song items, `dist/app.js`). | | |
| W-C4 | **Scripture.** **＋ Scripture**, then in the inspector **Link a scripture…**, enter `John 3:16` and link it. | The row shows the reference chip. A bundled translation is used, so this works offline. | | |
| W-C5 | **Text slide.** Make a second presentation "Welcome" with one **T Text** slide reading "Welcome". **Add to plan**. | A second Presentation item, linked. | | |
| W-C6 | **Timer item.** **＋ Timer**. | A Timer row is added to the run sheet. | | |
| W-C7 | **Present.** Press **Open in Live ▶**. In the Live Console, select the Welcome item, check **PREVIEW · STAGED**, press **GO LIVE** (Enter). | Preview shows the slide first; GO LIVE puts it on **LIVE · ON AIR** and on the audience display. Stage display shows current/next. | | Latency feel: |
| W-C8 | Select the song item; use the **Slides** tab and **Next ▶** (→). | Each slide reaches the audience display in order. The stage display shows the next slide. | | |
| W-C9 | In the **Scriptures** tab, search `John 3:16`, stage it and press Enter. | The verse appears on the audience display. | | |
| W-C10 | **Lower third.** Open **Screens & Outputs** (Ctrl+4), select **Audience — Main**, set **APPEARANCE › Theme** to the built-in theme **`lower-third`** (built-ins are listed by their stable name, `Theme::BUILTIN_NAMES` in `selahcue-present/src/theme.rs`). Put the scripture live. | The text draws in a band in the lower part of the audience display. There is no lower-third plan item (known gap, FR-049). Then set Theme back to **◈ Follow global**. A transparent (alpha) lower third is only a virtual NDI feed (**+ Add virtual output** › **Lower Third**, badge **L3 · ALPHA**) and is covered in section I. | | Theme label: |
| W-C11 | **Timers.** In the console's right column, **Service Timer** tab › **Timer** segment: set **SET A CUSTOM TIME** to 0:00:15 and press **Start**. Also try **⏱ 5:00**, **+ 1:00**, **Pause**/**Resume**, **Reset**. | The countdown runs on the topbar ⏱, the console and the stage display. Pause, resume and reset behave as labelled. | | |
| W-C12 | **TIME UP.** Pick the stage theme in the console: **Service Timer** tab › **Stage** segment › **STAGE THEME** › **Worship**. Let a 15-second timer reach 0:00. | The **stage** display shows TIME UP in its timer region. The **audience** display never shows TIME UP ("Audience outputs are excluded from TIME UP by default", LOCKED · STAGE ONLY). The words are solid, not flashing. | | |
| W-C13 | Try the other stage themes (**Scripture**, **Timer-only**) with TIME UP. | Scripture: TIME UP in the panel region. Timer-only: TIME UP full screen. Stage display only in every case. | | |
| W-C14 | **Stage message.** Choose **WRAP UP · 2 MIN LEFT**, press **Send to stage**, then **Clear**. | The message shows on the stage display only, never the audience ("Shows on the confidence screen only — never the audience."). Clear removes it. | | |

## D. Outputs on a second display

Source: `dist/index.html` (`#surface-screens`, `#emergency`, Settings › Outputs & Displays),
`dist/app.js` (`syncOutputState`, emergency chords), ADR-0004 / FR-041 / NFR-024.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-D1 | Windows display settings: **Extend** desktop to the second display. Open **Screens & Outputs**. | Cards for **Audience — Main** (badge MAIN) and **Stage Display** (badge STAGE). The topbar pill reads the number connected. | | |
| W-D2 | Press **Identify** in the Screens topbar. Repeat from Settings › **Outputs & Displays** › **Identify displays** › **Identify**. | Each display flashes its name and number. | | |
| W-D3 | Select Audience — Main. Under **DISPLAY** › **Monitor**, assign it to the external display. Assign Stage Display to the laptop panel (or a third display). | Each output window moves to, and fills, its assigned display. **Resolution** shows the real size. | | |
| W-D4 | With a slide live, **unplug** the audience display's cable. | The operator UI keeps working and the stage display keeps its content. **SIGNAL LOST** ("… reports no display signal.") appears in the bell **only if** the window ends up on no monitor: the host reports `no_signal` only when `current_monitor()` is None (`selahcue-desktop/src/main.rs` `OutputTelemetry::signal_label`). Windows usually moves the window to a remaining display instead, so no card may appear. Record where the audience window went; it must not cover the operator UI. | | |
| W-D5 | **Replug** the cable. | **The source predicts a Fail of FR-041** ("content auto-restores on reconnect"): the app has no hot-plug handling that moves the window back (ADR-0004 spike S4 still open). Any restore you see comes from Windows, not SelahCue. Record exactly what happened, then re-assign with **DISPLAY › Monitor** and record whether that recovers it. | | Seconds: |
| W-D6 | **Blackout.** Press **BLACKOUT** (or B). | The audience display goes black. The Live panel shows **BLACKOUT — OUTPUT DARK** and the bar says "Output is black — the audience sees nothing. Press B or click to restore." **↺ Restore output** appears. The stage display is not blacked out (blackout is audience-only). | | |
| W-D7 | Press **↺ Restore output** (or B again). | The same live content returns. | | |
| W-D8 | **Emergency clear.** With a slide live, press **Clear Output** (or Esc, Esc). | All live layers clear. Use **CLEAR ▾** to clear a single layer (Background, Lower third, Logo, Text) and record the result. | | |
| W-D9 | Click into a text field (for example the scripture search) and press **Ctrl+Shift+B**, then **Ctrl+Shift+.** | Blackout toggles and then clear-all fires, even with focus in a text field (the emergency chords "pierce everything"). | | |
| W-D10 | Close the Audience window with its own close button, then turn it back on with the Screens toggle. | Closing it flips its toggle off; turning the toggle back on re-creates the window on its assigned display. | | |

## E. Pair the phone controller

Source: `dist/index.html` (Settings › Network & Mobile, `#surface-remote`), `dist/remote.js`,
mobile `lib/views/pairing_view.dart`.

**Getting the phone app (OWNER PLACEHOLDER).** The controller is not in the stores yet. The repo
documents no beta-tester distribution. What exists: an Android debug APK compiles from
`implementation/mobile/selahcue_controller` with `flutter build apk --debug`
(`docs/release/mobile/2026-10-31-app-identity-evidence.md`; "not a store candidate"), which the
owner can sideload. iOS has no installable build; TestFlight internal testing is an open item in
`docs/release/mobile/RELEASE-CHECKLIST.md`. The owner decides the route and records it here.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-E0 | Record the phone, OS version, and how the controller build was installed. | — | | |
| W-E1 | Settings › **Network & Mobile** (also Ctrl+Shift+R). Under **DEVICES**, press **Manage devices ▶**. | The **Remote Control** page opens, with the **Pair a device** panel: a QR code, **Host fingerprint**, "Single-use · expires in m:ss" and **↻ New code**. Note: the brief's "Settings › Network & Mobile › Pair a device" is reached through **Manage devices ▶**. | | |
| W-E2 | If the page instead shows **No output window connected**, record it. | This banner means the operator lost its link to the output process; the fix is to restart the operator. It should not appear on a healthy launch. | | |
| W-E3 | On the phone (same Wi-Fi), open the controller: **Connect to a host** › **Scan the pairing QR** (or pick the host under **DISCOVERED ON YOUR NETWORK**). | The phone shows **Pair with <host>** and a **Host fingerprint**. It matches the desktop's fingerprint. | | Discovery worked? |
| W-E3b | **Discovered route (alternative to the QR).** On the phone pick the host under **DISCOVERED ON YOUR NETWORK**. Compare the fingerprint and tick **This matches the fingerprint the host shows**. In **Pairing code (on the host: press P)**, type the code shown on the host when P is pressed. Record where the code appears in the installed app (the P key belongs to the output window). | The **Pair** button enables once both are done (`pairing_view.dart`). | | Where the code showed: |
| W-E4 | Press **Pair** on the phone. | The phone shows **Waiting for the host to allow this device** ("This request expires in about 2 minutes."). The desktop shows the request under **Pending request**, with a **Role** select. | | |
| W-E5 | On the desktop choose role **Producer** and press **Approve**. The role list offers only **Producer**, **Assistant** and **Viewer**: a remotely paired device is capped at Producer, and the host refuses Operator (`dist/remote.js` header). | The device appears in **Paired devices** with status **Online**. | | |
| W-E6 | From the phone, advance slides and trigger blackout. | The desktop live output follows each command (METRIC-007 target ≤200 ms p95 on LAN; record how it felt, not a measurement). | | |
| W-E7 | Press **Revoke** for the device and confirm. | The phone is disconnected at once and has to pair again ("The device is disconnected at once and has to be paired again to control this service."). | | |
| W-E8 | Let a code expire, then press **↻ New code**. | The expired code reads "Single-use · code expired — generate a new one"; a new code works. | | |

## F. Crash reporting (opt-in, off by default)

Source: `dist/index.html` Settings › Security › CRASH REPORTS, `dist/settings-security.js`,
`docs/ops/DEPLOYMENT.md` §6e, ADR-0011.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-F1 | Settings › **Security** › **CRASH REPORTS**. | **Send crash reports** is **off**. The status reads "Off (the default): nothing is collected or sent. Turn on to help us fix crashes." | | |
| W-F2 | Turn **Send crash reports** on. | "This build does not send crash reports (development build, or no reporting address). Your choice is still saved." The release pipeline does not set `SELAHCUE_SENTRY_DSN` (`docs/ops/DEPLOYMENT.md` §6e), so the beta build has no reporting address. If it says "On: if SelahCue crashes, a report is sent the next time it starts." instead, record that: a DSN was added. | | Status text: |
| W-F3 | Quit and relaunch; reopen Settings › Security. | The choice is remembered. | | |
| W-F4 | **N/A while the build has no DSN** (W-F2). Only if W-F2 said "On": with reports on, trip the crash-loop breaker (W-H5), then ask the owner to check the Sentry project. | One crash-loop report arrives, with no path, user name, computer name or quoted text (§6e "What crash reports contain"). OWNER PLACEHOLDER: Sentry access. | | |
| W-F5 | Turn **Send crash reports** off. | The status returns to "Off (the default)…". Waiting reports are deleted (§6e). Leave it **off** for the rest of the run unless F4 is in progress. | | |

## G. Updates (Windows installs; never while live)

Source: `dist/settings-about.js`, `implementation/desktop/crates/selahcue-operator/src/updater.rs`,
`docs/ops/UPDATER-KEY-CUSTODY.md`.

**Precondition 1 (owner action, before the beta build):** the `trust.rs` release key and feed URL
are configured (`UPDATER-KEY-CUSTODY.md` › Generating the release key). On current source they are
not: `src/updater/trust.rs` has `RELEASE_UPDATE_PUBLIC_KEYS = &[]`, `RELEASE_UPDATE_FEED_URL = None`
and `DOWNLOAD_PAGE_URL = None`. **If this precondition is not met, run W-G0 only and mark W-G1 to
W-G9 N/A.**

**Precondition 2 (OWNER PLACEHOLDER):** a signed `update.json` on the beta channel, published next
to `releases/current.json` with the **release** updater key, offering a version newer than the one
installed, and issued less than 14 days ago. Without a newer published version, only W-G1 to W-G3
can run. There is no automatic check: checks happen only when the operator presses **Check for
updates** (`UPDATER-KEY-CUSTODY.md` › Not done yet).

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-G0 | Settings › **About & Licensing** › **Update status**. Record whether precondition 1 was met for this build. | **Precondition 1 not met:** badge **UNAVAILABLE**, message "Updates are not configured in this build." (`updater.rs` `NotConfigured`), with **Check for updates** unusable; the rest of section G is N/A. **Met:** continue with W-G1. | | |
| W-G1 | Settings › **About & Licensing** › **Update status**. | A status badge (**NOT CHECKED** before the first check). **No DEVELOPMENT KEY badge**: a release build never trusts the development key. | | |
| W-G2 | Press **Check for updates**. | "Checking for updates…", then **UP TO DATE** or **AVAILABLE**. No check happened earlier at startup. | | Badge: |
| W-G3 | If the feed is older than 14 days, record what is shown. | **FAILED** / out-of-date feed. The ratchet is not raised. | | |
| W-G4 | (Newer version offered) Put any slide live, then look at **Download <version>**. | **Download** is disabled, with "Not while live: <reason>. Updates wait until nothing is on the audience output." **Install update** is not shown yet: it stays hidden until **VERIFIED** (`settings-about.js`). | | |
| W-G5 | Clear the output (nothing live). Press **Download <version>**. | **DOWNLOADING** with a progress bar, then **VERIFIED** (size and SHA-256 matched the signed values). | | |
| W-G6 | Put a slide live again. | **Install update** is disabled with the "Not while live" message. | | |
| W-G7 | Clear the output. Press **Install update**. | **INSTALLING**. The host re-checks that nothing is live, then runs the verified NSIS installer passively (`/P /UPDATE /R`). The operator exits; the installer replaces it and relaunches the new version. | | |
| W-G8 | After the relaunch, open About & Licensing. | The new version is shown. Plan, decks and account state are kept. No SmartScreen prompt is expected for the updater-run installer: the app downloaded it, so it carries no mark of the web. Smart App Control, if on, still evaluates it, and may block it as unsigned. Record what appeared. | | New version: |
| W-G9 | **Best effort** (the window is a few moments; needs a second newer version, or run before W-G7). With nothing live and **VERIFIED** showing, press **Install update** and at once put a slide live while **INSTALLING** shows. | The install is cancelled because something went live; the page shows the outcome rather than staying on "Installing". | | |

## H. Recovery: autosave, crash recovery, crash-loop breaker

Source: Settings › **Storage & Backups** › RELIABILITY, `dist/app.js` (`syncRecovered`, plan
autosave restore), `implementation/desktop/crates/selahcue-desktop/src/guard.rs` (3 unstable
launches in 60 s; a launch is stable after 10 s), METRIC-005 and METRIC-008.

Kill both processes, `selahcue-operator.exe` and `selahcue-output.exe`, in Task Manager ›
Details › End task (or `taskkill /F /IM selahcue-operator.exe /IM selahcue-output.exe`). Record
whether killing only the operator also ends the output process.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-H1 | Settings › **Storage & Backups** › **RELIABILITY**. | **Autosave**: "Always on. At most 5 seconds of work is lost on a forced shutdown." (**ON · SAVES WITHIN 5s**). **Crash-loop protection**: **ALWAYS ON**. | | |
| W-H2 | Rename a plan item, wait 10 seconds, put a slide live, then force-kill both processes. | — | | Orphan process? |
| W-H3 | Relaunch SelahCue Operator. | The notification panel shows **Session restored** ("Your plan, themes, slides and edits were restored from the last autosave."). The rename is present. The live state is restored (METRIC-008: 100% of forced-shutdown tests restore live state). | | Live restored? |
| W-H4 | Repeat W-H2, but force-kill within 2 seconds of the edit. | Record whether the edit survived. METRIC-005 allows up to 5 s of loss, so either outcome is a pass; record it. | | |
| W-H5 | **Crash-loop breaker.** Inside 60 s: launch and force-kill both processes within 10 s, twice. Then launch a third time and watch. | That third launch starts clean: it shows the seeded **Sunday Service** demo plan instead of your plan, and the notice reads **Started clean after repeated restarts** ("SelahCue restarted N times in quick succession, so this launch did not resume automatically. Your previous session is preserved — relaunch once this run is stable to resume it."). | | Launch that tripped: |
| W-H6 | Leave that launch running for more than 10 s, quit normally, relaunch. | The preserved session resumes (it was skipped, never deleted). | | |
| W-H7 | Compare with Storage & Backups. | Expect the notice text from W-H5, with no resume / start-clean choice. Storage & Backups claims crash-loop protection "asks whether to resume the last session or start clean". **Log this as a defect against FR-075** (the operator choice is not offered; known gap in the index). | | |

## I. NDI (DEC-021: user installs NDI's official runtime)

Source: DEC-021, `dist/app.js` (Screens › NDI OUTPUT), `src/ndi_runtime.rs`,
`WINDOWS-INSTALLER.md` › First-run verification. Needs internet for the download, an
administrator password for NDI's installer, and an NDI receiver (for example NDI Studio Monitor
from NDI Tools) on another machine on the LAN.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-I1 | Screens & Outputs › select **Audience — Main** › **NDI OUTPUT**. | **NDI Runtime not installed**, with "SelahCue uses NDI's own runtime to broadcast. Install it once: NDI's installer opens, shows NDI's licence and asks for an administrator password…", an **Install NDI Runtime** button, "The download needs an internet connection." and NDI's download page as text and a link. | | |
| W-I2 | **Offline variant.** Disconnect the network and press **Install NDI Runtime**. | It fails without hanging; NDI's download page stays visible as text. Reconnect. | | |
| W-I3 | Press **Install NDI Runtime**. | **Downloading NDI Runtime…**, then **Waiting for NDI's installer…**. NDI's own installer opens **visibly**, with NDI's licence and a UAC prompt. Nothing installs silently. | | |
| W-I4 | Close NDI's installer without installing. | After the wait: "If NDI's installer is still open, finish it there. If it closed without installing, press Install NDI Runtime again, or use NDI's download page below." The button works again. | | |
| W-I5 | Run it again and finish NDI's installer. | Without restarting SelahCue, the section changes to ready and offers **Broadcast as NDI**. If instead the log says `[ndi] NDI output is off: ... signed by "<organisation>"`, record the organisation (`WINDOWS-INSTALLER.md` step 2). | | Signer: |
| W-I6 | Turn on **Broadcast as NDI** and put a slide live. | The source appears on the NDI receiver with the live content (`WINDOWS-INSTALLER.md` step 3). | | Source name: |
| W-I7 | **+ Add virtual output** with role **Lower Third**, enable it with NDI on. | An **L3 · ALPHA** feed appears in the receiver. Record whether its background is transparent. | | |

## J. Uninstall and what is left behind

Quit SelahCue Operator first.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-J1 | Settings › Apps › Installed apps › **SelahCue Operator** › **Uninstall**. | The NSIS uninstaller runs, with the Tauri "Delete the application data" option. That option removes only the `com.selahcue.operator` folders (W-J5); the uninstaller also removes its HKCU registry keys. Record every page and what you chose. | | |
| W-J2 | Check the install folder from W-A9. | Removed. | | |
| W-J3 | Check the Start menu and desktop. | No SelahCue Operator shortcut is left. | | |
| W-J4 | Check `%APPDATA%\SelahCue`. | The shared data directory (`selahcue-desktop` `data_dir()`): the service database, transcripts, and the crash-report spool and consent. **Expected to remain** whatever was chosen in W-J1. Record its size. | | Left? Size: |
| W-J5 | Check `%APPDATA%\com.selahcue.operator` and `%LOCALAPPDATA%\com.selahcue.operator`. | The operator's Tauri app data (deck database, account state, WebView2 data). Removed if "Delete the application data" was ticked, otherwise kept. | | |
| W-J6 | `cmdkey /list \| findstr /i selahcue` (or Control Panel › Credential Manager › Windows Credentials). | Generic credentials under service **SelahCue** (device token, session, database key). **Expected to remain.** | | |
| W-J8 | Check Installed apps for NDI. | The NDI runtime (if section I ran) stays installed. It is NDI's own product, removed separately. | | |
| W-J9 | Reinstall from the same package and launch. | Record whether old data (plan, decks, activation) comes back. That shows what the uninstall kept. | | |

## Sign-off

| Field | Value |
|---|---|
| Overall result (Go / No-go / Go with known issues) | |
| Failures (row IDs) | |
| Blocked rows and why | |
| Issues raised (ClickUp links) | |
| Screenshots and logs location (private) | |

### Points resolved in review (PR #483), with their source

1. W-A8, W-A9: per-user NSIS install to `%LOCALAPPDATA%\SelahCue Operator`, no UAC prompt
   (`tauri.conf.json` sets no `installMode`; Tauri default `currentUser`).
2. W-B2: `selahcue-output.exe` triggers the firewall prompt; it hosts the LAN service (`dist/remote.js`).
3. W-B5: the skip choice persists (`dist/account.js`).
4. Section C: songs are lyric-slide decks; Song plan items cannot link content (`dist/app.js`).
   Known gap FR-019/020/021/024.
5. W-C10: the theme is listed as `lower-third` (`selahcue-present/src/theme.rs` `BUILTIN_NAMES`).
6. W-D4, W-D5: no auto-restore on replug; SIGNAL LOST only when the window has no monitor
   (`selahcue-desktop/src/main.rs` `signal_label`). Expected Fail of FR-041.
7. W-F2, W-F4: no DSN in the release pipeline (`docs/ops/DEPLOYMENT.md` §6e), so "This build does not
   send crash reports" and W-F4 is N/A.
8. Section G: updater not configured on current source (`src/updater/trust.rs`); W-G0 shows
   UNAVAILABLE unless the owner configures it before the beta build.
9. W-G8: no SmartScreen for the updater-run installer; Smart App Control still evaluates it.
10. W-H7: notice text expected; the missing resume/start-clean choice is a defect against FR-075.
11. W-J1, W-J4 to W-J6: the uninstaller removes only the `com.selahcue.operator` folders and HKCU keys;
    `%APPDATA%\SelahCue` and the Credential Manager entries remain.

Still open: Section E, how the owner gets a phone test build (OWNER PLACEHOLDER).
