#!/usr/bin/env python3
"""Check that the Windows NSIS installer ships NO NDI runtime (17tnw2bmc7j).

SelahCue no longer bundles NDI. The packaged output host loads NDI only from NDI's official
runtime install under Program Files, after WinVerifyTrust accepts its signature
(selahcue-ndi-runtime; selahcue-desktop video_sink.rs `load_plan`). A DLL that slipped back into
the bundle would not be loaded, but it would be a redistribution of NDI's runtime the owner has
decided against, so the build fails. This check reads the built installer, not the configuration
that is supposed to produce it:

* the installer lists exactly one `selahcue-output.exe`, proving the listing really read the
  payload (an unreadable or empty listing can never pass as "no NDI");
* no file in it is an NDI runtime: `Processing.NDI*.dll` (any edition or architecture),
  `libndi*` (macOS/Linux names), or NDI's own redistributable installer.

7-Zip reads NSIS installers. It is preinstalled on the GitHub Windows runner.

Usage:
    check_windows_bundle.py --installer <setup.exe> [--sevenzip 7z.exe]
    check_windows_bundle.py --self-test [--require-7zip] [--sevenzip 7z.exe]
"""

from __future__ import annotations

import argparse
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

SIDECAR = "selahcue-output.exe"

# File names that are an NDI runtime or NDI's runtime installer, matched on the base name,
# case-insensitively. Broad on purpose: a false positive is a reviewable build failure; a false
# negative is a silent redistribution.
NDI_RUNTIME_NAMES = re.compile(
    r"^(processing\.ndi\..*\.dll|libndi.*|ndi[ _]?\d*[ _]?runtime.*\.exe|ndiredist.*)$",
    re.IGNORECASE,
)


class BundleError(RuntimeError):
    pass


def parse_listing(listing: str) -> list[str]:
    """Return the file paths (not folders) in `7z l -slt` output, with `/` separators."""
    files: list[str] = []
    path: str | None = None
    folder = False
    in_entries = False

    def flush() -> None:
        if path is not None and not folder:
            files.append(path)

    for raw in listing.splitlines():
        line = raw.strip()
        if line.startswith("----------"):
            # Everything before this separator describes the archive itself.
            in_entries = True
            continue
        if not in_entries:
            continue
        if line.startswith("Path = "):
            flush()
            path = line[len("Path = "):].replace("\\", "/")
            folder = False
        elif line.startswith("Folder = "):
            folder = line[len("Folder = "):] == "+"
        elif line.startswith("Attributes = ") and "D" in line[len("Attributes = "):].split("_")[0]:
            folder = True
    flush()
    return files


def ndi_files(files: list[str]) -> list[str]:
    return [f for f in files if NDI_RUNTIME_NAMES.match(PurePosixPath(f).name)]


