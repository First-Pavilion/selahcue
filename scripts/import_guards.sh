#!/bin/sh
# Structural merge gates for the presentation importer (selahcue-import).
#
# These are the two properties the security review asked to be made STRUCTURAL rather than
# aspirational, and they are one-line checks only because the importer is its own crate — inside
# the Tauri operator, whose graph legitimately contains a TLS stack via the scripture download
# feature and the cloud client, neither property would even be stateable.
#
#   B2 — "the importer's dependency graph contains no network crate." A document must never be
#        able to cause network I/O: that is a security defect (an XXE fetch is the exfiltration
#        channel) AND, in an offline-first app, a privacy defect on its own.
#   §14 — NO FILESYSTEM PRIMITIVE IS REACHABLE FROM HAND-WRITTEN IMPORTER CODE. Every effect is
#        injected through ByteSource / MediaSink, so file disclosure through a parser bug is
#        impossible rather than merely defended against.
#
#        Stated that way on purpose. The stronger-sounding claim this used to make — "the importer
#        performs no filesystem I/O at all" — is not true of the linked graph and never was:
#        selahcue-engine pulls cosmic-text for text layout, which pulls fontdb, which links
#        `memmap2` (it memory-maps system font files) and `rayon` (it enumerates them in parallel).
#        Both are in the allowlist below, deliberately. What the grep below actually asserts is the
#        property that matters and that a reviewer can check: nothing in `selahcue-import/src` can
#        name a file, so no path derived from a hostile document can reach one.
#
# Run from the repository root. Exits non-zero on a violation, with the offending line.

set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
DESKTOP="$ROOT/implementation/desktop"
SRC="$DESKTOP/crates/selahcue-import/src"
CARGO=${CARGO:-cargo}

fail() {
  echo "IMPORT GUARD FAILED: $1" >&2
  exit 1
}

# --- B2: the importer's normal dependency graph is an ALLOWLIST ---------------------------
# `-e normal` excludes dev- and build-dependencies: the test builder may legitimately use
# whatever it likes, but nothing the SHIPPED importer links may be able to open a socket.
#
# This was a denylist of fifteen crate names. A denylist answers "is it one of the fifteen network
# crates we thought of in 2026", which is not the property B2 states: the graph is transitive, so a
# routine bump of any dependency can pull in a sixteenth — an async runtime behind a feature, a
# telemetry shim, a crate that grew an HTTP client — and the check would pass while the property
# it exists to protect had quietly stopped holding. It also cannot see a crate arriving under a
# name nobody listed, which is the only way this realistically goes wrong.
#
# An allowlist inverts that. Anything new in the graph, from any depth and under any name, fails
# here and has to be looked at and added deliberately. Adding a line is a two-second change; the
# point is that a human has to make it, and the diff shows a reviewer exactly what entered the
# graph of the crate that parses hostile files.
echo ">> checking selahcue-import's dependency graph against the allowlist (B2)"
TREE=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-import -e normal --prefix none)

