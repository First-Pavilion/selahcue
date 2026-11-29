//! Integration tests for `transcript_repo::merge` (17tnw2bm3y3): folding a transcript that was
//! split by a listening interruption (B) back into the one before it (A). Public API only.
//!
//! Every refusal test asserts a FULL snapshot of every transcript-related table before and after,
//! so a refusal that half-ran (moved some rows, then bailed) cannot pass.

#![allow(clippy::unwrap_used)]

use selahcue_data::sermon_note_repo::{self, NewSermonNote};
use selahcue_data::transcript_repo::{self, MergeOutcome, NewTranscript};
use selahcue_data::{DataError, Database};

const T0: i64 = 1_757_150_000_000;

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

fn new_transcript(label: &str, started_at_ms: i64) -> NewTranscript {
    NewTranscript {
        label: label.into(),
        provider: "manual".into(),
        plan_id: None,
        started_at_ms,
    }
}

fn note(transcript_id: i64, title: &str, created_at_ms: i64) -> NewSermonNote {
    NewSermonNote {
        transcript_id,
        title: title.into(),
        summary: None,
        sections_json: "[]".into(),
        scriptures_json: "[]".into(),
        ai_generated: true,
        disclosure: Some("AI-generated.".into()),
        provider: "SelahCue AI".into(),
        model: None,
        created_at_ms,
    }
}

/// A: started at T0, two segments, ended at T0+60s.
/// B: started at T0+90s (30s of silence after A ended), two segments, ended at T0+150s.
struct Pair {
    a: i64,
    b: i64,
    a_segs: [i64; 2],
    b_segs: [i64; 2],
}

fn seed_pair(db: &Database) -> Pair {
    let a = transcript_repo::create(db, &new_transcript("Sunday — part 1", T0)).unwrap();
    let a0 = transcript_repo::append_segment(db, a, 0, 900, "a zero").unwrap();
    let a1 = transcript_repo::append_segment(db, a, 1_000, 1_900, "a one").unwrap();
    transcript_repo::end(db, a, T0 + 60_000).unwrap();

    let b = transcript_repo::create(db, &new_transcript("Sunday — part 2", T0 + 90_000)).unwrap();
    let b0 = transcript_repo::append_segment(db, b, 0, 800, "b zero").unwrap();
    let b1 = transcript_repo::append_segment(db, b, 2_000, 2_500, "b one").unwrap();
    transcript_repo::end(db, b, T0 + 150_000).unwrap();
    Pair {
        a,
        b,
        a_segs: [a0, a1],
        b_segs: [b0, b1],
    }
}

/// Every row of every transcript-related table, as text, in a stable order.
fn snapshot(db: &Database) -> Vec<String> {
    let queries = [
        "SELECT 'transcript', id, label, provider, plan_id, started_at, ended_at FROM transcript ORDER BY id",
        "SELECT 'segment', id, transcript_id, ord, start_ms, end_ms, text FROM transcript_segment ORDER BY id",
        "SELECT 'correction', id, segment_id, corrected_text, corrected_at FROM transcript_correction ORDER BY id",
        "SELECT 'detection', id, transcript_id, segment_id, reference, confidence FROM detection ORDER BY id",
        "SELECT 'note', id, transcript_id, title, created_at FROM sermon_note ORDER BY id",
        "SELECT 'gap', id, transcript_id, after_ord, gap_ms, merged_at FROM transcript_gap ORDER BY id",
    ];
    let mut out = Vec::new();
    for q in queries {
        let mut stmt = db.conn().prepare(q).unwrap();
        let cols = stmt.column_count();
        let rows = stmt
            .query_map([], |r| {
                let mut cells = Vec::with_capacity(cols);
                for i in 0..cols {
                    let v: rusqlite::types::Value = r.get(i)?;
                    cells.push(format!("{v:?}"));
                }
                Ok(cells.join("|"))
            })
            .unwrap();
        for row in rows {
            out.push(row.unwrap());
        }
    }
    out
}

fn assert_refused_unchanged(db: &Database, into: i64, from: i64) -> DataError {
    let before = snapshot(db);
    let err = transcript_repo::merge(db, into, from, T0 + 999_000).unwrap_err();
    assert_eq!(snapshot(db), before, "a refused merge must change nothing");
    err
}

// --- The merged transcript ---------------------------------------------------------------

#[test]
fn merge_appends_b_segments_after_a_with_times_rebased_by_the_real_clock_gap() {
    let db = db();
    let p = seed_pair(&db);

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();
    let texts: Vec<&str> = a.segments.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["a zero", "a one", "b zero", "b one"]);
    // B started 90s after A, so B's session-relative times move forward by 90_000 ms.
    let times: Vec<(u64, u64)> = a.segments.iter().map(|s| (s.start_ms, s.end_ms)).collect();
    assert_eq!(
        times,
        [(0, 900), (1_000, 1_900), (90_000, 90_800), (92_000, 92_500)]
    );
}