def check(installer: Path, sevenzip: str, runner=subprocess.run) -> str:
    if not installer.is_file() or installer.stat().st_size == 0:
        raise BundleError(f"installer not found or empty: {installer}")
    listed = runner([sevenzip, "l", "-slt", "--", str(installer)],
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
    if listed.returncode != 0:
        raise BundleError(f"7-Zip could not list the installer (exit {listed.returncode}): {listed.stderr}")
    files = parse_listing(listed.stdout)
    if not files:
        raise BundleError("7-Zip listed no files in the installer; refusing to pass an empty read")
    sidecars = [f for f in files if PurePosixPath(f).name.lower() == SIDECAR]
    if len(sidecars) != 1:
        raise BundleError(f"expected exactly one {SIDECAR} in the installer, found {len(sidecars)}: "
                          "the listing did not read the real payload, so 'no NDI' proves nothing")
    found = ndi_files(files)
    if found:
        raise BundleError(f"the installer ships an NDI runtime, which SelahCue no longer bundles: {found}")
    return f"{len(files)} files read (including {sidecars[0]}); no NDI runtime in the installer"


SAMPLE = """7-Zip 24.08

Listing archive: setup.exe

--
Path = setup.exe
Type = Nsis
Method = LZMA:24 Solid

----------
Path = {first}
Folder = -
Size = 10

Path = {second}
Folder = -
Size = 5

Path = resources
Folder = +
Size = 0
"""


SELF_TEST_SEVENZIP = {"path": "7z", "required": False}


class Controls(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="ndi-bundle-controls-")
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.installer = self.dir / "setup.exe"
        self.installer.write_bytes(b"MZ installer")

    @staticmethod
    def fake(listing, list_code=0):
        def runner(argv, **_kwargs):
            return subprocess.CompletedProcess(argv, list_code, listing, "list error")
        return runner

    def run_check(self, listing, **kw):
        return check(self.installer, "7z", runner=self.fake(listing, **kw))

    def test_an_installer_without_ndi_passes(self):
        listing = SAMPLE.format(first="$INSTDIR\\selahcue-output.exe", second="$INSTDIR\\selahcue-operator.exe")
        self.assertIn("no NDI runtime", self.run_check(listing))

    def test_archive_header_path_is_not_an_entry(self):
        self.assertEqual(parse_listing(SAMPLE.format(first="a.exe", second="b.dll")), ["a.exe", "b.dll"])

    def test_every_ndi_runtime_name_fails_wherever_it_sits(self):
        for name in ("Processing.NDI.Lib.x64.dll", "processing.ndi.lib.advanced.x64.dll",
                     "Processing.NDI.Lib.x86.dll", "PROCESSING.NDI.LIB.FILE.X64.DLL",
                     "libndi.dylib", "libndi.so.6", "libndi_advanced.dylib",
                     "NDI 6 Runtime.exe", "NDI_Runtime.exe", "NDIRedistV6.exe"):
            for where in ("$INSTDIR\\", "$INSTDIR\\resources\\", "nested/deeper/"):
                with self.subTest(name=name, where=where):
                    listing = SAMPLE.format(first="$INSTDIR\\selahcue-output.exe", second=where + name)
                    with self.assertRaisesRegex(BundleError, "ships an NDI runtime"):
                        self.run_check(listing)

    def test_ordinary_names_containing_ndi_letters_pass(self):
        # Negative control on the pattern: it matches NDI runtimes, not every word with "ndi".
        for name in ("windialog.dll", "binding.dll", "licenses/ndi-attribution.txt", "Indigo.png"):
            with self.subTest(name=name):
                listing = SAMPLE.format(first="selahcue-output.exe", second=name)
                self.assertIn("no NDI runtime", self.run_check(listing))

    def test_a_listing_that_did_not_read_the_payload_fails(self):
        with self.assertRaisesRegex(BundleError, "could not list"):
            self.run_check("", list_code=2)
        with self.assertRaisesRegex(BundleError, "listed no files"):
            self.run_check("----------\n")
        with self.assertRaisesRegex(BundleError, "found 0"):
            self.run_check(SAMPLE.format(first="a.exe", second="b.exe"))
        with self.assertRaisesRegex(BundleError, "found 2"):
            self.run_check(SAMPLE.format(first="selahcue-output.exe", second="x/selahcue-output.exe"))
        self.installer.write_bytes(b"")
        with self.assertRaisesRegex(BundleError, "empty"):
            self.run_check(SAMPLE.format(first="selahcue-output.exe", second="b.exe"))

    def test_real_7zip_archive(self):
        # Positive and negative control against real 7-Zip output (a .7z, not NSIS: the
        # listing format is the same `-slt` record layout). Skipped only when 7-Zip is absent
        # and the caller did not pass --require-7zip; the installer workflow passes it.
        sevenzip = shutil.which(SELF_TEST_SEVENZIP["path"])
        if not sevenzip:
            if SELF_TEST_SEVENZIP["required"]:
                self.fail(f"7-Zip is required for the self-test but was not found at {SELF_TEST_SEVENZIP['path']}")
            self.skipTest("7-Zip not installed; real-archive control skipped")
        for with_ndi, expected in ((False, None), (True, "ships an NDI runtime")):
            with self.subTest(with_ndi=with_ndi):
                root = self.dir / f"tree-{with_ndi}"
                app = root / "app"
                app.mkdir(parents=True)
                (app / "selahcue-output.exe").write_bytes(b"exe")
                (app / "selahcue-operator.exe").write_bytes(b"exe")
                if with_ndi:
                    (app / "Processing.NDI.Lib.x64.dll").write_bytes(b"dll")
                archive = self.dir / f"bundle-{with_ndi}.7z"
                subprocess.run([sevenzip, "a", str(archive), "app"], cwd=root, check=True,
                               stdout=subprocess.DEVNULL)
                if expected:
                    with self.assertRaisesRegex(BundleError, expected):
                        check(archive, sevenzip)
                else:
                    self.assertIn("no NDI runtime", check(archive, sevenzip))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--installer", type=Path)
    parser.add_argument("--sevenzip", default="7z")
    parser.add_argument("--require-7zip", action="store_true",
                        help="with --self-test: fail, not skip, the real-archive control without 7-Zip")
    args = parser.parse_args()
    if args.self_test:
        SELF_TEST_SEVENZIP.update(path=args.sevenzip, required=args.require_7zip)
        result = unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Controls))
        return 0 if result.wasSuccessful() else 1
    if not args.installer:
        parser.error("--installer is required")
    try:
        print(check(args.installer, args.sevenzip))
    except (BundleError, OSError) as error:
        print(f"Windows NDI bundle check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