# Every crate the importer is permitted to link, transitively. Keep sorted; add with a reason.
#
# Added with cosmic-text 0.19 (the text shaper selahcue-engine, and through it the importer, links
# for rasterising slides): harfrust (the pure-Rust HarfBuzz shaper that replaced rustybuzz),
# core_maths (libm-backed float maths for no_std), linebender_resource_handle (font blob handle
# types), smol_str (small-string optimisation) and once_cell (lazy statics, via read-fonts).
# Reviewed 2026-10-02: none of them touches the network, the filesystem, the process or the
# environment (no std::net/fs/process/env/os use in their sources); harfrust, core_maths and
# linebender_resource_handle contain no `unsafe`; once_cell and smol_str use it only for their own
# internal data-structure operations; their optional dependencies (serde_bytes, borsh, arbitrary,
# parking_lot_core, critical-section, portable-atomic) are not enabled, so none is in the graph.
#
# Added with the plan bundle (FR-139, 86ak0qn15), whose manifest and plan are JSON: serde_json and
# its two number formatters, itoa (integers) and zmij (floats). Reviewed 2026-11-29: pure parsing
# and formatting over in-memory slices; none touches the network, the filesystem, the process or
# the environment, and serde_json's optional std::io reader/writer is never called from this
# crate (it reads a byte slice the FR-138 extractor already holds).
ALLOWED=$(cat <<'EOF'
adler2
arrayvec
bitflags
bytemuck
bytemuck_derive
cfg-if
core_maths
cosmic-text
crc32fast
crossbeam-deque
crossbeam-epoch
crossbeam-utils
either
fdeflate
flate2
font-types
fontdb
harfrust
itoa
jpeg-decoder
libc
libm
linebender_resource_handle
log
memchr
memmap2
miniz_oxide
once_cell
png
proc-macro2
qrcode
quick-xml
quote
rangemap
rayon
rayon-core
read-fonts
rustc-hash
rustybuzz
selahcue-core
selahcue-engine
selahcue-import
selahcue-present
self_cell
serde
serde_core
serde_derive
serde_json
simd-adler32
skrifa
slotmap
smallvec
smol_str
swash
syn
sys-locale
tinyvec
tinyvec_macros
ttf-parser
unicode-bidi
unicode-bidi-mirroring
unicode-ccc
unicode-ident
unicode-linebreak
unicode-properties
unicode-script
unicode-segmentation
yazi
zeno
zmij
EOF
)

# `cargo tree` prints "name vX.Y.Z [(path)] [(*)]"; the first field is the crate name.
UNEXPECTED=$(echo "$TREE" | awk 'NF {print $1}' | sort -u | grep -vxF "$ALLOWED" || true)
if [ -n "$UNEXPECTED" ]; then
  echo "unexpected crates in selahcue-import's normal dependency graph:" >&2
  echo "$UNEXPECTED" >&2
  fail "the importer's dependency graph grew. A document must never be able to cause network I/O, and this crate parses hostile input — review each addition and add it to ALLOWED in this script if it is intended"
fi

# The named network crates stay called out explicitly as well. The allowlist already excludes them,
# but a future maintainer pasting a name into ALLOWED to make the build go green should have to
# delete this too, and see why.
for crate in reqwest hyper ureq curl isahc surf attohttpc rustls native-tls openssl tokio async-std smol socket2 mio; do
  if echo "$TREE" | awk '{print $1}' | grep -qx "$crate"; then
    echo "$TREE" | grep -n "^$crate" >&2
    fail "'$crate' is in selahcue-import's dependency graph — a document must never be able to cause network I/O"
  fi
done

# --- no filesystem or process primitives reachable from the parsers -----------------------
echo ">> checking no filesystem primitive is reachable from selahcue-import/src"
# Prose is filtered out: several module docs NAME these primitives to explain why they are
# absent, and a guard that could be silenced by deleting a comment would be measuring the wrong
# thing. Only real code counts.
#
# The patterns are REGEXES, not fixed strings, because `std::fs` alone does not find the way
# anyone would actually write it. `use std::{fs, io::Read};` followed by `fs::read(path)` contains
# neither the literal `std::fs` nor `File::open`, so the whole guard was blind to the single most
# idiomatic form of the thing it exists to forbid. Two rules close it: a braced `use std::{...}`
# naming one of these modules, and a bare `fs::` / `net::` / `process::` / `env::` call site
# wherever the import came from.
PATTERNS='
std::fs
std::net
std::process
std::env
File::open
OpenOptions
Command::new
use[[:space:]]+std::\{[^}]*\b(fs|net|process|env)\b
(^|[^[:alnum:]_:])(fs|net|process|env)::
'
echo "$PATTERNS" | while IFS= read -r pattern; do
  [ -n "$pattern" ] || continue
  # The trailing `|| true` keeps `set -e` from treating "no matches" as a failure. Comment lines
  # are filtered because several module docs NAME these primitives to explain why they are absent
  # — a guard that could be silenced by deleting a comment would be measuring the wrong thing.
  HITS=$(grep -rnE --include='*.rs' -- "$pattern" "$SRC" 2>/dev/null | grep -v ':[[:space:]]*//' || true)
  if [ -n "$HITS" ]; then
    echo "$HITS" >&2
    fail "'$pattern' appears in selahcue-import/src — no filesystem primitive may be reachable from the importer's own code (the shell injects every effect)"
  fi
