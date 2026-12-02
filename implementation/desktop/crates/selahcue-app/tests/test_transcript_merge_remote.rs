//! 17tnw2bm3y3: the `MergeTranscripts` LAN command, exercised through `LiveController::apply` —
//! proving it reaches the injected [`TranscriptEditor`] with the exact ids, that the reply carries
//! what the store reported, and that any refusal becomes a `Denied` with no store text in it.

#![allow(clippy::unwrap_used)]

use selahcue_app::{
    ControllerReply, LiveController, MergeSummary, OperatorShell, TranscriptEditor,
};
use selahcue_core::plan::{ItemKind, ServicePlan};
use selahcue_lan::protocol::{Command, DenyReason, ServerMessage};
use selahcue_present::Theme;
use std::sync::{Arc, Mutex};

fn controller() -> LiveController {
    let mut plan = ServicePlan::new("Sunday Service");
    plan.add_item(ItemKind::Section, "Sermon");
    LiveController::new(plan, 320, 180, Theme::dark())
}

const MERGE: Command = Command::MergeTranscripts {
    into_transcript_id: 7,
    from_transcript_id: 8,
};

#[derive(Clone, Default)]
struct SpyEditor(Arc<Mutex<SpyState>>);

#[derive(Default)]
struct SpyState {
    calls: Vec<(i64, i64)>,
    refuse: bool,
}

impl TranscriptEditor for SpyEditor {
    fn merge(&mut self, into_id: i64, from_id: i64) -> Result<MergeSummary, String> {
        let mut s = self.0.lock().unwrap();
        s.calls.push((into_id, from_id));
        if s.refuse {
            return Err("secret transcript words".into());
        }
        Ok(MergeSummary {
            gap_ms: 30_000,
            moved_segments: 2,
            discarded_note: true,
        })
    }
}

#[test]
fn merge_reaches_the_injected_editor_and_replies_with_its_summary() {
    let mut c = controller();
    let editor = SpyEditor::default();
    c.set_transcript_editor(Box::new(editor.clone()));

    let reply = c.apply(&MERGE);

    assert_eq!(editor.0.lock().unwrap().calls, [(7, 8)]);
    assert_eq!(
        reply,
        ControllerReply::Message(ServerMessage::TranscriptsMerged {
            transcript_id: 7,
            gap_ms: 30_000,
            moved_segments: 2,
            discarded_note: true,
        })
    );
}

#[test]
fn a_refused_merge_is_denied_without_the_store_message() {
    let mut c = controller();
    let editor = SpyEditor::default();
    editor.0.lock().unwrap().refuse = true;
    c.set_transcript_editor(Box::new(editor.clone()));

    let reply = c.apply(&MERGE);

    assert_eq!(reply, ControllerReply::Deny(DenyReason::BadRequest));
    assert!(!format!("{reply:?}").contains("secret"));
}

#[test]
fn with_no_editor_wired_a_merge_is_denied() {
    let mut c = controller();
    assert_eq!(
        c.apply(&MERGE),
        ControllerReply::Deny(DenyReason::BadRequest)
    );
}

#[test]
fn a_merge_does_not_mark_live_state_dirty() {
    // It edits the durable transcript store only, never the live/preview state or the plan.
    let mut c = controller();
    c.set_transcript_editor(Box::new(SpyEditor::default()));
    let _ = c.take_state_dirty();
    let _ = c.apply(&MERGE);
    assert!(!c.take_state_dirty());
}

#[test]
fn the_local_operator_shell_merges_through_the_controller() {
    let mut c = controller();
    let editor = SpyEditor::default();
    c.set_transcript_editor(Box::new(editor.clone()));
    let shell = OperatorShell::new(Arc::new(Mutex::new(c)));

    let summary = shell.merge_transcripts(7, 8);

    assert_eq!(editor.0.lock().unwrap().calls, [(7, 8)]);
    assert_eq!(
        summary,
        Some(MergeSummary {
            gap_ms: 30_000,
            moved_segments: 2,
            discarded_note: true,
        })
    );
    editor.0.lock().unwrap().refuse = true;
    assert_eq!(shell.merge_transcripts(7, 8), None);
}
