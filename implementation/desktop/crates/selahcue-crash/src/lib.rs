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
    /// (needle, marker), longest needle first. Needles are matched ignoring ASCII case.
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

    /// Read the home directory, user name and computer name of this machine.
    pub fn from_env() -> Self {
        let var = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| std::env::var(n).ok().filter(|v| !v.trim().is_empty()))
        };
        let mut host = var(&["COMPUTERNAME", "HOSTNAME"]);
        if host.is_none() {
            host = std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|h| h.trim().to_string())
                .filter(|h| !h.is_empty() && h.len() <= 255);
        }
        ScrubContext::new(
            var(&["HOME", "USERPROFILE"]),
            var(&["USER", "USERNAME", "LOGNAME"]),
            host,
        )
    }
}

fn cap_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// Replace every double-quoted and backticked span (quotes included) with `"<redacted>"`. An
/// unterminated quote redacts to the end: the safe reading of a truncated `Debug` string.
fn redact_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '"' || c == '`' {
            let close = c;
            let mut escaped = false;
            for d in chars.by_ref() {
                if escaped {
                    escaped = false;
                } else if d == '\\' && close == '"' {
                    escaped = true;
                } else if d == close {
                    break;
                }
            }
            out.push('"');
            out.push_str(REDACTED);
            out.push('"');
        } else {
            out.push(c);
        }
    }
    out
}

/// Replace `needle` with `marker` everywhere in `text`, ignoring ASCII case.
fn replace_ignoring_case(text: &str, needle: &str, marker: &str) -> String {
    let lower_text = text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    while let Some(found) = lower_text[from..].find(&lower_needle) {
        let at = from + found;
        // ASCII lowering keeps byte offsets, and `find` returns a char boundary of the lowered
        // text, which is a boundary of the original too.
        out.push_str(&text[from..at]);
        out.push_str(marker);
        from = at + lower_needle.len();
    }
    out.push_str(&text[from..]);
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

/// The scrubber every free-text field goes through. See the module documentation for the rules.
pub fn scrub_text(text: &str, ctx: &ScrubContext) -> String {
    // Bound the work before doing any: only the first few kilobytes can survive the final cut.
    let bounded = cap_chars(text, MAX_MESSAGE_CHARS * 8);
    let mut out = redact_quoted(&bounded);
    for (needle, marker) in &ctx.needles {
        out = replace_ignoring_case(&out, needle, marker);
    }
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
            let mut bytes = Vec::new();
            let read = std::fs::File::open(&path)
                .and_then(|f| f.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes));
            let _ = std::fs::remove_file(&path);
            if read.is_err() || bytes.len() as u64 > MAX_REPORT_BYTES {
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

/// Send what is waiting. Re-reads consent from disk before every send (the first included), so a choice made
/// after start-up is honoured before anything leaves; without consent it deletes the spool and
/// sends nothing. `send(url, body)` returns whether the server accepted it. One attempt per
/// report: a report is gone from disk once taken, whether or not the send succeeded.
pub fn deliver_pending<F>(data_dir: &Path, dsn: &Dsn, environment: &str, mut send: F) -> usize
where
    F: FnMut(&str, &str) -> bool,
{
    let spool = CrashSpool::in_data_dir(data_dir);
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
        let entered = IN_HOOK.with(|f| !f.replace(true));
        if entered {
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
            let _ = spool.write_if_consented(&report);
            IN_HOOK.with(|f| f.set(false));
        }
        previous(info);
    }));
}
