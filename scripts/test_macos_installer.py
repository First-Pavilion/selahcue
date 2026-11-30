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

    def app_bundle(self, *, runtime=b"ndi runtime", sidecar=True):
        app = self.scratch / "SelahCue Operator.app"
        frameworks = app / "Contents/Frameworks"
        frameworks.mkdir(parents=True)
        (app / "Contents/MacOS").mkdir()
        if runtime is not None:
            (frameworks / "libndi.dylib").write_bytes(runtime)
        if sidecar:
            (app / "Contents/MacOS/selahcue-output").write_bytes(b"sidecar")
        vendored = self.scratch / "vendored-libndi.dylib"
        vendored.write_bytes(b"ndi runtime")
        return app, vendored

    @staticmethod
    def bytes_equal(first, second):
        return first.read_bytes() == second.read_bytes()

    @staticmethod
    def otool(rpath_by_arch):
        def read(_binary, arch):
            path = rpath_by_arch.get(arch)
            body = (f"Load command 20\n          cmd LC_RPATH\n      cmdsize 48\n"
                    f"         path {path} (offset 12)\n") if path else ""
            return f"Load command 19\n      cmd LC_LOAD_DYLIB\n         name /usr/lib/libSystem.B.dylib (offset 24)\n{body}"
        return read

    def test_app_bundle_with_runtime_and_rpath_on_every_slice_passes(self):
        app, vendored = self.app_bundle()
        good = self.otool({"arm64": build.FRAMEWORKS_RPATH, "x86_64": build.FRAMEWORKS_RPATH})
        with patch("build_macos_installer.architectures", return_value={"arm64", "x86_64"}):
            build.check_app_bundle(app, vendored, read_load_commands=good, compare=self.bytes_equal)

    def test_app_bundle_failures_each_bite(self):
        good = {"arm64": build.FRAMEWORKS_RPATH, "x86_64": build.FRAMEWORKS_RPATH}
        cases = [
            ({"runtime": None}, good, {"arm64", "x86_64"}, "does not ship Contents/Frameworks"),
            ({"runtime": b"other runtime"}, good, {"arm64", "x86_64"}, "differs from the vendored"),
            ({"sidecar": False}, good, {"arm64", "x86_64"}, "selahcue-output sidecar"),
            ({}, good, {"arm64"}, "universal"),
            ({}, {"arm64": build.FRAMEWORKS_RPATH}, {"arm64", "x86_64"}, "x86_64 sidecar slice lacks"),
            ({}, {"arm64": "@loader_path", "x86_64": build.FRAMEWORKS_RPATH}, {"arm64", "x86_64"}, "arm64"),
        ]
        for index, (bundle, rpath_by_arch, slices, message) in enumerate(cases):
            with self.subTest(message=message):
                sub = self.scratch / f"case-{index}"
                sub.mkdir()
                with patch.object(self, "scratch", sub):
                    app, vendored = self.app_bundle(**bundle)
                with patch("build_macos_installer.architectures", return_value=slices):
                    with self.assertRaisesRegex(build.PackagingError, message):
                        build.check_app_bundle(app, vendored, read_load_commands=self.otool(rpath_by_arch),
                                               compare=self.bytes_equal)

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("cc"), "needs macOS otool and cc")
    def test_rpath_parser_reads_real_otool_output(self):
        # Positive and negative control on a real Mach-O: one linked with the Frameworks
        # rpath, one without, read by the real /usr/bin/otool.
        source = self.scratch / "main.c"
        source.write_text("int main(void) { return 0; }\n")
        with_rpath, without = self.scratch / "with", self.scratch / "without"
        subprocess.run(["cc", str(source), "-o", str(with_rpath), f"-Wl,-rpath,{build.FRAMEWORKS_RPATH}"], check=True)
        subprocess.run(["cc", str(source), "-o", str(without)], check=True)
        self.assertIn(build.FRAMEWORKS_RPATH, build.rpaths(build.load_commands(with_rpath, build.architectures(with_rpath).pop())))
        self.assertEqual(build.rpaths(build.load_commands(without, build.architectures(without).pop())), [])

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("cc"), "needs macOS codesign and cc")
    def test_bundled_runtime_compare_ignores_re_signing_but_not_code_changes(self):
        # Tauri re-signs bundled frameworks, so the real comparison must accept a re-signed
        # copy (positive control) and still refuse one whose code changed (negative control).
        source = self.scratch / "lib.c"
        source.write_text("int ndi_probe(void) { return 42; }\n")
        original = self.scratch / "libndi.dylib"
        subprocess.run(["cc", "-dynamiclib", str(source), "-o", str(original)], check=True)
        # Like the vendored runtime: a full codesign signature (NDI's), not the linker's.
        subprocess.run(["/usr/bin/codesign", "--force", "-s", "-", "-i", "libndi", str(original)],
                       check=True, capture_output=True)
        resigned = self.scratch / "resigned.dylib"
        shutil.copyfile(original, resigned)
        subprocess.run(["/usr/bin/codesign", "--force", "-s", "-", "-i", "other.identifier", str(resigned)],
                       check=True, capture_output=True)
        self.assertNotEqual(original.read_bytes(), resigned.read_bytes())
        self.assertTrue(build.same_code(original, resigned))
        source.write_text("int ndi_probe(void) { return 43; }\n")
        changed = self.scratch / "changed.dylib"
        subprocess.run(["cc", "-dynamiclib", str(source), "-o", str(changed)], check=True)
        self.assertFalse(build.same_code(original, changed))

    def test_old_dmg_cannot_be_mistaken_for_the_current_build(self):
        package = self.scratch / "old.dmg"
        package.write_bytes(b"old package")
        with self.assertRaisesRegex(build.PackagingError, "already exists"):
            build.require_new_file(package)
        build.require_new_file(self.scratch / "new.dmg")


if __name__ == "__main__":
    unittest.main()