done
# `while` above runs in a subshell, so `fail`'s exit does not leave this script. Re-check the
# whole set once more in THIS shell and exit properly if anything matched.
echo "$PATTERNS" | while IFS= read -r pattern; do
  [ -n "$pattern" ] || continue
  grep -rnE --include='*.rs' -- "$pattern" "$SRC" 2>/dev/null | grep -v ':[[:space:]]*//' || true
done | grep -q . && fail "a filesystem primitive is reachable from selahcue-import/src (see above)"


# --- the crate really is a workspace member, so `cargo test --workspace` covers it ---------
echo ">> checking selahcue-import is covered by the workspace test run"
grep -q '"crates/selahcue-import"' "$DESKTOP/Cargo.toml" \
  || fail "selahcue-import is not a workspace member — its hostile-input battery would not run in CI"

# --- no release-inheriting profile turns debug-assertions back on ------------------------
# `selahcue-licensing` trusts a DEVELOPMENT entitlement key under `#[cfg(debug_assertions)]`,
# and its seed is committed, so a release build that trusts it hands out unlimited
# entitlement to anyone.
#
# The crate's release-profile test asserts `if cfg!(debug_assertions) { present } else {
# absent }`. That asks the profile a question and checks the answer against itself -- it
# restates the `#[cfg]` attribute rather than checking the property that matters. Adding
#
#     [profile.release]
#     debug-assertions = true
#
# makes `cfg!(debug_assertions)` TRUE under `--release`, so the test passes green in BOTH
# profiles while the dev key ships in the release artefact. No source edit required.
# Reproduced before writing this guard: `cargo test -p selahcue-licensing --release` exited 0
# with the override in place.
#
# THIS IS NOT THE GATE. It is a better error message for the ordinary cases. Review found
# four more routes it misses -- `[profile]` with an inline `release = { .. }` table (which
# never matches a line-leading `[profile.` header), the legacy `.cargo/config` filename, a
# valueless `-C debug-assertions`, and a config in a parent directory or $CARGO_HOME -- and
# it can never see RUSTFLAGS in the environment. Each fix here narrows the gap by one
# spelling; none closes it, because this matches TEXT.
#
# The effect-level gate is scripts/dev_key_not_in_release.sh, which scans the emitted release
# rlib for the key bytes and so closes every one of the CONFIGURATION routes above at once.
#
# It is not a superset of everything, and this is the last place that said so without saying
# what it misses. It searches for the LITERAL key bytes, so it settles "is the key compiled
# into release" and is blind to "does a release binary obtain the key at runtime" -- a loader
# that derives the bytes leaves it nothing to find. The release `iff` test in CI is what
# catches that one, so the two are complementary and neither is redundant:
#
#   route                                          | byte scan | release iff test
#   -----------------------------------------------+-----------+------------------
#   profile table / cargo config / RUSTFLAGS       | KILL      | miss
#   runtime loader, non-literal key                | miss      | KILL
#   ...the same loader behind a runtime trigger    | miss      | miss
#
# The bottom row is closed by neither, deliberately: "no config loader in this crate" is a
# review-enforced rule (selahcue-licensing/src/trust.rs, `TrustedKeys::insert`), not a gate.
echo ">> checking no release-inheriting profile re-enables debug-assertions"
for manifest in "$DESKTOP/Cargo.toml" "$DESKTOP/crates/selahcue-operator/Cargo.toml"; do
  [ -f "$manifest" ] || fail "expected manifest $manifest is missing — repoint this guard"
  OFFENDER=$(awk '
    /^[[:space:]]*\[/ {
      section = $0
      sub(/^[[:space:]]*\[/, "", section); sub(/\].*$/, "", section)
      inprofile = (section ~ /^profile\./)
      name = section; sub(/^profile\./, "", name); sub(/\..*$/, "", name)
      # dev and test are debug profiles already; saying so there changes nothing.
      benign = (name == "dev" || name == "test")
      next
    }
    {
      # Strip trailing comments BEFORE matching. Without this a manifest could not document
      # that the setting is deliberately unset -- `# debug-assertions = true` tripped the
      # guard. Fails safe, but it is the exact mirror of the comment-defeat defect this
      # whole area exists to fix, so it is fixed on both sides.
      line = $0
      sub(/#.*$/, "", line)
    }
    inprofile && !benign && line ~ /debug[-_]assertions[[:space:]]*=[[:space:]]*true/ {
      print "[" section "] " line
    }
  ' "$manifest")
  if [ -n "$OFFENDER" ]; then
    echo "$OFFENDER" >&2
    fail "a release-inheriting profile in $manifest sets debug-assertions = true — that makes cfg!(debug_assertions) true under --release, so a release build would trust the committed development entitlement key"
  fi
done

# The same switch can arrive through a committed cargo config rather than a manifest.
echo ">> checking no committed cargo config forces debug-assertions on"
CARGO_CONFIGS=$(find "$ROOT" -name 'config.toml' -path '*/.cargo/*' -not -path '*/target/*' 2>/dev/null || true)
for cfg in $CARGO_CONFIGS; do
  if grep -qE 'debug[-_]assertions(=|[[:space:]]*=)?[[:space:]]*(on|yes|true)' "$cfg"; then
    grep -nE 'debug[-_]assertions' "$cfg" >&2
    fail "$cfg forces debug-assertions on — see the reasoning above"
  fi
done

# --- licensing is absent from the render / go-live / live-control closure (CON-P1/P2) -----
# NFR-024 says no component failure may blank live output, and CON-P1/CON-P2 sharpen that:
# no licensing state, response or outage may sit on the path that drives the screen. The way
# to make that structural is to ensure licensing code cannot be LINKED INTO the process at
# all — transitively, not just as a direct dependency.
#
# This asks cargo rather than reading Cargo.toml. A hand-written TOML walk lived in the
# crate's own test suite and was evadable by two ordinary declaration forms, both confirmed
# to link licensing into `selahcue-output` while the guard passed:
#
#   [dependencies.selahcue-licensing]                              # name lives in the HEADER
#   licensing = { package = "selahcue-licensing", path = "..." }   # key renamed
#
# Both matched on the KEY, not the package. `cargo tree` resolves real packages, so the
# whole class goes away instead of two more spellings being special-cased. `-e normal`
# excludes dev- and build-dependencies deliberately: the question is what ships inside the
# running process.
echo ">> checking selahcue-licensing is absent from the render/live-control closure (CON-P1/CON-P2)"
for root in selahcue-desktop selahcue-app; do
  LIVE_TREE=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p "$root" -e normal --prefix none)
  LIVE_PKGS=$(echo "$LIVE_TREE" | awk 'NF {print $1}' | sort -u)

  # Positive control: a walk that silently returned nothing would otherwise "pass".
  echo "$LIVE_PKGS" | grep -qx "selahcue-present" \
    || fail "the dependency walk for $root did not reach selahcue-present, so it is not resolving the graph and the check below proves nothing"

  if echo "$LIVE_PKGS" | grep -qx "selahcue-licensing"; then
    "$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p "$root" -e normal -i selahcue-licensing >&2 || true
    fail "selahcue-licensing is reachable from $root (see the inverted tree above). No licensing code may be linked into the render, go-live or live-control path — CON-P1/CON-P2, NFR-024/501/502"
  fi
done

# --- selahcue-licensing is a workspace member, so the default test run covers it ----------
# The licensing crate deliberately has NO Cargo features of its own: its network transport
# and secret store are selahcue-cloud's feature-gated impls, injected by the shell. The
# whole argument for that design is that 100% of its logic is therefore exercised by the
# plain `cargo test --workspace` — which rests entirely on it BEING a workspace member.
#
# Drop the member line and `--workspace` silently stops running its tests while the gate
# stays green: the never-blank closure guard, the credential-redaction sweep and the
# trust-store bounds all quietly stop protecting anything. This cannot be checked from
# inside the crate — `cargo test -p selahcue-licensing` fails to resolve the package, so a
# test living there never runs to report it. Same reasoning as the selahcue-import check
# above, and the same one-line fix.
echo ">> checking selahcue-licensing is covered by the workspace test run"
grep -q '"crates/selahcue-licensing"' "$DESKTOP/Cargo.toml" \
  || fail "selahcue-licensing is not a workspace member — its activation, custody, trust-store and never-blank guards would not run in CI"

# --- the JPEG decoder stays pinned, scalar-only and rayon-free ----------------------------
# The determinism contract (ADR-0025 decision 3) is a property of the PIN, not of the format:
# without `platform_independent` the crate does runtime SSSE3/NEON dispatch and the same binary
# produces different pixels on different CPUs, which would break the golden tests on some CI
# runners only.
echo ">> checking the JPEG decoder pin and features (ADR-0025)"
ENGINE_TOML="$DESKTOP/crates/selahcue-engine/Cargo.toml"
grep -q 'jpeg-decoder = { version = "=' "$ENGINE_TOML" \
  || fail "jpeg-decoder must be pinned to an EXACT version — a bump is a golden-test-affecting change"
grep -q 'default-features = false' "$ENGINE_TOML" \
  || fail "jpeg-decoder must be built with default-features = false (no rayon)"
grep -q '"platform_independent"' "$ENGINE_TOML" \
  || fail "jpeg-decoder must enable platform_independent — scalar only, no runtime SIMD dispatch"

# --- the XML parser stays pinned too -------------------------------------------------------
# ADR-0024 pins it. `quick-xml = "0.41"` is a caret RANGE, not a pin: a `cargo update` moves the
# parser that reads hostile XML out of every imported deck — the one dependency in this crate that
# touches untrusted input directly — with no diff to review. The jpeg-decoder pin was enforced here
# and this one was not, which is how it came to be written as a range in the first place.
echo ">> checking the XML parser pin (ADR-0024)"
IMPORT_TOML="$DESKTOP/crates/selahcue-import/Cargo.toml"
grep -q 'quick-xml = { version = "=' "$IMPORT_TOML" \
  || fail "quick-xml must be pinned to an EXACT version — it parses untrusted XML, and a range lets it move without review"
grep -q 'quick-xml = {.*default-features = false' "$IMPORT_TOML" \
  || fail "quick-xml must be built with default-features = false (no serialize/encoding/async-tokio)"

# --- selahcue-scripture's `installed` feature links no network crate (17tnw2b2jfz) ----------
# Downloaded Bibles are READ by the output host from files already on disk. The host must be able
# to do that without an HTTP client or a TLS stack in its render closure, so the crate has two
# features: `installed` (the catalogue, the validator, the registry and the bounded cache) and
# `download` (adds `ureq` and with it rustls). The host enables only `installed` (ticket A5).
#
# That is a statement about a dependency graph, so it is asked of cargo, not of Cargo.toml: it is
# an ALLOWLIST (anything new in the graph, from any depth and under any name, fails here and has to
# be looked at and added deliberately), with the named network crates called out as well so the
# failure message is plain. `-e normal` excludes dev- and build-dependencies, because the question
# is what ships inside the process.
#
# Two positive controls, since a walk that silently returned the wrong tree would otherwise pass:
# the `installed` walk must reach `selahcue-core`, and the very same walk with `download` must find
# `ureq`.
echo ">> checking selahcue-scripture --features installed links no network crate (17tnw2b2jfz)"
INSTALLED_TREE=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-scripture --no-default-features --features installed -e normal --prefix none)
INSTALLED_PKGS=$(echo "$INSTALLED_TREE" | awk 'NF {print $1}' | sort -u)
echo "$INSTALLED_PKGS" | grep -qx "selahcue-core" \
  || fail "the dependency walk for selahcue-scripture --features installed did not reach selahcue-core, so it is not resolving the graph and the check below proves nothing"
DOWNLOAD_PKGS=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-scripture --no-default-features --features download -e normal --prefix none | awk 'NF {print $1}' | sort -u)
echo "$DOWNLOAD_PKGS" | grep -qx "ureq" \
  || fail "the same walk with --features download did not find ureq, so this guard could not see a network crate if one arrived"

