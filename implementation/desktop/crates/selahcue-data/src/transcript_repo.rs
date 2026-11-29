//! Repository for transcript + detection persistence (86ajtxzrn; FR-130/153/154/137/082).
//!
//! A transcript = one listening session (one start-to-stop of the STT engine,
//! ADR-0010/0019), provider-agnostic. Its segments are the "raw immutable stream" —
//! unlike [`selahcue_core::transcript::TranscriptLog`]'s in-memory ring, nothing here
//! caps segment count or text length (that is this module's whole reason to exist: a
//! transcript survives the process and the ring's drop-oldest eviction). Corrections
//! are a separate, explicitly-editable layer that never overwrites the raw segment
//! text. Detections mirror [`selahcue_core::detection::DetectedReference`], tied to a
//! transcript and, where known, the segment that produced them.
//!
//! Deleting a transcript is one statement: FK `ON DELETE CASCADE` (enabled globally in
//! `Database::init`) removes its segments, corrections, and detections together in the
//! same transaction as the parent row — FR-153's "reliable deletion incl. derived
//! artifacts", for everything this ticket's schema owns. Retention is a
//! `transcript_setting` row, not a hardcoded constant (FR-153/FR-137): see
//! [`RetentionSettings`].
//!
//! No function in this module formats segment/detection/correction **text** (the raw
//! speech, its correction, or a detected reference) into a diagnostic — every error
//! path over that content carries only ids, counts, or a fixed literal (FR-082). The
//! one deliberate exception is [`load_retention_settings`], which echoes a malformed
//! `transcript_setting` *value* into `DataError::Corrupt` (PR #30 review, Sana F5/F4):
//! that string is an operator-set configuration value (e.g. a bad `retention_days`),
//! never speech, and surfacing it is the point — a privacy control that fails silently
//! on bad input is worse than one that names it. `tests/test_transcript_repo.rs`
//! verifies the no-speech-in-diagnostics half holds at runtime (every `DataError`
//! reachable from this module that touches segment/detection/correction text,
//! formatted, never contains planted marker text — checked against partial/truncated
//! leaks, not just an exact match, PR #30 review, Sana F7) with a positive control
//! proving the marker really was persisted, plus a static source scan mirroring
//! `selahcue-licensing`'s "never handed to a formatter" guard — see that scan's own
//! comment for exactly which tokens it forbids and why `format!` itself is still
//! allowed.
//!
//! The aggregate types below (`NewTranscript`, `TranscriptSummary`,
//! `SegmentCorrection`, `TranscriptDetail`) derive `Debug` even though they carry raw
//! text (PR #30 review, Sana F4). That is not itself an FR-082 exposure: the guarantee
//! above is about what this module's own functions *format into an error*, and none of
//! them ever formats a value of these types wholesale — only individual id/count
//! fields, which is what the static scan and the runtime test both check. `Debug` on
//! these structs is reachable today only from a test's own assertion-failure message
//! (this crate's tests, printed to `cargo test`'s own output, never a production log or
//! diagnostic) or a future caller's own debugging code. If a future caller (e.g.
//! 86akcfftu, the live write path) ever logs or reports one of these values wholesale,
//! that call site — not this derive — is what would need a redacting `Debug` or to log
//! selected fields only; nothing here forecloses that.

use crate::{DataError, Database, Result};
use rusqlite::params;
use selahcue_core::detection::DetectedReference;
use selahcue_core::transcript::TranscriptSegment;

/// A new transcript to open (the STT engine just started listening).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTranscript {
    /// Display label — the active plan's name + start timestamp, or just the
    /// timestamp when no plan was active. The caller resolves this string; the repo
    /// stores whatever it is given and never invents one, so a later rename
    /// (FR-130/R5, out of this ticket's scope) is a plain `UPDATE` against a column
    /// that already exists.
    pub label: String,
    /// The producing `TranscriptProvider::label()` (e.g. `"manual"`, `"whisper"`,
    /// `"deepgram"`) — free text, not an enum, so a new provider needs no migration.
    pub provider: String,
    /// The `service_plan` row active when listening started, if any.
    pub plan_id: Option<i64>,
    /// Listening start, caller-supplied epoch milliseconds — this crate reads no
    /// clock itself, matching `media_asset.imported_at`'s convention.
    pub started_at_ms: i64,
}

/// A lightweight transcript listing row: label, provider, timing, and segment count —
/// enough to render a list without a second read per row (86ajtxzrn acceptance
/// criterion).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptSummary {
    pub id: i64,
    pub label: String,
    pub provider: String,
    pub plan_id: Option<i64>,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub segment_count: i64,
}

/// One segment's correction (the "editable correction layer"). The raw segment text in
/// `transcript_segment` is never modified — a correction is a separate row a future
/// viewer overlays on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentCorrection {
    pub segment_id: i64,
    pub corrected_text: String,
    pub corrected_at_ms: i64,
}

