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
fn quoted_content_is_removed_wholesale() {
    // What an `unwrap()` on a song, verse, plan item or transcript looks like.
    let msg = r#"called `Result::unwrap()` on an `Err` value: Parse { line: "Amazing grace, how sweet the sound", verse: "John 3:16 For God so loved" }"#;
    let out = scrub_text(msg, &ScrubContext::default());
    assert!(!out.contains("Amazing grace"), "{out}");
    assert!(!out.contains("so loved"), "{out}");
    assert!(
        out.contains("Parse { line: \"<redacted>\""),
        "positive control: structure stays, {out}"
    );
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
fn file_paths_are_removed_and_source_files_keep_only_their_name() {
    let msg = "open failed for C:\\Users\\someone\\Music\\Song.pptx and /srv/plans/easter.json at /build/crates/x/src/lib.rs:10:3, done";
    let out = scrub_text(msg, &ScrubContext::default());
    for leak in ["Users", "someone", "Song.pptx", "easter", "/srv", "/build"] {
        assert!(!out.contains(leak), "{leak} in {out}");
    }
    assert!(out.contains("lib.rs:10:3,"), "{out}");
    assert_eq!(out.matches("<path>").count(), 2, "{out}");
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
