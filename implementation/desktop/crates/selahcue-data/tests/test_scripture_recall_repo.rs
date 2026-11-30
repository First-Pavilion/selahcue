//! Scripture history + favourites (FR-031; ticket 86ak0qn2u).

#![allow(clippy::unwrap_used)]

use selahcue_data::scripture_recall_repo::{
    self as repo, AddFavourite, MAX_FAVOURITES, MAX_HISTORY_ENTRIES, MAX_REFERENCE_LEN,
    MAX_TRANSLATION_LEN,
};
use selahcue_data::{migrations, DataError, Database};

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

fn refs(db: &Database) -> Vec<(String, String)> {
    repo::history(db)
        .unwrap()
        .into_iter()
        .map(|e| (e.reference, e.translation))
        .collect()
}

fn fav_refs(db: &Database) -> Vec<String> {
    repo::favourites(db)
        .unwrap()
        .into_iter()
        .map(|f| f.reference)
        .collect()
}

#[test]
fn history_is_newest_first() {
    let db = db();
    repo::record_presented(&db, "John 3:16", "KJV", 1).unwrap();
    repo::record_presented(&db, "Romans 8:28", "KJV", 2).unwrap();
    assert_eq!(
        refs(&db),
        vec![
            ("Romans 8:28".into(), "KJV".into()),
            ("John 3:16".into(), "KJV".into())
        ]
    );
}

#[test]
fn presenting_a_pair_again_moves_it_to_the_top_without_duplicating_it() {
    let db = db();
    repo::record_presented(&db, "John 3:16", "KJV", 1).unwrap();
    repo::record_presented(&db, "Romans 8:28", "KJV", 2).unwrap();
    repo::record_presented(&db, "John 3:16", "KJV", 3).unwrap();
    let h = repo::history(&db).unwrap();
    assert_eq!(h.len(), 2, "a re-presented pair is not listed twice");
    assert_eq!(h[0].reference, "John 3:16");
    assert_eq!(h[0].presented_at_ms, 3, "the row carries the latest time");
}

#[test]
fn the_same_reference_in_two_translations_is_two_entries() {
    let db = db();
    repo::record_presented(&db, "John 3:16", "KJV", 1).unwrap();
    repo::record_presented(&db, "John 3:16", "WEB", 2).unwrap();
    assert_eq!(
        refs(&db),
        vec![
            ("John 3:16".into(), "WEB".into()),
            ("John 3:16".into(), "KJV".into())
        ]
    );
}

#[test]
fn history_is_capped_at_the_bound_keeping_the_newest() {
    const _: () = assert!(MAX_HISTORY_ENTRIES >= 2);
    let db = db();
    let total = MAX_HISTORY_ENTRIES + 5;
    for i in 0..total {
        repo::record_presented(&db, &format!("Psalm {}:1", i + 1), "KJV", i as i64).unwrap();
    }
    // Count the ROWS on disk, not what `history` returns: its LIMIT would hide a missing prune.
    let on_disk: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM scripture_history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        on_disk as usize, MAX_HISTORY_ENTRIES,
        "the history ring grew past its bound on disk"
    );
    let h = repo::history(&db).unwrap();
    assert_eq!(h[0].reference, format!("Psalm {total}:1"), "newest kept");
    assert!(
        !h.iter().any(|e| e.reference == "Psalm 1:1"),
        "the oldest entry must be pruned"
    );
    // Positive control: below the bound nothing is pruned.
    let fresh = Database::open_in_memory().unwrap();
    for i in 0..(MAX_HISTORY_ENTRIES - 1) {
        repo::record_presented(&fresh, &format!("Psalm {}:1", i + 1), "KJV", i as i64).unwrap();
    }
    assert_eq!(
        repo::history(&fresh).unwrap().len(),
        MAX_HISTORY_ENTRIES - 1
    );
}

