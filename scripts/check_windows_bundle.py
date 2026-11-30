#!/usr/bin/env python3
"""Check that the Windows NSIS installer ships the verified NDI runtime beside the output host.

grafton-ndi 3 loads the NDI runtime at run time, and the packaged output host pins the
runtime it loads to `Processing.NDI.Lib.x64.dll` in its own directory
(selahcue-desktop/src/video_sink.rs, `bundled_runtime`). A build that leaves the DLL out, or
puts it anywhere else, still installs and still launches: NDI output is simply off. So this
check reads the built installer, not the configuration that is supposed to produce it:

* the installer has exactly one `selahcue-output.exe` and one `Processing.NDI.Lib.x64.dll`;
* both are in the same directory;
* the DLL in the installer has the SHA-256 the workflow recorded when it verified the runtime.

7-Zip reads NSIS installers. It is preinstalled on the GitHub Windows runner.

Usage:
    check_windows_bundle.py --installer <setup.exe> --expected-sha256 <hex> [--sevenzip 7z.exe]
    check_windows_bundle.py --installer <setup.exe> --runtime <verified dll> [--sevenzip 7z.exe]
    check_windows_bundle.py --self-test
"""

from __future__ import annotations

import argparse
import hashlib
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

SIDECAR = "selahcue-output.exe"
RUNTIME = "processing.ndi.lib.x64.dll"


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


def locate(files: list[str], name: str) -> str:
    matches = [f for f in files if PurePosixPath(f).name.lower() == name]
    if len(matches) != 1:
        raise BundleError(f"expected exactly one {name} in the installer, found {len(matches)}: {matches}")
    return matches[0]


def expected_digest(runtime: Path | None, expected_sha256: str | None) -> str:
    """The SHA-256 the shipped DLL must have: the recorded value if given, else the file's."""
    if expected_sha256 is not None:
        expected = expected_sha256.strip().lower()
        if not re.fullmatch(r"[0-9a-f]{64}", expected):
            raise BundleError(f"--expected-sha256 is not a SHA-256 hex digest: {expected_sha256!r}")
        return expected
    if runtime is None:
        raise BundleError("give the verified runtime's SHA-256 or the runtime file")
    if not runtime.is_file() or runtime.stat().st_size == 0:
        raise BundleError(f"verified runtime not found or empty: {runtime}")
    return hashlib.sha256(runtime.read_bytes()).hexdigest()


