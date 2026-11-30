//! selahcue-crash: scrubbing, the bounded spool, the opt-out, the send gate and the Sentry
//! event (17tnw2bme8h). The panic hook itself is in `test_panic_hook.rs` (its own binary: a
//! panic hook is process-global).
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use selahcue_crash::*;

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "selahcue-crash-test-{}-{tag}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ctx() -> ScrubContext {
    ScrubContext::new(
        Some("/home/janedoe".into()),
        Some("janedoe".into()),
        Some("FOH-MacBook".into()),
    )
}

const BACKTRACE: &str = "   0: std::backtrace_rs::backtrace::libunwind::trace
             at /rustc/abc/library/std/src/../../backtrace/src/backtrace/libunwind.rs:116:5
   1: std::backtrace::Backtrace::create
   2: selahcue_crash::install_panic_hook::{{closure}}
   3: std::panicking::rust_panic_with_hook
   4: core::panicking::panic_fmt
   5: selahcue_desktop::App::go_live::h0123456789abcdef
             at /home/janedoe/src/selahcue/implementation/desktop/crates/selahcue-desktop/src/main.rs:1234:9
   6: selahcue_desktop::main
             at C:\\Users\\janedoe\\code\\selahcue\\crates\\selahcue-desktop\\src\\main.rs:40:5
   7: std::rt::lang_start
";

fn report(i: u32) -> CrashReport {
    CrashReport::panic(
        Process::Output,
        "1.2.3",
        &format!("panic number {i}"),
        Some(("crates/selahcue-desktop/src/main.rs", 10)),
        BACKTRACE,
        &ctx(),
    )
}

// --- scrubbing ---------------------------------------------------------------------------------

#[test]
fn quoted_content_is_removed_wholesale_and_std_code_spans_are_kept() {
    // What an `unwrap()` on a song, verse, plan item or transcript looks like.
    let msg = r#"called `Result::unwrap()` on an `Err` value: Parse { line: "Amazing grace, how sweet the sound", verse: "John 3:16 For God so loved" }"#;
    let out = scrub_text(msg, &ScrubContext::default());
    assert_eq!(
        out,
        r#"called `Result::unwrap()` on an `Err` value: Parse { line: "<redacted>", verse: "<redacted>" }"#
    );
}

#[test]
fn backticked_text_that_is_not_code_is_redacted() {
    let out = scrub_text(
        "bad slide `Amazing grace how sweet` and `x y`",
        &ScrubContext::default(),
    );
    assert_eq!(out, "bad slide \"<redacted>\" and \"<redacted>\"");
}

#[test]
fn an_unterminated_quote_redacts_to_the_end() {
    let out = scrub_text(
        "bad title: \"Sermon on grief for the Smith family",
        &ScrubContext::default(),
    );
    assert_eq!(out, "bad title: \"<redacted>\"");
}

#[test]
fn home_user_and_host_names_are_removed_ignoring_case() {
    let msg = "user JaneDoe on foh-macbook could not lock /HOME/janedoe/.config";
    let out = scrub_text(msg, &ctx());
    let lower = out.to_lowercase();
    assert!(!lower.contains("janedoe"), "{out}");
    assert!(!lower.contains("foh-macbook"), "{out}");
    assert!(out.contains("<user>") && out.contains("<host>"), "{out}");
}

#[test]
fn non_ascii_names_are_removed_ignoring_case() {
    let ctx = ScrubContext::new(None, Some("jörg".into()), Some("Église-FOH".into()));
    let out = scrub_text("JÖRG on ÉGLISE-foh failed; Jörg retried", &ctx);
    assert_eq!(out, "<user> on <host> failed; <user> retried");
}

#[test]
fn file_paths_are_removed_and_source_files_keep_only_their_name() {
    let out = scrub_text(
        "panicked at /build/crates/x/src/lib.rs:10:3 because /srv/plans/easter.json failed",
        &ScrubContext::default(),
    );
    assert_eq!(out, "panicked at lib.rs:10:3 because <path>");
}