for crate in reqwest hyper ureq ureq-proto curl isahc surf attohttpc rustls rustls-pki-types rustls-webpki webpki-roots native-tls openssl ring tokio async-std smol socket2 mio h2 http; do
  if echo "$INSTALLED_PKGS" | grep -qx "$crate"; then
    "$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-scripture --no-default-features --features installed -e normal -i "$crate" >&2 || true
    fail "'$crate' is in selahcue-scripture's --features installed dependency graph: the output host would link a network stack to read a file from disk"
  fi
done

# Every crate `installed` may link, transitively. Keep sorted; add with a reason.
#   flate2, miniz_oxide, crc32fast, adler2, simd-adler32, cfg-if  gzip decoding (already the crate's)
#   serde_json, serde_core, itoa, memchr, zmij                    the catalogue and the receipt
#   sha2, digest, block-buffer, const-oid, crypto-common,
#     hybrid-array, typenum, cpufeatures, libc                    SHA-256 of installed files
INSTALLED_ALLOWED=$(cat <<'EOF'
adler2
block-buffer
cfg-if
const-oid
cpufeatures
crc32fast
crypto-common
digest
flate2
hybrid-array
itoa
libc
memchr
miniz_oxide
selahcue-core
selahcue-scripture
serde_core
serde_json
sha2
simd-adler32
typenum
zmij
EOF
)
INSTALLED_UNEXPECTED=$(echo "$INSTALLED_PKGS" | grep -vxF "$INSTALLED_ALLOWED" || true)
if [ -n "$INSTALLED_UNEXPECTED" ]; then
  echo "unexpected crates in selahcue-scripture's --features installed dependency graph:" >&2
  echo "$INSTALLED_UNEXPECTED" >&2
  fail "the installed-translation loader's dependency graph grew. The output host links it, so review each addition (it must not open a socket) and add it to INSTALLED_ALLOWED in this script if it is intended"