def check(installer: Path, runtime: Path | None, sevenzip: str, runner=subprocess.run,
          expected_sha256: str | None = None) -> str:
    verified = expected_digest(runtime, expected_sha256)
    if not installer.is_file() or installer.stat().st_size == 0:
        raise BundleError(f"installer not found or empty: {installer}")
    listed = runner([sevenzip, "l", "-slt", "--", str(installer)],
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
    if listed.returncode != 0:
        raise BundleError(f"7-Zip could not list the installer (exit {listed.returncode}): {listed.stderr}")
    files = parse_listing(listed.stdout)
    if not files:
        raise BundleError("7-Zip listed no files in the installer; refusing to pass an empty read")
    sidecar = locate(files, SIDECAR)
    dll = locate(files, RUNTIME)
    if PurePosixPath(sidecar).parent != PurePosixPath(dll).parent:
        raise BundleError(f"the NDI runtime is not beside the output host: {dll} vs {sidecar}")
    with tempfile.TemporaryDirectory(prefix="selahcue-ndi-bundle-") as scratch:
        # Extract by name, recursively: the listing above proved exactly one file has it.
        extracted = runner([sevenzip, "e", f"-o{scratch}", "-y", "-r", "--", str(installer),
                            PurePosixPath(dll).name],
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
        if extracted.returncode != 0:
            raise BundleError(f"7-Zip could not extract {dll} (exit {extracted.returncode}): {extracted.stderr}")
        found = [p for p in Path(scratch).iterdir() if p.name.lower() == RUNTIME]
        if len(found) != 1:
            raise BundleError(f"extracting {dll} produced {len(found)} matching files")
        shipped = hashlib.sha256(found[0].read_bytes()).hexdigest()
    if shipped != verified:
        raise BundleError(f"the shipped NDI runtime ({shipped}) is not the verified one ({verified})")
    return f"{dll} sits beside {sidecar}; SHA-256 {shipped} matches the verified runtime"


SAMPLE = """7-Zip 24.08

Listing archive: setup.exe

--
Path = setup.exe
Type = Nsis
Method = LZMA:24 Solid

----------
Path = {sidecar}
Folder = -
Size = 10

Path = {dll}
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
        self.runtime = self.dir / "verified.dll"
        self.runtime.write_bytes(b"verified runtime bytes")

    def fake(self, listing, shipped=b"verified runtime bytes", list_code=0, extract_code=0):
        def runner(argv, **_kwargs):
            if argv[1] == "l":
                return subprocess.CompletedProcess(argv, list_code, listing, "list error")
            out = Path(argv[2][2:])
            if extract_code == 0:
                (out / "Processing.NDI.Lib.x64.dll").write_bytes(shipped)
            return subprocess.CompletedProcess(argv, extract_code, "", "extract error")
        return runner

    def run_check(self, runner):
        return check(self.installer, self.runtime, "7z", runner=runner)

    def test_side_by_side_and_matching_runtime_passes(self):
        listing = SAMPLE.format(sidecar="$INSTDIR\\selahcue-output.exe", dll="$INSTDIR\\Processing.NDI.Lib.x64.dll")
        self.assertIn("matches the verified runtime", self.run_check(self.fake(listing)))

    def test_archive_header_path_is_not_an_entry(self):
        self.assertEqual(parse_listing(SAMPLE.format(sidecar="a.exe", dll="b.dll")), ["a.exe", "b.dll"])

    def test_missing_runtime_fails(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="other.dll")
        with self.assertRaisesRegex(BundleError, "processing.ndi.lib.x64.dll"):
            self.run_check(self.fake(listing))

    def test_runtime_in_another_directory_fails(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="resources/Processing.NDI.Lib.x64.dll")
        with self.assertRaisesRegex(BundleError, "not beside"):
            self.run_check(self.fake(listing))

    def test_duplicate_runtime_fails(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="Processing.NDI.Lib.x64.dll") + (
            "\nPath = Processing.NDI.Lib.x64.dll\nFolder = -\n")
        with self.assertRaisesRegex(BundleError, "found 2"):
            self.run_check(self.fake(listing))

    def test_different_runtime_bytes_fail(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="Processing.NDI.Lib.x64.dll")
        with self.assertRaisesRegex(BundleError, "not the verified one"):
            self.run_check(self.fake(listing, shipped=b"substituted runtime"))

    def test_unreadable_or_empty_installer_fails(self):
        with self.assertRaisesRegex(BundleError, "could not list"):
            self.run_check(self.fake("", list_code=2))
        with self.assertRaisesRegex(BundleError, "listed no files"):
            self.run_check(self.fake("----------\n"))
        self.installer.write_bytes(b"")
        with self.assertRaisesRegex(BundleError, "empty"):
            self.run_check(self.fake(SAMPLE))

    def test_recorded_digest_is_what_counts(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="Processing.NDI.Lib.x64.dll")
        digest = hashlib.sha256(b"verified runtime bytes").hexdigest()
        self.assertIn("matches", check(self.installer, None, "7z", runner=self.fake(listing),
                                       expected_sha256=digest.upper()))
        # The reference file being swapped after verification does not help: the recorded
        # digest still refuses the substituted DLL.
        self.runtime.write_bytes(b"substituted runtime")
        with self.assertRaisesRegex(BundleError, "not the verified one"):
            check(self.installer, self.runtime, "7z", runner=self.fake(listing, shipped=b"substituted runtime"),
                  expected_sha256=digest)
        for bad in ("", "abc", "g" * 64, digest + "0"):
            with self.subTest(bad=bad), self.assertRaisesRegex(BundleError, "not a SHA-256"):
                check(self.installer, None, "7z", runner=self.fake(listing), expected_sha256=bad)
        with self.assertRaisesRegex(BundleError, "give the verified"):
            check(self.installer, None, "7z", runner=self.fake(listing))

    def test_failed_extraction_fails(self):
        listing = SAMPLE.format(sidecar="selahcue-output.exe", dll="Processing.NDI.Lib.x64.dll")
        with self.assertRaisesRegex(BundleError, "could not extract"):
            self.run_check(self.fake(listing, extract_code=2))

    def test_real_7zip_archive(self):
        # Positive and negative control against real 7-Zip output (a .7z, not NSIS: the
        # listing format is the same `-slt` record layout). Skipped only when 7-Zip is absent
        # and the caller did not pass --require-7zip; the installer workflow passes it.
        sevenzip = shutil.which(SELF_TEST_SEVENZIP["path"])
        if not sevenzip:
            if SELF_TEST_SEVENZIP["required"]:
                self.fail(f"7-Zip is required for the self-test but was not found at {SELF_TEST_SEVENZIP['path']}")
            self.skipTest("7-Zip not installed; real-archive control skipped")
        for beside, expected in ((True, None), (False, "not beside")):
            with self.subTest(beside=beside):
                root = self.dir / f"tree-{beside}"
                app = root / "app"
                app.mkdir(parents=True)
                (app / "selahcue-output.exe").write_bytes(b"exe")
                dll_dir = app if beside else root / "elsewhere"
                dll_dir.mkdir(exist_ok=True)
                (dll_dir / "Processing.NDI.Lib.x64.dll").write_bytes(self.runtime.read_bytes())
                archive = self.dir / f"bundle-{beside}.7z"
                subprocess.run([sevenzip, "a", str(archive), "app", "elsewhere"] if not beside
                               else [sevenzip, "a", str(archive), "app"],
                               cwd=root, check=True, stdout=subprocess.DEVNULL)
                if expected:
                    with self.assertRaisesRegex(BundleError, expected):
                        check(archive, self.runtime, sevenzip)
                else:
                    self.assertIn("matches", check(archive, self.runtime, sevenzip))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--installer", type=Path)
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("--expected-sha256", help="SHA-256 recorded when the runtime was verified (preferred)")
    parser.add_argument("--sevenzip", default="7z")
    parser.add_argument("--require-7zip", action="store_true",
                        help="with --self-test: fail, not skip, the real-archive control without 7-Zip")
    args = parser.parse_args()
    if args.self_test:
        SELF_TEST_SEVENZIP.update(path=args.sevenzip, required=args.require_7zip)
        result = unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Controls))
        return 0 if result.wasSuccessful() else 1
    if not args.installer or not (args.runtime or args.expected_sha256):
        parser.error("--installer and one of --expected-sha256 / --runtime are required")
    try:
        print(check(args.installer, args.runtime, args.sevenzip, expected_sha256=args.expected_sha256))
    except (BundleError, OSError) as error:
        print(f"Windows NDI bundle check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