#[test]
fn relative_paths_and_urls_are_removed() {
    let out = scrub_text(
        "load songs/easter/he-is-risen.pro from https://church.example/plans?id=7 at crates/x/src/lib.rs:3",
        &ScrubContext::default(),
    );
    assert_eq!(out, "load <path> from <path> at lib.rs:3");
}

#[test]
fn paths_with_spaces_are_removed_whole() {
    let cases = [
        (
            "open C:\\Users\\Jane Doe\\Music\\Amazing Grace.mp3 failed",
            "open <path>",
        ),
        (
            "copy (\\\\FOH-PC\\Shared Songs\\Easter Morning.pro) failed",
            "copy (<path>) failed",
        ),
        (
            "missing /Volumes/USB Drive/Easter Sunday/Order of Service.pdf, skipped",
            "missing <path>, skipped",
        ),
        (
            "save ~/Documents/Sermon Notes.docx; retry",
            "save <path>; retry",
        ),
        ("drive D:/Media Library/Hymn 23.mov", "drive <path>"),
    ];
    for (input, want) in cases {
        let out = scrub_text(input, &ScrubContext::default());
        assert_eq!(out, want, "for {input}");
    }
}

#[test]
fn a_home_directory_path_with_spaces_is_removed_whole() {
    let ctx = ScrubContext::new(Some("/Users/Jane Doe".into()), None, None);
    let out = scrub_text("open /Users/Jane Doe/Music/Amazing Grace.mp3", &ctx);
    assert_eq!(out, "open <path>");
}

#[test]
fn bearer_tokens_are_removed() {
    let out = scrub_text(
        "request failed: Authorization: Bearer eyJhbGciOi.secret.sig (401)",
        &ScrubContext::default(),
    );
    assert_eq!(
        out,
        "request failed: Authorization: Bearer <redacted> (401)"
    );
    let lower = scrub_text("bearer abc123 refused", &ScrubContext::default());
    assert_eq!(lower, "bearer <redacted> refused");
}

#[test]
fn ip_addresses_with_and_without_ports_are_removed() {
    let cases = [
        ("connect to 203.0.113.9 failed", "connect to <ip> failed"),
        (
            "connect to 203.0.113.9:443 failed",
            "connect to <ip> failed",
        ),
        ("peer (192.168.1.20:5000), retry", "peer (<ip>), retry"),
        ("v6 2001:db8::7 down", "v6 <ip> down"),
        ("v6 [2001:db8::7]:8443 down", "v6 <ip> down"),
        ("loopback ::1.", "loopback <ip>."),
        ("addr=10.0.0.1 refused", "addr=<ip> refused"),
    ];
    for (input, want) in cases {
        assert_eq!(
            scrub_text(input, &ScrubContext::default()),
            want,
            "for {input}"
        );
    }
    // Positive control: times and versions are not addresses.
    let keep = "at 10:30:45 on v1.2 build";
    assert_eq!(scrub_text(keep, &ScrubContext::default()), keep);
}

#[test]
fn long_numeric_lists_are_removed() {
    // `Debug` of a `Vec<u8>` holding "Great is thy" is text in disguise.
    let out = scrub_text(
        "invalid utf-8: [71, 114, 101, 97, 116, 32, 105, 115, 32, 116, 104, 121] at 3",
        &ScrubContext::default(),
    );
    assert_eq!(out, "invalid utf-8: [<bytes>] at 3");
    // Positive control: a short list stays.
    let keep = "sizes [1, 2, 3] ok";
    assert_eq!(scrub_text(keep, &ScrubContext::default()), keep);
}

#[test]
fn the_input_is_bounded_before_any_scrubbing() {
    // A quote that only closes far beyond the pre-bound: with the bound it is unterminated (so
    // everything after it is redacted); without it, the text after the close would survive.
    let msg = format!(
        "{}\"{}\" LEAK after a long quote",
        "a".repeat(10),
        "b".repeat(SCRUB_INPUT_CHARS)
    );
    let out = scrub_text(&msg, &ScrubContext::default());
    assert_eq!(out, format!("{}\"<redacted>\"", "a".repeat(10)));
}