/// A transcript read back in full: identity, the raw immutable segments (in original
/// order), any corrections, and any detections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptDetail {
    pub id: i64,
    pub label: String,
    pub provider: String,
    pub plan_id: Option<i64>,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub segments: Vec<TranscriptSegment>,
    pub corrections: Vec<SegmentCorrection>,
    pub detections: Vec<DetectedReference>,
    /// Where listening was off inside this transcript, one per [`merge`] that folded a later
    /// transcript into it, in transcript order. Empty for a transcript that was never merged.
    pub gaps: Vec<TranscriptGap>,
}

/// One place inside a merged transcript where listening was off (FR-170's gap marker).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptGap {
    /// The first segment after the gap — the merged-in transcript's first segment. `None` when
    /// the merged-in transcript had no segments, so there is nothing to place the marker before.
    pub before_segment_id: Option<u64>,
    /// How long listening was off: the merged-in transcript's start minus this transcript's end
    /// at the time of the merge, floored at zero.
    pub gap_ms: i64,
    /// When the merge happened (caller-supplied epoch ms). A sermon-note draft generated before
    /// this moment covers only the part of the transcript before the gap.
    pub merged_at_ms: i64,
}

/// What [`merge`] did, for the caller's confirmation message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeOutcome {
    /// The recorded gap (see [`TranscriptGap::gap_ms`]).
    pub gap_ms: i64,
    /// How many segments moved from the merged-in transcript.
    pub moved_segments: i64,
    /// Whether the merged-in transcript had a sermon-note draft, which the merge deleted.
    pub discarded_note: bool,
}

/// Configurable retention + deletion-cascade policy (FR-153/FR-137). Persisted as a
/// flat key/value set (`transcript_setting`, mirroring `providers_setting`) rather
/// than typed columns, so a further open question resolves to a new key, never a new
/// migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionSettings {
    /// Days after which a transcript becomes eligible for automatic deletion via
    /// [`purge_expired`]. `None` = kept indefinitely — FR-153's current provisional
    /// default; this ticket does not change it (see 86ajtxzrn's open questions).
    pub retention_days: Option<u32>,
    /// Whether deleting a transcript should also delete the sermon-note draft
    /// generated from it. Enforced by [`delete`] and [`purge_expired`], which
    /// explicitly remove the matching `sermon_note` row (via
    /// `sermon_note_repo::delete_for_transcript`) inside the same transaction as the
    /// transcript delete, BEFORE it happens, whenever this is `true` — the schema's
    /// own `sermon_note.transcript_id ON DELETE SET NULL` is only the fallback floor
    /// for `false` (detach, don't delete).
    ///
    /// **Default is `true` (cascade) as of 86akgqdv0** — this is a PROPOSAL this
    /// ticket implements against, not a settled product decision, and it reverses
    /// 86ajtxzrn's placeholder `false`. Rationale: an AI-generated artifact derived
    /// from congregation speech shouldn't outlive the source once someone has asked
    /// for that speech to be deleted. Flagged explicitly in 86akgqdv0's PR/ClickUp
    /// comment as needing the product owner's explicit sign-off before merge — the
    /// same pattern 86ajtxzrn used for its own open questions (this field included,
    /// at the time it was only inert scaffolding). The seam stays fully live either
    /// way: an explicit `save_retention_settings` call with `delete_cascade_to_notes:
    /// false` restores the non-destructive behaviour with no migration required.
    pub delete_cascade_to_notes: bool,
}

impl Default for RetentionSettings {
    fn default() -> Self {
        RetentionSettings {
            retention_days: None,
            delete_cascade_to_notes: true,
        }
    }
}

const KEY_RETENTION_DAYS: &str = "retention_days";
const KEY_DELETE_CASCADE_TO_NOTES: &str = "delete_cascade_to_notes";

/// Open a new transcript. Returns its row id.
pub fn create(db: &Database, t: &NewTranscript) -> Result<i64> {
    db.conn().execute(
        "INSERT INTO transcript (plan_id, label, provider, started_at, ended_at)
         VALUES (?1, ?2, ?3, ?4, NULL)",
        params![t.plan_id, t.label, t.provider, t.started_at_ms],
    )?;
    Ok(db.conn().last_insert_rowid())
}

/// Mark a transcript's listening session as stopped (caller-supplied epoch ms).
/// `NotFound` if no such transcript.
pub fn end(db: &Database, transcript_id: i64, ended_at_ms: i64) -> Result<()> {
    let n = db.conn().execute(
        "UPDATE transcript SET ended_at = ?2 WHERE id = ?1",
        params![transcript_id, ended_at_ms],
    )?;
    if n == 0 {
        Err(DataError::NotFound)
    } else {
        Ok(())
    }
}

