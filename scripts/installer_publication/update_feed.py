"""Write the signed application update feed (`update.json`) for FR-155 (ClickUp 86ak0qmza).

The feed is published next to `releases/current.json`. It projects from exactly the same
revalidated evidence as the website manifest (`manifest.verified_release`), then signs it with the
owner-held Ed25519 updater key. The operator verifies it in
`implementation/desktop/crates/selahcue-operator/src/updater.rs`; the two sides agree on:

* envelope: {"format", "key_id", "payload" (base64), "signature" (base64)}, nothing else;
* signed message: b"selahcue-update-feed/1\\n" + payload bytes (domain separated);
* key_id: first 8 hex characters of SHA-256 over the raw 32-byte public key.

Signing uses the `openssl` command-line tool (OpenSSL 3, `pkeyutl -rawin`), so the publisher keeps
needing only the standard library. The private key is passed to openssl by path and never read by
this process. A key whose public half is not one of the operator's RELEASE updater keys is refused,
and the development key is refused by name: a feed it signs would be rejected by every release
build anyway, and refusing here keeps one from ever being published.
"""

import base64
import errno
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
from tempfile import TemporaryDirectory

from .contracts import MAX_MANIFEST_BYTES, PublicationError, canonical_bytes, require, semver
from .manifest import _TARGETS, verified_release
from .prepare import _absolute, _directory, _read, _write_atomic

FEED_FORMAT = "selahcue-update-feed/1"
SIGNING_DOMAIN = b"selahcue-update-feed/1\n"
CHANNEL = "beta"
_TRUST_RS = (Path(__file__).absolute().parents[2]
             / "implementation/desktop/crates/selahcue-operator/src/updater/trust.rs")
# DER SubjectPublicKeyInfo prefix of an Ed25519 public key (RFC 8410).
_SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")


def _key_array(text: str) -> bytes:
    return bytes(int(b, 16) if b.lower().startswith("0x") else int(b) for b in re.findall(r"0x[0-9a-fA-F]+|\d+", text))


def operator_keys(trust_rs: Path = _TRUST_RS) -> tuple[tuple[bytes, ...], bytes]:
    """The operator's (release keys, development key), parsed from trust.rs so they cannot drift."""
    source = trust_rs.read_text(encoding="utf-8")
    dev = re.search(r"pub const DEV_UPDATE_PUBLIC_KEY:\s*\[u8;\s*PUBLIC_KEY_BYTES\]\s*=\s*\[(.*?)\];", source, re.S)
    rel = re.search(r"pub const RELEASE_UPDATE_PUBLIC_KEYS:\s*&\[\[u8;\s*PUBLIC_KEY_BYTES\]\]\s*=\s*&\[(.*?)\];",
                    source, re.S)
    require(dev is not None and rel is not None, "Cannot read the operator's updater keys")
    dev_key = _key_array(dev.group(1))
    require(len(dev_key) == 32, "Operator development updater key is malformed")
    release = tuple(_key_array(m) for m in re.findall(r"\[(.*?)\]", rel.group(1), re.S))
    require(all(len(k) == 32 for k in release), "Operator release updater key is malformed")
    return release, dev_key


def key_id(public_key: bytes) -> str:
    return hashlib.sha256(public_key).hexdigest()[:8]


def _openssl(args: list[str], stdin: bytes | None = None) -> bytes:
    try:
        result = subprocess.run(["openssl", *args], input=stdin, capture_output=True, timeout=30, check=False,
                                env={"PATH": os.environ.get("PATH", os.defpath)})
    except (OSError, subprocess.TimeoutExpired):
        raise PublicationError(5, "Cannot run openssl for update feed signing") from None
    # Never echo openssl's output: it can name the key path.
    require(result.returncode == 0, "openssl refused the updater signing operation")
    return result.stdout


def _signing_key(path: Path) -> Path:
    key = _absolute(path)
    try:
        info = os.lstat(key)
    except OSError:
        raise PublicationError(2, "Updater signing key must be an existing regular file") from None
    require(stat.S_ISREG(info.st_mode), "Updater signing key must be a regular file, not a link")
    require(os.name != "posix" or info.st_mode & 0o077 == 0,
            "Updater signing key must not be readable by group or others (chmod 600)")
    return key


def public_key_of(key: Path) -> bytes:
    der = _openssl(["pkey", "-in", str(key), "-pubout", "-outform", "DER"])
    require(len(der) == 44 and der.startswith(_SPKI_PREFIX), "Updater signing key is not an Ed25519 key")
    return der[len(_SPKI_PREFIX):]