#[test]
fn a_backward_clock_does_not_freeze_the_ring() {
    // Ordering and pruning are by id, never by the timestamp.
    let db = db();
    for i in 0..MAX_HISTORY_ENTRIES {
        repo::record_presented(&db, &format!("Psalm {}:1", i + 1), "KJV", 1_000_000).unwrap();
    }
    repo::record_presented(&db, "Jude 1:24", "KJV", 0).unwrap();
    assert_eq!(repo::history(&db).unwrap()[0].reference, "Jude 1:24");
}

#[test]
fn clear_history_empties_it_and_keeps_favourites() {
    let db = db();
    repo::record_presented(&db, "John 3:16", "KJV", 1).unwrap();
    repo::add_favourite(&db, "Psalm 23:1", "KJV").unwrap();
    repo::clear_history(&db).unwrap();
    assert!(repo::history(&db).unwrap().is_empty());
    assert_eq!(fav_refs(&db), vec!["Psalm 23:1".to_string()]);
}

#[test]
fn favourites_keep_insertion_order_and_ignore_a_duplicate() {
    let db = db();
    let a = repo::add_favourite(&db, "Psalm 23:1", "KJV").unwrap();
    repo::add_favourite(&db, "John 3:16", "KJV").unwrap();
    let again = repo::add_favourite(&db, "Psalm 23:1", "KJV").unwrap();
    let AddFavourite::Added(a_id) = a else {
        panic!("first add must add")
    };
    assert_eq!(again, AddFavourite::AlreadyPresent(a_id));
    assert_eq!(fav_refs(&db), vec!["Psalm 23:1", "John 3:16"]);
}

#[test]
fn favourites_persist_across_a_reopen() {
    let file = tempfile::NamedTempFile::new().unwrap();
    {
        let db = Database::open(file.path()).unwrap();
        repo::add_favourite(&db, "Psalm 23:1", "WEB").unwrap();
        repo::record_presented(&db, "John 3:16", "KJV", 5).unwrap();
    }
    let db = Database::open(file.path()).unwrap();
    let f = repo::favourites(&db).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(
        (f[0].reference.as_str(), f[0].translation.as_str()),
        ("Psalm 23:1", "WEB")
    );
    assert_eq!(refs(&db), vec![("John 3:16".into(), "KJV".into())]);
}

#[test]
fn removing_a_favourite_is_permanent_and_unknown_ids_report_false() {
    let file = tempfile::NamedTempFile::new().unwrap();
    {
        let db = Database::open(file.path()).unwrap();
        let AddFavourite::Added(id) = repo::add_favourite(&db, "Psalm 23:1", "KJV").unwrap() else {
            panic!()
        };
        repo::add_favourite(&db, "John 3:16", "KJV").unwrap();
        assert!(repo::remove_favourite(&db, id).unwrap());
        assert!(!repo::remove_favourite(&db, id).unwrap());
        assert!(!repo::remove_favourite(&db, 9_999).unwrap());
    }
    let db = Database::open(file.path()).unwrap();
    assert_eq!(fav_refs(&db), vec!["John 3:16"]);
}

#[test]
fn move_favourite_reorders_and_clamps_past_the_end() {
    let db = db();
    let mut ids = Vec::new();
    for r in ["A 1:1", "B 1:1", "C 1:1"] {
        let AddFavourite::Added(id) = repo::add_favourite(&db, r, "KJV").unwrap() else {
            panic!()
        };
        ids.push(id);
    }
    assert!(repo::move_favourite(&db, ids[2], 0).unwrap());
    assert_eq!(fav_refs(&db), vec!["C 1:1", "A 1:1", "B 1:1"]);
    assert!(repo::move_favourite(&db, ids[2], 99).unwrap());
    assert_eq!(fav_refs(&db), vec!["A 1:1", "B 1:1", "C 1:1"]);
    assert!(!repo::move_favourite(&db, 9_999, 0).unwrap());
    // After a removal the order still holds and a new favourite goes last.
    repo::remove_favourite(&db, ids[0]).unwrap();
    repo::add_favourite(&db, "D 1:1", "KJV").unwrap();
    assert_eq!(fav_refs(&db), vec!["B 1:1", "C 1:1", "D 1:1"]);
}