#[test]
fn emails_are_removed() {
    let out = scrub_text(
        "licence for (pastor@church.example) refused",
        &ScrubContext::default(),
    );
    assert_eq!(out, "licence for (<email>) refused");
}

#[test]
fn ordinary_panic_text_is_kept() {
    let msg = "index out of bounds: the len is 3 but the index is 5";
    assert_eq!(scrub_text(msg, &ctx()), msg);
}

#[test]
fn messages_are_capped() {
    let out = scrub_text(&"x".repeat(100_000), &ScrubContext::default());
    assert!(out.chars().count() <= MAX_MESSAGE_CHARS + 1);
}

#[test]
fn backtraces_keep_function_and_file_name_only() {
    let frames = parse_backtrace(BACKTRACE);
    assert_eq!(
        frames[0].function, "selahcue_desktop::App::go_live",
        "machinery dropped, hash stripped"
    );
    assert_eq!(frames[0].file.as_deref(), Some("main.rs"));
    assert_eq!(frames[0].line, Some(1234));
    assert_eq!(frames[1].file.as_deref(), Some("main.rs"));
    let all = format!("{frames:?}");
    assert!(
        !all.contains("janedoe") && !all.contains("Users") && !all.contains("home"),
        "{all}"
    );
}

#[test]
fn a_panic_report_holds_only_scrubbed_text() {
    let r = CrashReport::panic(
        Process::Operator,
        "1.0.0",
        "failed to save \"Holy Week plan\" for janedoe@church.example",
        Some((
            "/home/janedoe/src/selahcue/crates/selahcue-operator/src/main.rs",
            77,
        )),
        BACKTRACE,
        &ctx(),
    );
    let text = serde_json::to_string(&r).unwrap();
    for leak in ["Holy Week", "janedoe", "church.example", "/home"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    assert!(r.message.ends_with("(at main.rs:77)"), "{}", r.message);
    assert_eq!(r.kind, CrashKind::Panic);
}

// --- the spool: bounded --------------------------------------------------------------------------

#[test]
fn the_spool_refuses_writes_beyond_its_cap() {
    const _: () = assert!(MAX_PENDING_REPORTS < 20);
    let dir = temp_dir("cap");
    let spool = CrashSpool::in_data_dir(&dir);
    for i in 0..MAX_PENDING_REPORTS {
        assert!(
            spool.write(&report(i as u32)).unwrap(),
            "positive control: write {i} under the cap must land"
        );
    }
    for i in 0..5 {
        assert!(
            !spool.write(&report(100 + i)).unwrap(),
            "a write over the cap must be refused"
        );
    }
    let files = std::fs::read_dir(spool.dir()).unwrap().count();
    assert_eq!(
        files, MAX_PENDING_REPORTS,
        "the spool directory must hold exactly the cap"
    );
    let taken = spool.take_all();
    assert_eq!(taken.len(), MAX_PENDING_REPORTS);
    assert!(taken.iter().all(|r| r.message.starts_with("panic number ")
        && r.message.split(' ').nth(2).unwrap().parse::<u32>().unwrap() < 100));
    assert_eq!(spool.pending_count(), 0, "take_all removes what it takes");
}

#[test]
fn take_all_reads_at_most_the_cap_whatever_is_on_disk() {
    let dir = temp_dir("planted");
    let spool = CrashSpool::in_data_dir(&dir);
    std::fs::create_dir_all(spool.dir()).unwrap();
    let body = serde_json::to_string(&report(1)).unwrap();
    for i in 0..20 {
        std::fs::write(spool.dir().join(format!("planted-{i}.json")), &body).unwrap();
    }
    let taken = spool.take_all();
    assert_eq!(
        taken.len(),
        MAX_PENDING_REPORTS,
        "one pass must read the cap, no more"
    );
    let left = std::fs::read_dir(spool.dir()).unwrap().count();
    assert_eq!(left, 20 - MAX_PENDING_REPORTS);
}

#[test]
fn an_oversized_or_foreign_file_is_dropped_unread() {
    let dir = temp_dir("oversize");
    let spool = CrashSpool::in_data_dir(&dir);
    std::fs::create_dir_all(spool.dir()).unwrap();
    // A valid report padded past the cap with trailing whitespace (still valid JSON).
    let mut big = serde_json::to_string(&report(1)).unwrap();
    big.push_str(&" ".repeat(MAX_REPORT_BYTES as usize));
    std::fs::write(spool.dir().join("big.json"), big).unwrap();
    std::fs::write(spool.dir().join("junk.json"), "{\"user\":\"x\"}").unwrap();
    std::fs::write(
        spool.dir().join("good.json"),
        serde_json::to_string(&report(2)).unwrap(),
    )
    .unwrap();
    let taken = spool.take_all();
    assert_eq!(
        taken.len(),
        1,
        "positive control: the good report is still read"
    );
    assert_eq!(taken[0].message, report(2).message);
    assert_eq!(spool.pending_count(), 0);
}

#[test]
fn a_huge_report_is_shrunk_to_fit() {
    let dir = temp_dir("shrink");
    let spool = CrashSpool::in_data_dir(&dir);
    let mut r = report(1);
    r.frames = (0..MAX_FRAMES * 4)
        .map(|i| Frame {
            function: format!("selahcue_x::{}", "f".repeat(150)),
            file: Some(format!("f{i}.rs")),
            line: Some(1),
        })
        .collect();
    assert!(spool.write(&r).unwrap());
    let len = std::fs::read_dir(spool.dir())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .metadata()
        .unwrap()
        .len();
    assert!(len <= MAX_REPORT_BYTES, "{len}");
}

// --- consent (opt-in, ADR-0011) and delivery ------------------------------------------------------

#[test]
fn reports_are_off_by_default_and_the_opt_in_persists() {
    let dir = temp_dir("consent");
    assert!(
        !reports_enabled(&dir),
        "no choice yet must mean OFF (ADR-0011: opt-in only)"
    );
    set_reports_enabled(&dir, true).unwrap();
    assert!(reports_enabled(&dir), "an explicit opt-in turns reports on");
    assert!(
        reports_enabled(&dir),
        "and it persists: a second read (a later launch) still sees it"
    );
    set_reports_enabled(&dir, false).unwrap();
    assert!(!reports_enabled(&dir), "a stored opt-out is off");
    assert!(
        dir.join(CONSENT_FILE_NAME).exists(),
        "the opt-out is stored, not just forgotten"
    );
}

#[test]
fn only_the_exact_consent_content_counts_as_consent() {
    let dir = temp_dir("consent-junk");
    for junk in [
        "",
        "enabled",
        "ENABLED\n",
        "enabled\nextra",
        "1\n",
        "true\n",
    ] {
        std::fs::write(dir.join(CONSENT_FILE_NAME), junk).unwrap();
        assert!(!reports_enabled(&dir), "{junk:?} must not count as consent");
    }
    std::fs::write(dir.join(CONSENT_FILE_NAME), CONSENT_ON).unwrap();
    assert!(
        reports_enabled(&dir),
        "positive control: the exact content does"
    );
}

#[test]
fn opting_out_deletes_waiting_reports() {
    let dir = temp_dir("optout-clear");
    set_reports_enabled(&dir, true).unwrap();
    let spool = CrashSpool::in_data_dir(&dir);
    spool.write(&report(1)).unwrap();
    assert_eq!(spool.pending_count(), 1);
    set_reports_enabled(&dir, false).unwrap();
    assert_eq!(spool.pending_count(), 0);
}

#[test]
fn nothing_is_collected_without_consent() {
    let dir = temp_dir("collect");
    let spool = CrashSpool::in_data_dir(&dir);
    assert!(
        !spool.write_if_consented(&report(1)).unwrap(),
        "no choice: nothing written"
    );
    set_reports_enabled(&dir, false).unwrap();
    assert!(
        !spool.write_if_consented(&report(2)).unwrap(),
        "stored opt-out: nothing written"
    );
    assert_eq!(spool.pending_count(), 0);
    set_reports_enabled(&dir, true).unwrap();
    assert!(
        spool.write_if_consented(&report(3)).unwrap(),
        "positive control: opted in, written"
    );
    assert_eq!(spool.pending_count(), 1);
}

fn dsn() -> Dsn {
    Dsn::parse("https://abc123@o1.ingest.example.invalid/42").unwrap()
}

/// Plant reports directly (as a stale spool from an older build, or a race, would) and try to
/// deliver: returns how many sends happened and how many reports are left.
fn deliver_with_planted_reports(dir: &std::path::Path) -> (usize, usize) {
    let spool = CrashSpool::in_data_dir(dir);
    spool.write(&report(1)).unwrap();
    spool.write(&report(2)).unwrap();
    let sends = Cell::new(0);
    deliver_pending(dir, &dsn(), "production", |_, _| {
        sends.set(sends.get() + 1);
        true
    });
    (sends.get(), spool.pending_count())
}

#[test]
fn no_choice_at_all_sends_nothing_and_deletes_the_spool() {
    let dir = temp_dir("deliver-none");
    assert_eq!(deliver_with_planted_reports(&dir), (0, 0));
}

#[test]
fn a_stored_opt_out_sends_nothing_and_deletes_the_spool() {
    let dir = temp_dir("deliver-off");
    set_reports_enabled(&dir, true).unwrap();
    set_reports_enabled(&dir, false).unwrap();
    assert_eq!(deliver_with_planted_reports(&dir), (0, 0));
}

#[test]
fn reports_are_sent_only_after_opt_in() {
    let dir = temp_dir("deliver-on");
    set_reports_enabled(&dir, true).unwrap();
    assert_eq!(
        deliver_with_planted_reports(&dir),
        (2, 0),
        "opted in: both reports sent once"
    );
}

#[test]
fn an_opted_in_user_sends_each_report_once_to_the_envelope_endpoint() {
    let dir = temp_dir("deliver-url");
    set_reports_enabled(&dir, true).unwrap();
    let spool = CrashSpool::in_data_dir(&dir);
    spool.write(&report(1)).unwrap();
    spool
        .write(&CrashReport::crash_loop(Process::Output, "1.2.3", 3))
        .unwrap();
    let mut urls = Vec::new();
    let n = deliver_pending(&dir, &dsn(), "production", |url, body| {
        urls.push(url.to_string());
        assert!(
            body.lines().count() == 3,
            "envelope header, item header, event"
        );
        true
    });
    assert_eq!(n, 2);
    assert!(urls.iter().all(|u| u == "https://o1.ingest.example.invalid/api/42/envelope/?sentry_key=abc123&sentry_version=7&sentry_client=selahcue-crash/0.1.0"));
    assert_eq!(
        deliver_pending(&dir, &dsn(), "production", |_, _| true),
        0,
        "nothing is sent twice"
    );
}

#[test]
fn an_opt_out_during_delivery_stops_the_next_send() {
    let dir = temp_dir("deliver-mid");
    set_reports_enabled(&dir, true).unwrap();
    let spool = CrashSpool::in_data_dir(&dir);
    for i in 0..3 {
        spool.write(&report(i)).unwrap();
    }
    let sends = Cell::new(0);
    deliver_pending(&dir, &dsn(), "production", |_, _| {
        sends.set(sends.get() + 1);
        set_reports_enabled(&dir, false).unwrap();
        true
    });
    assert_eq!(sends.get(), 1);
}

#[test]
fn the_send_gate_needs_a_dsn_a_release_build_and_consent() {
    let good = Some("https://abc123@o1.ingest.example.invalid/42");
    assert_eq!(send_gate(good, false, true), Ok(dsn()));
    assert_eq!(send_gate(None, false, true), Err(Off::NotInBuild));
    assert_eq!(send_gate(Some("  "), false, true), Err(Off::NotInBuild));
    assert_eq!(send_gate(good, true, true), Err(Off::DebugBuild));
    assert_eq!(send_gate(good, false, false), Err(Off::NotOptedIn));
    assert_eq!(
        send_gate(Some("http://abc@h/1"), false, true),
        Err(Off::BadDsn)
    );
}

#[test]
fn dsns_are_parsed_strictly() {
    assert!(Dsn::parse("https://k1@sentry.example.com/prefix/7")
        .unwrap()
        .envelope_url()
        .starts_with("https://sentry.example.com/prefix/api/7/envelope/?sentry_key=k1&"));
    for bad in [
        "",
        "http://k@h/1",
        "https://h/1",
        "https://k@h/",
        "https://k@h/abc",
        "https://k!@h/1",
        "https://k@h?x/1",
    ] {
        assert_eq!(Dsn::parse(bad), None, "{bad}");
    }
}

// --- the Sentry event: allowlist -----------------------------------------------------------------

#[test]
fn the_event_carries_only_the_allowlisted_fields() {
    let r = report(9);
    let event = sentry_event(&r, "production", "00112233445566778899aabbccddeeff");
    let mut keys: Vec<_> = event.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "contexts",
            "environment",
            "event_id",
            "exception",
            "level",
            "logger",
            "platform",
            "release",
            "tags",
            "timestamp"
        ]
    );
    assert_eq!(event["release"], "selahcue-desktop@1.2.3");
    assert_eq!(event["tags"]["process"], "output");
    assert_eq!(event["exception"]["values"][0]["value"], r.message.as_str());
    let frames = event["exception"]["values"][0]["stacktrace"]["frames"]
        .as_array()
        .unwrap();
    assert_eq!(
        frames.last().unwrap()["function"],
        "selahcue_desktop::App::go_live",
        "innermost frame last"
    );
    assert_eq!(frames.last().unwrap()["in_app"], true);
}

