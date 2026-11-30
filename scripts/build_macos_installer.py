#!/usr/bin/env python3
"""Build a local-STT, universal macOS DMG with portable Whisper CPU kernels."""
from __future__ import annotations

import argparse
import filecmp
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile

ARCHITECTURES = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}
PORTABLE_WHISPER = dict.fromkeys(
    ("GGML_NATIVE", "GGML_SSE42", "GGML_AVX", "GGML_AVX2", "GGML_BMI2", "GGML_FMA", "GGML_F16C"),
    "OFF",
)
FRAMEWORKS_RPATH = "@executable_path/../Frameworks"
RPATH_FLAG = f"-C link-arg=-Wl,-rpath,{FRAMEWORKS_RPATH}"
TAURI_VERSION = "tauri-cli 2.12.4"
DMG_NAME = "SelahCue Operator_0.1.0_universal.dmg"


class PackagingError(RuntimeError):
    pass


def build_environment(*, operator_target_dir: Path | None = None) -> dict[str, str]:
    # Derive the tool paths from the actual account home. Keep invocation-specific
    # state and provider, compiler, loader and signing overrides out of Cargo.
    # No NDI_SDK_DIR: grafton-ndi 3 needs no SDK to build for macOS; it loads the runtime
    # at run time, and the packaged sidecar pins Contents/Frameworks/libndi.dylib.
    home = Path.home()
    env = {
        "HOME": str(home),
        "PATH": f"{home}/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        "TMPDIR": "/private/tmp",
        "CARGO_BUILD_JOBS": "1",
        "MACOSX_DEPLOYMENT_TARGET": "13.0",
        "RUSTFLAGS": RPATH_FLAG,
    }
    if operator_target_dir is not None:
        env.update(PORTABLE_WHISPER, CARGO_TARGET_DIR=str(operator_target_dir), CI="true")
    return env


def architectures(binary: Path) -> set[str]:
    return set(subprocess.check_output(["/usr/bin/lipo", "-archs", str(binary)], text=True).split())


def sidecar_artifact(receipt: str, target_dir: Path, target: str) -> Path:
    artifacts = []
    for line in receipt.splitlines():
        item = json.loads(line)
        if (item["reason"] == "compiler-artifact" and item["target"]["name"] == "selahcue-output"
                and "bin" in item["target"]["kind"] and item.get("executable")):
            artifacts.append(item)
    if len(artifacts) != 1:
        raise PackagingError(f"Expected one release selahcue-output from Cargo for {target}")
    artifact = artifacts[0]
    if artifact.get("fresh") is not False or artifact.get("profile", {}).get("debug_assertions") is not False:
        raise PackagingError(f"Cargo did not compile a current release selahcue-output for {target}")
    binary = Path(artifact["executable"]).resolve()
    if binary != (target_dir / target / "release/selahcue-output").resolve() or not binary.is_file():
        raise PackagingError(f"Cargo emitted selahcue-output outside the expected {target} release path")
    arch = ARCHITECTURES[target]
    if architectures(binary) != {arch}:
        raise PackagingError(f"Cargo emitted selahcue-output without the expected single {arch} slice")
    return binary


def rpaths(load_commands: str) -> list[str]:
    """The LC_RPATH entries in `otool -l` output, in order."""
    found = []
    in_rpath = False
    for line in load_commands.splitlines():
        words = line.split()
        if words[:2] == ["cmd", "LC_RPATH"]:
            in_rpath = True
        elif words[:1] == ["cmd"]:
            in_rpath = False
        elif in_rpath and words[:1] == ["path"] and len(words) >= 2:
            found.append(line.split("path", 1)[1].rsplit("(offset", 1)[0].strip())
            in_rpath = False
    return found


def load_commands(binary: Path, arch: str) -> str:
    return subprocess.check_output(["/usr/bin/otool", "-arch", arch, "-l", str(binary)], text=True)


