//! The real panic hook, end to end: its own test binary because a panic hook is process-global.
//! One test, so no sibling can install a different hook underneath it.
#![allow(clippy::unwrap_used, clippy::unnecessary_literal_unwrap)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use selahcue_crash::*;

#[test]
fn a_panic_writes_one_scrubbed_report_and_still_runs_the_previous_hook() {
    let dir = std::env::temp_dir().join(format!("selahcue-crash-hook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let previous_ran = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&previous_ran);
    std::panic::set_hook(Box::new(move |_| flag.store(true, Ordering::SeqCst)));

    let scrub = ScrubContext::new(Some("/home/janedoe".into()), Some("janedoe".into()), None);
    install_panic_hook(
        CrashSpool::in_data_dir(&dir),
        Process::Operator,
        "9.9.9",
        scrub,
    );

    let lyric = String::from("Great is thy faithfulness");
    let result = std::panic::catch_unwind(|| {
        let parsed: Result<u32, String> = Err(lyric.clone());
        parsed.unwrap()
    });
    assert!(result.is_err());
    assert!(
        previous_ran.load(Ordering::SeqCst),
        "the previous hook must still run"
    );

    let spool = CrashSpool::in_data_dir(&dir);
    let reports = spool.take_all();
    assert_eq!(reports.len(), 1, "the hook must write exactly one report");
    let r = &reports[0];
    assert_eq!(
        (r.kind, r.process, r.app_version.as_str()),
        (CrashKind::Panic, Process::Operator, "9.9.9")
    );
    assert!(
        r.message.starts_with("called `Result::unwrap()`")
            || r.message.starts_with("called \"<redacted>\""),
        "{}",
        r.message
    );
    let text = serde_json::to_string(r).unwrap();
    assert!(!text.contains("faithfulness"), "{text}");
    assert!(!text.contains("janedoe"), "{text}");
    assert!(
        r.message.contains("test_panic_hook.rs:"),
        "the location keeps its file name: {}",
        r.message
    );
    let _ = std::panic::take_hook();
    std::fs::remove_dir_all(&dir).ok();
}