#[test]
fn the_envelope_contains_no_machine_or_user_data() {
    let r = CrashReport::panic(
        Process::Operator,
        "1.0.0",
        "could not open /home/janedoe/Documents/Easter.selahcue for janedoe on FOH-MacBook: \"He is risen\"",
        None,
        BACKTRACE,
        &ctx(),
    );
    let body = envelope(&r, "production");
    for leak in [
        "janedoe",
        "FOH-MacBook",
        "foh-macbook",
        "Easter",
        "He is risen",
        "/home",
        "Documents",
    ] {
        assert!(!body.contains(leak), "{leak} in {body}");
    }
    assert!(body.contains("could not open"), "positive control");
}

#[test]
fn a_crash_loop_report_has_fixed_text() {
    let r = CrashReport::crash_loop(Process::Output, "1.2.3", 4);
    assert_eq!(r.kind, CrashKind::CrashLoop { rapid_launches: 4 });
    assert_eq!(
        r.message,
        "4 unstable launches inside the crash-loop window"
    );
    let event = sentry_event(&r, "production", "x");
    assert_eq!(event["level"], "error");
    assert!(event["exception"]["values"][0].get("stacktrace").is_none());
}

// --- review round 1 (M1, L1, L4): bounds and guards that were previously untested -------------

/// A reader of `left` bytes that counts how many were actually pulled from it.
struct CountingReader<'a> {
    left: usize,
    pulled: &'a Cell<usize>,
}