def same_code(first: Path, second: Path) -> bool:
    """True when two Mach-O files are identical apart from their code signatures.

    Tauri re-signs every framework it bundles (ad hoc here), which rewrites the signature
    block, so a bundled dylib never byte-matches its source. Strip the signature from a copy
    of each and compare what is left: the code, data and load commands.
    """
    with tempfile.TemporaryDirectory(prefix="selahcue-same-code-") as scratch:
        copies = []
        for index, path in enumerate((first, second)):
            copy = Path(scratch) / f"{index}-{path.name}"
            shutil.copyfile(path, copy)
            subprocess.run(["/usr/bin/codesign", "--remove-signature", str(copy)], check=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            copies.append(copy)
        return filecmp.cmp(*copies, shallow=False)


def check_app_bundle(app: Path, vendored_runtime: Path, *, read_load_commands=load_commands,
                     compare=same_code) -> None:
    """The built .app must ship the NDI runtime where the output host pins it.

    The sidecar loads exactly ``<exe dir>/../Frameworks/libndi.dylib`` (selahcue-desktop
    video_sink.rs, ``bundled_runtime``). A bundle without it, or a sidecar whose slices lack
    the Frameworks rpath, still installs and launches, with NDI silently off.
    """
    runtime = app / "Contents/Frameworks/libndi.dylib"
    if not runtime.is_file() or runtime.is_symlink():
        raise PackagingError(f"The app does not ship Contents/Frameworks/libndi.dylib: {app}")
    if not compare(runtime, vendored_runtime):
        raise PackagingError("The bundled libndi.dylib differs from the vendored runtime (signatures aside)")
    if architectures(runtime) != set(ARCHITECTURES.values()):
        raise PackagingError("The bundled libndi.dylib must be universal")
    sidecar = app / "Contents/MacOS/selahcue-output"
    if not sidecar.is_file():
        raise PackagingError(f"The app does not ship the selahcue-output sidecar: {app}")
    slices = architectures(sidecar)
    if slices != set(ARCHITECTURES.values()):
        raise PackagingError(f"The bundled sidecar must be universal, found {sorted(slices)}")
    for arch in sorted(slices):
        if FRAMEWORKS_RPATH not in rpaths(read_load_commands(sidecar, arch)):
            raise PackagingError(f"The {arch} sidecar slice lacks the {FRAMEWORKS_RPATH} rpath")


def check_whisper_flags(target_dir: Path) -> dict[str, str]:
    receipts = {}
    for target, arch in ARCHITECTURES.items():
        release = target_dir / target / "release"
        caches = list(release.glob("build/whisper-rs-sys-*/out/build/CMakeCache.txt"))
        if len(caches) != 1:
            raise PackagingError(f"Expected one Whisper CMake cache for {arch}, found {len(caches)}")
        cache = caches[0]
        entries = dict(re.findall(r"^([^#\s/:=]+):[^=\n]+=(.*)$", cache.read_text(), re.MULTILINE))
        required = {"CMAKE_OSX_ARCHITECTURES": arch, **PORTABLE_WHISPER}
        for key, value in required.items():
            if entries.get(key) != value:
                raise PackagingError(f"{arch} Whisper CMake cache expected {key}={value}")
        cpu_flags = cache.parent / "ggml/src/CMakeFiles/ggml-cpu.dir/flags.make"
        if not cpu_flags.is_file():
            raise PackagingError(f"Whisper CMake compiler flags are missing for {arch}")
        flags = cpu_flags.read_text()
        for language in ("C", "CXX"):
            match = re.search(rf"^{language}_FLAGS\s*=\s*(.*)$", flags, re.MULTILINE)
            arguments = match[1].split() if match else []
            arch_flags = [value for flag, value in zip(arguments, arguments[1:]) if flag == "-arch"]
            if arch_flags != [arch]:
                raise PackagingError(f"Whisper {language} compiler flags do not select exactly the {arch} target")
            for flag in arguments:
                if re.fullmatch(r"-m(arch|cpu|tune)=.*|-m(avx.*|sse4.*|f16c|fma|bmi.*|amx.*)", flag):
                    raise PackagingError(f"{arch} Whisper {language} compiler flags contain {flag}")
        receipts[arch] = "\n".join(f"{key}={entries[key]}" for key in required) + "\n" + flags
    return receipts


def require_new_file(path: Path) -> None:
    if path.exists() or path.is_symlink():
        raise PackagingError(f"Output already exists at {path}")


def publish_dmg(package: Path, candidate: Path) -> None:
    require_new_file(candidate)
    with tempfile.NamedTemporaryFile(dir=candidate.parent, prefix=f".{candidate.name}.", suffix=".partial") as temporary:
        copied = Path(temporary.name)
        shutil.copy2(package, copied)
        if not filecmp.cmp(package, copied, shallow=False):
            raise PackagingError("Copied DMG does not match the completed Tauri image")
        # A same-directory hard link exposes the complete file atomically and
        # fails if another invocation published to the same name first.
        try:
            os.link(copied, candidate)
        except FileExistsError as exc:
            raise PackagingError(f"Output already exists at {candidate}") from exc


def run(command: list[str], directory: Path, env: dict[str, str], receipt: Path) -> Path:
    stdout = receipt.with_suffix(".stdout")
    stderr = receipt.with_suffix(".stderr")
    print(f"Running {command[0]} {command[1] if len(command) > 1 else ''}. Logs: {receipt}.*", flush=True)
    with stdout.open("w") as out, stderr.open("w") as err:
        try:
            subprocess.run(command, cwd=directory, env=env, check=True, stdout=out, stderr=err)
        except subprocess.CalledProcessError as exc:
            raise PackagingError(f"Command exited {exc.returncode}. See {stderr} and {stdout}") from exc
    return stdout


def build_installer(root: Path, output: Path, cli: Path) -> Path:
    if platform.system() != "Darwin":
        raise PackagingError("The universal DMG must be built on macOS")
    desktop = root / "implementation/desktop"
    operator = desktop / "crates/selahcue-operator"
    runtime = desktop / "vendor/ndi/macos/lib/libndi.dylib"
    env = build_environment()
    if subprocess.check_output([str(cli), "tauri", "--version"], env=env, text=True).strip() != TAURI_VERSION:
        raise PackagingError(f"Preflight requires {TAURI_VERSION}")
    if not runtime.is_file():
        raise PackagingError("Stage the macOS NDI runtime at implementation/desktop/vendor/ndi/macos/lib/libndi.dylib")
    if architectures(runtime) != set(ARCHITECTURES.values()):
        raise PackagingError("The NDI dylib must be universal")
    output.mkdir(parents=True, exist_ok=True)
    candidate = output / DMG_NAME
    require_new_file(candidate)
    work = output / "scratch"
    require_new_file(work)
    work.mkdir()
    target_dir = work / "target"
    stage = operator / "binaries"
    stage.mkdir(exist_ok=True)
    thin_binaries = []
    for target in ARCHITECTURES:
        receipt = run(
            ["cargo", "build", "--release", "--locked", "-p", "selahcue-desktop",
             "--bin", "selahcue-output", "--features", "ndi", "--target", target,
             "--target-dir", str(target_dir), "--message-format=json-render-diagnostics"],
            desktop, env, work / f"output-{target}",
        )
        artifact = sidecar_artifact(receipt.read_text(), target_dir, target)
        thin_binaries.append(str(artifact))
        shutil.copy2(artifact, stage / f"selahcue-output-{target}")
    universal = stage / "selahcue-output-universal-apple-darwin"
    lipo_output = work / universal.name
    subprocess.run(["/usr/bin/lipo", "-create", *thin_binaries, "-output", str(lipo_output)], check=True)
    if architectures(lipo_output) != set(ARCHITECTURES.values()):
        raise PackagingError("The staged sidecar must contain both slices")
    shutil.copy2(lipo_output, universal)

    operator_env = build_environment(operator_target_dir=target_dir)
    tauri = [str(cli), "tauri"]
    options = ["--target", "universal-apple-darwin", "--features", "stt", "--ci"]
    run([*tauri, "build", *options, "--no-bundle", "--", "--locked"], operator, operator_env, work / "tauri-build")
    for arch, receipt in check_whisper_flags(target_dir).items():
        (work / f"whisper-{arch}.txt").write_text(receipt)
    run([*tauri, "bundle", *options, "--bundles", "dmg"], operator, operator_env, work / "tauri-bundle")
    apps = list((target_dir / "universal-apple-darwin/release/bundle/macos").glob("*.app"))
    if len(apps) != 1:
        raise PackagingError(f"Expected one .app from Tauri, found {len(apps)}")
    check_app_bundle(apps[0], runtime)
    package = target_dir / "universal-apple-darwin/release/bundle/dmg" / DMG_NAME
    if not package.is_file() or package.stat().st_size == 0:
        raise PackagingError("Tauri did not produce the expected DMG")
    publish_dmg(package, candidate)
    return candidate


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tauri", required=True, type=Path, help="path to the pinned cargo-tauri binary")
    parser.add_argument("--output", required=True, type=Path, help="directory for this DMG and build receipts")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    try:
        print(build_installer(root, args.output.resolve(), args.tauri.resolve()))
    except (PackagingError, OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"Mac packaging failed. {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
