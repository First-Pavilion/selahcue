//! SelahCue application wiring.
//!
//! [`LiveController`] maps RBAC-checked LAN control commands onto the presenter and
//! service plan, so a remote/mobile controller drives the audience output. With the
//! `server` feature, [`handler_for`] plugs it into the pinned-TLS control server.

#![forbid(unsafe_code)]

pub mod autosave_store;
mod controller;
pub mod keymap;
mod operator;
#[cfg(feature = "server")]
mod operator_reply;
pub mod scripture_recall_store;
pub mod sermon_note_store;
mod timers;
pub mod transcript_editor;
pub mod transcript_pump;
pub mod transcript_sink;

pub use autosave_store::{AutosaveSlotSummary, AutosaveStore, NullAutosaveStore};
pub use controller::{
    plan_document_items, plan_document_page, plan_from_document, ControllerReply,
    ControllerSnapshot, CrashDecision, LiveController, PlanDocumentPages, PlanExportError, Screen,
    ScreenRegistry, ScreenRole, AUDIENCE_SCREENS, IDENTIFY_TTL, MAX_SAVED_THEMES, MAX_SCREENS,
    MAX_THEME_NAME_LEN,
};
pub use keymap::{CanonicalAction, KeyPress, Keymap};
pub use operator::{
    bundle_import_chunks, is_timer_collection_command, BundleImportRefused, ItemView,
    OperatorShell, OperatorView, RecallLists, RecallRefused,
};
pub use scripture_recall_store::{
    FavouriteAdded, MemoryScriptureRecallStore, RecallEntry, ScriptureRecallStore,
};
pub use sermon_note_store::{NullSermonNoteStore, RegenerationSlot, SermonNoteStore};
pub use transcript_editor::{MergeSummary, NullTranscriptEditor, TranscriptEditor};
pub use transcript_pump::pump_transcript;
pub use transcript_sink::{
    BackgroundTranscriptWriter, BatchingTranscriptWriter, EpochClock, MonotonicClock,
    NullTranscriptSink, SystemEpochClock, SystemMonotonicClock, TranscriptCompletion,
    TranscriptSessionStatus, TranscriptSink, TranscriptStorageHealth, TranscriptStoreWriter,
    FLUSH_INTERVAL, FLUSH_SEGMENT_THRESHOLD, MAX_PENDING_SEGMENTS, MAX_PENDING_SEGMENT_TEXT_LEN,
    MAX_PENDING_SESSIONS, MAX_SESSION_METADATA_BYTES,
};

#[cfg(feature = "server")]
pub use controller::handler_for;
#[cfg(feature = "server")]
pub use operator::RemoteOperator;