#[test]
fn a_full_favourites_list_refuses_a_new_pair_and_changes_nothing() {
    const _: () = assert!(MAX_FAVOURITES >= 1);
    let db = db();
    for i in 0..MAX_FAVOURITES {
        repo::add_favourite(&db, &format!("Psalm {}:1", i + 1), "KJV").unwrap();
    }
    assert_eq!(
        repo::add_favourite(&db, "Jude 1:24", "KJV").unwrap(),
        AddFavourite::Full
    );
    let on_disk: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM scripture_favourite", [], |r| r.get(0))
        .unwrap();
    assert_eq!(on_disk as usize, MAX_FAVOURITES);
    // An existing favourite is still recognised when the list is full.
    assert!(matches!(
        repo::add_favourite(&db, "Psalm 1:1", "KJV").unwrap(),
        AddFavourite::AlreadyPresent(_)
    ));
    // Positive control: one slot free admits exactly one more.
    let f = repo::favourites(&db).unwrap();
    repo::remove_favourite(&db, f[0].id).unwrap();
    assert!(matches!(
        repo::add_favourite(&db, "Jude 1:24", "KJV").unwrap(),
        AddFavourite::Added(_)
    ));
}

#[test]
fn oversized_or_empty_strings_are_refused_without_quoting_them() {
    let db = db();
    let long_ref = "x".repeat(MAX_REFERENCE_LEN + 1);
    let long_tr = "T".repeat(MAX_TRANSLATION_LEN + 1);
    for err in [
        repo::record_presented(&db, &long_ref, "KJV", 0).unwrap_err(),
        repo::add_favourite(&db, &long_ref, "KJV").unwrap_err(),
        repo::record_presented(&db, "John 3:16", &long_tr, 0).unwrap_err(),
    ] {
        assert!(matches!(err, DataError::TooLarge(_)), "got {err:?}");
        assert!(!err.to_string().contains("xxxx") && !err.to_string().contains("TTTT"));
    }
    for (r, t) in [("", "KJV"), ("  ", "KJV"), ("John 3:16", "")] {
        assert!(matches!(
            repo::record_presented(&db, r, t, 0).unwrap_err(),
            DataError::Refused(_)
        ));
        assert!(matches!(
            repo::add_favourite(&db, r, t).unwrap_err(),
            DataError::Refused(_)
        ));
    }
    // The bounds themselves are accepted.
    repo::record_presented(&db, &"x".repeat(MAX_REFERENCE_LEN), "KJV", 0).unwrap();
    repo::add_favourite(&db, "John 3:16", &"T".repeat(MAX_TRANSLATION_LEN)).unwrap();
    assert!(repo::history(&db).unwrap().len() == 1 && repo::favourites(&db).unwrap().len() == 1);
}

#[test]
fn a_v25_database_upgrades_in_place_with_empty_history_and_favourites() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_path_buf();
    {
        let _ = Database::open(&path).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO deck (name, deck_json) VALUES ('Kept', '{\"id\":7}');
             DROP TABLE scripture_history;
             DROP TABLE scripture_favourite;
             DROP TABLE transcript_gap; ALTER TABLE session_state DROP COLUMN timers; ALTER TABLE autosave_slot DROP COLUMN timers;
             PRAGMA user_version = 25;",
        )
        .unwrap();
    }
    let db = Database::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), migrations::target_version());
    assert!(repo::history(&db).unwrap().is_empty());
    assert!(repo::favourites(&db).unwrap().is_empty());
    assert_eq!(selahcue_data::deck_repo::load_all(&db).unwrap().len(), 1);
    repo::add_favourite(&db, "Psalm 23:1", "KJV").unwrap();
    assert_eq!(fav_refs(&db), vec!["Psalm 23:1"]);
}
