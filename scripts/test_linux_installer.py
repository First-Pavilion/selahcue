#!/usr/bin/env python3
import contextlib
import io
import json
from pathlib import Path
import stat
import subprocess
import sys
import struct
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import build_linux_installer as build
from build_linux_installer import (effective_config, build_environment, build_commands,
                                   stage_sidecar, select_deb, validate_config, PackagingError,
                                   require_fresh_bundle_directory, scan_package, check_elf_closure)
from crash_report_dsn import DsnError
from installer_secret_scan import ScanError
from test_crash_report_dsn import SAMPLE as DSN, CrashReportDsnTests, WindowsWorkflowTests
from test_whisper_cpu_policy import PolicyTests
from smoke_linux_install import request, main as smoke_main


class PackagingTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.op = self.root / "implementation/desktop/crates/selahcue-operator"
        self.op.mkdir(parents=True)
        self.base = {"bundle": {"targets": ["nsis"], "resources": {"binaries/NDI.dll": "NDI.dll"},
                                "externalBin": ["binaries/selahcue-output"]}, "build": {"frontendDist": "dist"}}
        (self.op / "tauri.conf.json").write_text(json.dumps(self.base))
        (self.op / "tauri.linux.conf.json").write_text(json.dumps({"bundle": {"targets": ["deb"], "resources": []}}))

    def test_linux_array_replaces_windows_resource_map_and_preserves_base(self):
        got = effective_config(self.root)
        self.assertEqual(got["bundle"]["resources"], [])
        self.assertEqual(got["bundle"]["targets"], ["deb"])
        self.assertEqual(json.loads((self.op / "tauri.conf.json").read_text()), self.base)
        validate_config(got)

    def test_inspection_cli_validates_effective_config_without_building(self):
        script = Path(__file__).with_name("build_linux_installer.py")
        result = subprocess.run([sys.executable, str(script), "--root", str(self.root), "--inspect-config"],
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        value = json.loads(result.stdout)
        self.assertEqual(value["bundle"]["targets"], ["deb"])
        self.assertFalse(value["public_download_ready"])

    def run_installed_smoke(self, connected):
        app = self.root / "installed/selahcue-operator"
        app.parent.mkdir()
        app.write_bytes(b"fixture")
        (app.parent / "selahcue-output").write_bytes(b"fixture")
        def response(_base, path, body=None, method=None):
            if path == "/status":
                return {"ready": True}
            if path == "/session":
                return {"sessionId": "fixture-session"}
            if path.endswith("/execute/async"):
                return connected
            return None
        with patch("sys.argv", ["smoke", "--application", str(app)]), \
             patch.dict("os.environ", {}, clear=True), \
             patch("smoke_linux_install.subprocess.Popen") as spawn, \
             patch("smoke_linux_install.os.killpg") as kill, \
             patch("smoke_linux_install.time.sleep"), \
             patch("smoke_linux_install.request", side_effect=response) as transport, \
             contextlib.redirect_stdout(io.StringIO()):
            spawn.return_value.pid = 2_000_000_000
            spawn.return_value.poll.return_value = None
            if connected is True:
                self.assertEqual(smoke_main(), 0)
            else:
                with self.assertRaisesRegex(RuntimeError, "real audience backend"):
                    smoke_main()
            self.assertTrue(kill.called)
            self.assertTrue(any(call.kwargs.get("method") == "DELETE" for call in transport.call_args_list))

    def test_demo_false_reply_cannot_pass_even_when_webdriver_session_exists(self):
        self.run_installed_smoke(False)

    def test_actual_true_reply_finishes_and_closes_the_session(self):
        self.run_installed_smoke(True)

    def test_webdriver_error_is_not_accepted_or_echoed(self):
        reply = io.BytesIO(b'{"value":{"error":"failed","message":"sensitive response body"}}')
        with patch("urllib.request.urlopen", return_value=reply):
            with self.assertRaisesRegex(RuntimeError, "^Installed-app WebDriver command failed$"):
                request("http://127.0.0.1:4444", "/session")

    def test_empty_resource_object_is_not_a_valid_override(self):
        (self.op / "tauri.linux.conf.json").write_text('{"bundle":{"targets":["deb"],"resources":{}}}')
        with self.assertRaises(PackagingError):
            validate_config(effective_config(self.root))

    def test_commands_preserve_release_defaults_and_forbid_ndi_or_dev_features(self):
        sidecar, operator = build_commands(self.root)
        self.assertIn("--release", sidecar)
        self.assertIn("--locked", sidecar)
        self.assertNotIn("--no-default-features", sidecar + operator)
        self.assertNotIn("ndi", sidecar + operator)
        self.assertIn("stt", operator)
        self.assertNotIn("dev-keys", sidecar + operator)
        self.assertNotIn("--debug", operator)

    def test_developer_overrides_are_removed_without_printing_values(self):
        incoming = {"PATH": "/bin", "OPENAI_API_KEY": "private", "DEEPGRAM_API_KEY": "private",
                    "RUSTFLAGS": "debug-assertions=yes", "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS": "true",
                    "CARGO_TARGET_DIR": "/stale", "TAURI_CONFIG": "override", "LD_LIBRARY_PATH": "/dev",
                    "NDI_SDK_DIR": "/sdk", "SELAHCUE_CLOUD_URL": "https://example.test",
                    "SELAHCUE_SENTRY_DSN": "added back for the operator only"}
        self.assertEqual(build_environment(incoming), {"PATH": "/bin"})

    def build_with_fakes(self, *, operator, environ):
        """Run main() with every external command faked. Only the operator build may see the address."""
        root, triple = self.root.resolve(), build.TARGET
        elf = bytearray(1_000_000)
        elf[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<H", elf, 18, 62)
        read_text = Path.read_text

        def fake_read_text(path, *args, **kwargs):
            return 'ID=ubuntu\nVERSION_ID="24.04"\n' if str(path) == "/etc/os-release" else read_text(path, *args, **kwargs)

        def fake_run(command, _root, env, stdout=None, **_kwargs):
            tauri = command[:2] == ["cargo", "tauri"]
            self.assertEqual(env.get("SELAHCUE_SENTRY_DSN"), DSN if tauri else None)
            if tauri:
                bundle = root / ".target/portable-linux" / triple / "release/bundle/deb"
                bundle.mkdir(parents=True)
                (bundle / "app.deb").write_bytes(b"package")
            elif command[0] == "cargo":
                output = root / "implementation/desktop/target/selahcue-output"
                output.parent.mkdir(parents=True)
                output.write_bytes(elf)
                stdout.write(json.dumps({"reason": "compiler-artifact", "target": {"name": "selahcue-output"},
                                         "executable": str(output), "profile": {"debug_assertions": False}}) + "\n")
            elif command[1] == "--extract":
                binaries = Path(command[3]) / "usr/bin"
                binaries.mkdir(parents=True)
                (binaries / "selahcue-operator").write_bytes(operator)
                (binaries / "selahcue-output").write_bytes(elf)
            return SimpleNamespace(stdout="Package: app\nVersion: 0.1.0\nArchitecture: amd64\n")

        with patch("sys.argv", ["build", "--root", str(root)]), patch.dict("os.environ", environ, clear=True), \
             patch.object(build.platform, "system", return_value="Linux"), \
             patch.object(build.platform, "machine", return_value="x86_64"), \
             patch.object(Path, "read_text", fake_read_text), patch.object(build, "run", side_effect=fake_run) as run, \
             patch.object(build, "verify", return_value={}), patch.object(build, "check_elf_closure", return_value={}), \
             patch.object(build, "scan_package"), contextlib.redirect_stdout(io.StringIO()):
            try:
                self.assertEqual(build.main(), 0)
            finally:
                self.commands = run.call_count

    def test_build_embeds_the_crash_report_address_in_the_operator_only(self):
        self.build_with_fakes(operator=b"code " + DSN.encode(), environ={"SELAHCUE_SENTRY_DSN": DSN})
        self.assertTrue((self.root / "dist/linux/app.deb").is_file())

    def test_build_refuses_an_operator_without_the_crash_report_address(self):
        with self.assertRaisesRegex(DsnError, "without the crash-report address"):
            self.build_with_fakes(operator=b"code", environ={"SELAHCUE_SENTRY_DSN": DSN})
        self.assertFalse((self.root / "dist/linux/app.deb").exists())

    def test_build_needs_a_valid_crash_report_address_before_it_builds(self):
        for environ in ({}, {"SELAHCUE_SENTRY_DSN": "https://example.test"}):
            with self.subTest(environ=environ), self.assertRaises(DsnError):
                self.build_with_fakes(operator=b"code", environ=environ)
            self.assertEqual(self.commands, 0)

    def test_sidecar_staging_rejects_empty_debug_and_wrong_architecture(self):
        src = self.root / "output"
        for payload in (b"", b"MZ" + bytes(80), b"\x7fELF"):
            src.write_bytes(payload)
            with self.assertRaises(PackagingError):
                stage_sidecar(src, self.op / "binaries/sidecar", debug_assertions=False)
        data = bytearray(1_000_000)
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<H", data, 18, 62)
        src.write_bytes(data)
        with self.assertRaises(PackagingError):
            stage_sidecar(src, self.op / "binaries/sidecar", debug_assertions=True)
        dst = self.op / "binaries/sidecar"
        stage_sidecar(src, dst, debug_assertions=False)
        self.assertEqual(dst.read_bytes(), data)
        self.assertTrue(dst.stat().st_mode & stat.S_IXUSR)

    def test_wrong_elf_cpu_is_rejected_even_at_real_artifact_size(self):
        data = bytearray(1_000_000)
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<H", data, 18, 183)
        source = self.root / "wrong-arch"
        source.write_bytes(data)
        with self.assertRaises(PackagingError):
            stage_sidecar(source, self.root / "destination", debug_assertions=False)

    def test_old_bundle_is_rejected_before_tauri_can_reuse_it(self):
        bundle = self.root / "old-bundle"
        require_fresh_bundle_directory(bundle)
        bundle.mkdir()
        require_fresh_bundle_directory(bundle)
        (bundle / "stale.deb").write_bytes(b"stale")
        with self.assertRaises(PackagingError):
            require_fresh_bundle_directory(bundle)

    def test_scanner_reads_both_uncompressed_binaries_and_deb(self):
        unpacked = self.root / "unpacked"
        binary_dir = unpacked / "usr/bin"
        binary_dir.mkdir(parents=True)
        for name in ("selahcue-operator", "selahcue-output"):
            (binary_dir / name).write_bytes(bytes(1_000_000))
        package = self.root / "fixture.deb"
        package.write_bytes(bytes(1_000_000))
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            scan_package(unpacked, package, "selahcue-operator")
            (binary_dir / "selahcue-operator").write_bytes(b"OPENAI_API_KEY" + bytes(1_000_000))
            with self.assertRaises(ScanError):
                scan_package(unpacked, package, "selahcue-operator")
            (binary_dir / "selahcue-operator").write_bytes(bytes(1_000_000))
            (binary_dir / "selahcue-output").unlink()
            with self.assertRaises(ScanError):
                scan_package(unpacked, package, "selahcue-operator")

    def test_unresolved_ndi_and_development_rpaths_fail_closure(self):
        binary = self.root / "native"
        data = bytearray(1_000_000)
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<H", data, 18, 62)
        binary.write_bytes(data)
        binary.chmod(0o755)
        cases = [("", "library.so => not found"), ("NEEDED libndi.so", ""),
                 (f"RUNPATH [{self.root}/target/release]", "")]
        for dynamic, linked in cases:
            with self.subTest(dynamic=dynamic, linked=linked):
                with patch("build_linux_installer.run", side_effect=[SimpleNamespace(stdout=dynamic), SimpleNamespace(stdout=linked)]):
                    with self.assertRaises(PackagingError):
                        check_elf_closure(binary, self.root, {})

    def test_deb_selection_requires_one_unambiguous_package(self):
        directory = self.root / "deb"
        directory.mkdir()
        with self.assertRaises(PackagingError):
            select_deb(directory)
        (directory / "a.deb").write_bytes(b"fixture")
        self.assertEqual(select_deb(directory).name, "a.deb")
        (directory / "b.deb").write_bytes(b"fixture")
        with self.assertRaises(PackagingError):
            select_deb(directory)


if __name__ == "__main__":
    unittest.main()
