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
| 6 | Present a slide | `python3 scripts/soak.py --probe --isolate --app /usr/bin/selahcue-operator`: builds a plan, selects the first song, Go Live, then Next + Go Live, then checks the host's Live frame | PASS: Live frame detail 3.8% then 3.4%; blank threshold 0.3%. [acceptance-probe.json](beta-installed-app-ubuntu-20261130/acceptance-probe.json) |
| 7 | Second output (stage/confidence) | Same probe: the host reports outputs `main` and `stage`, both enabled, both 800×600, signal `healthy`. `set_stage_template` was acknowledged and the stage window was on screen in step 5. | PASS, **on one virtual screen**. Both windows sit on the same Xvfb screen. The host lists one display (`screen 3840x1080`). Assignment to a second physical monitor was not exercised. |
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

**Self-test.** `python3 scripts/soak.py --self-test` runs 18 checks, then 10 in-process mutants. Each mutant must turn the suite red, and all 10 are killed:
- growth taken from the first window;
- sign flipped;
- median replaced by the mean;
- slope halved;
- fitted growth ignored;
- blank threshold inverted, and blank never detected;
- violations not counted;
- blackout state ignored;
- window not scaled.

Separately, five source-level edits to a copy of the file each made `--self-test` exit 1:
- growth divided by the last-window median;
- second window starting at 0, so warm-up is included;
- growth target raised to 50%;
- blank threshold 10× lower;
- violation verdicts emptied.

The self-test is wired into `make ci` and into the CI step beside the NFR token-leak self-test.

**Growth definition.** As ticketed: (last-hour median − second-hour median) / second-hour median, with the first hour as warm-up. The PRD itself gives only the target (<5%, no unbounded leak). A least-squares slope after warm-up is also gated ("fitted growth" at 5% or more fails), as is handle or thread growth. For a run shorter than 12 h the windows scale to duration/12. That result is reported as *indicative only*, and METRIC-003 is then always INCONCLUSIVE, never PASS or FAIL.

**Limit.** The blank check reads the host's composited Live frame (`GetConsoleThumbnails`, 96×54), not the X server's scanout. A presentation-layer blank, such as a driver or swapchain fault after composition, is invisible to it.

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

The output host's private memory rises in 8 MiB steps during the first ~5.5 min. It then stays flat at 367.8 MiB for the remaining 4.5 min (11 consecutive samples). A first dry run, superseded and not committed, showed the same plateau at 359 MiB. That run found the harness bug fixed below. This is consistent with warm-up as the cycle first touches each theme, scripture passage and stage template. The 50-second "second window" falls inside that warm-up, which is why short runs never decide METRIC-003. The 12-hour run will show whether the plateau holds.

The first dry run found a harness bug. A relative checkpoint path produced relative `XDG_*` paths, which the app ignores, so it wrote to the real `~/.local`. The fix makes the run directory absolute and has `--isolate` refuse to start if the endpoint would resolve outside the run directory. The stray data that run created in `/root/.local` was removed.

### 12-hour Linux soak (in progress)

| Field | Value |
|---|---|
| **Started** | 2026-11-30 18:54:42 UTC; due to end about 2026-12-01 06:55 UTC |
| **Command** | `setsid nohup ./run-soak.sh soak-12h-20261130 12h`, run in `/home/user/soak-w8`, with the same harness copy and hash as the dry run |
| **Harness PID** | 23524 (`python3 -u soak.py`), under `xvfb-run` PID 23508 |
| **Checkpoint** | `/home/user/soak-w8/soak-12h-20261130.jsonl` |
| **Report on completion** | `soak-12h-20261130-report.json` and `.txt` beside it |
| **Health at 15.5 min** (19:10 UTC) | Healthy. Harness, Xvfb, operator (PID 23525) and output (PID 23568) all running, with no process lost.<br>930 s span, 32 samples, 96 steps, 0 step errors.<br>121 output checks (115 content), 0 unintended blanks, 0 blackout failures, 3 of 3 detector controls.<br>Private memory: operator 68.1 → 71.3 MiB; output 291.6 → 375.8 MiB (flat at 368 MiB from minute 5.5 to minute 13, then one 8 MiB step to 376 MiB); total 378.1 → 820.3 MiB, mostly WebKitWebProcess starting.<br>fds: output 36, operator 49. Threads: output 41, operator 27. |
| **Final result** | Not yet available. This record is updated with the final report when the run ends. |

Check progress with `python3 /home/user/soak-w8/soak.py --summarize /home/user/soak-w8/soak-12h-20261130.jsonl`. It exits 3 while the run is incomplete.

If the container restarts, the run dies with it. In that case:
- `./run-soak.sh soak-12h-20261130 resume` continues the checkpoint as a new segment, but METRIC-003 then becomes INCONCLUSIVE by design.
- Starting a fresh 12-hour run with a new name is the only way to get a continuous series.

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
