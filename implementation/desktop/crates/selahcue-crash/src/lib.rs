//! Desktop crash reporting (17tnw2bme8h): what a crash report may contain, where it waits, and
//! how it is turned into a Sentry event. **No network code lives here**: the operator injects
//! the sender, so every privacy rule below is tested offline.
//!
//! # Opt-in only (ADR-0011)
//!
//! ADR-0011 (Observability, Accepted) rejects crash reporting that is on by default and requires
//! off-device diagnostics to be opt-in, default-off and disclosed (threat model T19: "opt-in
//! diagnostics only"). So **nothing is collected and nothing is sent until the user turns crash
//! reports on** in Settings → Security. The choice is the consent file
//! ([`CONSENT_FILE_NAME`]) in the app data directory: only its exact "enabled" content counts as
//! consent ([`reports_enabled`]); no file (no choice yet), a stored "off", or anything unreadable
//! means off. Turning reports off stores "off" and deletes every waiting report.
//!
//! # The flow
//!
//! 1. Both desktop processes (the operator console and the `selahcue-output` window) install
//!    [`install_panic_hook`] at start-up. On a panic it checks consent AT THAT MOMENT and, only if
//!    the user opted in, writes ONE scrubbed [`CrashReport`] to the [`CrashSpool`]
//!    (`<data dir>/crash-reports/`); then it runs the previous hook unchanged. The hook never
//!    touches the network: a panicking process is the worst place to open a socket.
//! 2. The output window's crash-loop breaker (FR-169, `selahcue-desktop/src/guard.rs`) also files
//!    a report ([`CrashReport::crash_loop`], through [`CrashSpool::write_if_consented`]) when it
//!    trips, which is the only signal of a crash the hook could not see (an abort, a driver fault,
//!    a kill).
//! 3. The operator, at start-up, decides with [`send_gate`] whether this build may send at all
//!    (a DSN compiled in, a release build, the user has opted in). If not, it deletes the spool.
//!    If so, [`deliver_pending`] re-reads consent, takes the reports off disk and hands each
//!    Sentry envelope to the injected sender, re-checking consent before every send.
//!
//! # What is sent (allowlist, by construction)
//!
//! [`sentry_event`] builds the event from [`CrashReport`]'s fields only: crash kind, process,
//! scrubbed panic message, stack frames (function name, source file NAME, line), OS family, CPU
//! architecture, app version, timestamp. There is no user, no host name, no install id (the only
//! per-install id the app has is the licensing fingerprint, which is linked to the church account,
//! so it is deliberately left out), no breadcrumbs and no attachments.
//!
//! # What is scrubbed
//!
//! The panic message is free text the program wrote, so [`scrub_text`] removes by rule: every
//! double-quoted or backticked span (Rust's `Debug` quotes strings, so a song title, a verse, a
//! plan item or a transcript in an `unwrap()` message is quoted), the home directory, the user
//! name and the computer name (case-insensitive), every path-like token (a source file keeps its
//! base name and line), and every email address; then it truncates to [`MAX_MESSAGE_CHARS`].
//! Frame file paths keep only their base name. docs/ops/DEPLOYMENT.md section 6e ("What crash
//! reports contain") is the human-readable copy the privacy policy cites; change both together.
//!
//! # Bounds
//!
//! At most [`MAX_PENDING_REPORTS`] reports wait on disk (a write beyond that is refused, not
//! queued), each at most [`MAX_REPORT_BYTES`]; [`CrashSpool::take_all`] reads at most that many
//! files and at most that many bytes of each, whatever else is in the directory.

#![forbid(unsafe_code)]

use std::backtrace::Backtrace;
use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The spool directory's name inside the app data directory (shared by both processes).
pub const SPOOL_DIR_NAME: &str = "crash-reports";
/// The consent file's name inside the app data directory (shared by both processes). Its exact
/// content is [`CONSENT_ON`] when the user opted in and [`CONSENT_OFF`] when they turned reports
/// off again; absent means no choice yet. Only [`CONSENT_ON`] means on.
pub const CONSENT_FILE_NAME: &str = "crash-reports-consent";
/// The consent file's content when the user opted in.
pub const CONSENT_ON: &str = "enabled\n";
/// The consent file's content when the user turned reports off.
pub const CONSENT_OFF: &str = "disabled\n";
/// Reports that may wait on disk. A write when this many exist is refused, never queued.
pub const MAX_PENDING_REPORTS: usize = 8;
/// The largest report file written or read.
pub const MAX_REPORT_BYTES: u64 = 32 * 1024;
/// The panic message is cut to this many characters after scrubbing.
pub const MAX_MESSAGE_CHARS: usize = 512;
/// Stack frames kept per report.
pub const MAX_FRAMES: usize = 48;
/// A frame's function name is cut to this many characters.
pub const MAX_FUNCTION_CHARS: usize = 160;
/// The report format version written in every file.
pub const REPORT_SCHEMA: u32 = 1;

