#!/usr/bin/env python3
"""Scan current Cargo artifacts for the development entitlement key.

Invoked by scripts/dev_key_not_in_release.sh. See that script for why this is the gate and
the source-text guards are not.
"""
import json
import pathlib
import re
import sys


def artifacts(json_path: str) -> tuple[list[pathlib.Path], list[pathlib.Path]]:
    """The licensing rlibs and operator executable from this invocation.

    Read from cargo's `--message-format=json` rather than globbed out of `target/`. The first
    cut of this scan globbed `target/release/deps/libselahcue_licensing*.rlib` and reported a
    clean tree as POISONED, because a stale rlib from an earlier poisoned probe was still
    sitting there under a different hash. Globbing is wrong in both directions: a stale
    poisoned artefact is a false red, and a stale clean one standing in for a build that never
    ran is a false green.
    """
    libraries: list[pathlib.Path] = []
    executables: list[pathlib.Path] = []
    for line in pathlib.Path(json_path).read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        if msg.get("reason") != "compiler-artifact":
            continue
        # cargo reports the TARGET name, which uses underscores (`selahcue_licensing`), not
        # the hyphenated package name. Matching the package name found nothing and the scan
        # reported "no rlib to scan" -- which failed closed, correctly, but only because that
        # case was made an error rather than a pass.
        name = ((msg.get("target") or {}).get("name") or "").replace("-", "_")
        if name == "selahcue_operator" and "bin" in msg["target"]["kind"]:
            executable = msg.get("executable")
            if executable and pathlib.Path(executable).is_file():
                executables.append(pathlib.Path(executable))
        if name != "selahcue_licensing":
            continue
        for f in msg.get("filenames") or []:
            p = pathlib.Path(f)
            if p.suffix == ".rlib" and p.is_file():
                libraries.append(p)
    return libraries, executables


def updater_dev_key(trust_rs: pathlib.Path) -> bytes:
    """The DEVELOPMENT updater key (FR-155), parsed from the operator's updater/trust.rs.

    Located from the licensing trust.rs path so the shell wrapper needs no second argument.
    """
    parents = trust_rs.resolve().parents
    if len(parents) < 3:
        sys.exit(f"DEV KEY SCAN FAILED: cannot locate the operator from {trust_rs} -- repoint this scan, never drop it")
    path = parents[2] / "selahcue-operator" / "src" / "updater" / "trust.rs"
    if not path.is_file():
        sys.exit(f"DEV KEY SCAN FAILED: cannot find {path} -- repoint this scan, never drop it")
    m = re.search(
        r"pub const DEV_UPDATE_PUBLIC_KEY:\s*\[u8;\s*PUBLIC_KEY_BYTES\]\s*=\s*\[(.*?)\];",
        path.read_text(encoding="utf-8"),
        re.S,
    )
    if not m:
        sys.exit("DEV KEY SCAN FAILED: could not parse DEV_UPDATE_PUBLIC_KEY out of updater/trust.rs")
    key = bytes(int(b, 16) for b in re.findall(r"0x([0-9a-fA-F]{2})", m.group(1)))
    if len(key) != 32:
        sys.exit(f"DEV KEY SCAN FAILED: parsed {len(key)} updater key bytes, expected 32")
    return key


def scan_updater_key(trust_rs: pathlib.Path, release_bins, debug_bins) -> None:
    """The DEVELOPMENT updater key must be in the debug operator (positive control) and absent
    from the release operator. Its private half is not a release credential, so a release build
    that trusted it would accept updates nobody in owner custody signed (86ak0qmza)."""
    key = updater_dev_key(trust_rs)
    if not [p for p in debug_bins if key in p.read_bytes()]:
        sys.exit(
            "DEV KEY SCAN FAILED: the development UPDATER key was not found in the debug operator. "
            "The scan is not working, so its 'release is clean' verdict proves nothing."
        )
    hits = [p for p in release_bins if key in p.read_bytes()]
    if hits:
        for p in hits:
            print(f"  development updater key present in {p}", file=sys.stderr)
        sys.exit(
            "DEV KEY SCAN FAILED: the DEVELOPMENT updater key is present in a RELEASE operator. "
            "A release build must trust only the owner's release updater keys. Something "
            "re-enabled debug-assertions for release or removed the cfg gate in trusted_keys()."
        )
    print(f"== updater dev key scan: OK == (present in debug, absent from {len(release_bins)} release operator(s))")