fi

# --- selahcue-ndi-runtime's default build links no HTTP client (17tnw2bmc7j) -----------------
# The output host (selahcue-desktop) uses selahcue-ndi-runtime only to find NDI's official runtime
# and verify its signature. Downloading NDI's installer is the operator's job, behind the crate's
# `install` feature (ureq). So: the crate's default graph has no HTTP client, and selahcue-desktop's
# graph has no `ureq` at all (the host legitimately links rustls/tokio for the LAN server, so the
# host-side check names the downloader crates only). Walked for all three desktop targets, since
# the crate's platform code is behind cfg(windows)/cfg(target_os = "macos").
# Positive controls: the same walk with `--features install` must find ureq, and the host's walk
# must reach selahcue-ndi-runtime (else it is not the graph the host ships).
echo ">> checking selahcue-ndi-runtime's default build, and the output host, link no HTTP client (17tnw2bmc7j)"
for triple in x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-unknown-linux-gnu; do
  NDI_RT_PKGS=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-ndi-runtime -e normal --prefix none --target "$triple" | awk 'NF {print $1}' | sort -u)
  NDI_RT_INSTALL_PKGS=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-ndi-runtime --features install -e normal --prefix none --target "$triple" | awk 'NF {print $1}' | sort -u)
  echo "$NDI_RT_INSTALL_PKGS" | grep -qx "ureq" \
    || fail "[$triple] the selahcue-ndi-runtime walk with --features install did not find ureq, so this guard could not see a network crate if one arrived"
  for crate in reqwest hyper ureq ureq-proto curl isahc surf attohttpc rustls rustls-webpki webpki-roots native-tls openssl ring tokio socket2 mio h2; do
    if echo "$NDI_RT_PKGS" | grep -qx "$crate"; then
      fail "[$triple] '$crate' is in selahcue-ndi-runtime's default dependency graph: the output host would link an HTTP client just to verify a file"
    fi
  done
  HOST_PKGS=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-desktop --features ndi -e normal --prefix none --target "$triple" | awk 'NF {print $1}' | sort -u)
  echo "$HOST_PKGS" | grep -qx "selahcue-ndi-runtime" \
    || fail "[$triple] the selahcue-desktop --features ndi walk did not reach selahcue-ndi-runtime, so the check below proves nothing"
  for crate in ureq ureq-proto reqwest; do
    if echo "$HOST_PKGS" | grep -qx "$crate"; then
      fail "[$triple] '$crate' is in selahcue-desktop's dependency graph: the NDI installer download (selahcue-ndi-runtime's \`install\` feature) must stay in the operator"
    fi
  done