#[test]
fn merge_keeps_segment_ids_so_corrections_follow_their_segments() {
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::correct_segment(&db, p.b_segs[1], "b one, corrected", T0 + 200_000).unwrap();

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();
    let ids: Vec<u64> = a.segments.iter().map(|s| s.id).collect();
    let expected: Vec<u64> = p
        .a_segs
        .iter()
        .chain(p.b_segs.iter())
        .map(|&i| i as u64)
        .collect();
    assert_eq!(ids, expected, "segment ids are preserved, not copied");
    assert_eq!(a.corrections.len(), 1);
    assert_eq!(a.corrections[0].segment_id, p.b_segs[1]);
    assert_eq!(a.corrections[0].corrected_text, "b one, corrected");
}

#[test]
fn merge_moves_detections_including_one_with_no_known_segment() {
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::append_detection(&db, p.a, Some(p.a_segs[0]), "John 3:16", 90).unwrap();
    transcript_repo::append_detection(&db, p.b, Some(p.b_segs[0]), "Psalm 23:1", 80).unwrap();
    transcript_repo::append_detection(&db, p.b, None, "Romans 8:28", 70).unwrap();

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();
    let refs: Vec<&str> = a.detections.iter().map(|d| d.reference.as_str()).collect();
    assert_eq!(refs, ["John 3:16", "Psalm 23:1", "Romans 8:28"]);
    assert_eq!(a.detections[1].source_segment, p.b_segs[0] as u64);
}

#[test]
fn merge_takes_b_end_time_and_removes_b() {
    let db = db();
    let p = seed_pair(&db);

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();
    assert_eq!(a.ended_at_ms, Some(T0 + 150_000));
    assert_eq!(a.label, "Sunday — part 1", "A keeps its own label");
    assert!(matches!(
        transcript_repo::load(&db, p.b),
        Err(DataError::NotFound)
    ));
    let listed: Vec<i64> = transcript_repo::list(&db)
        .unwrap()
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(listed, [p.a]);
}

#[test]
fn merge_records_one_gap_where_listening_was_off() {
    let db = db();
    let p = seed_pair(&db);

    let outcome = transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    // A ended at T0+60s, B started at T0+90s: listening was off for 30s.
    assert_eq!(
        outcome,
        MergeOutcome {
            gap_ms: 30_000,
            moved_segments: 2,
            discarded_note: false,
        }
    );
    let a = transcript_repo::load(&db, p.a).unwrap();
    assert_eq!(a.gaps.len(), 1);
    assert_eq!(
        a.gaps[0].before_segment_id,
        Some(p.b_segs[0] as u64),
        "the marker sits before B's first segment"
    );
    assert_eq!(a.gaps[0].gap_ms, 30_000);
    assert_eq!(a.gaps[0].merged_at_ms, T0 + 500_000);
}

#[test]
fn merge_continues_ord_after_a_sparse_high_water_mark() {
    // A's ords may have holes; B's segments must land after A's HIGHEST ord, never collide.
    let db = db();
    let p = seed_pair(&db);
    db.conn()
        .execute(
            "UPDATE transcript_segment SET ord = 40 WHERE id = ?1",
            [p.a_segs[1]],
        )
        .unwrap();

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();
    let texts: Vec<&str> = a.segments.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["a zero", "a one", "b zero", "b one"]);
    // And A can still be appended to afterwards without a UNIQUE(transcript_id, ord) clash.
    transcript_repo::append_segment(&db, p.a, 99_000, 99_500, "after merge").unwrap();
}

#[test]
fn merge_of_an_empty_b_records_no_gap() {
    let db = db();
    let a = transcript_repo::create(&db, &new_transcript("A", T0)).unwrap();
    transcript_repo::append_segment(&db, a, 0, 900, "a zero").unwrap();
    transcript_repo::end(&db, a, T0 + 60_000).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", T0 + 70_000)).unwrap();
    transcript_repo::end(&db, b, T0 + 71_000).unwrap();

    let outcome = transcript_repo::merge(&db, a, b, T0 + 500_000).unwrap();

    assert_eq!(outcome.moved_segments, 0);
    let detail = transcript_repo::load(&db, a).unwrap();
    assert_eq!(detail.segments.len(), 1);
    // Nothing was added, so there is no seam to mark and A's notes still cover everything
    // (a gap row here would flag them partial, and would collide with a later merge's marker).
    assert!(detail.gaps.is_empty());
}

