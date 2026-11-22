//! Scripture HISTORY and FAVOURITES (PRD FR-031; ticket 86ak0qn2u).
//!
//! History is the last [`MAX_HISTORY_ENTRIES`] scripture passages that reached the LIVE output,
//! newest first, one row per (reference, translation) pair. Favourites are an operator-ordered
//! list of at most [`MAX_FAVOURITES`] pairs that persists until the operator removes one.
//!
//! The caller (the desktop host) decides WHEN to record: only a passage committed to Live
//! counts, never one merely staged in Preview. This module only stores what it is given and
//! enforces the bounds, so memory and disk stay bounded however long the app runs (no-leak rule).
//!
//! Every write validates its strings against [`MAX_REFERENCE_LEN`] / [`MAX_TRANSLATION_LEN`]
//! and refuses an empty one with [`DataError::TooLarge`] / [`DataError::Refused`], carrying the
//! field name, never the value. The table CHECKs in migration v26 back the same bounds up.

use crate::{DataError, Database, Result};
use rusqlite::params;

/// Hard cap on the history ring. [`record_presented`] keeps only the newest this many rows,
/// pruning the rest in the same transaction as the insert.
pub const MAX_HISTORY_ENTRIES: usize = 100;

/// Hard cap on favourites. [`add_favourite`] refuses a new pair once this many are saved; it
/// never evicts one the operator chose to keep.
pub const MAX_FAVOURITES: usize = 100;

/// Longest reference accepted, in bytes (a real reference such as
/// "Song of Solomon 2:10-13" is far shorter). Mirrors the v26 CHECK.
pub const MAX_REFERENCE_LEN: usize = 128;

/// Longest translation code accepted, in bytes (bundled codes are 3 to 5). Mirrors the v26 CHECK.
pub const MAX_TRANSLATION_LEN: usize = 32;

// The SQL CHECKs in migration v26 hard-code these values; keep them in step.
const _: () = assert!(MAX_REFERENCE_LEN == 128 && MAX_TRANSLATION_LEN == 32);
const _: () = assert!(MAX_HISTORY_ENTRIES > 0 && MAX_FAVOURITES > 0);

/// One history row, newest first in [`history`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub reference: String,
    pub translation: String,
    pub presented_at_ms: i64,
}

/// One favourite, in operator order in [`favourites`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favourite {
    pub id: i64,
    pub reference: String,
    pub translation: String,
}

/// What [`add_favourite`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddFavourite {
    /// Saved at the end of the list, with this id.
    Added(i64),
    /// The pair was already a favourite (this id); nothing changed.
    AlreadyPresent(i64),
}

fn validate(reference: &str, translation: &str) -> Result<()> {
    if reference.trim().is_empty() {
        return Err(DataError::Refused("reference is empty".into()));
    }
    if translation.trim().is_empty() {
        return Err(DataError::Refused("translation is empty".into()));
    }
    if reference.len() > MAX_REFERENCE_LEN {
        return Err(DataError::TooLarge(format!(
            "reference (max {MAX_REFERENCE_LEN} bytes)"
        )));
    }
    if translation.len() > MAX_TRANSLATION_LEN {
        return Err(DataError::TooLarge(format!(
            "translation (max {MAX_TRANSLATION_LEN} bytes)"
        )));
    }
    Ok(())
}

/// Record that `reference` in `translation` reached the Live output at `presented_at_ms`.
///
/// The pair moves to the top: its earlier row (if any) is deleted and a new one inserted, so a
/// pair is never listed twice. The ring is then pruned to [`MAX_HISTORY_ENTRIES`] by `id` (never
/// by the wall-clock timestamp, which can run backwards). All of it is one transaction.
pub fn record_presented(
    db: &Database,
    reference: &str,
    translation: &str,
    presented_at_ms: i64,
) -> Result<()> {
    validate(reference, translation)?;
    let tx = db.conn().unchecked_transaction()?;
    tx.execute(
        "DELETE FROM scripture_history WHERE reference = ?1 AND translation = ?2",
        params![reference, translation],
    )?;
    tx.execute(
        "INSERT INTO scripture_history (reference, translation, presented_at_ms)
         VALUES (?1, ?2, ?3)",
        params![reference, translation, presented_at_ms],
    )?;
    tx.execute(
        "DELETE FROM scripture_history WHERE id NOT IN (
            SELECT id FROM scripture_history ORDER BY id DESC LIMIT ?1
        )",
        params![MAX_HISTORY_ENTRIES as i64],
    )?;
    tx.commit()?;
    Ok(())
}