impl std::io::Read for CountingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(self.left);
        buf[..n].fill(b' ');
        self.left -= n;
        self.pulled.set(self.pulled.get() + n);
        Ok(n)
    }
}

#[test]
fn a_report_read_never_pulls_more_than_the_cap_plus_one_byte() {
    let pulled = Cell::new(0);
    let huge = (MAX_REPORT_BYTES as usize) * 16;
    let bytes = read_report_bytes(CountingReader {
        left: huge,
        pulled: &pulled,
    })
    .unwrap();
    assert_eq!(bytes.len() as u64, MAX_REPORT_BYTES + 1);
    assert!(
        pulled.get() as u64 <= MAX_REPORT_BYTES + 1,
        "pulled {} bytes from a {huge}-byte source; the read is not bounded",
        pulled.get()
    );
    // Positive control: a small source is read whole.
    let small = Cell::new(0);
    let bytes = read_report_bytes(CountingReader {
        left: 10,
        pulled: &small,
    })
    .unwrap();
    assert_eq!((bytes.len(), small.get()), (10, 10));
}

#[test]
fn directories_named_like_reports_do_not_count_against_the_cap() {
    let dir = temp_dir("dirs");
    let spool = CrashSpool::in_data_dir(&dir);
    std::fs::create_dir_all(spool.dir()).unwrap();
    for i in 0..MAX_PENDING_REPORTS {
        std::fs::create_dir_all(spool.dir().join(format!("squat-{i}.json"))).unwrap();
    }
    assert_eq!(spool.pending_count(), 0, "directories are not reports");
    assert!(spool.write(&report(1)).unwrap(), "a real report still fits");
    assert_eq!(spool.take_all().len(), 1);
}