/// Append one immutable segment to a transcript's raw stream; returns its row id.
///
/// Unbounded: unlike [`selahcue_core::transcript::TranscriptLog`], neither the
/// segment's text length nor the transcript's segment count is capped here — that
/// is 86ajtxzrn's acceptance criterion, not an oversight. `ord` is assigned from a
/// high-water mark (`COALESCE(MAX(ord), -1) + 1`), inside the same transaction as the
/// insert, so segments always read back in append order regardless of whatever id the
/// live in-memory engine assigned them. This must be a high-water mark, not a row
/// count: a row count under-counts as soon as any segment is removed from the middle
/// of the sequence (nothing in this ticket's API does that today, but the schema
/// permits arbitrary row deletion), and it would then collide with an existing `ord`
/// and fail `UNIQUE (transcript_id, ord)` on the very next append (PR #30 review,
/// Sana S1). `MAX` on the indexed `(transcript_id, ord)` column is also one B-tree
/// seek instead of a full per-transcript count, which matters here because this is
/// the one call the live writer (86akcfftu) will make on every single segment of
/// every service (measured: ~2.4µs vs ~190µs at n=20,000 — Vera F2).
pub fn append_segment(
    db: &Database,
    transcript_id: i64,
    start_ms: u64,
    end_ms: u64,
    text: &str,
) -> Result<i64> {
    let tx = db.conn().unchecked_transaction()?;
    let ord: i64 = tx.query_row(
        "SELECT COALESCE(MAX(ord), -1) + 1 FROM transcript_segment WHERE transcript_id = ?1",
        params![transcript_id],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO transcript_segment (transcript_id, ord, start_ms, end_ms, text)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![transcript_id, ord, start_ms as i64, end_ms as i64, text],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// Upsert the correction for one segment (the "editable correction layer"); a second
/// call for the same segment replaces the first (latest wins, the same shape as
/// `session_state`'s singleton upsert) — the raw segment itself is never touched.
pub fn correct_segment(
    db: &Database,
    segment_id: i64,
    corrected_text: &str,
    corrected_at_ms: i64,
) -> Result<()> {
    db.conn().execute(
        "INSERT INTO transcript_correction (segment_id, corrected_text, corrected_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(segment_id) DO UPDATE SET
            corrected_text = ?2, corrected_at = ?3",
        params![segment_id, corrected_text, corrected_at_ms],
    )?;
    Ok(())
}

/// Persist one detection tied to a transcript (and, where known, the segment that
/// produced it). Returns its row id.
pub fn append_detection(
    db: &Database,
    transcript_id: i64,
    segment_id: Option<i64>,
    reference: &str,
    confidence: u8,
) -> Result<i64> {
    db.conn().execute(
        "INSERT INTO detection (transcript_id, segment_id, reference, confidence)
         VALUES (?1, ?2, ?3, ?4)",
        params![transcript_id, segment_id, reference, confidence as i64],
    )?;
    Ok(db.conn().last_insert_rowid())
}

/// List transcripts, most recently started first — enough per row (label, provider,
/// timing, segment count) to render a list UI without a second read per row.
///
/// The "no second read" guarantee is structural, in the SQL below: `segment_count` is
/// a correlated subquery inside the single `SELECT`, not a per-row follow-up query
/// issued from Rust (`EXPLAIN QUERY PLAN` shows one statement, no N+1) — verified by
/// hand during the PR #30 review (Vera F4). This is *not* a property a public-API test
/// can pin directly: a real statement-count guard needs `Connection::trace`, which
/// needs `&mut Connection`, and [`Database::conn`] hands out `&Connection`. The test
/// `listing_returns_label_provider_timing_and_segment_count` therefore checks only the
/// returned values, which an N+1 rewrite would return identically — that test does not
/// (and structurally cannot, through this crate's public API) guard "one statement";
/// this comment is where that invariant actually lives.
pub fn list(db: &Database) -> Result<Vec<TranscriptSummary>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT t.id, t.label, t.provider, t.plan_id, t.started_at, t.ended_at,
                (SELECT COUNT(*) FROM transcript_segment s WHERE s.transcript_id = t.id)
         FROM transcript t
         ORDER BY t.started_at DESC, t.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TranscriptSummary {
            id: r.get(0)?,
            label: r.get(1)?,
            provider: r.get(2)?,
            plan_id: r.get(3)?,
            started_at_ms: r.get(4)?,
            ended_at_ms: r.get(5)?,
            segment_count: r.get(6)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

/// The id of the MOST RECENTLY STARTED transcript, if any — a dedicated `LIMIT 1` seek on
/// `idx_transcript_started_at`, not [`list`]'s full materialisation of every row (PR #33
/// review, Vera F2 / Cody Low: `list(db).first()` used to be the only way to answer this,
/// costing an O(total segments) scan — a correlated `segment_count` subquery per row — just
/// to keep the first one; measured 3.6–10.5 ms at ~208k segment rows versus ~0.04 ms here).
///
/// This is also the query the desktop answers the LAN `GetActiveTranscriptId` command with
/// (86akgqdv0, `selahcue-lan`'s protocol — this crate does not depend on it, so no intra-doc
/// link here): "the transcript new AI-derived content should attach to right now" is, for a
/// single-active-session desktop app, the same question as "which transcript started most
/// recently" — whether it is still open or has already ended.
pub fn most_recent_id(db: &Database) -> Result<Option<i64>> {
    db.conn()
        .query_row(
            "SELECT id FROM transcript ORDER BY started_at DESC, id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other.into()),
        })
}

fn decode_segment(row: &rusqlite::Row<'_>) -> Result<TranscriptSegment> {
    let id: i64 = row.get(0)?;
    let start_ms: i64 = row.get(1)?;
    let end_ms: i64 = row.get(2)?;
    let text: String = row.get(3)?;
    let id = u64::try_from(id)
        .map_err(|_| DataError::Corrupt(format!("negative transcript_segment id {id}")))?;
    Ok(TranscriptSegment {
        id,
        start_ms: start_ms as u64,
        end_ms: end_ms as u64,
        text,
    })
}

/// Read up to `limit` raw segments in original order without loading transcript
/// metadata, corrections or detections. A zero limit or missing transcript returns no segments.
pub fn load_segments_prefix(
    db: &Database,
    transcript_id: i64,
    limit: usize,
) -> Result<Vec<TranscriptSegment>> {
    // SQLite treats negative LIMIT values as unlimited.
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut stmt = db.conn().prepare(
        "SELECT id, start_ms, end_ms, text FROM transcript_segment
         WHERE transcript_id = ?1 ORDER BY ord LIMIT ?2",
    )?;
    let rows = stmt.query_and_then(params![transcript_id, limit], decode_segment)?;
    rows.collect()
}

/// Read one transcript back in full: identity, raw segments in original order,
/// corrections, and detections. `NotFound` if no such transcript.
pub fn load(db: &Database, transcript_id: i64) -> Result<TranscriptDetail> {
    let conn = db.conn();
    let (label, provider, plan_id, started_at_ms, ended_at_ms): (
        String,
        String,
        Option<i64>,
        i64,
        Option<i64>,
    ) = conn
        .query_row(
            "SELECT label, provider, plan_id, started_at, ended_at
             FROM transcript WHERE id = ?1",
            params![transcript_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => DataError::NotFound,
            other => DataError::from(other),
        })?;

    let mut seg_stmt = conn.prepare(
        "SELECT id, start_ms, end_ms, text FROM transcript_segment
         WHERE transcript_id = ?1 ORDER BY ord",
    )?;
    let segments = seg_stmt
        .query_and_then(params![transcript_id], decode_segment)?
        .collect::<Result<Vec<_>>>()?;
    drop(seg_stmt);

    let mut corr_stmt = conn.prepare(
        "SELECT c.segment_id, c.corrected_text, c.corrected_at
         FROM transcript_correction c
         JOIN transcript_segment s ON s.id = c.segment_id
         WHERE s.transcript_id = ?1
         ORDER BY s.ord",
    )?;
    let corr_rows = corr_stmt.query_map(params![transcript_id], |r| {
        Ok(SegmentCorrection {
            segment_id: r.get(0)?,
            corrected_text: r.get(1)?,
            corrected_at_ms: r.get(2)?,
        })
    })?;
    let corrections = corr_rows.collect::<std::result::Result<Vec<_>, _>>()?;
    drop(corr_stmt);

    let mut det_stmt = conn.prepare(
        "SELECT id, segment_id, reference, confidence FROM detection
         WHERE transcript_id = ?1 ORDER BY id",
    )?;
    let det_rows = det_stmt.query_map(params![transcript_id], |r| {
        let id: i64 = r.get(0)?;
        let segment_id: Option<i64> = r.get(1)?;
        let reference: String = r.get(2)?;
        let confidence: i64 = r.get(3)?;
        Ok((id, segment_id, reference, confidence))
    })?;
    let mut detections = Vec::new();
    for row in det_rows {
        let (id, segment_id, reference, confidence) = row?;
        let id = u64::try_from(id)
            .map_err(|_| DataError::Corrupt(format!("negative detection id {id}")))?;
        // `detection.segment_id` is nullable by design (a detection can exist with no
        // known source segment), but `DetectedReference::source_segment` is a mandatory
        // `u64` with no "unknown" representation — changing that is out of this ticket's
        // `selahcue-data`-only file footprint (it is a `selahcue-core` domain type used
        // elsewhere, e.g. the live detection queue). `0` is a deliberate, documented
        // sentinel for "no known segment" here, not a real segment id: `transcript_
        // segment.id` is an `INTEGER PRIMARY KEY` rowid alias, which SQLite allocates
        // starting at 1, so a genuine segment `0` cannot exist via this insert path
        // (PR #30 review, Cody #2 / Quinn ADVISORY-1). `segment_id_is_none_reads_back_
        // as_the_documented_zero_sentinel` in `tests/test_transcript_repo.rs` pins this
        // on purpose so it cannot silently drift.
        let source_segment = u64::try_from(segment_id.unwrap_or(0)).map_err(|_| {
            DataError::Corrupt(format!("negative detection segment_id {segment_id:?}"))
        })?;
        let confidence = u8::try_from(confidence).map_err(|_| {
            DataError::Corrupt(format!("detection confidence {confidence} out of range"))
        })?;
        detections.push(DetectedReference {
            id,
            reference,
            source_segment,
            confidence,
        });
    }

    let gaps = load_gaps(db, transcript_id)?;

    Ok(TranscriptDetail {
        id: transcript_id,
        label,
        provider,
        plan_id,
        started_at_ms,
        ended_at_ms,
        segments,
        corrections,
        detections,
        gaps,
    })
}

fn load_gaps(db: &Database, transcript_id: i64) -> Result<Vec<TranscriptGap>> {
    // The operator opens the host's store read-only and never migrates it, so it can read a
    // store written by an older host build, which has no `transcript_gap` table (schema < v27).
    // That store has no merges, so "no table" is "no gaps", never an error that would stop
    // every transcript from opening.
    let has_table: bool = db.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'transcript_gap')",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(Vec::new());
    }
    let mut stmt = db.conn().prepare(
        "SELECT (SELECT s.id FROM transcript_segment s
                 WHERE s.transcript_id = g.transcript_id AND s.ord > g.after_ord
                 ORDER BY s.ord LIMIT 1),
                g.gap_ms, g.merged_at
         FROM transcript_gap g
         WHERE g.transcript_id = ?1
         ORDER BY g.after_ord, g.id",
    )?;
    let rows = stmt.query_map(params![transcript_id], |r| {
        Ok((
            r.get::<_, Option<i64>>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut gaps = Vec::new();
    for row in rows {
        let (before, gap_ms, merged_at_ms) = row?;
        let before_segment_id = before
            .map(u64::try_from)
            .transpose()
            .map_err(|_| DataError::Corrupt("negative transcript_segment id in a gap".into()))?;
        gaps.push(TranscriptGap {
            before_segment_id,
            gap_ms,
            merged_at_ms,
        });
    }
    Ok(gaps)
}

/// Fold transcript `from_id` (B) into transcript `into_id` (A): the repair for one sermon that
/// was saved as two transcripts because listening stopped and restarted (17tnw2bm3y3).
///
/// In one transaction, so a failure at any step changes nothing:
/// - B's segments move under A, KEEPING their row ids (an `UPDATE`, never a copy), so every
///   correction and segment-linked detection follows its segment with no remapping. Their `ord`
///   continues after A's high-water mark, and their session-relative times shift forward by the
///   real clock distance between the two sessions' starts.
/// - B's detections (including any with no known segment) move to A.
/// - B's sermon-note draft, if any, is deleted (an owner decision: A's draft is the one kept),
///   regardless of [`RetentionSettings::delete_cascade_to_notes`].
/// - One [`TranscriptGap`] row records where listening was off and for how long (none when B
///   had no segments: there is no seam to mark).
/// - A takes B's end time; A keeps its own label, plan and provider; B's row is deleted.
///
/// Refused (`DataError::Refused`, nothing changed) when `into_id == from_id`, when either has not
/// ended (still recording — the live writer would keep appending to a row that no longer
/// exists), or when B is not the transcript immediately after A by start time (which also
/// refuses merging the later one's predecessor into it), or when shifting B's times would
/// overflow. `NotFound` when either id is missing.
/// Refusal messages are fixed literals and carry no transcript text (FR-082).
pub fn merge(db: &Database, into_id: i64, from_id: i64, merged_at_ms: i64) -> Result<MergeOutcome> {
    if into_id == from_id {
        return Err(DataError::Refused(
            "a transcript cannot be merged into itself".into(),
        ));
    }
    // IMMEDIATE: take the write lock before the reads, so the live writer committing a segment
    // between this function's reads and its first write cannot make the upgrade fail with BUSY.
    let tx =
        rusqlite::Transaction::new_unchecked(db.conn(), rusqlite::TransactionBehavior::Immediate)?;
    let times = |id: i64| -> Result<(i64, Option<i64>)> {
        tx.query_row(
            "SELECT started_at, ended_at FROM transcript WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => DataError::NotFound,
            other => DataError::from(other),
        })
    };
    let (a_started, a_ended) = times(into_id)?;
    let (b_started, b_ended) = times(from_id)?;
    let (Some(a_ended), Some(b_ended)) = (a_ended, b_ended) else {
        return Err(DataError::Refused(
            "a transcript that is still recording cannot be merged".into(),
        ));
    };
    let next_id: Option<i64> = tx
        .query_row(
            "SELECT id FROM transcript WHERE (started_at, id) > (?1, ?2)
             ORDER BY started_at, id LIMIT 1",
            params![a_started, into_id],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;
    if next_id != Some(from_id) {
        return Err(DataError::Refused(
            "only the transcript immediately after this one can be merged into it".into(),
        ));
    }

    let (a_max_ord, b_min_ord): (i64, Option<i64>) = tx.query_row(
        "SELECT (SELECT COALESCE(MAX(ord), -1) FROM transcript_segment WHERE transcript_id = ?1),
                (SELECT MIN(ord) FROM transcript_segment WHERE transcript_id = ?2)",
        params![into_id, from_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Start/end times are host-stamped, but the startup sweep back-fills a crashed transcript's
    // end from client-supplied segment times, so no arithmetic here trusts their range.
    let out_of_range = || DataError::Refused("a segment time is out of range for merging".into());
    let ord_shift = (a_max_ord + 1)
        .checked_sub(b_min_ord.unwrap_or(0))
        .ok_or_else(out_of_range)?;
    let time_shift = b_started.checked_sub(a_started).ok_or_else(out_of_range)?;
    // Segment times are client-supplied (`IngestTranscript`), so one can sit near the top of the
    // range. SQLite does not fail on integer overflow, it stores a REAL, which `load` then cannot
    // read: the merged transcript would never open again. Refuse before writing anything.
    let b_max_time: Option<i64> = tx.query_row(
        "SELECT MAX(MAX(start_ms), MAX(end_ms)) FROM transcript_segment WHERE transcript_id = ?1",
        params![from_id],
        |r| r.get(0),
    )?;
    if b_max_time.is_some_and(|t| t.checked_add(time_shift).is_none()) {
        return Err(out_of_range());
    }
    let moved_segments = tx.execute(
        "UPDATE transcript_segment
         SET transcript_id = ?1, ord = ord + ?3, start_ms = start_ms + ?4, end_ms = end_ms + ?4
         WHERE transcript_id = ?2",
        params![into_id, from_id, ord_shift, time_shift],
    )?;
    tx.execute(
        "UPDATE detection SET transcript_id = ?1 WHERE transcript_id = ?2",
        params![into_id, from_id],
    )?;
    let discarded_note = tx.execute(
        "DELETE FROM sermon_note WHERE transcript_id = ?1",
        params![from_id],
    )? > 0;
    let gap_ms = b_started.saturating_sub(a_ended).max(0);
    // Only when something moved: an empty B adds no seam to mark, must not flag A's notes as
    // partial, and would otherwise share `after_ord` with a later merge's marker.
    if moved_segments > 0 {
        tx.execute(
            "INSERT INTO transcript_gap (transcript_id, after_ord, gap_ms, merged_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![into_id, a_max_ord, gap_ms, merged_at_ms],
        )?;
    }
    tx.execute(
        "UPDATE transcript SET ended_at = ?2 WHERE id = ?1",
        params![into_id, b_ended],
    )?;
    tx.execute("DELETE FROM transcript WHERE id = ?1", params![from_id])?;
    tx.commit()?;
    // B's deleted label, and its discarded draft if any, should not linger in the `-wal`
    // sidecar (FR-153; the same best-effort step as [`delete`]).
    db.try_checkpoint_truncate();
    Ok(MergeOutcome {
        gap_ms,
        moved_segments: i64::try_from(moved_segments).unwrap_or(i64::MAX),
        discarded_note,
    })
}

/// Read ONLY the notes-cascade flag (`delete_cascade_to_notes`), never `retention_days`.
///
/// [`delete`] needs just this one bit to decide whether to cascade — not the whole
/// [`RetentionSettings`] set. Routing it through [`load_retention_settings`] anyway used
/// to mean a malformed `retention_days` (a value only `purge_expired` actually reads)
/// blocked every MANUAL transcript deletion too, via the SAME `DataError::Corrupt` fail-
/// closed path that is correct for the automated purge sweep (PR #30 review, Sana F5) but
/// wrong here: deleting IS the privacy action, and refusing it over a field this call
/// never consults is not "failing closed", it is failing the deletion request itself
/// (PR #33 review, Vera F4). This function cannot return `Corrupt` for that reason — it
/// never inspects `retention_days` — so [`delete`] now always applies the (deliberately
/// fail-open, matching the row's absence) cascade default even when the stored
/// `retention_days` value is garbage. `purge_expired` is unaffected: it still calls
/// [`load_retention_settings`] directly and still fails closed on a malformed
/// `retention_days`, because THAT function genuinely needs the window to compute a
/// cutoff.
fn load_cascade_setting(db: &Database) -> Result<bool> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT value FROM transcript_setting WHERE key = ?1")?;
    let mut rows = stmt.query_map(params![KEY_DELETE_CASCADE_TO_NOTES], |r| {
        r.get::<_, String>(0)
    })?;
    match rows.next() {
        Some(value) => Ok(value? == "true"),
        None => Ok(RetentionSettings::default().delete_cascade_to_notes),
    }
}

/// Delete a transcript and everything derived from it — segments, corrections, and
/// detections — together, in one statement (FK `ON DELETE CASCADE`, FR-153).
/// `NotFound` if no such transcript.
///
/// Whether this also deletes the transcript's generated sermon-note draft (added by
/// 86akgqdv0) is read from [`RetentionSettings::delete_cascade_to_notes`] — via
/// [`load_cascade_setting`], NOT [`load_retention_settings`]; see that function's doc
/// comment for why (PR #33 review, Vera F4). When the flag is `true` (the current
/// PROPOSED default — see that field's doc comment), the `sermon_note` row is deleted
/// explicitly, inside the same transaction as the transcript delete and BEFORE it, so
/// the schema's own `ON DELETE SET NULL` floor (detach, don't delete) never gets a
/// chance to apply. When `false`, nothing extra happens here and that floor is exactly
/// what fires: the note survives with `transcript_id = NULL`.
///
/// The `DELETE FROM sermon_note` below is deliberately inline raw SQL rather than a
/// call into `sermon_note_repo` — that module's functions take `&Database` (they
/// open their own implicit transaction per call), and this cascade must run inside
/// the SAME transaction as the transcript delete, which a `&Database`-shaped API
/// cannot participate in. `sermon_note_repo::delete_for_transcript` remains the
/// canonical row-level API for every other caller.
pub fn delete(db: &Database, transcript_id: i64) -> Result<()> {
    let cascade_to_notes = load_cascade_setting(db)?;
    let tx = db.conn().unchecked_transaction()?;
    if cascade_to_notes {
        tx.execute(
            "DELETE FROM sermon_note WHERE transcript_id = ?1",
            params![transcript_id],
        )?;
    }
    let n = tx.execute(
        "DELETE FROM transcript WHERE id = ?1",
        params![transcript_id],
    )?;
    if n == 0 {
        // Dropping `tx` without committing rolls back (rusqlite's `Drop` impl) — the
        // cascade delete above, if it ran, is undone too, so "no such transcript" is
        // still a true no-op even when cascade is on.
        return Err(DataError::NotFound);
    }
    tx.commit()?;
    // Best-effort: try to keep the just-deleted text from lingering in the `-wal`
    // sidecar (FR-153; PR #30 review, Sana F6). Bounded to near-zero wait via a
    // scoped `busy_timeout = 0` (PR #30 review, Vera F5) — it cannot meaningfully
    // block this call or any other connection's write, but under contention it may
    // skip the truncate entirely; see `Database::try_checkpoint_truncate`'s doc
    // comment for the full trade-off and why that is still an acceptable, self-
    // healing degradation rather than a failure.
    db.try_checkpoint_truncate();
    Ok(())
}

/// Load the retention/deletion-cascade settings. An empty store yields the safe
/// placeholder defaults (kept indefinitely; notes not cascade-deleted) — never an
/// error, mirroring `providers_repo::load`'s empty-store fallback.
///
/// A *present but malformed* `retention_days` value is different from an absent one,
/// and is reported as [`DataError::Corrupt`] rather than silently falling back to
/// "kept indefinitely" (PR #30 review, Sana F5/T4): `retention_days` is a privacy
/// control (FR-153), and silently discarding a value nobody could parse would fail
/// *open* — the one setting on this whole table where the safe direction is to refuse
/// and surface the problem, not to quietly grant the least protection.
pub fn load_retention_settings(db: &Database) -> Result<RetentionSettings> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT key, value FROM transcript_setting")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut settings = RetentionSettings::default();
    for row in rows {
        let (key, value) = row?;
        match key.as_str() {
            KEY_RETENTION_DAYS => {
                settings.retention_days = Some(value.parse::<u32>().map_err(|_| {
                    DataError::Corrupt(format!(
                        "transcript_setting {KEY_RETENTION_DAYS} is not a valid u32"
                    ))
                })?);
            }
            KEY_DELETE_CASCADE_TO_NOTES => settings.delete_cascade_to_notes = value == "true",
            // Forward-compatible: an unknown key written by a newer build is ignored,
            // not fatal (the same spirit as `media_repo::load_all` dropping an
            // unrecognised `kind` tag rather than failing the whole load).
            _ => {}
        }
    }
    Ok(settings)
}

/// Persist the retention/deletion-cascade settings, replacing the stored set in one
/// transaction — the same replace-the-whole-set shape as `providers_repo::save`.
///
/// FR-137 "Administrator-gated": enforcing WHO may call this is a command/RBAC-layer
/// concern, per the existing precedent for provider consent (`selahcue-core::providers`
/// — "Administrator-gated at the command layer" — and `selahcue-lan::rbac::authorize`).
/// This function only makes the setting exist outside a hardcoded constant, which is
/// this ticket's acceptance criterion; it does not itself check any role.
pub fn save_retention_settings(db: &Database, settings: &RetentionSettings) -> Result<()> {
    let tx = db.conn().unchecked_transaction()?;
    tx.execute("DELETE FROM transcript_setting", [])?;
    if let Some(days) = settings.retention_days {
        tx.execute(
            "INSERT INTO transcript_setting (key, value) VALUES (?1, ?2)",
            params![KEY_RETENTION_DAYS, days.to_string()],
        )?;
    }
    tx.execute(
        "INSERT INTO transcript_setting (key, value) VALUES (?1, ?2)",
        params![
            KEY_DELETE_CASCADE_TO_NOTES,
            if settings.delete_cascade_to_notes {
                "true"
            } else {
                "false"
            }
        ],
    )?;
    tx.commit()?;
    Ok(())
}

/// A never-`end()`ed transcript is only ever treated as abandoned (see [`purge_expired`])
/// once it has been running at least this long — long enough that no real service is
/// still recording. This is a floor, not a target: it exists so a short or zero-day
/// `retention_days` setting can never purge a genuinely live, still-recording session
/// out from under it (86ajtxzrn Sana F2 / this ticket's own FR-075 crash-path note).
const ORPHAN_GRACE_MS: i64 = 86_400_000; // 24h

/// Delete every transcript whose retention window has elapsed as of `now_ms`, AND every
/// DETACHED sermon-note draft (`transcript_id IS NULL` — a non-cascading transcript
/// delete's leftover, [`sermon_note_repo::list_detached`]) whose own `edited_at` has
/// elapsed the same window (PR #33 review, Sana F3): without this, a detached note is
/// unreachable through every other function in this crate and survives forever
/// regardless of retention, which is an FR-153 "reliable deletion" gap for exactly the
/// content this ticket's `sermon_note` table introduced. Applied unconditionally
/// (regardless of the CURRENT `delete_cascade_to_notes` setting) so a note detached
/// under a past cascade-off period is still reachable by retention after the setting is
/// later flipped back on — the setting governs what a FUTURE `delete`/`purge_expired`
/// call does to a transcript that still exists, not whether an already-orphaned note
/// stays invisible forever.
///
/// A normally-ended transcript expires `retention_days` days after `ended_at`. A
/// transcript that was never `end()`ed — a crash mid-service, which FR-075 treats as
/// routine, not exceptional — used to be exempt from retention *forever*, regardless
/// of how old it was (86ajtxzrn open question #1 / Sana F2): retention only ever
/// looked at `ended_at`, and an orphan has none. That is fixed here by treating
/// `started_at` as the effective end for a never-ended transcript, but only once it
/// has been running longer than [`ORPHAN_GRACE_MS`] — a transcript that started
/// recently and simply hasn't stopped yet (a real, in-progress multi-hour service)
/// must never be purged regardless of the configured window; one that started days or
/// weeks ago and never stopped is, past the grace period, indistinguishable from an
/// abandoned crash artifact and is evaluated against the same retention window using
/// `started_at`. Cascades to segments/corrections/detections exactly like [`delete`].
/// A `None` `retention_days` (the default) purges nothing at all, orphans OR detached
/// notes included — retention stays opt-in until the FR-153 default is finalized.
/// Returns the deleted TRANSCRIPT ids (detached-note ids are not transcript ids and are
/// not included — nothing today consumes this return value for that purpose).
pub fn purge_expired(db: &Database, now_ms: i64) -> Result<Vec<i64>> {
    let settings = load_retention_settings(db)?;
    let Some(days) = settings.retention_days else {
        return Ok(Vec::new());
    };
    let window_ms = i64::from(days) * 86_400_000;
    let cutoff = now_ms - window_ms;
    // An orphan (`ended_at IS NULL`) is eligible only once it clears BOTH floors: the
    // grace period (it can no longer plausibly be a live session) AND the configured
    // retention window measured from its `started_at`.
    let orphan_cutoff = cutoff.min(now_ms - ORPHAN_GRACE_MS);

    let tx = db.conn().unchecked_transaction()?;
    let mut stmt = tx.prepare(
        "SELECT id FROM transcript
         WHERE (ended_at IS NOT NULL AND ended_at <= ?1)
            OR (ended_at IS NULL AND started_at <= ?2)",
    )?;
    let ids: Vec<i64> = stmt
        .query_map(params![cutoff, orphan_cutoff], |r| r.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);
    for id in &ids {
        // Same cascade decision as `delete` — see its doc comment. Deleting the note
        // first, in the same transaction, means an interrupted purge cannot leave a
        // transcript gone with its note still pointing at a live cascade-eligible id.
        if settings.delete_cascade_to_notes {
            tx.execute(
                "DELETE FROM sermon_note WHERE transcript_id = ?1",
                params![id],
            )?;
        }
        tx.execute("DELETE FROM transcript WHERE id = ?1", params![id])?;
    }
    tx.commit()?;
    // Detached notes are a SEPARATE concern from the transcript purge above — they have
    // no surviving transcript row to be transactionally atomic with (that is what
    // "detached" means), so this runs as its own step, through the public repo API
    // rather than inline SQL inside `tx` (Sana F3's fix is deliberately NOT coupled to
    // the cascade-delete transaction above).
    let mut detached_purged = false;
    for note in crate::sermon_note_repo::list_detached(db)? {
        if note.edited_at_ms <= cutoff {
            crate::sermon_note_repo::delete_by_id(db, note.id)?;
            detached_purged = true;
        }
    }
    if !ids.is_empty() || detached_purged {
        // Same best-effort WAL truncate as `delete` (FR-153; Sana F6) — only worth
        // attempting when something was actually removed.
        db.try_checkpoint_truncate();
    }
    Ok(ids)
}