def scan_shipped_release(trust_rs: pathlib.Path, release_bins: list[pathlib.Path]) -> None:
    """`--updater-release`: the DEVELOPMENT updater key must be absent from the exact release
    executable(s) a packaging workflow ships (windows-installer.yml runs this on the exe it
    bundles). That workflow builds no debug operator, so the positive control is synthetic: the
    same parse and the same byte search must find the key planted in a scratch blob, and every
    target must be a real, non-trivial file. A scan that cannot see the key fails closed."""
    import tempfile

    key = updater_dev_key(trust_rs)
    with tempfile.TemporaryDirectory() as d:
        planted = pathlib.Path(d) / "planted.bin"
        planted.write_bytes(b"\x00" * 4096 + key + b"\xff" * 4096)
        if key not in planted.read_bytes():
            sys.exit("DEV KEY SCAN FAILED: the positive control could not find a planted updater key")
    if not release_bins:
        sys.exit("DEV KEY SCAN FAILED: no release executable was given to scan")
    for p in release_bins:
        if not p.is_file() or p.stat().st_size < 1_000_000:
            sys.exit(f"DEV KEY SCAN FAILED: {p} is not a built release executable (missing or too small)")
        if key in p.read_bytes():
            sys.exit(
                f"DEV KEY SCAN FAILED: the DEVELOPMENT updater key is present in the shipped {p}. "
                "A release build must trust only the owner's release updater keys."
            )
    print(f"== updater dev key scan (shipped): OK == (absent from {len(release_bins)} release executable(s))")


def main() -> None:
    if len(sys.argv) >= 2 and sys.argv[1] == "--updater-release":
        root = pathlib.Path(__file__).resolve().parents[1]
        scan_shipped_release(
            root / "implementation/desktop/crates/selahcue-licensing/src/trust.rs",
            [pathlib.Path(a) for a in sys.argv[2:]],
        )
        return
    trust_rs, release_json, debug_json = (pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3])

    # The key bytes come from trust.rs, so the scan follows the constant instead of
    # duplicating it. A rotated dev key needs no edit here.
    m = re.search(
        r"const DEV_PUBLIC_KEY:\s*\[u8;\s*PUBLIC_KEY_BYTES\]\s*=\s*\[(.*?)\];",
        trust_rs.read_text(),
        re.S,
    )
    if not m:
        sys.exit("DEV KEY SCAN FAILED: could not parse DEV_PUBLIC_KEY out of trust.rs")
    key = bytes(int(b) for b in re.findall(r"\d+", m.group(1)))
    if len(key) != 32:
        sys.exit(f"DEV KEY SCAN FAILED: parsed {len(key)} key bytes, expected 32")

    release_libs, release_bins = artifacts(release_json)
    debug_libs, debug_bins = artifacts(debug_json)
    mode = sys.argv[4] if len(sys.argv) > 4 else "desktop"
    if mode not in {"desktop", "operator"}:
        sys.exit(f"DEV KEY SCAN FAILED: unknown mode {mode!r}")
    if mode == "operator" and (not release_bins or not debug_bins):
        sys.exit("DEV KEY SCAN FAILED: expected a linked operator executable in both profiles")
    if not release_libs or not debug_libs:
        sys.exit(
            f"DEV KEY SCAN FAILED: cargo emitted no rlib to scan (release={len(release_libs)}, "
            f"debug={len(debug_libs)}). A scan with nothing to scan must never report success."
        )

    def carries(paths):
        return [p for p in paths if key in p.read_bytes()]

    # POSITIVE CONTROL FIRST. A scanner that cannot find the bytes anywhere would report a
    # clean release build for the wrong reason -- and would do so silently, forever.
    debug_hits = carries(debug_libs)
    if not debug_hits:
        sys.exit(
            "DEV KEY SCAN FAILED: the key bytes were not found in ANY debug rlib. The scan is "
            "not working, so its 'release is clean' verdict proves nothing. Check the key "
            "parse and the artefact paths before trusting this gate again."
        )

    if mode == "operator" and not carries(debug_bins):
        sys.exit("DEV KEY SCAN FAILED: the linked debug operator does not contain the development key")

    if mode == "operator":
        scan_updater_key(trust_rs, release_bins, debug_bins)

    release_artifacts = release_libs + release_bins if mode == "operator" else release_libs
    release_hits = carries(release_artifacts)
    if release_hits:
        for p in release_hits:
            print(f"  dev key present in {p}", file=sys.stderr)
        sys.exit(
            "DEV KEY SCAN FAILED: the development entitlement key is present in a RELEASE "
            "artefact. Its seed is committed, so anyone could mint unlimited entitlement "
            "against this build. Something re-enabled debug-assertions for release (a profile "
            "table, a cargo config, RUSTFLAGS) or the cfg gate in bundled() was removed."
        )

    print(
        f"== dev key scan: OK == (present in {len(debug_hits)}/{len(debug_libs)} debug "
        f"rlib(s), absent from {len(release_artifacts)} {mode} release artifact(s))"
    )


if __name__ == "__main__":
    main()
