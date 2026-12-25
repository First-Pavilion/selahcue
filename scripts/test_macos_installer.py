#!/usr/bin/env python3
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import build_macos_installer as build
from crash_report_dsn import DsnError
from test_crash_report_dsn import SAMPLE as DSN


class MacOSPackagingTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name).resolve()
        self.desktop = self.scratch / "desktop"
        self.target_dir = self.scratch / "target"

    def test_build_environments_exclude_developer_values_and_pin_portable_operator(self):
        incoming = {
            "HOME": "/example/home", "PATH": "/untrusted/bin", "NDI_SDK_DIR": "/developer/ndi",
            "DEEPGRAM_API_KEY": "sample", "OPENAI_API_KEY": "sample",
            "SELAHCUE_PILOT_CONFIG_PATH": "/private/input",
            "SELAHCUE_SENTRY_DSN": "added back for the operator only",
            "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS": "true", "TAURI_CONFIG": "{}",
            "APPLE_SIGNING_IDENTITY": "Developer ID", "APPLE_API_KEY_PATH": "/private/key",
            "RUSTFLAGS": "-C target-cpu=native", "GGML_NATIVE": "ON", "DYLD_LIBRARY_PATH": "/developer",
        }
        with patch("build_macos_installer.Path.home", return_value=Path("/release/home")):
            sidecar = build.build_environment()
            operator = build.build_environment(operator_target_dir=self.target_dir)
            with patch.dict("os.environ", incoming, clear=True):
                self.assertEqual(build.build_environment(), sidecar)
                self.assertEqual(
                    build.build_environment(operator_target_dir=self.target_dir), operator
                )
        self.assertNotIn("NDI_SDK_DIR", sidecar)
        self.assertNotIn("NDI_SDK_DIR", operator)
        self.assertEqual(sidecar["CARGO_BUILD_JOBS"], "1")
        self.assertEqual(sidecar["MACOSX_DEPLOYMENT_TARGET"], "13.0")
        self.assertNotIn("GGML_NATIVE", sidecar)
        for name in ("NATIVE", "SSE42", "AVX", "AVX2", "BMI2", "FMA", "F16C"):
            self.assertEqual(operator[f"GGML_{name}"], "OFF")

    def receipt(self, binary: Path, *, debug=False):
        return json.dumps({
            "reason": "compiler-artifact", "target": {"name": "selahcue-output", "kind": ["bin"]},
            "profile": {"debug_assertions": debug}, "fresh": False, "executable": str(binary),
        })

    def test_cargo_artifact_requires_a_current_release_receipt_and_target_path(self):
        target = "aarch64-apple-darwin"
        path = self.target_dir / target / "release/selahcue-output"
        path.parent.mkdir(parents=True)
        path.write_bytes(b"fixture")
        for receipt in ("", self.receipt(path, debug=True), self.receipt(path) + "\n" + self.receipt(path),
                        self.receipt(self.scratch / "old-target/selahcue-output")):
            with self.subTest(receipt=receipt), self.assertRaises(build.PackagingError):
                build.sidecar_artifact(receipt, self.target_dir, target)
        with patch("build_macos_installer.architectures", return_value={"x86_64"}):
            with self.assertRaisesRegex(build.PackagingError, "arm64"):
                build.sidecar_artifact(self.receipt(path), self.target_dir, target)
        with patch("build_macos_installer.architectures", return_value={"arm64"}):
            self.assertEqual(build.sidecar_artifact(self.receipt(path), self.target_dir, target), path)

    def test_cargo_reports_a_stale_sidecar_even_at_the_correct_path(self):
        target = "aarch64-apple-darwin"
        path = self.target_dir / target / "release/selahcue-output"
        path.parent.mkdir(parents=True)
        path.write_bytes(b"old build")
        receipt = json.loads(self.receipt(path))
        receipt["fresh"] = True
        with patch("build_macos_installer.architectures", return_value={"arm64"}):
            with self.assertRaisesRegex(build.PackagingError, "current"):
                build.sidecar_artifact(json.dumps(receipt), self.target_dir, target)

    def whisper_output(self, target, arch, *, tuning_flag="", native="OFF"):
        out = self.target_dir / target / "release/build/whisper-rs-sys-fixture/out/build"
        cpu = out / "ggml/src/CMakeFiles/ggml-cpu.dir"
        cpu.mkdir(parents=True)
        entries = [f"CMAKE_OSX_ARCHITECTURES:STRING={arch}"]
        entries.extend(
            f"GGML_{name}:BOOL={native if name == 'NATIVE' else 'OFF'}"
            for name in ("NATIVE", "SSE42", "AVX", "AVX2", "BMI2", "FMA", "F16C")
        )
        (out / "CMakeCache.txt").write_text("\n".join(entries))
        (cpu / "flags.make").write_text(
            f"C_FLAGS = -O3 -arch {arch} {tuning_flag}\n"
            f"CXX_FLAGS = -O3 -arch {arch} {tuning_flag}\n"
        )
        return cpu

    def test_portability_check_reads_actual_cpu_flags_for_both_slices(self):
        self.whisper_output("aarch64-apple-darwin", "arm64")
        intel = self.whisper_output("x86_64-apple-darwin", "x86_64", tuning_flag="-march=native")
        with self.assertRaisesRegex(build.PackagingError, "x86_64.*-march=native"):
            build.check_whisper_flags(self.target_dir)
        shutil.rmtree(intel.parents[2])
        self.whisper_output("x86_64-apple-darwin", "x86_64")
        self.assertEqual(set(build.check_whisper_flags(self.target_dir)), {"arm64", "x86_64"})

    def test_native_whisper_cache_and_missing_slice_both_fail(self):
        arm = self.whisper_output("aarch64-apple-darwin", "arm64", native="ON")
        with self.assertRaisesRegex(build.PackagingError, "GGML_NATIVE"):
            build.check_whisper_flags(self.target_dir)
        shutil.rmtree(arm.parents[2])
        self.whisper_output("aarch64-apple-darwin", "arm64")
        with self.assertRaisesRegex(build.PackagingError, "x86_64"):
            build.check_whisper_flags(self.target_dir)

    def test_compiler_architecture_prefix_cannot_satisfy_the_slice_check(self):
        self.whisper_output("aarch64-apple-darwin", "arm64")
        intel = self.whisper_output("x86_64-apple-darwin", "x86_64")
        flags = intel / "flags.make"
        flags.write_text(flags.read_text().replace("-arch x86_64", "-arch x86_64h"))
        with self.assertRaisesRegex(build.PackagingError, "x86_64 target"):
            build.check_whisper_flags(self.target_dir)

    def test_interrupted_copy_cleans_temporary_file_and_allows_retry(self):
        source = self.scratch / "source.dmg"
        source.write_bytes(b"complete disk image")
        destination = self.scratch / "candidate.dmg"

        def interrupted_copy(_source, temporary):
            Path(temporary).write_bytes(b"partial")
            self.assertFalse(destination.exists())
            raise KeyboardInterrupt

        with patch("build_macos_installer.shutil.copy2", side_effect=interrupted_copy):
            with self.assertRaises(KeyboardInterrupt):
                build.publish_dmg(source, destination)
        self.assertEqual(list(self.scratch.iterdir()), [source])

        build.publish_dmg(source, destination)
        self.assertEqual(destination.read_bytes(), source.read_bytes())
        self.assertEqual(set(self.scratch.iterdir()), {source, destination})

    def test_corrupted_copy_does_not_publish_even_with_matching_size(self):
        source = self.scratch / "source.dmg"
        source.write_bytes(b"correct")
        destination = self.scratch / "candidate.dmg"

        def corrupt_copy(_source, temporary):
            Path(temporary).write_bytes(b"corrupt")

        with patch("build_macos_installer.shutil.copy2", side_effect=corrupt_copy):
            with self.assertRaisesRegex(build.PackagingError, "does not match"):
                build.publish_dmg(source, destination)
        self.assertEqual(list(self.scratch.iterdir()), [source])

    def test_competing_publish_preserves_winner_and_cleans_temporary_file(self):
        source = self.scratch / "source.dmg"
        source.write_bytes(b"our disk image")
        destination = self.scratch / "candidate.dmg"
        copy = shutil.copy2

        def competing_copy(actual_source, temporary):
            copy(actual_source, temporary)
            destination.write_bytes(b"other disk image")

        with patch("build_macos_installer.shutil.copy2", side_effect=competing_copy):
            with self.assertRaisesRegex(build.PackagingError, "already exists"):
                build.publish_dmg(source, destination)
        self.assertEqual(destination.read_bytes(), b"other disk image")
        self.assertEqual(set(self.scratch.iterdir()), {source, destination})

    def app_bundle(self, *, sidecar=True, extra=()):
        app = self.scratch / "SelahCue Operator.app"
        (app / "Contents/Frameworks").mkdir(parents=True)
        (app / "Contents/MacOS").mkdir()
        (app / "Contents/Resources").mkdir()
        if sidecar:
            (app / "Contents/MacOS/selahcue-output").write_bytes(b"sidecar")
        for relative in extra:
            path = app / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"ndi runtime")
        return app

    def test_app_bundle_without_ndi_and_with_a_universal_sidecar_passes(self):
        app = self.app_bundle(extra=("Contents/Resources/licenses/ndi-attribution.txt",
                                     "Contents/Frameworks/libbinding.dylib"))
        with patch("build_macos_installer.architectures", return_value={"arm64", "x86_64"}):
            build.check_app_bundle(app)

    def test_app_bundle_failures_each_bite(self):
        cases = [
            ({"extra": ("Contents/Frameworks/libndi.dylib",)}, {"arm64", "x86_64"}, "ships an NDI runtime"),
            ({"extra": ("Contents/Resources/libndi_advanced.dylib",)}, {"arm64", "x86_64"}, "ships an NDI runtime"),
            ({"extra": ("Contents/MacOS/LIBNDI.DYLIB",)}, {"arm64", "x86_64"}, "ships an NDI runtime"),
            ({"extra": ("Contents/Resources/Processing.NDI.Lib.x64.dll",)}, {"arm64", "x86_64"}, "ships an NDI runtime"),
            ({"sidecar": False}, {"arm64", "x86_64"}, "selahcue-output sidecar"),
            ({}, {"arm64"}, "universal"),
        ]
        for index, (bundle, slices, message) in enumerate(cases):
            with self.subTest(message=message, bundle=bundle):
                sub = self.scratch / f"case-{index}"
                sub.mkdir()
                with patch.object(self, "scratch", sub):
                    app = self.app_bundle(**bundle)
                with patch("build_macos_installer.architectures", return_value=slices):
                    with self.assertRaisesRegex(build.PackagingError, message):
                        build.check_app_bundle(app)

    def test_a_symlinked_ndi_runtime_is_refused_too(self):
        app = self.app_bundle()
        (app / "Contents/Frameworks/libndi.dylib").symlink_to("/usr/local/lib/libndi.dylib")
        with patch("build_macos_installer.architectures", return_value={"arm64", "x86_64"}):
            with self.assertRaisesRegex(build.PackagingError, "ships an NDI runtime"):
                build.check_app_bundle(app)

    def test_the_tauri_config_bundles_no_ndi_framework(self):
        root = Path(__file__).resolve().parents[1]
        operator = root / "implementation/desktop/crates/selahcue-operator"
        mac = json.loads((operator / "tauri.macos.conf.json").read_text())
        frameworks = mac.get("bundle", {}).get("macOS", {}).get("frameworks", [])
        self.assertFalse([f for f in frameworks if "ndi" in f.lower()], frameworks)
        base = json.loads((operator / "tauri.conf.json").read_text())
        resources = base.get("bundle", {}).get("resources", {})
        names = list(resources) + list(resources.values()) if isinstance(resources, dict) else list(resources)
        self.assertFalse([n for n in names if build.NDI_RUNTIME_NAMES.match(Path(n).name)], names)

    def test_build_installer_checks_the_app_that_tauri_bundled_and_publishes_the_dmg(self):
        """Tauri deletes the .app when only the dmg bundle was requested (tauri-bundler bundle.rs)."""
        checked, candidate, output = self.build_with_fakes(operator=b"code " + DSN.encode())
        checked.assert_called_once()
        self.assertEqual(candidate, output / build.DMG_NAME)
        self.assertEqual(candidate.read_bytes(), b"disk image")

    def test_build_installer_refuses_an_operator_without_the_crash_report_address(self):
        with self.assertRaisesRegex(DsnError, "without the crash-report address"):
            self.build_with_fakes(operator=b"code")

    def test_build_installer_needs_the_crash_report_address_before_it_builds(self):
        with self.assertRaisesRegex(DsnError, "is not set"):
            self.build_with_fakes(operator=b"code", environ={})
        self.assertFalse((self.scratch / "output").exists())

    def build_with_fakes(self, *, operator, environ=None):
        root, output = self.scratch / "root", self.scratch / "output"
        (root / "implementation/desktop/crates/selahcue-operator").mkdir(parents=True)
        self.target_dir = output / "scratch/target"

        def slices(binary):
            for target, arch in build.ARCHITECTURES.items():
                if target in binary.parts:
                    return {arch}
            return {"arm64", "x86_64"}

        def fake_run(command, _directory, env, receipt):
            stdout = receipt.with_suffix(".stdout")
            # Only the operator build gets the address, never the output window's.
            self.assertEqual(env.get("SELAHCUE_SENTRY_DSN"), None if command[0] == "cargo" else DSN)
            if command[0] == "cargo":
                binary = self.target_dir / command[command.index("--target") + 1] / "release/selahcue-output"
                binary.parent.mkdir(parents=True)
                binary.write_bytes(b"sidecar")
                stdout.write_text(self.receipt(binary))
            elif command[2] == "build":
                for target, arch in build.ARCHITECTURES.items():
                    self.whisper_output(target, arch)
                    (self.target_dir / target / "release/selahcue-operator").write_bytes(operator)
            else:
                requested = command[command.index("--bundles") + 1].split(",")
                bundle = self.target_dir / "universal-apple-darwin/release/bundle"
                (bundle / "macos").mkdir(parents=True)
                (bundle / "dmg").mkdir()
                if "dmg" in requested:
                    (bundle / "dmg" / build.DMG_NAME).write_bytes(b"disk image")
                if "app" in requested:
                    with patch.object(self, "scratch", bundle / "macos"):
                        self.app_bundle()
            return stdout

        def fake_lipo(command, check):
            Path(command[command.index("-output") + 1]).write_bytes(b"universal sidecar")

        environ = {"SELAHCUE_SENTRY_DSN": DSN} if environ is None else environ
        with patch("build_macos_installer.platform.system", return_value="Darwin"), \
                patch.dict("os.environ", environ, clear=True), \
                patch("build_macos_installer.subprocess.check_output", return_value=build.TAURI_VERSION), \
                patch("build_macos_installer.subprocess.run", side_effect=fake_lipo), \
                patch("build_macos_installer.architectures", side_effect=slices), \
                patch("build_macos_installer.run", side_effect=fake_run), \
                patch("build_macos_installer.check_app_bundle", wraps=build.check_app_bundle) as checked:
            candidate = build.build_installer(root, output, Path("/pinned/cargo-tauri"))

        return checked, candidate, output

    def test_old_dmg_cannot_be_mistaken_for_the_current_build(self):
        package = self.scratch / "old.dmg"
        package.write_bytes(b"old package")
        with self.assertRaisesRegex(build.PackagingError, "already exists"):
            build.require_new_file(package)
        build.require_new_file(self.scratch / "new.dmg")


if __name__ == "__main__":
    unittest.main()
