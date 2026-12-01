# Soak runbook: 12-hour METRIC-003 / METRIC-001 run on booth hardware

Ticket: [12-hour soak harness and Linux soak run (W8)](https://app.clickup.com/t/17tnw2bmxd7). Go/no-go: 12 Dec 2026.

This is how the owner runs `scripts/soak.py` for 12 hours on the Windows and macOS booth machines, with a real GPU and real displays, and what to attach to the go/no-go ticket. The Linux container run (Xvfb, lavapipe software Vulkan, no physical display, no audio) is recorded separately in [beta-installed-app-ubuntu-20261130.md](beta-installed-app-ubuntu-20261130.md). **It is not booth evidence.** Only a run on the booth machines can show how real GPU drivers, real display outputs and a real 12-hour desktop session behave.

## What the harness does

- **Launches the installed operator** (`--app`). The operator starts its bundled output host, as in normal use. The harness then reads the owner-only endpoint descriptor that the host publishes. It connects over the same pinned-TLS control link that the operator console, the mobile controller and `make remote` use. The certificate is checked against the descriptor's pin. The token is never printed or written to the checkpoint.
- **Replaces the loaded plan** with a soak plan: two songs (four and three stanzas), a scripture item linked to John 3:16-18, a welcome text slide, a slide on the `lower-third` theme, and an unlinked media item. The media item renders the missing-media placeholder. No media file is decoded. Then it cycles a realistic service, with one step every 10 s by default:
  - next and go live through every slide, then previous;
  - timer reset and start, pause, resume and ±adjust, then stop;
  - theme changes across the five built-ins;
  - stage template and stage message changes;
  - a virtual stream screen added and removed;
  - blackout on and off, clear and restore;
  - an ad-hoc scripture staged and taken live.
- **Samples memory every 30 s** for every SelahCue process: the operator, the output host and the webview helpers the operator owns. Each sample records resident set, private bytes, handles or file descriptors, and threads.
  - Windows: `WorkingSetSize`, `PrivateUsage`, `GetProcessHandleCount` and the Toolhelp thread count. WebView2 helpers (`msedgewebview2.exe`) are sampled as children of the operator.
  - macOS: `proc_pid_rusage` resident size and **physical footprint** (`ri_phys_footprint`, the number Activity Monitor shows as Memory), and `proc_pidinfo` thread and descriptor counts. These read the counters without the task port and without pausing the process; `vmmap` is no longer used. The `com.apple.WebKit.*` helpers are sampled too, matched to the operator by the kernel's responsible-process attribution (what Activity Monitor groups by), so Safari's or Mail's helpers are never counted.
  - Linux: private bytes are `Private_Clean + Private_Dirty + Swap` from `smaps_rollup`, so a leak pushed out to swap still counts; PSS is recorded beside it.
- **Checks the live output after every step** that should leave content on air. It reads the host's State (the blackout flag), then **polls the host's composited Live frame** (`GetConsoleThumbnails`, the 96×54 pixels the operator's Live monitor shows) at 10 Hz for 1.5 s (`--watch-hz`, `--watch-s`). One blank frame among them counts as an unintended blank, so a brief black flash inside that window is caught. Only clear and blackout may leave the output blank. A blackout that leaves any polled frame visible is reported separately.
- **Writes a JSONL checkpoint** with one fsynced line per record. If the machine or the harness stops, `--resume` continues the same checkpoint and `--summarize` rebuilds the report from whatever was written.
- **Survives a hang.** A step or check that cannot reach the control surface (a timeout or a dropped connection, after one reconnect) is recorded as `control_unreachable`. Six in a row (`--max-control-failures`) end the run as a **FAIL**: the app hung or the link is gone. Whatever stops the run, including a harness error, the report is still built from the checkpoint. Add `--leave-running-on-hang` to keep a hung app running so you can inspect it (Task Manager, Activity Monitor, a sample or dump) before quitting it yourself.

### Pass rules

- **METRIC-003:** growth = (median of the last hour − median of the second hour) / median of the second hour, under 5%. The first hour is warm-up and is excluded. It is gated for the total **and for every process** (operator, output host, each webview helper) that ran for the whole series and whose second-hour median is at least 32 MiB; a smaller helper is reported but not gated, so a few hundred KiB of noise cannot fail a run. The gated value is private bytes (physical footprint on macOS), or RSS where private bytes are unavailable; the report marks the gated metric for every process. Two more conditions fail the metric:
  - the least-squares slope after warm-up implies 5% or more growth across the run, for any gated process;
  - a handle or thread count, for the total or for any process, grows by more than 25% plus 8 between the second and last hours.
- **METRIC-001:** zero unintended blanks, with at least one content check performed and at least one detector positive control (the cleared output read as blank) seen.
- **The run also FAILS** if any SelahCue process (operator, output host or a webview helper) disappears, if a blackout leaves the output visible, if the app refuses or wrongly answers a step, or if the control surface stops answering.
- **Exit status:** 0 pass, 1 fail, 2 usage error or harness error with nothing failing, 3 inconclusive. A run is inconclusive if it is shorter than asked, if the app was relaunched part-way (there is then no continuous 12-hour series), if some steps could not be checked, or if no detector control ran.

**Limit of the blank check.** The check reads the host's composited Live frame, not the physical display's scanout. A driver, compositor or cable fault that blanks the screen while the host's frame is correct is not detected. Polling at 10 Hz for 1.5 s after each step catches a flash of about 100 ms or longer in that window; a shorter one, or one in the ~8 s between polling windows, is not. Watch the displays at the start, at least once mid-run and at the end. Note any visible blank against the wall-clock time.

## What the soak changes on the machine

The harness drives a real app with real settings, so it changes them. On Linux, `--isolate` gives the app private state directories and nothing below applies to the real account. **`--isolate` works on Linux only**; on Windows and macOS it has no effect, and the harness prints a warning.

- **Restored automatically at the end of the run** (also after a harness error or Ctrl+C, and from the original values on `--resume`): the global theme, the stage template, the stage message, and the virtual screens the soak added. The soak removes **only the screen ids it added itself**; a booth's own virtual screens are never touched. Anything that could not be restored is printed as `soak: not restored: …` and logged in the checkpoint as `booth_restored`. A theme that is neither built-in nor in the saved-theme library cannot be put back by the harness; set it by hand.
- **Not restored:**
  - **The loaded plan.** The harness calls `new_plan`. The previous plan stays in the autosave slots but is no longer loaded. Reload it from the operator afterwards.
  - The timer state, the Live and Preview content, and any blackout or clear state at the moment the run ends.
  - The autosave slots, which now contain the soak plan.
- Nothing is restored after a hang (the control surface is not answering); restore the items above by hand.

## Before you start (both platforms)

1. Install the candidate under test on the booth machine and record its version, its SHA-256 and the source commit.
2. **Choose the OS account.** Use a dedicated OS user account for the soak if you can: the plan it replaces and the settings it changes are then that account's, not Sunday's. Display assignments are stored per account, so the next step must be done **in the account the soak will run in**. If you run in the Sunday account instead, accept the changes listed in "What the soak changes on the machine" and reload the plan afterwards.
3. Connect the real displays: the main audience output and the stage/confidence output. In the soak account, assign them in the operator the way the booth runs on Sunday, then quit the operator.
4. Disable sleep, the screensaver, display power-off and automatic updates for the 12 hours. Keep the machine on mains power.
5. Install Python 3.10 or newer (standard library only) and get a checkout of this repository at the reviewed commit. The harness imports `scripts/endpoint_path.py` from beside itself.
6. Run the self-test first. It must print `all 31 mutants killed` and exit 0:

   ```
   python3 scripts/soak.py --self-test
   ```

7. Do a 10-minute dry run on the same machine. Expect exit 3 (inconclusive by design for a short run). On a 10-minute run the windows scale to 50 s, so a sub-5% growth reading proves nothing about 12 hours. Look at the summary: about 70 `content` checks (one per step that should show content; the container dry run had 72), `unintended blanks 0`, `detector controls` 2 of 2, `step errors 0` and `control unreachable 0`.

   ```
   python3 scripts/soak.py --app "<operator path>" --duration 10m --checkpoint dry.jsonl --report dry-report.json
   ```

**Attach mode.** Without `--app`, the harness attaches to an operator that is already running and samples every SelahCue process and the helpers it spawned. It refuses to start unless you pass `--attach-replaces-plan` (accept that the soak replaces the loaded plan) or `--no-plan-setup` (drive the plan already loaded). Prefer `--app`: attach mode cannot tell you whether the app was started cleanly.

## Windows

- **Operator path:** the NSIS installer installs `selahcue-operator.exe` with `selahcue-output.exe` beside it. Check the actual folder in the Start-menu shortcut's properties; for a per-user install it is usually `%LOCALAPPDATA%\SelahCue Operator\`.
- **Keychain:** the app uses Windows Credential Manager for its at-rest key, so no `SELAHCUE_PASSPHRASE` is needed. Do not set one on the booth machine.
- **Start the run** in a PowerShell window that stays open. Do not close it, and do not log off. Locking the screen is acceptable only if the displays stay on.

  ```powershell
  cd C:\path\to\selahcue
  py -3 scripts\soak.py --app "$env:LOCALAPPDATA\SelahCue Operator\selahcue-operator.exe" `
     --duration 12h --checkpoint soak-win.jsonl --report soak-win-report.json
  ```

- **Check progress** from another window. The last line of the checkpoint is the latest sample or check:

  ```powershell
  Get-Content soak-win.jsonl -Tail 3
  py -3 scripts\soak.py --summarize soak-win.jsonl
  ```

  `--summarize` exits 3 (inconclusive) while the run is shorter than 12 hours. That is expected mid-run. It exits 1 mid-run if a gated process has already grown 5% or more: that FAIL stands.

- **If the run is interrupted** (a reboot, or a closed window), continue it:

  ```powershell
  py -3 scripts\soak.py --resume soak-win.jsonl
  ```

  The app is relaunched as a new segment. The report will say the run is inconclusive for METRIC-003, because growth needs one continuous 12-hour series. Restart from scratch with a new checkpoint if there is time.

- **Windows-specific notes:**
  - Handle counts include GDI and USER objects only indirectly, through `GetProcessHandleCount`, which counts kernel handles. If the operator looks visually degraded after hours, also record GDI objects from Task Manager's Details tab.
  - The WebView2 helpers (`msedgewebview2.exe`) are sampled when they are descendants of the operator. They usually are; check Task Manager's process tree at the start.

## macOS

- **Operator path:** `/Applications/SelahCue Operator.app/Contents/MacOS/`. Run `ls` on that folder and use the operator executable in it. The output sidecar `selahcue-output` is beside it.
- **Gatekeeper:** first-launch approval (DEC-022) must be done once by opening the app normally from Finder before the soak. Quit it afterwards.
- **Keychain:** the app uses the login keychain. Do not set `SELAHCUE_PASSPHRASE`.
- **Keep the machine awake** with `caffeinate` for the length of the run:

  ```sh
  cd ~/selahcue
  caffeinate -dimsu python3 scripts/soak.py \
    --app "/Applications/SelahCue Operator.app/Contents/MacOS/<operator executable>" \
    --duration 12h --checkpoint soak-mac.jsonl --report soak-mac-report.json
  ```

- **Private bytes** are the physical footprint from `proc_pid_rusage`. If libproc cannot be loaded, the harness logs `libproc_unavailable`, falls back to `ps` RSS and the gate uses RSS for that process. The report says which value was gated.
- **WebKit helpers:** the `com.apple.WebKit.WebContent`, `.Networking` and `.GPU` helpers are launched by launchd, not by the operator, so they are not in the operator's process tree. The harness attributes them to the operator by responsible process. If that lookup is unavailable, it logs `webview_helpers_unattributed` once and does not sample them: then record their memory in Activity Monitor at the start and end of the run, and attach a screenshot. Close Safari and Mail during the soak either way, so the screenshots are unambiguous.
- **Progress and resume:** the same as Windows, with `--summarize` and `--resume`.

## Linux (installed `.deb`)

```sh
python3 scripts/soak.py --app /usr/bin/selahcue-operator --duration 12h \
  --checkpoint soak-linux.jsonl --report soak-linux-report.json
```

On a desktop session, no other setup is needed. For a headless container, wrap the command in `xvfb-run -a -s "-screen 0 3840x1080x24" dbus-run-session --`. Then add `--isolate` and set `SELAHCUE_PASSPHRASE` to a throwaway value, because there is no keychain. That is how the container run was done, and the evidence document records it.

## What to attach to the go/no-go ticket

1. `soak-<platform>-report.json` and `soak-<platform>-report.json.txt`, the human summary with the verdict, per-process growth, slope, the gated metric per process, and the handle and thread counts.
2. The full checkpoint, `soak-<platform>.jsonl`. Compress it first; it is a few megabytes for 12 hours. From the run directory `soak-<platform>.d/`, attach **only** `evidence/` (the `violation-*.png` Live frames captured at any failing check) and the `app-segment*.log` files (the app's own output). **Do not attach `state/`**: with `--isolate` it holds the app's private state, including the endpoint descriptor with its control token, and the at-rest data.
3. Machine facts: OS version and build, CPU, RAM, GPU model and driver version, and the displays connected (model, resolution, refresh rate, cable or adapter).
4. The candidate's version, SHA-256 and source commit, plus the `scripts/soak.py` commit used.
5. Photos or screenshots of both physical displays at the start, the middle and the end of the run, with a note of anything visible that the harness cannot see: flicker, a black screen, a frozen frame, or a moved window.
6. Activity Monitor or Task Manager screenshots of all SelahCue and webview processes at the start and end.
7. Any `soak: not restored: …` lines the harness printed.

## Reading the result

- **`PASS`** (exit 0) means METRIC-003 and METRIC-001 both pass on this machine for this candidate. It does not cover audio, NDI or a live sermon with STT; the soak drives none of them.
- **`FAIL`** (exit 1): the report lists each reason. A growth failure names the process and whether it was the medians or the fitted slope. A blank failure has a PNG of the frame in `evidence/`. A lost control surface means the app hung or dropped the link: if you passed `--leave-running-on-hang`, inspect the app before quitting it. Raise a defect with the report attached; do not re-run until the cause is understood.
- **`INCONCLUSIVE`** (exit 3) means there is not enough evidence, not that the run passed. The run was too short, interrupted, relaunched, had steps it could not check, or never saw a detector control. Re-run.
- **Exit 2** after a run had started means the harness itself stopped on an error; the report (built from the checkpoint) names it. Fix the cause and start a fresh run.