#[cfg(unix)]
#[test]
fn a_symlinked_report_is_never_read_or_followed() {
    let dir = temp_dir("symreport");
    let outside = temp_dir("symreport-target");
    let target = outside.join("victim.json");
    std::fs::write(&target, serde_json::to_string(&report(7)).unwrap()).unwrap();
    let spool = CrashSpool::in_data_dir(&dir);
    std::fs::create_dir_all(spool.dir()).unwrap();
    std::os::unix::fs::symlink(&target, spool.dir().join("link.json")).unwrap();
    assert!(
        spool.take_all().is_empty(),
        "a symlink must not be read as a report"
    );
    assert!(target.exists(), "and its target must not be touched");
}

#[cfg(unix)]
#[test]
fn a_symlinked_consent_file_is_not_consent() {
    let dir = temp_dir("symconsent");
    let outside = temp_dir("symconsent-target");
    std::fs::write(outside.join("c"), CONSENT_ON).unwrap();
    std::os::unix::fs::symlink(outside.join("c"), dir.join(CONSENT_FILE_NAME)).unwrap();
    assert!(
        !reports_enabled(&dir),
        "a symlink means off, even to an 'enabled' file"
    );
    // Positive control: the same content as a regular file is consent.
    std::fs::remove_file(dir.join(CONSENT_FILE_NAME)).unwrap();
    std::fs::write(dir.join(CONSENT_FILE_NAME), CONSENT_ON).unwrap();
    assert!(reports_enabled(&dir));
}

