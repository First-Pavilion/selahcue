//! Changes to SAVED transcripts (17tnw2bm3y3): the host-side seam the `MergeTranscripts` LAN
//! command executes against. A sibling of [`crate::sermon_note_store::SermonNoteStore`], for the
//! identical reason: `selahcue-app` must not depend on `selahcue-data`, so the desktop binary
//! (which depends on both) wires a real implementation in via
//! [`LiveController::set_transcript_editor`](crate::LiveController::set_transcript_editor).
//! The operator never opens the transcript store for writing itself.

/// What a merge did — ids and counts only, never transcript text (FR-082).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeSummary {
    /// How long listening was off between the two halves.
    pub gap_ms: i64,
    /// How many segments moved from the merged-in transcript.
    pub moved_segments: i64,
    /// Whether the merged-in transcript's sermon-note draft was discarded.
    pub discarded_note: bool,
}

/// Edits to saved transcripts.
pub trait TranscriptEditor: Send {
    /// Fold transcript `from_id` into transcript `into_id` (the shape of
    /// `selahcue_data::transcript_repo::merge`). `Err` when the store refuses (not consecutive,
    /// still recording, missing) or fails; the controller answers every `Err` with the same
    /// `Denied`, so the message never reaches a client.
    fn merge(&mut self, into_id: i64, from_id: i64) -> Result<MergeSummary, String>;
}

/// The default: no store wired, so every edit is refused.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullTranscriptEditor;

impl TranscriptEditor for NullTranscriptEditor {
    fn merge(&mut self, _into_id: i64, _from_id: i64) -> Result<MergeSummary, String> {
        Err("transcript storage unavailable".into())
    }
}