const _: () = assert!(MAX_PENDING_REPORTS >= 2 && MAX_PENDING_REPORTS <= 64);
// A report made only of the capped message (4 bytes a char at worst) plus its fixed fields fits
// the file cap, so shrinking frames (see `CrashSpool::write`) always reaches a writable size.
const _: () = assert!((MAX_MESSAGE_CHARS as u64) * 4 + 1024 < MAX_REPORT_BYTES);

const REDACTED: &str = "<redacted>";
const PATH_MARKER: &str = "<path>";
const EMAIL_MARKER: &str = "<email>";
const USER_MARKER: &str = "<user>";
const HOST_MARKER: &str = "<host>";
const HOME_MARKER: &str = "~";
const IP_MARKER: &str = "<ip>";
const BYTES_MARKER: &str = "<bytes>";

/// Which desktop process crashed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Process {
    /// The Tauri operator console.
    Operator,
    /// The native audience-output window (`selahcue-output`).
    Output,
}

impl Process {
    /// The stable tag value sent to Sentry.
    pub fn as_str(self) -> &'static str {
        match self {
            Process::Operator => "operator",
            Process::Output => "output",
        }
    }
}

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    /// A Rust panic, caught by [`install_panic_hook`].
    Panic,
    /// The crash-loop breaker tripped: this many unstable launches inside its window.
    CrashLoop { rapid_launches: u32 },
}