#[test]
fn a_negative_clock_gap_is_recorded_as_zero() {
    // B started before A's recorded end (clock skew, or A's end was stamped late).
    let db = db();
    let a = transcript_repo::create(&db, &new_transcript("A", T0)).unwrap();
    transcript_repo::end(&db, a, T0 + 60_000).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", T0 + 50_000)).unwrap();
    transcript_repo::end(&db, b, T0 + 80_000).unwrap();

    let outcome = transcript_repo::merge(&db, a, b, T0 + 500_000).unwrap();
    assert_eq!(outcome.gap_ms, 0);
}

#[test]
fn deleting_the_merged_transcript_removes_its_gaps() {
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    transcript_repo::delete(&db, p.a).unwrap();

    let gaps: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM transcript_gap", [], |r| r.get(0))
        .unwrap();
    assert_eq!(gaps, 0);
}

#[test]
fn a_transcript_that_was_never_merged_has_no_gaps() {
    let db = db();
    let p = seed_pair(&db);
    assert!(transcript_repo::load(&db, p.a).unwrap().gaps.is_empty());
}

// --- Sermon notes ------------------------------------------------------------------------

#[test]
fn merge_keeps_a_note_and_discards_b_note() {
    let db = db();
    let p = seed_pair(&db);
    sermon_note_repo::create(&db, &note(p.a, "A notes", T0 + 61_000)).unwrap();
    sermon_note_repo::create(&db, &note(p.b, "B notes", T0 + 151_000)).unwrap();

    let outcome = transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    assert!(outcome.discarded_note);
    let a_note = sermon_note_repo::find_by_transcript(&db, p.a)
        .unwrap()
        .unwrap();
    assert_eq!(a_note.title, "A notes");
    // B's note is gone as a ROW, not merely detached (the schema's ON DELETE SET NULL floor
    // would otherwise leave it behind with transcript_id = NULL).
    let notes: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM sermon_note", [], |r| r.get(0))
        .unwrap();
    assert_eq!(notes, 1);
}

#[test]
fn merge_discards_b_note_even_when_delete_cascade_is_off() {
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::save_retention_settings(
        &db,
        &transcript_repo::RetentionSettings {
            retention_days: None,
            delete_cascade_to_notes: false,
        },
    )
    .unwrap();
    sermon_note_repo::create(&db, &note(p.b, "B notes", T0 + 151_000)).unwrap();

    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();

    let notes: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM sermon_note", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        notes, 0,
        "the merge decision is to discard B's draft, always"
    );
}

// --- Refusals: each leaves every table exactly as it was ------------------------------------

#[test]
fn merging_a_transcript_into_itself_is_refused() {
    let db = db();
    let p = seed_pair(&db);
    assert!(matches!(
        assert_refused_unchanged(&db, p.a, p.a),
        DataError::Refused(_)
    ));
}

#[test]
fn merging_a_missing_transcript_is_not_found() {
    let db = db();
    let p = seed_pair(&db);
    assert!(matches!(
        assert_refused_unchanged(&db, p.a, 9_999),
        DataError::NotFound
    ));
    assert!(matches!(
        assert_refused_unchanged(&db, 9_999, p.b),
        DataError::NotFound
    ));
}

#[test]
fn merging_the_earlier_transcript_into_the_later_one_is_refused() {
    let db = db();
    let p = seed_pair(&db);
    assert!(matches!(
        assert_refused_unchanged(&db, p.b, p.a),
        DataError::Refused(_)
    ));
}

#[test]
fn merging_a_transcript_that_is_not_the_next_one_is_refused() {
    let db = db();
    let p = seed_pair(&db);
    let c = transcript_repo::create(&db, &new_transcript("C", T0 + 200_000)).unwrap();
    transcript_repo::end(&db, c, T0 + 210_000).unwrap();
    assert!(matches!(
        assert_refused_unchanged(&db, p.a, c),
        DataError::Refused(_)
    ));
}

#[test]
fn merging_while_either_transcript_is_still_recording_is_refused() {
    let db = db();
    let a = transcript_repo::create(&db, &new_transcript("A", T0)).unwrap();
    transcript_repo::end(&db, a, T0 + 60_000).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", T0 + 90_000)).unwrap();
    // B never ended: it is the live session.
    assert!(matches!(
        assert_refused_unchanged(&db, a, b),
        DataError::Refused(_)
    ));

    let db = Database::open_in_memory().unwrap();
    let a = transcript_repo::create(&db, &new_transcript("A", T0)).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", T0 + 90_000)).unwrap();
    transcript_repo::end(&db, b, T0 + 100_000).unwrap();
    // A never ended.
    assert!(matches!(
        assert_refused_unchanged(&db, a, b),
        DataError::Refused(_)
    ));
}

#[test]
fn refusal_messages_carry_no_transcript_text() {
    // FR-082: no diagnostic may contain segment, label or correction text.
    let db = db();
    let p = seed_pair(&db);
    for (into, from) in [(p.a, p.a), (p.b, p.a), (p.a, 9_999)] {
        let msg = transcript_repo::merge(&db, into, from, 0)
            .unwrap_err()
            .to_string();
        for secret in ["a zero", "a one", "b zero", "b one", "Sunday", "part"] {
            assert!(
                !msg.contains(secret),
                "refusal message leaked transcript text: {msg}"
            );
        }
    }
}