done

# --- the cloud client's TLS posture: OS trust store, ring only (DEC-019, 17tnw2b9ax2) -------
# The owner decided that `selahcue-cloud --features http` (reqwest 0.13) trusts the operating
# system's certificate store and that `ring` stays the ONLY crypto provider in the workspace.
# Both are one Cargo feature away from silently reverting, in a way no test would notice:
#   - reqwest's `rustls` feature (the obvious fix when `rustls-no-provider` looks fiddly) adds
#     aws-lc-rs and aws-lc-sys, a second provider and a C/cmake/NASM build on the Windows installer;
#   - a webpki-roots bundle (the old trust model) can come back through a feature or a new HTTP
#     client, and would turn the OS-store decision into "Mozilla's list as of the last build";
#   - reqwest's `native-tls` feature, behind `cfg(windows)`, would make Windows use SChannel instead
#     of rustls and ring (reqwest 0.13's default backend switches to native-tls when that feature
#     is unified in), and CI is Ubuntu-only, so nothing else would notice.
# Asked of cargo's resolved graph for ALL THREE desktop targets (not just the host: a
# `cfg(windows)` dependency is invisible to a host-only walk), not of Cargo.toml, with positive
# controls proving each target was really walked; and of every committed lock file, because the
# operator and the STT crate are separate roots that `cargo tree -p selahcue-cloud` never visits.
echo ">> checking the cloud client's TLS posture: OS trust store, ring the only provider (DEC-019)"
CLOUD_PKGS=$("$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-cloud --features http -e normal --prefix none \
  --target x86_64-pc-windows-msvc --target aarch64-apple-darwin --target x86_64-unknown-linux-gnu \
  | awk 'NF {print $1}' | sort -u)
# reqwest, ring, rustls and the OS verifier prove the walk resolved the graph at all; windows-sys
# exists only on the Windows target, security-framework only on Apple's and rustls-native-certs only
# on Linux/BSD's, so each proves its target was walked and a graph walked for the host alone fails.
for want in reqwest ring rustls rustls-platform-verifier windows-sys security-framework rustls-native-certs; do
  echo "$CLOUD_PKGS" | grep -qx "$want" \
    || fail "the three-target dependency walk for selahcue-cloud --features http did not find '$want', so it is not resolving every target (or the TLS posture changed) and the check below proves nothing"
done
for crate in aws-lc-rs aws-lc-sys aws-lc-fips-sys webpki-roots webpki-root-certs native-tls hyper-tls tokio-native-tls openssl openssl-sys; do
  if echo "$CLOUD_PKGS" | grep -qx "$crate"; then
    "$CARGO" tree --manifest-path "$DESKTOP/Cargo.toml" -p selahcue-cloud --features http -e normal -i "$crate" \
      --target x86_64-pc-windows-msvc --target aarch64-apple-darwin --target x86_64-unknown-linux-gnu >&2 || true
    fail "'$crate' is in selahcue-cloud's --features http dependency graph (Windows, macOS or Linux): DEC-019 says the cloud client trusts the operating-system store (no bundled root set, no native-tls backend) with ring as the only crypto provider"
  fi
done
for lock in "$DESKTOP/Cargo.lock" "$DESKTOP/crates/selahcue-operator/Cargo.lock" "$DESKTOP/crates/selahcue-stt/Cargo.lock"; do
  grep -q '^name = "ring"$' "$lock" \
    || fail "$lock has no 'ring' package, so the checks below could not tell a clean lock from an unreadable one"
  for crate in aws-lc-rs aws-lc-sys aws-lc-fips-sys native-tls hyper-tls tokio-native-tls; do
    if grep -q "^name = \"$crate\"\$" "$lock"; then
      fail "$lock contains '$crate': a second crypto provider (aws-lc) or a native-tls backend has entered the workspace. DEC-019: ring is the only provider and reqwest uses rustls-no-provider, not rustls or native-tls"
    fi
  done
done

echo "== import guards: OK =="
