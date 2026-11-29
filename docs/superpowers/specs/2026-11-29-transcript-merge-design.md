# Merge two transcripts (repair a cut-off sermon)

## Context

When speech-to-text stops mid-sermon (operator stops it by mistake, a crash, a device drop) and is restarted, one sermon ends up as two saved transcripts. Operators need to put it back together as one, so the Transcripts workspace, scripture detections and sermon-notes generation see the whole sermon. Today saved transcripts are read-only in the operator app (no rename/delete/edit commands exist) and every write goes to the desktop host over the LAN protocol; there is no merge anywhere in code, docs or ClickUp. Closest requirement: PRD FR-170 (visible gap marker after a drop-out and resume).

## Decisions (made with the user, 2026-11-29)

- **Why:** repair a transcript split by a listening interruption.
- **Originals:** B (the later one) folds into A (the earlier one). A keeps its id, label, service plan and notes; B disappears. Not undoable, so the UI confirms first.
- **Notes:** keep A's draft, flag it as covering only part of the merged transcript, offer the existing Regenerate. If B had a draft, the confirm dialog warns it will be discarded.
- **Approach:** a new host-side LAN command; the desktop host merges in one SQLite transaction. Rejected: an operator-side writable DB (breaks the single-writer rule, clashes with live recording); link-instead-of-move (every reader must learn about links; conflicts with "B disappears").

## My calls (correct any)

- Only **consecutive** transcripts: B must be the transcript immediately after A by `started_at`. UI entry point: **"Merge next transcript in…"** in A's detail header, shown only when such a B exists.
- Refuse when A or B is still recording (the active transcript id), when A == B, or when B started before A.
- B's segment times are rebased by the real clock gap: `delta_ms = (B.started_at − A.started_at)` in ms, added to B's `start_ms`/`end_ms`. B's `ord` values shift by `A.max_ord + 1`. Segment **ids are preserved** (UPDATE, not copy), so corrections and detections move with no remapping; detections get `transcript_id = A`.
- A's `ended_at` becomes B's `ended_at`. A's `provider` stays (B's provider differing is noted nowhere, as it's a single column; acceptable for a repair).
- Gap marker: new migration **v26 → v27** (main had already reached v26) adding `transcript_gap(id, transcript_id → transcript ON DELETE CASCADE, after_ord, gap_ms, merged_at)`. Persisted at merge time, so the view and notes staleness check can read it.
- Notes staleness: A's draft is shown as partial when a `transcript_gap` row for A has `merged_at` later than the draft's last generation/update time. The draft's generation time is `sermon_note.created_at` (regeneration resets it; edits do not).
- Permission: **Operator-only** (like `SaveSermonNotes`), not `Transcribe`.
- Privacy (FR-082): no error carries segment text; fixed UI messages like the existing notes commands.
- The mobile app is unchanged.

## Status

Approved by the owner on 2026-11-29. ClickUp: 17tnw2bm3y3.


## As built (differences from the plan)

- **Schema v27, not v26.** `main` had already reached v26 (scripture history), so `transcript_gap` is v26 → v27.
- **No Dart fixture change.** The mobile controller never sends transcript or sermon-note commands. `MergeTranscripts` and `TranscriptsMerged` are pinned in `selahcue-lan/tests/test_protocol.rs` only, like the other operator-only commands.
- **New permission `EditTranscripts`** (Operator only), rather than reusing `SaveSermonNotes`.
- **No separate "still recording" check in the controller.** `transcript_repo::merge` refuses any transcript without `ended_at`, and the host writer sets `ended_at` only after its final flush. A controller check against the session's last confirmed id would wrongly block the most common case (stop, restart, stop, merge), because that id stays set after the session ends.
- **Gap marker placement.** The marker is drawn inside the first row after the gap, as a full-width line above it, so the virtualised log's measured row height includes it (ADR-0026). It is not a separate row.
- **The next transcript is found in the webview,** from the already-loaded list. No new list command was needed.
