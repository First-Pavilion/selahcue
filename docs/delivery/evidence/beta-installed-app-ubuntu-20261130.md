# Public beta: Ubuntu 24.04 installed-app acceptance and container soak (2026-11-30)

Tickets:
- [Installed-app acceptance: Ubuntu run, Windows/macOS checklists, time-to-first-slide protocol (W8)](https://app.clickup.com/t/17tnw2bmxd8). This record covers the Ubuntu part only.
- [12-hour soak harness and Linux soak run (METRIC-003/001) (W8)](https://app.clickup.com/t/17tnw2bmxd7).

Go/no-go: 12 Dec 2026. Hosted CI was blocked, so all of this is local evidence from one cloud container.

**Read this first.** The container is a 4-CPU, 15 GB Linux VM, with no GPU (`/dev/dri` is absent), no physical display, no audio device and no keychain. Every window ran on Xvfb (one 3840×1080 virtual screen) and every frame was rendered by Mesa lavapipe, a software Vulkan rasteriser.

**Not booth evidence.** A soak with software rendering in a container says nothing about GPU drivers, real display outputs, multi-monitor placement or audio. The Windows and macOS booth runs in [soak-runbook.md](soak-runbook.md) are what METRIC-003 and METRIC-001 need for the go/no-go.

## Candidate

| Field | Value |
|---|---|
| **Source** | `835dd599ef499f7d21fcd63ea9a6e0505e2febae` (origin/main at the start of this work; the PR adds only the harness, docs and evidence, no product code) |
| **Builder** | `python3 scripts/build_linux_installer.py`, exactly as `.github/workflows/linux-installer.yml` runs it, natively on Ubuntu 24.04.5 x86_64 |
| **Toolchain** | Rust 1.98.0 (the `rust-toolchain.toml` pin), tauri-cli 2.12.4 and tauri-driver 2.1.0, both installed `--locked` as the workflow pins them |
| **Package** | `SelahCue Operator_0.1.0_amd64.deb`; package `selah-cue-operator`, version `0.1.0`, `amd64` |
| **Size** | 40,573,234 bytes (Installed-Size 91,826 KiB) |
| **SHA-256** | `6d58be51ec1bd63633c6b02d3054f58117960d9ba41479c1d19836dd1f7dd8e2` |
| **Payload** | `/usr/bin/selahcue-operator`, 55,582,544 bytes, SHA-256 `fff64fa0…b7f595`<br>`/usr/bin/selahcue-output`, 38,355,904 bytes, SHA-256 `13baaf8a…e58b0a`<br>a desktop entry and three icons |
| **Profile** | `ordinary-release-no-ndi-with-local-stt` |
| **Operator features** | `default` + `stt`. Default is `read-encrypted-transcripts`, `native-account`, `auto-update` and `crash-reports`. |
| **Output features** | `default`, which is `encryption`, in release mode with no debug assertions (Cargo JSON). No `ndi`. |
| **Release-unsafe features** | None. `make release-ai-guard RELEASE=1 OP_FEATURES=stt` passes. The same command with `stt,cloud-stt` refuses, so the guard is live. `check_installer_features.py` reports exact feature parity. |
| **Vendor inputs** | None needed. The Linux overlay (`tauri.linux.conf.json`) sets `resources: []`, so no NDI DLL and no NDI runtime are staged or shipped. The workflow's NDI placeholder staging applies only to Windows. The real output sidecar was built and staged by the builder, not a placeholder. **Nothing was substituted.** |
| **Signing** | Unsigned (`signed: false`), as DEC-022 and the Linux workflow expect. |
| **Metadata** | `release-metadata.json` records `public_download_ready: false`, `pilot_credentials_embedded: false` and `runtime_validation: not-run-by-build`. |

**Target directories.** The builder deliberately strips `CARGO_TARGET_DIR` and requires an empty operator target (`.target/portable-linux`, the portable-Whisper policy). The shared target directories were therefore not used for this build. The sidecar built in 3 min 31 s and the operator in 6 min 26 s.

## Build-time checks (all from the builder run)

| Check | Result |
|---|---|
| `python3 scripts/test_linux_installer.py` | PASS: 23 tests |
| `python3 scripts/installer_secret_scan.py --self-test` | PASS: 45 cases, 1 skipped (`unreadable_file`: root ignores mode 000) |
| `build_linux_installer.py --inspect-config` | PASS: effective bundle is `deb` only, `resources: []`, `externalBin: binaries/selahcue-output` |
| ELF and `ldd` closure | PASS: both binaries are executable x86_64 ELF, and `ldd` reports nothing missing<br>operator: 17 `NEEDED` (GTK 3, WebKitGTK 4.1, libsoup 3, ALSA, D-Bus, libc and others)<br>output: 5 `NEEDED` (D-Bus, libgcc, libm, libc, the loader)<br>No RPATH or RUNPATH, no `libndi`, no `.dll` |
| Sidecar identity | PASS: the bundled `/usr/bin/selahcue-output` is byte-identical to the release executable Cargo emitted |
| Installer marker scan | PASS: 0 of 9 developer-key signatures in either uncompressed binary or the `.deb`<br>Positive control: 18/18 signature-encoding pairs detected on each of the 3 artefacts |
| Portable Whisper CPU policy | PASS: GCC with `-march=x86-64`, 24 compile commands, 18 GGML ISA options disabled<br>Compile-database SHA-256 `091678aa…`, CMake-cache SHA-256 `e2e5cec7…` |
| Updater development key in the shipped binaries | PASS: `dev_key_scan.py --updater-release /usr/bin/selahcue-operator /usr/bin/selahcue-output` reports it absent from 2 executables |
| Entitlement development key in the shipped binaries | Absent, from a byte search of both installed binaries for `DEV_PUBLIC_KEY`. **No positive control was run for this ad-hoc search.** The full `scripts/dev_key_not_in_release.sh --operator`, which rebuilds both profiles, was not run. |

## Installed-app acceptance (headless, Xvfb + lavapipe)

`sudo apt install ./dist/linux/SelahCue\ Operator_0.1.0_amd64.deb` was run after `sha256sum --check SHA256SUMS` returned OK. Each step's command or method is listed with its result.

| # | Step | Method | Result |
|---|---|---|---|
| 1 | Checksum before install | `sha256sum --check SHA256SUMS` | PASS |
| 2 | Install | `sudo apt install ./…deb`: 1 newly installed, status `install ok installed`, both binaries in `/usr/bin` | PASS. Apt pulled no extra packages, because this container already has the build dependencies. **This is not minimal-runtime proof.** |
| 3 | Output presents a real frame | `dbus-run-session -- xvfb-run -a timeout 60s /usr/bin/selahcue-output --smoke`, `WGPU_BACKEND=vulkan` | PASS: `SMOKE OK: main output window presented its first frame in 177 ms`, clean exit |
| 4 | Installed operator connects to the real output backend | `xvfb-run python3 scripts/smoke_linux_install.py --application /usr/bin/selahcue-operator` (tauri-driver 2.1.0, WebKitWebDriver 2.52.6) | PASS: `Installed operator real host_connected IPC: true (no mocked bridge)` |
| 5 | Launch and operator window | Launched `/usr/bin/selahcue-operator` with private XDG dirs. It started its bundled output host (endpoint in about 1 s); `xwininfo -root -tree` was listed. | PASS: windows `SelahCue Operator` (1520×984), `SelahCue Output` (800×600) and `SelahCue Stage / Confidence` (800×600). Screenshot: [operator-presenting-xvfb.png](beta-installed-app-ubuntu-20261130/operator-presenting-xvfb.png). The operator shows `Connected`, the live slide and the running timer; the stage window shows the slide, the next line and the service timer. |
| 6 | Present a slide | `python3 scripts/soak.py --probe --isolate --app /usr/bin/selahcue-operator`: builds a plan, selects the first song, Go Live, then Next + Go Live, then checks the host's Live frame | PASS: Live frame detail 3.8% then 3.4%; blank threshold 0.3%. [acceptance-probe.json](beta-installed-app-ubuntu-20261130/acceptance-probe.json), recorded with the earlier harness revision (one frame per check). Its `seconds_to_first_slide_after_connect` field is misnamed: it is the whole probe's duration after the endpoint appeared (plan setup plus eight checked steps), **not METRIC-006**. The harness now calls it `probe_seconds_after_endpoint`; the recorded file is left as it was produced. |
| 7 | Second output (stage/confidence) | Same probe: the host reports outputs `main` and `stage`, both enabled, both 800×600, with a host-reported signal of `healthy`. That field is the host's own claim, not a measurement: under Xvfb the same records show `fps: 0` and `assigned: false` for both outputs. `set_stage_template` was acknowledged and the stage window was on screen in step 5. | PASS, **on one virtual screen and on the host's word**. Both windows sit on the same Xvfb screen. The host lists one display (`screen 3840x1080`). Assignment to a second physical monitor, frame pacing and real signal health were not exercised. |
| 8 | Blackout, restore, clear | Same probe | PASS: blackout gives a black frame with the blackout flag set; blackout off and Go Live after clear both restore content. A cleared frame is detected as blank: the detector's positive control. |
| 9 | Uninstall | `sudo apt-get remove -y selah-cue-operator` | PASS: package not installed afterwards; `/usr/bin/selahcue-*`, the desktop entry and the icons are gone. User data is left in place by design (Debian `remove`). The isolated test state directories were untouched. |
| 10 | Reinstall for the soak | `sudo apt install ./…deb` | PASS: the installed binary hashes match the scanned payload above |

## Soak harness (`scripts/soak.py`)

**What it is.** A standard-library Python 3 harness for Windows, macOS and Linux. It drives the installed app through the real pinned-TLS WebSocket control protocol, with credentials from the owner-only endpoint descriptor. It never prints them. Each cycle covers:
- songs, scripture (a linked passage and an ad-hoc staged reference), a text slide, a lower-third slide and an unlinked media placeholder;
- timer start, pause, resume, ±adjust, stop and reset;
- theme and stage-output changes;
- adding and removing a virtual stream screen;
- blackout and restore, clear and restore.

**What it records.** Every 30 s it samples RSS, private bytes, file descriptors or handles, and threads for every SelahCue process (operator, output and the WebKit helpers). After each step it checks the host's composited Live frame for unintended blanks. Everything goes to an fsynced JSONL checkpoint that `--resume` continues and `--summarize` re-reads. The runbook, [soak-runbook.md](soak-runbook.md), covers the owner's Windows and macOS runs.

**Self-test.** `python3 scripts/soak.py --self-test` runs 37 checks, then 31 mutants, and exits 0 only if every mutant turns the suite red. All 31 are killed.
- **18 function mutants**, each replacing one function for a run of the checks: growth from the first window; sign flipped; median replaced by the mean; slope halved; fitted growth ignored; blank threshold inverted; blank never detected; violations not counted; blackout state ignored; window not scaled; `count_leak` always False; gating only the total; gating only the total, operator and output (the rule before review); process loss tracked for the operator and output only; only the first polled frame judged; attach mode by executable name only; the sampling catch-up guard removed; `--isolate` containment by string prefix.
- **13 source mutants**, each an exact edit to the harness's own code, executed as a fresh module whose checks must go red: `process_lost` ignored; the span-shorter check removed; a multi-segment run not forced inconclusive; the report-level fitted-growth gate removed; blackout failures not failing; step errors not failing; a lost control surface not failing; a run with no detector control still passing; the per-role floor ignored; count leaks gated for the total only; Swap left out of Linux private bytes; the consecutive-failure counter never reset; a harness error not surfaced. Each edit's target must occur exactly once, so a refactor that moves the logic fails the self-test loudly instead of testing nothing.

The report-level cases include the shape the container soak exposed (below): big processes flat, one 40 MiB process growing 31%, the total under 5%. It must FAIL, and it does.

The self-test is wired into `make ci` and into the CI step beside the NFR token-leak self-test.

**Growth definition.** As ticketed: (last-hour median − second-hour median) / second-hour median, with the first hour as warm-up. The PRD itself gives only the target (<5%, no unbounded leak). A least-squares slope after warm-up is also gated ("fitted growth" at 5% or more fails), as is handle or thread growth. Both are gated for the total **and for every process role** with a full series whose second-hour median is at least 32 MiB; handle and thread growth is gated for every role. Each report names the gated metric per role. For a run shorter than 12 h the windows scale to duration/12. That result is reported as *indicative only*, and METRIC-003 is then always INCONCLUSIVE, never PASS or FAIL.

**Limit.** The blank check reads the host's composited Live frame (`GetConsoleThumbnails`, 96×54), not the X server's scanout. A presentation-layer blank, such as a driver or swapchain fault after composition, is invisible to it. The harness now polls that frame at 10 Hz for 1.5 s after every step, so a flash of 100 ms or longer inside that window is caught; a shorter one, or one between polling windows, is not. The dry run and both 12-hour container runs below used the earlier revision, which read one frame per step.

### 10-minute dry run (installed `.deb`, Xvfb + lavapipe)

Command: `run-soak.sh dryrun-10m 10m`, which runs `xvfb-run -a -s "-screen 0 3840x1080x24" dbus-run-session -- python3 soak.py --app /usr/bin/selahcue-operator --isolate --duration 10m`. `WGPU_BACKEND=vulkan` and a throwaway `SELAHCUE_PASSPHRASE` were set, because the container has no keychain. Harness SHA-256 `8ec7a4ba3d28108e6ead3660e709de9f5ea58933fd15940d0cd2fce91422535e`. Results: [report](beta-installed-app-ubuntu-20261130/dryrun-10m-report.json.txt), [JSON](beta-installed-app-ubuntu-20261130/dryrun-10m-report.json), [checkpoint](beta-installed-app-ubuntu-20261130/dryrun-10m.jsonl.gz).

**Verdict:** the harness works end to end. Exit status 3 means INCONCLUSIVE by design for a 10-minute run.
- **METRIC-001: PASS.** 76 output checks, 72 of them content checks. 0 unintended blanks, 0 blackout failures, 2 of 2 detector positive controls detected.
- **Steps:** 60, with 0 step errors.
- **METRIC-003: INCONCLUSIVE**, a 10-minute run.

| Process | Private bytes first → last | Scaled-window growth (indicative) |
|---|---|---|
| operator | 68.3 → 70.4 MiB | +0.04% |
| output | 295.9 → 367.8 MiB | +12.06% |
| WebKitWebProcess | 8.0 → 355.1 MiB | +10.15% |
| total | 382.5 → 803.0 MiB | +9.90% |

The output host's private memory rises in 8 MiB steps during the first ~5.5 min. It then stays flat at 367.8 MiB for the remaining 4.5 min (11 consecutive samples). A first dry run, superseded and not committed, showed the same plateau at 359 MiB. That run found the harness bug fixed below. For the output host this is consistent with warm-up as the cycle first touches each theme, scripture passage and stage template, and the 5h15m container run bears it out: the output host stayed flat for hours.

**The warm-up reading does not hold for WebKitWebProcess (`webview-content`).** In the dry run it grew +10.15% on the scaled windows. The 5h15m run shows it still growing at about 9.8 MiB/h five hours in (below), so its dry-run growth was the start of that trend, not warm-up. The 50-second "second window" of a 10-minute run falls inside warm-up, which is why short runs never decide METRIC-003.

The first dry run found a harness bug. A relative checkpoint path produced relative `XDG_*` paths, which the app ignores, so it wrote to the real `~/.local`. The fix makes the run directory absolute and has `--isolate` refuse to start if the endpoint would resolve outside the run directory. The stray data that run created in `/root/.local` was removed.

### 12-hour Linux soak, first attempt: `soak-12h-20261130` (ended at 5h15m: container restart)

| Field | Value |
|---|---|
| **Started** | 2026-11-30 18:54:42 UTC (checkpoint meta) |
| **Command** | `setsid nohup ./run-soak.sh soak-12h-20261130 12h` in `/home/user/soak-w8`, with the harness revision of the dry run (SHA-256 `8ec7a4ba…22535e`, the PR's first head) |
| **Ended** | The last checkpoint record is at 2026-12-01 00:10:14 UTC, a continuous span of 18,930 s (5 h 15.5 min) of the requested 43,200 s. **The container restarted and took the run with it.** The harness wrote no `completed` or `stopped` event and no report. Nothing in the checkpoint points at the app: the last records are ordinary passing checks. The run was not resumed, because a resumed run cannot give the continuous 12-hour series METRIC-003 needs. |
| **Checkpoint** | A copy taken after the restart: [soak-12h-20261130-partial-5h15m.jsonl.gz](beta-installed-app-ubuntu-20261130/soak-12h-20261130-partial-5h15m.jsonl.gz). SHA-256 of the uncompressed file: `6cdb7d54d409fa05b7812e646c3b3724e6abed97d6bd1cffe9eee690857f0c67`. |
| **Summary, earlier harness** | [summary-old-harness.txt](beta-installed-app-ubuntu-20261130/soak-12h-20261130-partial-5h15m-summary-old-harness.txt): INCONCLUSIVE, because the span was short. That revision gated only the total, the operator and the output, so it could not flag the growth below. |
| **Report, this revision** | `python3 scripts/soak.py --summarize` on a copy of the checkpoint: [report](beta-installed-app-ubuntu-20261130/soak-12h-20261130-partial-5h15m-report.json.txt), [JSON](beta-installed-app-ubuntu-20261130/soak-12h-20261130-partial-5h15m-report.json). **FAIL** (exit 1): `webview-content: growth 8.59% >= 5.0%` and `webview-content: fitted growth 11.15% >= 5.0% (steady leak)`. The short span is listed as well. |

Private bytes (Private_Clean + Private_Dirty: this checkpoint predates Swap being added), PRD hour windows. "Last hour" is the last hour measured, 4h15m to 5h15m, not hour 12.

| Process | First → last sample | Growth (second → last hour) | Fitted growth | Slope | fds | Threads |
|---|---|---|---|---|---|---|
| operator | 68.1 → 72.3 MiB | +0.01% | +0.01% | +0.00 MiB/h | 41 → 49 | 28 → 27 |
| output | 291.6 → 376.3 MiB | +0.00% | −1.02% | −0.89 MiB/h | 36 → 36 | 41 → 41 |
| **WebKitWebProcess (`webview-content`)** | **8.0 → 409.3 MiB** | **+8.59%** | **+11.15%** | **+9.82 MiB/h** | 13 → 28 | 6 → 32 |
| WebKitNetworkProcess (`webview-network`) | 10.3 → 9.8 MiB | +0.00% | +0.00% | +0.00 MiB/h | 21 → 21 | 11 → 9 |
| total | 378.1 → 867.6 MiB | +3.75% | +4.58% | +8.94 MiB/h | 111 → 134 | 86 → 109 |

- **METRIC-001 over the 5h15m:** 2,414 output checks (2,303 content), 0 unintended blanks, 0 blackout failures, 55 of 55 detector positive controls detected. 1,893 steps with 0 step errors. No process lost.
- **Operator and output host:** flat after warm-up. The output host's early 8 MiB steps (dry run, above) stopped; it sat at 368.4 MiB in both the second and the last hour.
- **WebKitWebProcess, the operator console's web content process: a likely leak, under investigation.** It grew about 9.8 MiB an hour, steadily, from the second hour to the end, and its thread count rose from 6 to 32. The total stayed under 5% only because the operator and the output host are larger and flat. This is review finding H1 in real data: the harness revision that ran it could not fail on it. The investigation is on branch `claude/fix-operator-webview-growth`. **No conclusion about the cause is drawn here.**
- **What this shows:** a FAIL measured on a partial series stands, because the growth was already there. It does not say what the 12-hour number would have been. METRIC-003 is **not passed** on Linux.

### 12-hour Linux soak, second attempt: `soak-12h-20261201` (in progress)

| Field | Value |
|---|---|
| **Started** | 2026-12-01 00:13:12 UTC by the container clock, as recorded in the checkpoint meta; due to end about 12:13 UTC by the same clock |
| **Command** | `run-soak.sh soak-12h-20261201 12h` in `/home/user/soak-w8`: a fresh checkpoint, not a resume, with the same harness copy as the first attempt (SHA-256 `8ec7a4ba…22535e`) |
| **Checkpoint** | `/home/user/soak-w8/soak-12h-20261201.jsonl`; the report `soak-12h-20261201-report.json` and `.txt` are written beside it when it ends |
| **Final result** | Not yet available. The harness copy running it is the earlier revision, so its own report gates only the total, operator and output. **The verdict to record is the one this revision's `--summarize` gives on the finished checkpoint**, which gates every role. This record is updated then. |

Neither container run used the harness revision in this PR; the running soak's files were not touched. If the container restarts again, the run dies with it. `./run-soak.sh soak-12h-20261201 resume` would continue it as a new segment, but METRIC-003 is then INCONCLUSIVE by design; only a fresh run gives a continuous series.

## Not verified: say so, never pass

**Hardware and display**
- **Real GPU:** every frame was rendered by lavapipe on a CPU. No vendor driver, no device-loss or TDR path, no GPU memory behaviour.
- **Real displays:** there were no physical monitors, so none of these were exercised:
  - second-monitor assignment and placement;
  - hot-plug and reconnection;
  - refresh pacing;
  - what the audience actually sees on the scanout.

  The host reported `fps: 0` for both outputs under Xvfb, so the measured-frame-rate field was not validated either.

**Not present in the container or the package**
- **Audio, microphone and local STT:** no audio device and no Whisper model. The soak drives no transcription.
- **NDI:** not in the Linux package by design.
- **Wayland:** X11 (Xvfb) only.
- **OS keychain first run:** a test passphrase replaced Secret Service in every run.

**Install and lifecycle**
- **Clean or minimal Ubuntu runtime:** the container has the build dependencies preinstalled, so the apt dependency closure on a clean machine is unproven.
- **Upgrade:** no second package version exists. Only a reinstall of the same version was done. DEPLOYMENT.md's Ubuntu row asks for upgrade, and it remains open.
- **Normal close and no orphan processes:** every run ended by signalling the process group.

**Features outside this run**
- **Pairing a mobile controller, auto-update, sign-in and activation, crash reporting:** none were exercised.
- **The entitlement development key:** the full rebuild gate was not run (see above).

**Rest of the ticket**
- **Windows and macOS checklists, and the METRIC-006 time-to-first-slide protocol:** the remaining deliverables of the acceptance ticket, not in this record.