/// One stack frame. Function names are code symbols; `file` is a base name only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub function: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// Everything a crash report holds. Nothing outside these fields can reach Sentry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrashReport {
    pub schema: u32,
    pub kind: CrashKind,
    pub process: Process,
    /// Already scrubbed and capped.
    pub message: String,
    /// Innermost first, panic machinery removed, at most [`MAX_FRAMES`].
    pub frames: Vec<Frame>,
    /// `std::env::consts::OS` (`windows`, `macos`, `linux`).
    pub os: String,
    /// `std::env::consts::ARCH`.
    pub arch: String,
    pub app_version: String,
    /// Unix seconds.
    pub timestamp: u64,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl CrashReport {
    /// A panic report from the raw payload text, panic location and `Backtrace` text. Every
    /// free-text input is scrubbed here, so no caller can forget to.
    pub fn panic(
        process: Process,
        app_version: &str,
        payload: &str,
        location: Option<(&str, u32)>,
        backtrace: &str,
        scrub: &ScrubContext,
    ) -> Self {
        let mut message = scrub_text(payload, scrub);
        if let Some((file, line)) = location {
            let shown = format!(" (at {}:{line})", base_name(file));
            if message.chars().count() + shown.chars().count() <= MAX_MESSAGE_CHARS {
                message.push_str(&shown);
            }
        }
        CrashReport {
            schema: REPORT_SCHEMA,
            kind: CrashKind::Panic,
            process,
            message,
            frames: parse_backtrace(backtrace),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            app_version: cap_chars(app_version, 64),
            timestamp: now_secs(),
        }
    }

    /// The crash-loop breaker's report. Its message is fixed text: nothing user-supplied.
    pub fn crash_loop(process: Process, app_version: &str, rapid_launches: u32) -> Self {
        CrashReport {
            schema: REPORT_SCHEMA,
            kind: CrashKind::CrashLoop { rapid_launches },
            process,
            message: format!("{rapid_launches} unstable launches inside the crash-loop window"),
            frames: Vec::new(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            app_version: cap_chars(app_version, 64),
            timestamp: now_secs(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Scrubbing
// ---------------------------------------------------------------------------------------------

/// The machine-specific strings removed from every message: home directory, user name, computer
/// name. Captured once, when the hook is installed, so the hook itself reads no environment.
#[derive(Debug, Clone, Default)]
pub struct ScrubContext {
    /// (needle, marker), longest needle first. Needles are matched ignoring case (Unicode
    /// lower-casing, so `JÖRG` matches `jörg`).
    needles: Vec<(String, &'static str)>,
}

impl ScrubContext {
    /// Build from explicit values (the test seam). Empty or one-character values are ignored:
    /// they would erase ordinary text without protecting anyone.
    pub fn new(home: Option<String>, user: Option<String>, host: Option<String>) -> Self {
        let mut needles = Vec::new();
        for (value, marker) in [
            (home, HOME_MARKER),
            (user, USER_MARKER),
            (host, HOST_MARKER),
        ] {
            if let Some(v) = value {
                let v = v.trim().trim_end_matches(['/', '\\']).to_string();
                if v.chars().count() >= 2 {
                    needles.push((v, marker));
                }
            }
        }
        needles.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        ScrubContext { needles }
    }

    /// Read the home directory, user name and computer name of this machine. The computer name
    /// comes from `COMPUTERNAME`/`HOSTNAME` when set, else from the operating system
    /// ([`system_host_name`]), which is what macOS needs: it exports neither variable.
    pub fn from_env() -> Self {
        let var = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| std::env::var(n).ok().filter(|v| !v.trim().is_empty()))
        };
        let host = var(&["COMPUTERNAME", "HOSTNAME"]).or_else(system_host_name);
        ScrubContext::new(
            var(&["HOME", "USERPROFILE"]),
            var(&["USER", "USERNAME", "LOGNAME"]),
            host,
        )
    }
}

/// The computer's host name from the operating system (`uname(2)` through rustix on macOS and
/// Linux; Windows always sets `COMPUTERNAME`, so it needs no call). `None` when unavailable.
pub fn system_host_name() -> Option<String> {
    #[cfg(unix)]
    {
        let uname = rustix::system::uname();
        let name = uname.nodename().to_string_lossy().trim().to_string();
        (!name.is_empty() && name.len() <= 255).then_some(name)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn cap_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// Backticked text std writes itself (`Result::unwrap()`, `Err`, `Option::expect()`) is code, not
/// content: one word of identifier and path characters. Anything else in backticks is redacted.
fn is_code_span(content: &str) -> bool {
    !content.is_empty()
        && content.chars().count() <= 64
        && content
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_:<>()&[]'".contains(c))
}

/// Replace every double-quoted span, and every backticked span that is not code
/// ([`is_code_span`]), with `"<redacted>"`. An unterminated quote redacts to the end: the safe
/// reading of a truncated `Debug` string.
fn redact_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '"' || c == '`' {
            let close = c;
            let mut escaped = false;
            let mut content = String::new();
            let mut closed = false;
            for d in chars.by_ref() {
                if escaped {
                    escaped = false;
                } else if d == '\\' && close == '"' {
                    escaped = true;
                } else if d == close {
                    closed = true;
                    break;
                }
                content.push(d);
            }
            if close == '`' && closed && is_code_span(&content) {
                out.push('`');
                out.push_str(&content);
                out.push('`');
            } else {
                out.push('"');
                out.push_str(REDACTED);
                out.push('"');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Replace `needle` with `marker` everywhere in `text`, ignoring case. Compares Unicode-lowercased
/// characters, mapping each back to its span in the original, so non-ASCII names match too.
fn replace_ignoring_case(text: &str, needle: &str, marker: &str) -> String {
    // (lowered char, byte start in `text`, byte end in `text`)
    let mut lowered: Vec<(char, usize, usize)> = Vec::with_capacity(text.len());
    for (start, c) in text.char_indices() {
        let end = start + c.len_utf8();
        for l in c.to_lowercase() {
            lowered.push((l, start, end));
        }
    }
    let pattern: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if pattern.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0; // byte offset in `text` copied so far
    let mut i = 0;
    while i + pattern.len() <= lowered.len() {
        let window = &lowered[i..i + pattern.len()];
        let starts_clean = i == 0 || lowered[i - 1].1 != window[0].1;
        let last = window[window.len() - 1];
        let ends_clean = lowered.get(i + pattern.len()).is_none_or(|n| n.1 != last.1);
        if starts_clean && ends_clean && window.iter().zip(&pattern).all(|(w, p)| w.0 == *p) {
            out.push_str(&text[copied..window[0].1]);
            out.push_str(marker);
            copied = last.2;
            i += pattern.len();
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// `Bearer <token>` (any case) keeps the word and loses the token.
fn redact_bearer(text: &str) -> String {
    let lower = text.to_ascii_lowercase(); // ASCII lowering keeps byte offsets
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = lower[from..].find("bearer") {
        let at = from + found;
        let after_word = at + "bearer".len();
        let rest = &text[after_word..];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let token_len = rest[spaces..]
            .find(char::is_whitespace)
            .unwrap_or(rest.len() - spaces);
        if spaces > 0 && token_len > 0 {
            out.push_str(&text[copied..after_word + spaces]);
            out.push_str(REDACTED);
            copied = after_word + spaces + token_len;
            from = copied;
        } else {
            from = after_word;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Where a path may begin: the text start, whitespace, or an opening bracket, quote or `=`.
fn path_boundary(prev: Option<char>) -> bool {
    prev.is_none_or(|p| p.is_whitespace() || "([{='<".contains(p))
}

/// Whether `rest` begins with an absolute or home-relative path: a drive letter (`C:\`, `C:/`),
/// a UNC or network prefix (`\\`), a leading `/` followed by a path character, or `~/`, `~\`.
fn starts_path(rest: &str) -> bool {
    let b = rest.as_bytes();
    match b {
        [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic() => true,
        [b'\\', b'\\', ..] => true,
        [b'~', b'/' | b'\\', ..] => true,
        [b'/', next, ..] => !next.is_ascii_whitespace(),
        _ => false,
    }
}

/// A path runs to the end of the line or the next `)`, `,` or `;`, so a path with spaces in it
/// (`C:\Users\Jane Doe\Music\Amazing Grace.mp3`) goes as a whole. The one exception keeps
/// information that is not personal: when the path's first word is a Rust source location
/// (`.rs`, optionally `:line:col`), only that word is replaced, by its file name.
fn redact_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if path_boundary(prev) && starts_path(rest) {
            let end = rest.find(['\n', '\r', ')', ',', ';']).unwrap_or(rest.len());
            let first_word_len = rest[..end].find(char::is_whitespace).unwrap_or(end);
            let first_word = rest[..first_word_len].trim_end_matches(['.', ':']);
            if let Some(loc) = source_location(first_word) {
                out.push_str(&loc);
                i += first_word.len();
            } else {
                let span = rest[..end].trim_end();
                out.push_str(PATH_MARKER);
                i += span.len();
            }
            prev = Some('x');
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        out.push(c);
        prev = Some(c);
        i += c.len_utf8();
    }
    out
}

/// A run of at least [`NUMBER_RUN_MIN`] comma-separated integers (a `Debug` byte dump such as
/// `[71, 114, 101, ...]`, which is text in disguise) becomes `<bytes>`.
const NUMBER_RUN_MIN: usize = 8;

fn redact_number_runs(text: &str) -> String {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < chars.len() {
        let starts_number =
            chars[i].1.is_ascii_digit() && (i == 0 || !chars[i - 1].1.is_ascii_alphanumeric());
        if !starts_number {
            i += 1;
            continue;
        }
        // Scan `digits (, spaces digits)*`.
        let mut j = i;
        let mut count = 0;
        let mut run_end = i;
        loop {
            let d0 = j;
            while j < chars.len() && chars[j].1.is_ascii_digit() {
                j += 1;
            }
            if j == d0 {
                break;
            }
            count += 1;
            run_end = j;
            let mut k = j;
            if k < chars.len() && chars[k].1 == ',' {
                k += 1;
                while k < chars.len() && chars[k].1 == ' ' {
                    k += 1;
                }
                if k < chars.len() && chars[k].1.is_ascii_digit() {
                    j = k;
                    continue;
                }
            }
            break;
        }
        if count >= NUMBER_RUN_MIN {
            let start_byte = chars[i].0;
            let end_byte = chars.get(run_end).map_or(text.len(), |c| c.0);
            out.push_str(&text[copied..start_byte]);
            out.push_str(BYTES_MARKER);
            copied = end_byte;
        }
        i = run_end.max(i + 1);
    }
    out.push_str(&text[copied..]);
    out
}

fn is_email(token: &str) -> bool {
    match token.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty() && domain.contains('.') && !domain.starts_with('.')
        }
        None => false,
    }
}

/// An IPv4 or IPv6 address, with or without a port (`203.0.113.9:443`, `[2001:db8::1]:80`).
fn is_ip(text: &str) -> bool {
    text.parse::<std::net::IpAddr>().is_ok() || text.parse::<std::net::SocketAddr>().is_ok()
}

/// `Some("main.rs:12:5")` when `core` is a path to a Rust source file, optionally `:line[:col]`.
fn source_location(core: &str) -> Option<String> {
    let mut path = core;
    let mut suffix = Vec::new();
    while let Some((head, tail)) = path.rsplit_once(':') {
        if !tail.is_empty()
            && tail.len() <= 7
            && tail.bytes().all(|b| b.is_ascii_digit())
            && suffix.len() < 2
        {
            suffix.push(tail);
            path = head;
        } else {
            break;
        }
    }
    if !path.ends_with(".rs") {
        return None;
    }
    let mut shown = base_name(path).to_string();
    for part in suffix.iter().rev() {
        shown.push(':');
        shown.push_str(part);
    }
    Some(shown)
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn scrub_token(token: &str) -> String {
    // `key=value`: judge the value on its own (`addr=10.0.0.1`, `user=a@b.org`).
    if let Some((key, value)) = token.split_once('=') {
        let plain_key = key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c));
        if !key.is_empty() && plain_key && !value.is_empty() {
            return format!("{key}={}", scrub_token(value));
        }
    }
    // Addresses first, before brackets and colons are trimmed off as punctuation.
    let inner = token.trim_matches(|c: char| "(),;'".contains(c));
    let inner_lead = token.find(inner).unwrap_or(0);
    let sentence_end = inner.trim_end_matches('.');
    for candidate in [inner, sentence_end] {
        if !candidate.is_empty() && is_ip(candidate) {
            return format!(
                "{}{IP_MARKER}{}",
                &token[..inner_lead],
                &token[inner_lead + candidate.len()..]
            );
        }
    }
    const LEAD: &[char] = &['(', '[', '{', '<', '\''];
    const TRAIL: &[char] = &[')', ']', '}', '>', ',', ';', '.', ':', '\''];
    let start = token.len() - token.trim_start_matches(LEAD).len();
    let core_and_trail = &token[start..];
    let core = core_and_trail.trim_end_matches(TRAIL);
    let lead = &token[..start];
    let trail = &core_and_trail[core.len()..];
    if core.is_empty() {
        return token.to_string();
    }
    let replaced = if is_email(core) {
        EMAIL_MARKER.to_string()
    } else if core.contains('/') || core.contains('\\') {
        source_location(core).unwrap_or_else(|| PATH_MARKER.to_string())
    } else {
        return token.to_string();
    };
    format!("{lead}{replaced}{trail}")
}

/// The pre-bound: only this many characters of a message are ever looked at. Everything past
/// it could never survive the final [`MAX_MESSAGE_CHARS`] cut anyway, and bounding first keeps
/// an enormous panic message from costing time or memory in the hook, and stops a quote or path
/// that only closes far out of view from changing what is kept.
pub const SCRUB_INPUT_CHARS: usize = MAX_MESSAGE_CHARS * 8;

/// The scrubber every free-text field goes through. See the module documentation for the rules.
pub fn scrub_text(text: &str, ctx: &ScrubContext) -> String {
    let bounded = cap_chars(text, SCRUB_INPUT_CHARS);
    let mut out = redact_quoted(&bounded);
    for (needle, marker) in &ctx.needles {
        out = replace_ignoring_case(&out, needle, marker);
    }
    out = redact_bearer(&out);
    out = redact_paths(&out);
    out = redact_number_runs(&out);
    let mut rebuilt = String::with_capacity(out.len());
    let mut token = String::new();
    for c in out.chars() {
        if c.is_whitespace() {
            if !token.is_empty() {
                rebuilt.push_str(&scrub_token(&token));
                token.clear();
            }
            rebuilt.push(c);
        } else {
            token.push(c);
        }
    }
    if !token.is_empty() {
        rebuilt.push_str(&scrub_token(&token));
    }
    cap_chars(&rebuilt, MAX_MESSAGE_CHARS)
}

// ---------------------------------------------------------------------------------------------
// Stack frames
// ---------------------------------------------------------------------------------------------

/// Frames of the panic machinery itself, dropped from the top of the stack.
const MACHINERY: &[&str] = &[
    "std::backtrace",
    "std::panicking",
    "std::panic::",
    "core::panicking",
    "core::panic::",
    "core::ops::function",
    "core::result::unwrap_failed",
    "core::option::unwrap_failed",
    "core::option::expect_failed",
    "rust_begin_unwind",
    "__rustc",
    "selahcue_crash::",
    "<alloc::boxed::Box<F,A> as core::ops::function::Fn",
    "std::sys",
];

fn strip_symbol_hash(symbol: &str) -> &str {
    match symbol.rsplit_once("::h") {
        Some((head, hash)) if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
            head
        }
        _ => symbol,
    }
}

/// Parse `std::backtrace::Backtrace`'s text into frames: innermost first, panic machinery at the
/// top removed, file paths reduced to a base name, at most [`MAX_FRAMES`].
pub fn parse_backtrace(text: &str) -> Vec<Frame> {
    let mut frames: Vec<Frame> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("at ") {
            if let Some(last) = frames.last_mut() {
                if last.file.is_none() {
                    let (file, number) = match source_location(rest) {
                        Some(loc) => {
                            let mut parts = loc.split(':');
                            let file = parts.next().unwrap_or_default().to_string();
                            (file, parts.next().and_then(|n| n.parse().ok()))
                        }
                        None => (cap_chars(base_name(rest), 64), None),
                    };
                    last.file = Some(file);
                    last.line = number;
                }
            }
            continue;
        }
        let Some((index, symbol)) = line.split_once(": ") else {
            continue;
        };
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if frames.len() >= MAX_FRAMES * 2 {
            break;
        }
        frames.push(Frame {
            function: cap_chars(strip_symbol_hash(symbol.trim()), MAX_FUNCTION_CHARS),
            file: None,
            line: None,
        });
    }
    let skip = frames
        .iter()
        .take_while(|f| MACHINERY.iter().any(|m| f.function.starts_with(m)))
        .count();
    frames.into_iter().skip(skip).take(MAX_FRAMES).collect()
}

// ---------------------------------------------------------------------------------------------
// The spool
// ---------------------------------------------------------------------------------------------

/// The bounded on-disk queue of reports waiting to be sent.
#[derive(Debug, Clone)]
pub struct CrashSpool {
    dir: PathBuf,
}

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl CrashSpool {
    /// The spool inside `data_dir` (both processes pass the same app data directory).
    pub fn in_data_dir(data_dir: &Path) -> Self {
        CrashSpool {
            dir: data_dir.join(SPOOL_DIR_NAME),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Up to `limit` report files (`*.json`, regular files, symlinks ignored). Never lists more.
    fn report_files(&self, limit: usize) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .take(limit)
            .collect()
    }

    /// How many reports are waiting (stops counting at `MAX_PENDING_REPORTS + 1`).
    pub fn pending_count(&self) -> usize {
        self.report_files(MAX_PENDING_REPORTS + 1).len()
    }

    /// Write one report. `Ok(false)` when [`MAX_PENDING_REPORTS`] are already waiting: the new one
    /// is dropped, never queued. Frames are dropped from the outer end until the file fits
    /// [`MAX_REPORT_BYTES`].
    pub fn write(&self, report: &CrashReport) -> std::io::Result<bool> {
        if self.pending_count() >= MAX_PENDING_REPORTS {
            return Ok(false);
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut report = report.clone();
        let body = loop {
            let body = serde_json::to_vec(&report).map_err(std::io::Error::other)?;
            if (body.len() as u64) <= MAX_REPORT_BYTES {
                break body;
            }
            if report.frames.pop().is_none() {
                if report.message.chars().count() <= 65 {
                    return Err(std::io::Error::other(
                        "crash report does not fit the size cap",
                    ));
                }
                report.message = cap_chars(&report.message, 64);
            }
        };
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let stem = format!(
            "{}-{}-{}-{seq}",
            report.process.as_str(),
            report.timestamp,
            std::process::id()
        );
        let tmp = self.dir.join(format!("{stem}.tmp"));
        std::fs::write(&tmp, body)?;
        std::fs::rename(&tmp, self.dir.join(format!("{stem}.json")))?;
        Ok(true)
    }

    /// Take up to [`MAX_PENDING_REPORTS`] reports off disk: each file is deleted as it is read,
    /// so a report is offered at most once. A file over [`MAX_REPORT_BYTES`] or one that does not
    /// parse is deleted unread (or half-read) and skipped.
    pub fn take_all(&self) -> Vec<CrashReport> {
        let mut out = Vec::new();
        for path in self.report_files(MAX_PENDING_REPORTS) {
            let read = std::fs::File::open(&path).and_then(read_report_bytes);
            let _ = std::fs::remove_file(&path);
            let Ok(bytes) = read else { continue };
            if bytes.len() as u64 > MAX_REPORT_BYTES {
                continue;
            }
            if let Ok(report) = serde_json::from_slice::<CrashReport>(&bytes) {
                out.push(report);
            }
        }
        out
    }

    /// [`CrashSpool::write`], but only when the user has opted in (checked now, from disk), so a
    /// process that cannot see the Settings page still collects nothing without consent.
    /// `Ok(false)` when not consented or full.
    pub fn write_if_consented(&self, report: &CrashReport) -> std::io::Result<bool> {
        match self.dir.parent() {
            Some(data_dir) if reports_enabled(data_dir) => self.write(report),
            _ => Ok(false),
        }
    }

    /// Delete every waiting report and any half-written temporary file.
    pub fn clear(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let ours = path.extension().is_some_and(|x| x == "json" || x == "tmp");
            if ours && entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Read at most `MAX_REPORT_BYTES + 1` bytes from `reader`, whatever it holds: one byte more than
/// a report may have, so an over-cap file is recognisable without ever being read whole. The
/// memory bound of [`CrashSpool::take_all`]; public so a test can count what it pulls.
pub fn read_report_bytes<R: Read>(reader: R) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

// ---------------------------------------------------------------------------------------------
// The user's consent (opt-in, ADR-0011)
// ---------------------------------------------------------------------------------------------

/// Whether the user has opted in. ONLY a regular consent file whose whole content is
/// [`CONSENT_ON`] counts: no file (no choice yet), [`CONSENT_OFF`], a symlink, a directory, other
/// content or any read error all mean NOT allowed. Fail closed.
pub fn reports_enabled(data_dir: &Path) -> bool {
    let path = data_dir.join(CONSENT_FILE_NAME);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() == CONSENT_ON.len() as u64 => {
            let mut text = String::new();
            std::fs::File::open(&path)
                .and_then(|f| f.take(CONSENT_ON.len() as u64).read_to_string(&mut text))
                .is_ok()
                && text == CONSENT_ON
        }
        _ => false,
    }
}

/// Record the user's choice; it persists across launches. Turning reports off stores
/// [`CONSENT_OFF`] and deletes every report waiting to be sent.
pub fn set_reports_enabled(data_dir: &Path, enabled: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(CONSENT_FILE_NAME);
    let tmp = data_dir.join(format!("{CONSENT_FILE_NAME}.tmp"));
    std::fs::write(&tmp, if enabled { CONSENT_ON } else { CONSENT_OFF })?;
    std::fs::rename(&tmp, &path)?;
    if !enabled {
        CrashSpool::in_data_dir(data_dir).clear();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The send decision
// ---------------------------------------------------------------------------------------------

/// A parsed Sentry DSN (`https://<public key>@<host>[/<path>]/<project id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dsn {
    origin: String,
    path_prefix: String,
    public_key: String,
    project_id: String,
}

impl Dsn {
    /// HTTPS only; a key of letters and digits; a numeric project id. Anything else is `None`.
    pub fn parse(text: &str) -> Option<Dsn> {
        let rest = text.trim().strip_prefix("https://")?;
        let (key, rest) = rest.split_once('@')?;
        let key = key.split(':').next()?;
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        let (host, path) = rest.split_once('/')?;
        let host_ok = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b));
        let path = path.trim_end_matches('/');
        let (prefix, project) = match path.rsplit_once('/') {
            Some((p, id)) => (format!("/{p}"), id),
            None => (String::new(), path),
        };
        if !host_ok
            || project.is_empty()
            || !project.bytes().all(|b| b.is_ascii_digit())
            || prefix.contains(['?', '#', '@'])
        {
            return None;
        }
        Some(Dsn {
            origin: format!("https://{host}"),
            path_prefix: prefix,
            public_key: key.to_string(),
            project_id: project.to_string(),
        })
    }

    /// The envelope endpoint, authenticated by query string (the key is a public client key).
    pub fn envelope_url(&self) -> String {
        format!(
            "{}{}/api/{}/envelope/?sentry_key={}&sentry_version=7&sentry_client=selahcue-crash/{}",
            self.origin,
            self.path_prefix,
            self.project_id,
            self.public_key,
            env!("CARGO_PKG_VERSION")
        )
    }
}

/// Why nothing is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    /// No DSN was compiled into this build (or the `crash-reports` feature is off).
    NotInBuild,
    /// The compiled DSN does not parse.
    BadDsn,
    /// A debug build: never sends, whatever DSN it has.
    DebugBuild,
    /// The user has not opted in (no choice yet, or turned off).
    NotOptedIn,
}

/// The one send decision. Every input must allow sending; the first that does not wins.
pub fn send_gate(
    build_dsn: Option<&str>,
    debug_build: bool,
    user_enabled: bool,
) -> Result<Dsn, Off> {
    let raw = build_dsn
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .ok_or(Off::NotInBuild)?;
    if debug_build {
        return Err(Off::DebugBuild);
    }
    if !user_enabled {
        return Err(Off::NotOptedIn);
    }
    Dsn::parse(raw).ok_or(Off::BadDsn)
}

// ---------------------------------------------------------------------------------------------
// The Sentry event
// ---------------------------------------------------------------------------------------------

fn event_id(report: &CrashReport) -> String {
    // Per-process random keys: unique enough for an event id without a random-number crate.
    let state = RandomState::new();
    let mut a = state.build_hasher();
    a.write(report.message.as_bytes());
    a.write_u64(report.timestamp);
    a.write_u64(SEQUENCE.fetch_add(1, Ordering::Relaxed));
    let mut b = RandomState::new().build_hasher();
    b.write_u64(a.finish());
    format!("{:016x}{:016x}", a.finish(), b.finish())
}

/// The Sentry event for one report, built from the report's fields ONLY (see module docs).
pub fn sentry_event(report: &CrashReport, environment: &str, event_id: &str) -> Value {
    let (exception_type, level, crash_kind) = match report.kind {
        CrashKind::Panic => ("panic", "fatal", "panic"),
        CrashKind::CrashLoop { .. } => ("crash_loop", "error", "crash_loop"),
    };
    // Sentry wants the outermost frame first.
    let frames: Vec<Value> = report
        .frames
        .iter()
        .rev()
        .map(|f| {
            json!({
                "function": f.function,
                "filename": f.file,
                "lineno": f.line,
                "in_app": f.function.trim_start_matches('<').starts_with("selahcue"),
            })
        })
        .collect();
    let mut exception = json!({
        "type": exception_type,
        "value": report.message,
        "mechanism": {"type": exception_type, "handled": false},
    });
    if !frames.is_empty() {
        exception["stacktrace"] = json!({ "frames": frames });
    }
    json!({
        "event_id": event_id,
        "timestamp": report.timestamp,
        "platform": "native",
        "level": level,
        "logger": "selahcue.crash",
        "release": format!("selahcue-desktop@{}", report.app_version),
        "environment": environment,
        "tags": {"process": report.process.as_str(), "crash_kind": crash_kind},
        "contexts": {
            "os": {"name": report.os},
            "device": {"arch": report.arch},
            "app": {"app_version": report.app_version},
        },
        "exception": {"values": [exception]},
    })
}

/// The envelope body POSTed to [`Dsn::envelope_url`].
pub fn envelope(report: &CrashReport, environment: &str) -> String {
    let id = event_id(report);
    let event = sentry_event(report, environment, &id).to_string();
    format!(
        "{}\n{}\n{event}\n",
        json!({ "event_id": id }),
        json!({ "type": "event", "length": event.len() })
    )
}

/// Crash reports sent per calendar day (UTC), at most. A crash loop that survives the breaker, or
/// a bug that panics on every start, cannot turn one machine into a stream of uploads.
pub const MAX_SENDS_PER_DAY: u32 = 5;
/// The send log's name, next to the consent file: `<day number> <sends that day>`.
pub const SEND_LOG_FILE_NAME: &str = "crash-reports-sent";

fn sends_on(data_dir: &Path, day: u64) -> u32 {
    let mut text = String::new();
    let read = std::fs::File::open(data_dir.join(SEND_LOG_FILE_NAME))
        .and_then(|f| f.take(64).read_to_string(&mut text));
    if read.is_err() {
        return 0;
    }
    let mut parts = text.split_whitespace();
    match (
        parts.next().and_then(|d| d.parse::<u64>().ok()),
        parts.next().and_then(|n| n.parse::<u32>().ok()),
    ) {
        (Some(d), Some(n)) if d == day => n,
        // Another day: a fresh budget.
        (Some(_), Some(_)) => 0,
        // A log that exists but does not parse is treated as a full budget: fail closed.
        _ => MAX_SENDS_PER_DAY,
    }
}

fn record_send(data_dir: &Path, day: u64, count: u32) -> std::io::Result<()> {
    let tmp = data_dir.join(format!("{SEND_LOG_FILE_NAME}.tmp"));
    std::fs::write(&tmp, format!("{day} {count}\n"))?;
    std::fs::rename(&tmp, data_dir.join(SEND_LOG_FILE_NAME))
}

/// Send what is waiting. Re-reads consent from disk before every send (the first included), so a choice made
/// after start-up is honoured before anything leaves; without consent it deletes the spool and
/// sends nothing. `send(url, body)` returns whether the server accepted it. One attempt per
/// report: a report is gone from disk once taken, whether or not the send succeeded.
pub fn deliver_pending<F>(data_dir: &Path, dsn: &Dsn, environment: &str, send: F) -> usize
where
    F: FnMut(&str, &str) -> bool,
{
    deliver_pending_at(data_dir, dsn, environment, now_secs(), send)
}

/// [`deliver_pending`] with the clock injected (unix seconds), for the daily cap's tests. At most
/// [`MAX_SENDS_PER_DAY`] attempts per UTC day, counted in [`SEND_LOG_FILE_NAME`] BEFORE each send;
/// reports over the budget are dropped, not kept.
pub fn deliver_pending_at<F>(
    data_dir: &Path,
    dsn: &Dsn,
    environment: &str,
    now: u64,
    mut send: F,
) -> usize
where
    F: FnMut(&str, &str) -> bool,
{
    let spool = CrashSpool::in_data_dir(data_dir);
    let day = now / 86_400;
    let url = dsn.envelope_url();
    let mut delivered = 0;
    // ONE consent check, immediately before each send (the first included), so there is a single
    // control to mutate: no consent at the first report means nothing is sent and the spool is
    // emptied; consent withdrawn mid-way stops the next send.
    for report in spool.take_all() {
        if !reports_enabled(data_dir) {
            spool.clear();
            break;
        }
        let used = sends_on(data_dir, day);
        if used >= MAX_SENDS_PER_DAY || record_send(data_dir, day, used + 1).is_err() {
            spool.clear();
            break;
        }
        if send(&url, &envelope(&report, environment)) {
            delivered += 1;
        }
    }
    delivered
}

// ---------------------------------------------------------------------------------------------
// The panic hook
// ---------------------------------------------------------------------------------------------

thread_local! {
    static IN_HOOK: Cell<bool> = const { Cell::new(false) };
}

/// The panic hook's re-entrancy guard: while one is alive on a thread, [`HookGuard::enter`] on the
/// same thread returns `None`, so a panic raised while a report is being built cannot recurse
/// into building another. Public only so a test can prove the guard is live.
#[derive(Debug)]
pub struct HookGuard(());

impl HookGuard {
    pub fn enter() -> Option<HookGuard> {
        IN_HOOK.with(|f| (!f.replace(true)).then_some(HookGuard(())))
    }
}

impl Drop for HookGuard {
    fn drop(&mut self) {
        IN_HOOK.with(|f| f.set(false));
    }
}

static CAPTURES: AtomicU64 = AtomicU64::new(0);

/// How many reports the panic hook has BUILT (backtrace captured, message scrubbed) in this
/// process. Without consent it builds none: the check comes first.
pub fn hook_captures() -> u64 {
    CAPTURES.load(Ordering::SeqCst)
}

/// The text of a panic payload (`&str` or `String`), or a fixed placeholder.
pub fn payload_text(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s
    } else {
        "<non-string panic payload>"
    }
}

/// Install the reporting panic hook in front of the current one. On a panic it writes one
/// scrubbed report to `spool` (never the network) ONLY if the user has opted in at that moment,
/// then runs the previous hook, so the usual stderr message and any abort behaviour are
/// unchanged.
pub fn install_panic_hook(
    spool: CrashSpool,
    process: Process,
    app_version: &'static str,
    scrub: ScrubContext,
) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Consent FIRST: without it nothing is captured, scrubbed or written.
        let consented = spool.dir().parent().is_some_and(reports_enabled);
        if consented {
            if let Some(_guard) = HookGuard::enter() {
                CAPTURES.fetch_add(1, Ordering::SeqCst);
                let location = info.location().map(|l| (l.file(), l.line()));
                let backtrace = Backtrace::force_capture().to_string();
                let report = CrashReport::panic(
                    process,
                    app_version,
                    payload_text(info.payload()),
                    location,
                    &backtrace,
                    &scrub,
                );
                let _ = spool.write(&report);
            }
        }
        previous(info);
    }));
}
