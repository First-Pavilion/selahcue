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
from datetime import datetime, timezone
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
# Feeds are re-signed at least this often; the client refuses one older than 14 days.
_ISSUED_AT_FORMAT = "%Y-%m-%dT%H:%M:%SZ"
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


def operator_channel(trust_rs: Path = _TRUST_RS) -> str:
    """The channel the operator accepts (`UPDATE_CHANNEL` in trust.rs), so the two cannot drift."""
    m = re.search(r'pub const UPDATE_CHANNEL: &str = "([a-z0-9-]{1,32})";', trust_rs.read_text(encoding="utf-8"))
    require(m is not None, "Cannot read the operator's update channel")
    return m.group(1)


def _identifier_key(part: str) -> tuple:
    # SemVer 11.4.1-3: numeric identifiers compare numerically and sort below alphanumeric ones.
    return (0, int(part), "") if part.isdigit() else (1, 0, part)


def semver_compare(a: str, b: str) -> int:
    """SemVer 2.0.0 section 11 precedence of two build-metadata-free versions: -1, 0 or 1."""
    def split(text: str):
        core, dash, pre = text.partition("-")
        return tuple(int(p) for p in core.split(".")), (pre.split(".") if dash else [])

    (core_a, pre_a), (core_b, pre_b) = split(a), split(b)
    if core_a != core_b:
        return -1 if core_a < core_b else 1
    if not pre_a or not pre_b:  # 11.3: a release ranks above any pre-release of it
        return (len(pre_b) > 0) - (len(pre_a) > 0) if (pre_a or pre_b) else 0
    for x, y in zip(pre_a, pre_b):
        kx, ky = _identifier_key(x), _identifier_key(y)
        if kx != ky:
            return -1 if kx < ky else 1
    return (len(pre_a) > len(pre_b)) - (len(pre_a) < len(pre_b))  # 11.4.4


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


def _payload(prepared, observations, min_version: str, channel: str, issued_at: str) -> bytes:
    # Build metadata has no precedence in SemVer, so the client refuses it in the feed; the signed
    # version is the packaged version without it (the client strips it from its own version too).
    version = prepared.input.version.partition("+")[0]
    require(semver(min_version) == min_version and "+" not in min_version,
            "Minimum version must be a plain semantic version")
    require(semver_compare(min_version, version) <= 0, "Minimum version cannot be above the released version")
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
        "channel": channel,
        "version": version,
        "min_version": min_version,
        "release_id": prepared.input.release_id,
        "issued_at": issued_at,
        "targets": targets,
    })


def emit_update_feed(release_dir: Path, verification_path: Path, signing_key_path: Path, min_version: str,
                     out_path: Path, *, keys: tuple[tuple[bytes, ...], bytes] | None = None,
                     issued_at: str | None = None) -> Path:
    """Write the signed feed atomically, stamped with the signing time (`issued_at`).

    The operator refuses a feed issued more than 14 days ago (freeze-attack protection), so the
    owner re-signs and republishes the current feed at least every 14 days, even with no new
    release. `keys` and `issued_at` are overridable for tests only.
    """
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
    stamp = issued_at or datetime.now(timezone.utc).strftime(_ISSUED_AT_FORMAT)
    require(re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z", stamp) is not None, "issued_at must be UTC seconds")
    payload = _payload(prepared, observations, min_version, operator_channel(), stamp)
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
