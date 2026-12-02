# NDI runtime: user-installed, never bundled (and the dev-only SDK tree)

SelahCue's optional **NDI output** (Screens page → "NDI OUTPUT") broadcasts a composed audience
feed as an NDI source. It is compiled only under `--features ndi` on `selahcue-desktop`, via the
[`grafton-ndi`](https://crates.io/crates/grafton-ndi) crate. Since grafton-ndi 3 nothing is linked
at build time: the crate ships its own NDI 6.4 declarations and **loads the NDI runtime (`libndi`)
with dlopen when the first sender starts**. The build reads no SDK file and needs no
`NDI_SDK_DIR`.

## Shipped apps: NDI's official runtime, installed by the user (17tnw2bmc7j)

**No SelahCue installer ships an NDI runtime.** The owner decided on 2026-11-30 ("option 3") that
the app uses NDI's **official** runtime, installed by the user the first time they turn on NDI
output, and only when they start it. Church booth PCs are often offline or locked down, so the app
never installs anything silently or during setup.

A release build loads NDI **only** from the location NDI's own runtime installer uses, and only
after the file's code signature is verified as NDI's (`crates/selahcue-ndi-runtime`):

| OS | Runtime file | Installed by | Signature check |
|---|---|---|---|
| Windows | `%ProgramFiles%\NDI\NDI 6 Runtime\v6\Processing.NDI.Lib.x64.dll` (`NDI_RUNTIME_DIR_V6` is a hint only, accepted only inside `Program Files\NDI\`) | `NDI 6 Runtime.exe` from `ndi.link/NDIRedistV6` | `WinVerifyTrust` + signer organisation `Vizrt AG` (verified on the installer; the DLL's own signer is still to be confirmed on a real Windows install) |
| macOS | `/usr/local/lib/libndi.dylib`, root-owned, not group/world-writable | `libNDI_for_Mac.pkg` (`com.newtek.libndi`) from `ndi.link/NDIRedistV6Apple` | `SecStaticCodeCheckValidity`: Developer ID Application, Team ID `W8U66ET244` (NewTek, Inc.), identifier `libndi` |
| Linux | none: NDI publishes no runtime installer | — | NDI stays off in release builds |

The path goes to `grafton_ndi::Runtime::select` with an exact `library_path`, so **no search
path is used**. A missing runtime or a bad signature leaves NDI off with one log line
(`[ndi] NDI output is off: …`), never a fallback to a search.

**The in-app install.** When the runtime is missing, NDI OUTPUT shows "NDI Runtime not installed"
and an **Install NDI Runtime** button. The button downloads NDI's installer (HTTPS to `ndi.link`
and `downloads.ndi.tv` only, capped at 64 MiB, streamed through a fixed buffer), verifies NDI's
signature the same way (`pkgutil --check-signature` for the macOS package, which must also be
notarized; whole-chain revocation for the Windows installer, since the machine is online then),
and opens it
**visibly**, so the user sees NDI's licence and the OS administrator prompt. The output host
retries NDI every few seconds and grafton-ndi lets a failed selection be retried, so NDI comes on
when the installer finishes, with no restart. For an offline machine the page shows
`https://ndi.video/tools/` as selectable text and a link.

Facts behind the table were checked on 2026-11-30: the redirect targets and sizes by HTTP `HEAD`,
the signatures by `codesign -dv`, `pkgutil --check-signature` and the Authenticode certificate of
the downloaded installers (which were not run, and were deleted afterwards).

## Dev runs: this tree

Debug builds (and only debug builds, `cfg!(debug_assertions)` in `video_sink.rs`) fall back to
grafton-ndi's search when no verified official runtime is installed: the executable's directory,
then `NDI_RUNTIME_DIR_V6`, then `PATH`+System32 (Windows), `@rpath`/`DYLD_LIBRARY_PATH` (macOS) or
the native loader path (Linux, which needs the `libndi.so.6` name; `fetch_ndi_sdk.sh` links it).
The dev targets set `NDI_RUNTIME_DIR_V6` to this tree, so `make run`/`make output` work from a
vendored SDK. A release-profile run (`RELEASE=1`) behaves like the shipped app: it uses only the
verified official runtime, and a vendored copy re-signed by another team is refused.

### Layout (what the dev targets expect)

```
implementation/desktop/vendor/ndi/
  macos/    lib/libndi.dylib
  linux/    lib/x86_64-linux-gnu/libndi.so.6  (a link to libndi.so, made by fetch_ndi_sdk.sh)
  windows/  lib/x64/Processing.NDI.Lib.x64.dll
```

The SDK binaries are **not committed** (see `.gitignore` here). Populate them from the official
SDK with:

```
scripts/fetch_ndi_sdk.sh            # copies from an installed NDI SDK, or a path you pass
scripts/fetch_ndi_sdk.sh /path/to/NDI\ SDK\ for\ macOS
make ndi-preflight                  # verifies the runtime for your OS is here
make output-ndi                     # output window with NDI transmission
```

## What each installer build checks

Each check reads the built artefact, not just the configuration, and has a self-test with
positive and negative controls:

- **Windows:** `scripts/check_windows_bundle.py` fails if the NSIS installer contains any NDI
  runtime file (`Processing.NDI*.dll`, `libndi*`, NDI's own installer), and also fails unless it
  can see `selahcue-output.exe`, so an unreadable installer never passes as "no NDI". The
  installer workflow downloads nothing from NDI.
- **macOS:** `check_app_bundle` in `scripts/build_macos_installer.py` fails if any `libndi*` or
  `Processing.NDI*` file is anywhere in the `.app`, and requires the universal sidecar.
- **Linux:** `scripts/build_linux_installer.py` refuses a package with `libndi*`, and
  `scripts/ubuntu_packaging_preflight.py` refuses `--ndi enabled` and any bundled NDI resource.
