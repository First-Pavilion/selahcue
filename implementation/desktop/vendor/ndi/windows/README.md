# Vendored Windows NDI headers

Since grafton-ndi 3 the build reads no NDI SDK file: the crate carries its own declarations and
loads the runtime at run time. The installer build therefore needs only the runtime DLL, which
`.github/workflows/windows-installer.yml` fetches from the public NDI runtime redistributable
(`ndi.link/NDIRedistV6`), refuses without a valid Authenticode signature from an NDI publisher,
and stages beside `selahcue-output.exe`. `scripts/check_windows_bundle.py` then checks that the
built installer ships that exact DLL beside the output host.

The headers in `include/` are no longer used by any build. `scripts/check_ndi.py` still copies
them into its check-only placeholder tree; they can go once that script is simplified.

## If you ever want the real SDK instead

On a Windows machine with the NDI 6 SDK installed (from https://ndi.video/), under Git Bash,
`scripts/fetch_ndi_sdk.sh` populates `windows/{include,lib/x64}`, which `make ndi-preflight` needs for a
local Windows dev run with NDI. Not required for the CI build.

## Licence

The NDI runtime is redistributed under the NDI SDK License Agreement (internal test build,
owner-approved): the DLL is shipped unrenamed with attribution
"NDI® is a registered trademark of Vizrt NDI AB." The headers are committed for reference only.
