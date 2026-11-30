# Vendored Windows NDI headers

Since grafton-ndi 3 the build reads no NDI SDK file: the crate carries its own declarations and
loads the runtime at run time. **The Windows installer ships no NDI runtime** (17tnw2bmc7j): the
packaged output host loads only NDI's official runtime from
`%ProgramFiles%\NDI\NDI 6 Runtime\v6\Processing.NDI.Lib.x64.dll`, after `WinVerifyTrust` accepts
its signature from NDI's verified publisher (`Vizrt AG`). The user installs that runtime from the Screens
page (Install NDI Runtime, which opens NDI's own installer visibly) or from
https://ndi.video/tools/. `.github/workflows/windows-installer.yml` therefore downloads nothing
from NDI, and `scripts/check_windows_bundle.py` fails the build if the installer contains any NDI
runtime file. See `../README.md` for the full model.

The headers in `include/` are not used by any build. `scripts/check_ndi.py` still copies them into
its check-only placeholder tree; they can go once that script is simplified.

## A local Windows dev run with NDI

On a Windows machine with the NDI 6 SDK installed (from https://ndi.video/), under Git Bash,
`scripts/fetch_ndi_sdk.sh` populates `windows/{include,lib/x64}`, which `make ndi-preflight` needs
for a debug dev run that finds the runtime through `NDI_RUNTIME_DIR_V6`. A release build ignores
that copy. Installing NDI's runtime instead also works for a dev run.

## Licence

SelahCue redistributes no NDI runtime. The NDI attribution
("NDI® is a registered trademark of Vizrt NDI AB.") stays in the app's About page because NDI
output support is compiled in. The headers are committed for reference only.