/// The history, newest first. Bounded on disk by [`record_presented`]; the `LIMIT` is defence
/// in depth.
pub fn history(db: &Database) -> Result<Vec<HistoryEntry>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, reference, translation, presented_at_ms
         FROM scripture_history ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![MAX_HISTORY_ENTRIES as i64], |r| {
        Ok(HistoryEntry {
            id: r.get(0)?,
            reference: r.get(1)?,
            translation: r.get(2)?,
            presented_at_ms: r.get(3)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(DataError::from)
}

/// Delete the whole history. Favourites are untouched.
pub fn clear_history(db: &Database) -> Result<()> {
    db.conn().execute("DELETE FROM scripture_history", [])?;
    Ok(())
}

/// Favourites in operator order. Bounded by [`add_favourite`]; the `LIMIT` is defence in depth.
pub fn favourites(db: &Database) -> Result<Vec<Favourite>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, reference, translation FROM scripture_favourite
         ORDER BY position ASC, id ASC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![MAX_FAVOURITES as i64], |r| {
        Ok(Favourite {
            id: r.get(0)?,
            reference: r.get(1)?,
            translation: r.get(2)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(DataError::from)
}

/// Save a pair as a favourite at the end of the list.
///
/// An existing favourite is left where it is ([`AddFavourite::AlreadyPresent`]). A full list
/// ([`MAX_FAVOURITES`]) refuses with [`DataError::Refused`] and changes nothing.
pub fn add_favourite(db: &Database, reference: &str, translation: &str) -> Result<AddFavourite> {
    validate(reference, translation)?;
    let tx = db.conn().unchecked_transaction()?;
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM scripture_favourite WHERE reference = ?1 AND translation = ?2",
            params![reference, translation],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;
    if let Some(id) = existing {
        return Ok(AddFavourite::AlreadyPresent(id));
    }
    let count: i64 = tx.query_row("SELECT COUNT(*) FROM scripture_favourite", [], |r| r.get(0))?;
    if count >= MAX_FAVOURITES as i64 {
        return Err(DataError::Refused(format!(
            "favourites are full (max {MAX_FAVOURITES})"
        )));
    }
    let next: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM scripture_favourite",
        [],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO scripture_favourite (reference, translation, position) VALUES (?1, ?2, ?3)",
        params![reference, translation, next],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(AddFavourite::Added(id))
}

/// Remove a favourite permanently. `Ok(false)` if no favourite has that id.
pub fn remove_favourite(db: &Database, id: i64) -> Result<bool> {
    let tx = db.conn().unchecked_transaction()?;
    let removed = tx.execute("DELETE FROM scripture_favourite WHERE id = ?1", params![id])? > 0;
    if removed {
        renumber(&tx)?;
    }
    tx.commit()?;
    Ok(removed)
}

/// Move a favourite to `to_index` (0-based; past the end means last). `Ok(false)` if no
/// favourite has that id. Positions are rewritten densely in one transaction.
pub fn move_favourite(db: &Database, id: i64, to_index: usize) -> Result<bool> {
    let tx = db.conn().unchecked_transaction()?;
    let mut ids: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM scripture_favourite ORDER BY position ASC, id ASC LIMIT ?1")?;
        let rows = stmt.query_map(params![MAX_FAVOURITES as i64], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    let Some(from) = ids.iter().position(|&x| x == id) else {
        return Ok(false);
    };
    let moved = ids.remove(from);
    ids.insert(to_index.min(ids.len()), moved);
    write_positions(&tx, &ids)?;
    tx.commit()?;
    Ok(true)
}

fn renumber(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let ids: Vec<i64> = {
        let mut stmt =
            tx.prepare("SELECT id FROM scripture_favourite ORDER BY position ASC, id ASC")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    write_positions(tx, &ids)
}

fn write_positions(tx: &rusqlite::Transaction<'_>, ids: &[i64]) -> Result<()> {
    let mut stmt = tx.prepare("UPDATE scripture_favourite SET position = ?1 WHERE id = ?2")?;
    for (pos, id) in ids.iter().enumerate() {
        stmt.execute(params![pos as i64, id])?;
    }
    Ok(())
}