def sign(key: Path, message: bytes) -> bytes:
    with TemporaryDirectory(prefix="update-feed-") as directory:
        data = Path(directory) / "message"
        data.write_bytes(message)
        signature = _openssl(["pkeyutl", "-sign", "-rawin", "-inkey", str(key), "-in", str(data)])
    require(len(signature) == 64, "Updater signature has the wrong length")
    return signature


def verify(public_key: bytes, message: bytes, signature: bytes) -> bool:
    with TemporaryDirectory(prefix="update-feed-") as directory:
        pub = Path(directory) / "pub.der"
        pub.write_bytes(_SPKI_PREFIX + public_key)
        data = Path(directory) / "message"
        data.write_bytes(message)
        sig = Path(directory) / "sig"
        sig.write_bytes(signature)
        try:
            _openssl(["pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER", "-inkey", str(pub),
                      "-in", str(data), "-sigfile", str(sig)])
        except PublicationError:
            return False
    return True


def _payload(prepared, observations, min_version: str) -> bytes:
    # Build metadata has no precedence in SemVer, so the client refuses it in the feed; the signed
    # version is the packaged version without it (the client strips it from its own version too).
    version = prepared.input.version.partition("+")[0]
    require(semver(min_version) == min_version and "+" not in min_version,
            "Minimum version must be a plain semantic version")

    def key(text: str) -> tuple:
        core, _, pre = text.partition("-")
        return tuple(int(p) for p in core.split(".")), (pre == "", pre)

    require(key(min_version) <= key(version), "Minimum version cannot be above the released version")
    objects = {obj.id: obj for obj in prepared.public_plan.objects}
    observed = {obj.id: obj for obj in observations}
    targets = {}
    for artifact_id, target in _TARGETS:
        obj = observed[artifact_id]
        targets[target] = {
            "url": obj.url,
            "filename": objects[artifact_id].filename,
            "size_bytes": obj.observed_size_bytes,
            "sha256": obj.observed_sha256,
        }
    return canonical_bytes({
        "schema": 1,
        "channel": CHANNEL,
        "version": version,
        "min_version": min_version,
        "release_id": prepared.input.release_id,
        "targets": targets,
    })


def emit_update_feed(release_dir: Path, verification_path: Path, signing_key_path: Path, min_version: str,
                     out_path: Path, *, keys: tuple[tuple[bytes, ...], bytes] | None = None) -> Path:
    """Write the signed feed atomically. `keys` overrides the trust.rs keys for tests only."""
    out = _absolute(out_path)
    require(bool(out.name) and tuple(part.casefold() for part in out.parts[-3:])
            not in (("public", "releases", "current.json"), ("public", "releases", "update.json")),
            "Expected a separate update feed candidate output file")
    release_keys, dev_key = keys if keys is not None else operator_keys()
    signing_key = _signing_key(signing_key_path)
    public_key = public_key_of(signing_key)
    require(public_key != dev_key, "Refusing to sign a release update feed with the DEVELOPMENT updater key")
    require(public_key in release_keys,
            "Updater signing key is not a release key of this operator build (add it to trust.rs first)")

    prepared, observations = verified_release(release_dir, verification_path)
    payload = _payload(prepared, observations, min_version)
    message = SIGNING_DOMAIN + payload
    signature = sign(signing_key, message)
    require(verify(public_key, message, signature), "Updater signature did not verify after signing")
    raw = canonical_bytes({
        "format": FEED_FORMAT,
        "key_id": key_id(public_key),
        "payload": base64.b64encode(payload).decode("ascii"),
        "signature": base64.b64encode(signature).decode("ascii"),
    })
    require(len(raw) <= MAX_MANIFEST_BYTES, "Update feed exceeds its byte limit")
    try:
        with _directory(out.parent) as parent:
            try:
                _write_atomic(parent, out.name, raw)
            except FileExistsError:
                try:
                    existing = _read(parent, out.name, MAX_MANIFEST_BYTES)
                except OSError:
                    raise PublicationError(2, "Update feed output must be a contained regular file") from None
                require(existing == raw, "Existing update feed output differs")
    except OSError as error:
        if error.errno in (errno.ENOENT, errno.ENOTDIR, errno.ELOOP):
            raise PublicationError(2, "Update feed output directory must be a contained directory") from None
        raise PublicationError(5, "Cannot write or sync the update feed output") from None
    return out