#[test]
fn merging_twice_records_two_gaps_in_order_on_the_original_clock() {
    // A (T0..T0+60s) + B (T0+90s..T0+150s), then C starting T0+170s: 20s after B's end.
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).unwrap();
    let c = transcript_repo::create(&db, &new_transcript("Part 3", T0 + 170_000)).unwrap();
    let c0 = transcript_repo::append_segment(&db, c, 500, 900, "c zero").unwrap();
    transcript_repo::end(&db, c, T0 + 200_000).unwrap();

    let outcome = transcript_repo::merge(&db, p.a, c, T0 + 600_000).unwrap();

    assert_eq!(
        outcome.gap_ms, 20_000,
        "measured from B's end, which A took over"
    );
    let a = transcript_repo::load(&db, p.a).unwrap();
    let texts: Vec<&str> = a.segments.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["a zero", "a one", "b zero", "b one", "c zero"]);
    assert_eq!(
        (a.segments[4].start_ms, a.segments[4].end_ms),
        (170_500, 170_900),
        "still on A's clock"
    );
    let gaps: Vec<(Option<u64>, i64)> = a
        .gaps
        .iter()
        .map(|g| (g.before_segment_id, g.gap_ms))
        .collect();
    assert_eq!(
        gaps,
        [
            (Some(p.b_segs[0] as u64), 30_000),
            (Some(c0 as u64), 20_000)
        ]
    );
    assert_eq!(a.ended_at_ms, Some(T0 + 200_000));
}

#[test]
fn a_merge_that_fails_after_writing_rolls_everything_back() {
    // Force a failure AFTER the segments, detections and note have been touched: the gap insert.
    let db = db();
    let p = seed_pair(&db);
    transcript_repo::append_detection(&db, p.b, Some(p.b_segs[0]), "Psalm 23:1", 80).unwrap();
    sermon_note_repo::create(&db, &note(p.b, "B notes", T0 + 151_000)).unwrap();
    db.conn()
        .execute_batch(
            "CREATE TRIGGER fail_gap BEFORE INSERT ON transcript_gap
             BEGIN SELECT RAISE(ABORT, 'forced'); END;",
        )
        .unwrap();
    let before = snapshot(&db);

    assert!(transcript_repo::merge(&db, p.a, p.b, T0 + 500_000).is_err());

    assert_eq!(snapshot(&db), before, "a failure part-way changes nothing");
}

#[test]
fn a_merge_whose_shifted_times_would_overflow_is_refused() {
    // A segment time near the top of the range (a hostile or broken client can send one): adding
    // the clock shift would leave SQLite storing a REAL, and the merged transcript unreadable.
    let db = db();
    let a = transcript_repo::create(&db, &new_transcript("A", T0)).unwrap();
    transcript_repo::end(&db, a, T0 + 60_000).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", T0 + 90_000)).unwrap();
    transcript_repo::append_segment(&db, b, i64::MAX as u64 - 10, i64::MAX as u64, "huge").unwrap();
    transcript_repo::end(&db, b, T0 + 100_000).unwrap();

    assert!(matches!(
        assert_refused_unchanged(&db, a, b),
        DataError::Refused(_)
    ));
    assert!(transcript_repo::load(&db, b).is_ok());
}

#[test]
fn a_store_without_the_gap_table_still_loads() {
    // The operator opens the host's store read-only and never migrates it, so it can meet a store
    // an older host build wrote: no transcript_gap table. Loading must not fail on that.
    let db = db();
    let p = seed_pair(&db);
    db.conn()
        .execute_batch("DROP TABLE transcript_gap;")
        .unwrap();

    let a = transcript_repo::load(&db, p.a).unwrap();

    assert_eq!(a.segments.len(), 2);
    assert!(a.gaps.is_empty());
}

#[test]
fn a_merge_whose_clock_distance_would_overflow_is_refused() {
    // Start/end times are host-stamped, but the startup sweep back-fills a crashed transcript's end
    // from client-supplied segment times, so the arithmetic on them must not trust their range.
    let db = db();
    let a = transcript_repo::create(&db, &new_transcript("A", i64::MIN + 1)).unwrap();
    transcript_repo::end(&db, a, i64::MIN + 2).unwrap();
    let b = transcript_repo::create(&db, &new_transcript("B", i64::MAX - 1)).unwrap();
    transcript_repo::append_segment(&db, b, 0, 1, "b").unwrap();
    transcript_repo::end(&db, b, i64::MAX).unwrap();

    assert!(matches!(
        assert_refused_unchanged(&db, a, b),
        DataError::Refused(_)
    ));
}