#[test]
fn the_hook_guard_refuses_reentry_on_the_same_thread() {
    let outer = HookGuard::enter();
    assert!(
        outer.is_some(),
        "positive control: the first entry is allowed"
    );
    assert!(
        HookGuard::enter().is_none(),
        "a nested entry must be refused"
    );
    drop(outer);
    assert!(
        HookGuard::enter().is_some(),
        "and allowed again once the first ends"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn the_system_host_name_is_read_from_the_operating_system() {
    let kernel = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
    assert_eq!(system_host_name().as_deref(), Some(kernel.trim()));
}

#[test]
fn sends_are_capped_per_day() {
    const _: () = assert!(MAX_SENDS_PER_DAY < MAX_PENDING_REPORTS as u32);
    let dir = temp_dir("budget");
    set_reports_enabled(&dir, true).unwrap();
    let spool = CrashSpool::in_data_dir(&dir);
    let fill = || {
        for i in 0..MAX_PENDING_REPORTS {
            spool.write(&report(i as u32)).unwrap();
        }
    };
    let day = 20_000 * 86_400;
    let sends = Cell::new(0);
    let count = |now| {
        sends.set(0);
        deliver_pending_at(&dir, &dsn(), "production", now, |_, _| {
            sends.set(sends.get() + 1);
            true
        });
        sends.get()
    };
    fill();
    assert_eq!(
        count(day),
        MAX_SENDS_PER_DAY as usize,
        "the first day sends the budget"
    );
    assert_eq!(
        spool.pending_count(),
        0,
        "reports over the budget are dropped, not kept"
    );
    fill();
    assert_eq!(count(day + 3_600), 0, "the same day sends nothing more");
    fill();
    assert_eq!(
        count(day + 86_400),
        MAX_SENDS_PER_DAY as usize,
        "the next day has a fresh budget"
    );
}
