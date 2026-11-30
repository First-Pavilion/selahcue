# Vendored NDI SDK

SelahCue's optional **NDI output** (Screens page → "NDI OUTPUT") broadcasts a composed audience
feed as an NDI source. It is compiled only under `--features ndi` on `selahcue-desktop`, via the
[`grafton-ndi`](https://crates.io/crates/grafton-ndi) crate. Since grafton-ndi 3 nothing is linked
at build time: the crate ships its own NDI 6.4 declarations and **loads the NDI runtime (`libndi`)
with dlopen when the first sender starts**. The build reads no SDK file and needs no
`NDI_SDK_DIR`; only the runtime library matters, and it is what `make ndi-preflight` and the
dev targets' NDI auto-detection check for.

At run time the packaged output host loads its **bundled** runtime by absolute path (beside the
`.exe` on Windows, `Contents/Frameworks/libndi.dylib` on macOS) and does not search. Anywhere else
(a dev build in `target/`) grafton-ndi searches: the executable's directory, then
`NDI_RUNTIME_DIR_V6`, then `PATH`+System32 (Windows), `@rpath`/`DYLD_LIBRARY_PATH` (macOS) or the
native loader path (Linux, which needs the `libndi.so.6` name; `fetch_ndi_sdk.sh` links it). The
dev targets set `NDI_RUNTIME_DIR_V6` to this tree. NDI Tools' own installer may also set that
variable, which a dev run would then prefer. A load failure is logged once as
`[ndi] NDI output unavailable, runtime did not load: …` and NDI stays off.

To keep dev runs **self-contained** (no reliance on a system-installed runtime or another app's
copy) the runtime lives here. The dev targets point grafton-ndi at it with `NDI_RUNTIME_DIR_V6`
(see the root `Makefile` and `make ndi-preflight`).

## Layout (what the dev targets expect)

The file that must exist per OS is the runtime grafton-ndi loads. The headers that
`fetch_ndi_sdk.sh` also copies are kept for reference and are not read by the build:

```
implementation/desktop/vendor/ndi/
  macos/    lib/libndi.dylib
  linux/    lib/x86_64-linux-gnu/libndi.so.6  (a link to libndi.so, made by fetch_ndi_sdk.sh)
  windows/  lib/x64/Processing.NDI.Lib.x64.dll
```

## Populating it

The SDK binaries are **not committed** by default (see `.gitignore` here) — they are large (~30 MB
per platform) and carry the NDI SDK licence. Populate them from the official SDK with:

```
scripts/fetch_ndi_sdk.sh            # copies from an installed NDI SDK, or a path you pass
scripts/fetch_ndi_sdk.sh /path/to/NDI\ SDK\ for\ macOS
```

Then build/run with NDI on:

```
make ndi-preflight                  # verifies the runtime for your OS is here
make output-ndi                     # output window with NDI transmission (or: make launch-ndi)
```

## Two decisions that are NOT mine to make (flagged for the owner)

1. **Commit the binaries, or fetch them?** Committing gives a truly offline, self-contained
   checkout but adds ~30 MB/platform to git (use **Git LFS** if so). Fetch-on-setup keeps the repo
   lean. Default here is fetch (`.gitignore` excludes the payload); switch to LFS-committed if the
   team wants zero-setup builds.
2. **NDI redistribution licence.** Bundling and shipping the NDI runtime is governed by the **NDI
   SDK License Agreement** (attribution "NDI® is a registered trademark of Vizrt NDI AB"; you must
   not rename the library; redistribution terms apply). Product/legal must approve bundling the
   runtime in a released SelahCue build.

## Packaging into a shipped app

The packaged output host loads only the runtime bundled with it, and each installer build checks
the built artefact, not just its configuration:

- **macOS (.app):** `libndi.dylib` in `Contents/Frameworks/` and the sidecar linked with an
  `@executable_path/../Frameworks` rpath (the dylib's install name is `@rpath/libndi.dylib`).
  `scripts/build_macos_installer.py` refuses a bundle whose dylib is missing or differs from this
  tree's, or whose sidecar slices lack that rpath.
- **Windows:** `Processing.NDI.Lib.x64.dll` next to `selahcue-output.exe`. The installer workflow
  downloads it from the public NDI redistributable, refuses it without a valid Authenticode
  signature from an NDI publisher, records its SHA-256 in `ndi-runtime.json`, and
  `scripts/check_windows_bundle.py` checks the built NSIS installer ships that same file beside
  the output host.
- **Linux:** ship `libndi.so.6` and set an `$ORIGIN` rpath (not yet covered by a check).
