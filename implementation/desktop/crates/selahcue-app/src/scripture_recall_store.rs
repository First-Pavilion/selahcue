//! A store for scripture HISTORY and FAVOURITES (PRD FR-031; ticket 86ak0qn2u).
//!
//! The same seam shape as [`crate::autosave_store`] and [`crate::sermon_note_store`]:
//! `selahcue-app` must not depend on `selahcue-data`, so [`LiveController`](crate::LiveController)
//! holds a `Box<dyn ScriptureRecallStore>` and the desktop host wires in one backed by its own
//! `Database` (`selahcue_data::scripture_recall_repo`).
//!
//! The default is [`MemoryScriptureRecallStore`], not a no-op: the operator's stand-alone demo
//! shell (no database) still gets a working history and favourites for the session, bounded by
//! the same caps as the durable store and simply lost on exit.
//!
//! Every method is cheap (a handful of rows, at most [`MAX_SCRIPTURE_HISTORY`] /
//! [`MAX_SCRIPTURE_FAVOURITES`]), so the controller calls them synchronously from `apply`.

use selahcue_lan::protocol::{MAX_SCRIPTURE_FAVOURITES, MAX_SCRIPTURE_HISTORY};
use std::collections::VecDeque;

/// One stored history entry or favourite. `presented_at_ms` is `Some` for history only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallEntry {
    pub id: i64,
    pub reference: String,
    pub translation: String,
    pub presented_at_ms: Option<i64>,
}

/// What [`ScriptureRecallStore::add_favourite`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavouriteAdded {
    /// Saved at the end of the list.
    Added,
    /// Already a favourite; nothing changed.
    AlreadyPresent,
    /// The list is full ([`MAX_SCRIPTURE_FAVOURITES`]); nothing changed.
    Full,
}

/// A store for scripture history and favourites. `Err` is a genuine storage failure only; an
/// empty list is `Ok(Vec::new())`.
pub trait ScriptureRecallStore: Send {
    /// Record that `reference` in `translation` reached Live just now. The pair moves to the
    /// top of the history (never listed twice) and the history stays at most
    /// [`MAX_SCRIPTURE_HISTORY`] entries. The store stamps the time.
    fn record_presented(&mut self, reference: &str, translation: &str) -> Result<(), String>;
    /// The history, newest first.
    fn history(&mut self) -> Result<Vec<RecallEntry>, String>;
    /// Delete the whole history; favourites stay.
    fn clear_history(&mut self) -> Result<(), String>;
    /// The favourites, in operator order.
    fn favourites(&mut self) -> Result<Vec<RecallEntry>, String>;
    /// Save a pair as a favourite at the end of the list.
    fn add_favourite(
        &mut self,
        reference: &str,
        translation: &str,
    ) -> Result<FavouriteAdded, String>;
    /// Remove a favourite. `Ok(false)` if no favourite has that id.
    fn remove_favourite(&mut self, id: i64) -> Result<bool, String>;
    /// Move a favourite to `to_index` (past the end means last). `Ok(false)` for an unknown id.
    fn move_favourite(&mut self, id: i64, to_index: usize) -> Result<bool, String>;
}

/// The default, in-memory store: the same behaviour and bounds as the durable one, for the
/// session only. Ids and timestamps come from one counter (it has no clock to read).
#[derive(Debug, Default)]
pub struct MemoryScriptureRecallStore {
    /// Newest at the front. Never longer than [`MAX_SCRIPTURE_HISTORY`].
    history: VecDeque<RecallEntry>,
    favourites: Vec<RecallEntry>,
    next_id: i64,
}

impl MemoryScriptureRecallStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn issue_id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }
}

impl ScriptureRecallStore for MemoryScriptureRecallStore {
    fn record_presented(&mut self, reference: &str, translation: &str) -> Result<(), String> {
        self.history
            .retain(|e| !(e.reference == reference && e.translation == translation));
        let id = self.issue_id();
        self.history.push_front(RecallEntry {
            id,
            reference: reference.to_string(),
            translation: translation.to_string(),
            presented_at_ms: Some(id),
        });
        self.history.truncate(MAX_SCRIPTURE_HISTORY);
        Ok(())
    }

    fn history(&mut self) -> Result<Vec<RecallEntry>, String> {
        Ok(self.history.iter().cloned().collect())
    }

    fn clear_history(&mut self) -> Result<(), String> {
        self.history.clear();
        Ok(())
    }

    fn favourites(&mut self) -> Result<Vec<RecallEntry>, String> {
        Ok(self.favourites.clone())
    }

    fn add_favourite(
        &mut self,
        reference: &str,
        translation: &str,
    ) -> Result<FavouriteAdded, String> {
        if self
            .favourites
            .iter()
            .any(|f| f.reference == reference && f.translation == translation)
        {
            return Ok(FavouriteAdded::AlreadyPresent);
        }
        if self.favourites.len() >= MAX_SCRIPTURE_FAVOURITES {
            return Ok(FavouriteAdded::Full);
        }
        let id = self.issue_id();
        self.favourites.push(RecallEntry {
            id,
            reference: reference.to_string(),
            translation: translation.to_string(),
            presented_at_ms: None,
        });
        Ok(FavouriteAdded::Added)
    }

    fn remove_favourite(&mut self, id: i64) -> Result<bool, String> {
        let before = self.favourites.len();
        self.favourites.retain(|f| f.id != id);
        Ok(self.favourites.len() != before)
    }

    fn move_favourite(&mut self, id: i64, to_index: usize) -> Result<bool, String> {
        let Some(from) = self.favourites.iter().position(|f| f.id == id) else {
            return Ok(false);
        };
        let moved = self.favourites.remove(from);
        let to = to_index.min(self.favourites.len());
        self.favourites.insert(to, moved);
        Ok(true)
    }
}
