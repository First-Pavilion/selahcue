# Public beta installed-app checklist: Windows 11 x64

ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (Public Beta W8; go/no-go 12 Dec 2026).
The owner runs this by hand on a **clean** Windows machine, using the package **downloaded in a
browser** from the public download page. Fill in every row. A row that cannot be run is
**Blocked**, with the reason in Notes; it is never left empty.

How to read this:

- **Expected** is what the source and docs say should happen. Each step cites where that comes
  from, so a mismatch can be traced.
- **TO CONFIRM** marks something the source does not settle. Record what you saw; that observation
  is the evidence.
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
| W-A3 | `Get-Item "$env:USERPROFILE\Downloads\<file>-setup.exe" -Stream Zone.Identifier` | A `Zone.Identifier` stream exists (ZoneId=3). This proves it is a browser-downloaded copy, so SmartScreen is really exercised. | | |
| W-A4 | `Get-AuthenticodeSignature "$env:USERPROFILE\Downloads\<file>-setup.exe" \| Format-List` | `Status : NotSigned` (DEC-022). Any other status is a mismatch with the disclosure; record it. | | |
| W-A5 | Double-click the installer. | **If Smart App Control is On:** Windows blocks the unsigned installer outright, with no override (`DEPLOYMENT.md`). Record the exact message and a screenshot, mark W-A5 F/B as observed, and continue on a machine where Smart App Control is Off or in Evaluation. Do not turn Smart App Control off on this machine to get past it: Windows cannot turn it back on without a reset. | | |
| W-A6 | (Smart App Control not blocking) Observe the SmartScreen dialog. | "Windows protected your PC". The publisher shows as unknown. That warning is expected and is not a failure (`DEPLOYMENT.md`). | | Exact text: |
| W-A7 | Click **More info**, then **Run anyway**. | The NSIS installer starts. | | |
| W-A8 | Go through the installer. Record every page and whether a UAC (administrator) prompt appears. | Per-user install (the Tauri NSIS default; `docs/ops/UPDATER-KEY-CUSTODY.md` › "NSIS install mode"), so **no UAC prompt is expected** (TO CONFIRM). The WebView2 bootstrapper runs automatically if WebView2 is missing (`WINDOWS-INSTALLER.md` › What's inside); on Windows 11 it is normally already present. | | UAC prompt? |
| W-A9 | Note the install folder the installer reports, then open it. | Contains `selahcue-operator.exe` and `selahcue-output.exe` side by side. **No NDI runtime DLL** is shipped (DEC-021). Expected folder `%LOCALAPPDATA%\SelahCue Operator` (TO CONFIRM). | | Path: |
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
| W-B2 | Record any Windows Defender Firewall prompt (the LAN control server is always on: Settings › Network & Mobile, "the server is always on when the app runs"). | If a prompt appears, record which `.exe` asked, then allow **Private networks** only. TO CONFIRM which process prompts. | | |
| W-B3 | Look at the first-run dialog. | A dialog titled **Activate SelahCue** ("Connect this computer to your organisation's SelahCue account and register it on your plan."), with **Sign in to your SelahCue account** ("Recommended for managing your SelahCue plan."), **Enter an organisation enrollment key** (Optional), the note **SelahCue works offline** ("Set up later from Settings › Account. Live presentation works without activation.") and a **Skip — set up later** button. A badge reads **Works offline**. | | |
| W-B4 | **Set up later path.** Press **Skip — set up later**. Then open Settings (app menu **SelahCue ▾** › **Settings**, or Ctrl+,) › **Account**. | The dialog closes and the console is usable. Settings › Account shows **Device not activated** and a **Set up this device** button. Live presentation works (section C can run with no account). | | |
| W-B5 | Quit and relaunch the app. | The first-run dialog does not come back, because the skip choice was remembered (TO CONFIRM: if "Setup was closed, but SelahCue couldn't remember your choice." was shown, it may reappear). | | |
| W-B6 | **Create an account.** Settings › Account › **Set up this device** › **Sign in to your SelahCue account** › **Create account**. | The default browser opens the website's sign-up page (record the URL; expected under `https://selahcueapp.com`). The dialog says "Finish in your browser, then return here to sign in." | | URL: |
| W-B7 | Sign up with a new, operator-controlled mailbox (OWNER PLACEHOLDER). Open the verification email and confirm. | Exactly one verification email arrives and its single-use link confirms the account (`DEPLOYMENT.md` › Free account and activation acceptance, step 1). | | Arrival time: |
| W-B8 | Back in the app, enter the email and password and press **Continue**. | **Activating this device…** ("Contacting SelahCue and registering this install on your plan."), then the success view **You're ready to present** ("Slides, local scripture, media, blackout, clear and timers still work."). | | |
| W-B9 | Settings › **Account**. | Banner **Device activated** / **Signed entitlement verified**. **Activated** chip under **This device**. Under **Plan & licence**: **Plan** reads **Beta until 5 May 2027**; **Device instances** reads **1 of 10 used**; **Licence status** reads **Licence active**; **Licence valid through** shows a date; **Verified** chip. This is the DEPLOYMENT.md "Grant at sign-up" check. | | Plan line: |
| W-B10 | Press **Check licence status**. | Status refreshes with no error. **Last checked** updates. | | |
| W-B11 | Quit and relaunch. | The activated state persists, with no sign-in prompt (`DEPLOYMENT.md` step 2: "restart and verify the persisted identity"). | | |
| W-B12 | Disconnect the network and relaunch. | The app opens and presents normally. Account status never blocks live output ("Account status never interrupts live output."). Record what Settings › Account shows offline. Reconnect afterwards. | | |

## C. Build and present a service plan

Source: `dist/index.html` (`#surface-plan`, `#surface-presentation`, console timers), `dist/app.js`
(`PLAN_ADD_KINDS`, link modal), Settings › Outputs & Displays › TIME UP SAFETY.

Songs: this build has no lyrics or song editor (About & Licensing › SONG COPYRIGHT & CCLI: "SelahCue
bundles no copyrighted lyrics"), and only **Scripture** and **Presentation** plan items can carry
content. A song is therefore a presentation of lyric slides. Use public-domain words (for example
"Amazing Grace"). TO CONFIRM that this is the intended beta song workflow.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-C1 | Open **Service Plan** (Ctrl+5). | Heading **Service Plan**, with columns **ADD ITEM**, **RUN SHEET** and **PLAN SUMMARY**. The palette lists **＋ Song**, **＋ Scripture**, **＋ Presentation**, **＋ Media**, **＋ Announcement**, **＋ Timer**, **＋ Section**. | | |
| W-C2 | **Song.** Open **Presentation** (Ctrl+2) › **＋ New Presentation**. Name it "Amazing Grace". **Edit ▸** › **+ Add slide** › **T Text**, type verse 1; add a second slide with verse 2. **‹ Done**. Then **Add to plan**. | The deck shows 2 slides. **Add to plan** adds a **Presentation** item to the run sheet, linked to the deck (the inspector shows **LINKED PRESENTATION** with the deck name). | | |
| W-C3 | **Song item (record only).** In Service Plan, press **＋ Song**. | A Song row is added. Record whether it offers any way to attach content. Expected: none (no link control for Song items). TO CONFIRM. | | |
| W-C4 | **Scripture.** **＋ Scripture**, then in the inspector **Link a scripture…**, enter `John 3:16` and link it. | The row shows the reference chip. A bundled translation is used, so this works offline. | | |
| W-C5 | **Text slide.** Make a second presentation "Welcome" with one **T Text** slide reading "Welcome". **Add to plan**. | A second Presentation item, linked. | | |
| W-C6 | **Timer item.** **＋ Timer**. | A Timer row is added to the run sheet. | | |
| W-C7 | **Present.** Press **Open in Live ▶**. In the Live Console, select the Welcome item, check **PREVIEW · STAGED**, press **GO LIVE** (Enter). | Preview shows the slide first; GO LIVE puts it on **LIVE · ON AIR** and on the audience display. Stage display shows current/next. | | Latency feel: |
| W-C8 | Select the song item; use the **Slides** tab and **Next ▶** (→). | Each slide reaches the audience display in order. The stage display shows the next slide. | | |
| W-C9 | In the **Scriptures** tab, search `John 3:16`, stage it and press Enter. | The verse appears on the audience display. | | |
| W-C10 | **Lower third.** Open **Screens & Outputs** (Ctrl+4), select **Audience — Main**, set **APPEARANCE › Theme** to the built-in lower-third theme (stable name `lower-third`; the label shown in the picker is TO CONFIRM). Put the scripture live. | The text draws in a band in the lower part of the audience display. Record what the picker calls the theme. Then set Theme back to **◈ Follow global**. A transparent (alpha) lower third is only a virtual NDI feed (**+ Add virtual output** › **Lower Third**, badge **L3 · ALPHA**) and is covered in section I. | | Theme label: |
| W-C11 | **Timers.** In the console's right column, **Timer** tab: set **SET A CUSTOM TIME** to 0:00:15 and press **Start**. Also try **⏱ 5:00**, **+ 1:00**, **Pause**/**Resume**, **Reset**. | The countdown runs on the topbar ⏱, the console and the stage display. Pause, resume and reset behave as labelled. | | |
| W-C12 | **TIME UP.** Let a 15-second timer reach 0:00 with the **Worship** stage theme. | The **stage** display shows TIME UP in its timer region. The **audience** display never shows TIME UP ("Audience outputs are excluded from TIME UP by default", LOCKED · STAGE ONLY). The words are solid, not flashing. | | |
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
| W-D4 | With a slide live, **unplug** the audience display's cable. | The operator UI keeps working. The notification bell shows a card: **SIGNAL LOST** for that output ("… reports no display signal."). The stage display keeps showing content (no other output blanks: FR-041/NFR-024). Record whether the audience window jumps onto the operator's display; it must not cover the operator UI. | | |
| W-D5 | **Replug** the cable. | Content comes back on that display without any operator action (FR-041 "content auto-restores on reconnect"). TO CONFIRM: hot-plug robustness is the open spike S4 (ADR-0004), so record exactly what happened and how long it took. | | Seconds: |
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
| W-E4 | Press **Pair** on the phone. | The phone shows **Waiting for the host to allow this device** ("This request expires in about 2 minutes."). The desktop shows the request under **Pending request**, with a **Role** select. | | |
| W-E5 | On the desktop choose role **Operator** and press **Approve**. | The device appears in **Paired devices** with status **Online**. | | |
| W-E6 | From the phone, advance slides and trigger blackout. | The desktop live output follows each command (METRIC-007 target ≤200 ms p95 on LAN; record how it felt, not a measurement). | | |
| W-E7 | Press **Revoke** for the device and confirm. | The phone is disconnected at once and has to pair again ("The device is disconnected at once and has to be paired again to control this service."). | | |
| W-E8 | Let a code expire, then press **↻ New code**. | The expired code reads "Single-use · code expired — generate a new one"; a new code works. | | |

## F. Crash reporting (opt-in, off by default)

Source: `dist/index.html` Settings › Security › CRASH REPORTS, `dist/settings-security.js`,
`docs/ops/DEPLOYMENT.md` §6e, ADR-0011.

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-F1 | Settings › **Security** › **CRASH REPORTS**. | **Send crash reports** is **off**. The status reads "Off (the default): nothing is collected or sent. Turn on to help us fix crashes." | | |
| W-F2 | Turn **Send crash reports** on. | The status reads either "On: if SelahCue crashes, a report is sent the next time it starts." (the build has a reporting address) or "This build does not send crash reports (development build, or no reporting address). Your choice is still saved." §6e says the release pipeline does not set `SELAHCUE_SENTRY_DSN` yet. Record which one appears; TO CONFIRM which the beta should show. | | Status text: |
| W-F3 | Quit and relaunch; reopen Settings › Security. | The choice is remembered. | | |
| W-F4 | (Only if W-F2 said "On") With reports on, trip the crash-loop breaker (W-H5). Then ask the owner to check the Sentry project. | One crash-loop report arrives, with no path, user name, computer name or quoted text (§6e "What crash reports contain"). OWNER PLACEHOLDER: Sentry access. | | |
| W-F5 | Turn **Send crash reports** off. | The status returns to "Off (the default)…". Waiting reports are deleted (§6e). Leave it **off** for the rest of the run unless F4 is in progress. | | |

## G. Updates (Windows installs; never while live)

Source: `dist/settings-about.js`, `implementation/desktop/crates/selahcue-operator/src/updater.rs`,
`docs/ops/UPDATER-KEY-CUSTODY.md`.

**Precondition (OWNER PLACEHOLDER):** a signed `update.json` on the beta channel, published next to
`releases/current.json` with the **release** updater key, offering a version newer than the one
installed, and issued less than 14 days ago. Without a newer published version, only W-G1 to W-G3
can run. There is no automatic check: checks happen only when the operator presses **Check for
updates** (`UPDATER-KEY-CUSTODY.md` › Not done yet).

| # | Step | Expected | Result | Notes / observed |
|---|---|---|---|---|
| W-G1 | Settings › **About & Licensing** › **Update status**. | A status badge (**NOT CHECKED** before the first check). **No DEVELOPMENT KEY badge**: a release build never trusts the development key. | | |
| W-G2 | Press **Check for updates**. | "Checking for updates…", then **UP TO DATE** or **AVAILABLE**. No check happened earlier at startup. | | Badge: |
| W-G3 | If the feed is older than 14 days, record what is shown. | **FAILED** / out-of-date feed. The ratchet is not raised. | | |
| W-G4 | (Newer version offered) Put any slide live, then try **Download <version>** and **Install update**. | The buttons are disabled. "Not while live: <reason>. Updates wait until nothing is on the audience output." | | |
| W-G5 | Clear the output (nothing live). Press **Download <version>**. | **DOWNLOADING** with a progress bar, then **VERIFIED** (size and SHA-256 matched the signed values). | | |
| W-G6 | Put a slide live again. | **Install update** is disabled with the "Not while live" message. | | |
| W-G7 | Clear the output. Press **Install update**. | **INSTALLING**. The host re-checks that nothing is live, then runs the verified NSIS installer passively (`/P /UPDATE /R`). The operator exits; the installer replaces it and relaunches the new version. | | |
| W-G8 | After the relaunch, open About & Licensing. | The new version is shown. Plan, decks and account state are kept. Record whether SmartScreen appeared for the updater-run installer (it was not browser-downloaded, so none is expected; TO CONFIRM). | | New version: |
| W-G9 | (Needs a second newer version, or run before W-G7.) With nothing live and **VERIFIED** showing, press **Install update** and at once put a slide live while **INSTALLING** shows. | The install is cancelled because something went live; the page shows the outcome rather than staying on "Installing". | | |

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
| W-H5 | **Crash-loop breaker.** Launch, then force-kill both processes within 10 s. Do this three times inside 60 s. | On the third unstable launch the notice reads **Started clean after repeated restarts** ("SelahCue restarted N times in quick succession, so this launch did not resume automatically. Your previous session is preserved — relaunch once this run is stable to resume it."). | | Launch that tripped: |
| W-H6 | Leave that launch running for more than 10 s, quit normally, relaunch. | The preserved session resumes (it was skipped, never deleted). | | |
| W-H7 | Record a wording mismatch. | Storage & Backups says crash-loop protection "asks whether to resume the last session or start clean". The notice offers no such choice; it says to relaunch. TO CONFIRM which is intended; record what you saw. | | |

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
| W-J1 | Settings › Apps › Installed apps › **SelahCue Operator** › **Uninstall**. | The NSIS uninstaller runs. Record every page, including any "Delete the application data" option (the Tauri default; TO CONFIRM) and what you chose. | | |
| W-J2 | Check the install folder from W-A9. | Removed. | | |
| W-J3 | Check the Start menu and desktop. | No SelahCue Operator shortcut is left. | | |
| W-J4 | Check `%APPDATA%\SelahCue`. | Holds the service database and transcripts (`selahcue-desktop` `data_dir()`). Record whether it is still there. | | Left? Size: |
| W-J5 | Check `%APPDATA%\com.selahcue.operator` and `%LOCALAPPDATA%\com.selahcue.operator`. | The operator's app data: deck database, account state, `crash-reports`, WebView2 data. Record whether each is still there, and whether the W-J1 option changed that. | | |
| W-J6 | `cmdkey /list \| findstr /i selahcue` (or Control Panel › Credential Manager › Windows Credentials). | Generic credentials under service **SelahCue** (device token, session, database key). Record whether they remain. | | |
| W-J7 | Check `%TEMP%` for `selahcue-autolaunch-*`. | Record any left. | | |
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

### TO CONFIRM items in this checklist

1. W-A8, W-A9: per-user install, no UAC prompt, install folder path.
2. W-B2: which process triggers a firewall prompt.
3. W-B5: the skip choice suppresses the dialog on relaunch.
4. Section C: songs are presentations of lyric slides; a Song plan item cannot hold content.
5. W-C10: the picker label of the built-in `lower-third` theme.
6. W-D5: automatic restore on replug (spike S4).
7. W-F2: whether the beta build carries a crash-report DSN.
8. W-G8: no SmartScreen prompt for the updater-launched installer.
9. W-H7: crash-loop wording (Storage & Backups vs the notice).
10. W-J1, W-J5: the uninstaller's "Delete the application data" option and what it removes.
11. Section E: how the owner gets a phone test build (OWNER PLACEHOLDER).
