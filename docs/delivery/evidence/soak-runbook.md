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
  - Windows: `WorkingSetSize`, `PrivateUsage`, `GetProcessHandleCount` and the Toolhelp thread count.
  - macOS: `ps` RSS, `vmmap --summary` physical footprint, `lsof` descriptors and `ps -M` threads.
- **Checks the live output after every step** that should leave content on air. It asks the host for its State and its composited Live frame (`GetConsoleThumbnails`, the pixels the operator's Live monitor shows). A blank frame counts as an unintended blank. Only clear and blackout may leave the output blank. A blackout that leaves the output visible is reported separately.
- **Writes a JSONL checkpoint** with one fsynced line per record. If the machine or the harness stops, `--resume` continues the same checkpoint and `--summarize` rebuilds the report from whatever was written.

### Pass rules

- **METRIC-003:** growth = (median of the last hour − median of the second hour) / median of the second hour, under 5% for the total and for the operator and output separately. The first hour is warm-up and is excluded. The gated value is private bytes, or RSS where private bytes are unavailable. RSS is reported alongside it. Two more conditions fail the metric:
  - the least-squares slope after warm-up implies 5% or more growth across the run;
  - a handle or thread count grows by more than 25% plus 8 between the second and last hours.
- **METRIC-001:** zero unintended blanks, with at least one content check actually performed.
- **Exit status:** 0 pass, 1 fail, 2 harness error, 3 inconclusive. A run is inconclusive if it is shorter than asked, or if the app was relaunched part-way, because there is then no continuous 12-hour series.

**Limit of the blank check.** The check reads the host's composited Live frame, not the physical display's scanout. A driver, compositor or cable fault that blanks the screen while the host's frame is correct is not detected. Watch the displays at the start, at least once mid-run and at the end. Note any visible blank against the wall-clock time.

## Before you start (both platforms)

1. Install the candidate under test on the booth machine and record its version, its SHA-256 and the source commit.
2. Connect the real displays: the main audience output and the stage/confidence output. Assign them in the operator the way the booth runs on Sunday, then quit the operator.
3. Use a dedicated OS user account for the soak, or accept that the harness replaces the loaded plan. The harness calls `new_plan`. The previous plan stays in the autosave slots but is no longer loaded.
4. Disable sleep, the screensaver, display power-off and automatic updates for the 12 hours. Keep the machine on mains power.
5. Install Python 3.10 or newer (standard library only) and get a checkout of this repository at the reviewed commit. The harness imports `scripts/endpoint_path.py` from beside itself.
6. Run the self-test first. It must print `all 10 mutants killed` and exit 0:

   ```
   python3 scripts/soak.py --self-test
   ```

7. Do a 10-minute dry run on the same machine. Expect exit 0 or 3. On a 10-minute run the windows scale to 50 s, so a sub-5% growth reading is plausible but proves nothing about 12 hours. Look at the summary: `content` checks should be in the hundreds and `unintended blanks 0`.

   ```
   python3 scripts/soak.py --app "<operator path>" --duration 10m --checkpoint dry.jsonl --report dry-report.json
   ```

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

  `--summarize` exits 3 (inconclusive) while the run is shorter than 12 hours. That is expected mid-run.

- **If the run is interrupted** (a reboot, or a closed window), continue it:

  ```powershell
  py -3 scripts\soak.py --resume soak-win.jsonl
  ```

  The app is relaunched as a new segment. The report will say the run is inconclusive for METRIC-003, because growth needs one continuous 12-hour series. Restart from scratch with a new checkpoint if there is time.

- **Windows-specific notes:**
  - Handle counts include GDI and USER objects only indirectly, through `GetProcessHandleCount`, which counts kernel handles. If the operator looks visually degraded after hours, also record GDI objects from Task Manager's Details tab.
  - Thread counts include the WebView2 helpers (`msedgewebview2.exe`) only when they are children of the operator. They usually are.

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

- **Private bytes** come from `vmmap --summary`, the physical footprint. If `vmmap` is missing or refused, the private column is empty, and the gate falls back to RSS for that process. The report says which value was gated.
- **WebKit helpers:** the `com.apple.WebKit.WebContent` and `.Networking` helpers are launched by launchd, not by the operator, so they are not in the operator's process tree. Record their memory in Activity Monitor at the start and end of the run, and attach a screenshot.
- **Progress and resume:** the same as Windows, with `--summarize` and `--resume`.

## Linux (installed `.deb`)

```sh
python3 scripts/soak.py --app /usr/bin/selahcue-operator --duration 12h \
  --checkpoint soak-linux.jsonl --report soak-linux-report.json
```

On a desktop session, no other setup is needed. For a headless container, wrap the command in `xvfb-run -a -s "-screen 0 3840x1080x24" dbus-run-session --`. Then add `--isolate` and set `SELAHCUE_PASSPHRASE` to a throwaway value, because there is no keychain. That is how the container run was done, and the evidence document records it.

## What to attach to the go/no-go ticket

1. `soak-<platform>-report.json` and `soak-<platform>-report.json.txt`, the human summary with the verdict, per-process growth, slope, and the handle and thread counts.
2. The full checkpoint, `soak-<platform>.jsonl`. Compress it first; it is a few megabytes for 12 hours. Also attach the run directory `soak-<platform>.d/`: its `evidence/violation-*.png` files are Live frames captured at any failing check, and `app-segment*.log` is the app's own output.
3. Machine facts: OS version and build, CPU, RAM, GPU model and driver version, and the displays connected (model, resolution, refresh rate, cable or adapter).
4. The candidate's version, SHA-256 and source commit, plus the `scripts/soak.py` commit used.
5. Photos or screenshots of both physical displays at the start, the middle and the end of the run, with a note of anything visible that the harness cannot see: flicker, a black screen, a frozen frame, or a moved window.
6. Activity Monitor or Task Manager screenshots of all SelahCue and webview processes at the start and end.

## Reading the result

- **`PASS`** (exit 0) means METRIC-003 and METRIC-001 both pass on this machine for this candidate. It does not cover audio, NDI or a live sermon with STT; the soak drives none of them.
- **`FAIL`** (exit 1): the report lists each reason. A growth failure names the process and whether it was the medians or the fitted slope. A blank failure has a PNG of the frame in `evidence/`. Raise a defect with the report attached; do not re-run until the cause is understood.
- **`INCONCLUSIVE`** (exit 3) means there is not enough evidence, not that the run passed. The run was too short, interrupted, or relaunched. Re-run.
