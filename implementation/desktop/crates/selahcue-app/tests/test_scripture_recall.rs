//! Scripture history + favourites through the controller (FR-031; ticket 86ak0qn2u).

#![allow(clippy::unwrap_used)]

use selahcue_app::{
    ControllerReply, FavouriteAdded, LiveController, MemoryScriptureRecallStore, RecallEntry,
    ScriptureRecallStore,
};
use selahcue_core::plan::{ItemKind, ServicePlan};
use selahcue_lan::protocol::{
    Command, DenyReason, ScriptureRecallView, ServerMessage, MAX_SCRIPTURE_FAVOURITES,
    MAX_SCRIPTURE_HISTORY,
};
use selahcue_present::Theme;

fn controller() -> LiveController {
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    LiveController::new(plan, 320, 180, Theme::dark())
}

fn stage(c: &mut LiveController, reference: &str, translation: Option<&str>) {
    assert_eq!(
        c.apply(&Command::StageScripture {
            reference: reference.into(),
            translation: translation.map(str::to_string),
        }),
        ControllerReply::Ack
    );
}

fn recall(c: &mut LiveController) -> (Vec<ScriptureRecallView>, Vec<ScriptureRecallView>) {
    match c.apply(&Command::ListScriptureRecall) {
        ControllerReply::Message(ServerMessage::ScriptureRecall {
            history,
            favourites,
        }) => (history, favourites),
        other => panic!("expected ScriptureRecall, got {other:?}"),
    }
}

fn history_pairs(c: &mut LiveController) -> Vec<(String, String)> {
    recall(c)
        .0
        .into_iter()
        .map(|v| (v.reference, v.translation))
        .collect()
}

fn pair(r: &str, t: &str) -> (String, String) {
    (r.to_string(), t.to_string())
}

#[test]
fn staging_alone_adds_nothing_and_go_live_records_the_pair() {
    let mut c = controller();
    stage(&mut c, "John 3:16", Some("WEB"));
    assert!(
        history_pairs(&mut c).is_empty(),
        "Preview alone is not history"
    );
    assert_eq!(c.apply(&Command::GoLive), ControllerReply::Ack);
    assert_eq!(history_pairs(&mut c), vec![pair("John 3:16", "WEB")]);
    let (h, _) = recall(&mut c);
    assert!(h[0].presented_at_ms.is_some() && h[0].unavailable.is_none());
}

#[test]
fn going_live_with_a_plan_item_records_nothing() {
    let mut c = controller();
    c.apply(&Command::Next);
    assert_eq!(c.apply(&Command::GoLive), ControllerReply::Ack);
    assert!(history_pairs(&mut c).is_empty());
}

#[test]
fn a_range_is_recorded_as_the_verse_that_was_shown_newest_first_without_duplicates() {
    let mut c = controller();
    stage(&mut c, "Romans 8:28-30", None);
    c.apply(&Command::GoLive);
    stage(&mut c, "John 3:16", None);
    c.apply(&Command::GoLive);
    stage(&mut c, "Romans 8:28", None);
    c.apply(&Command::GoLive);
    assert_eq!(
        history_pairs(&mut c),
        vec![pair("Romans 8:28", "KJV"), pair("John 3:16", "KJV")]
    );
}

#[test]
fn following_records_only_when_it_moves_live() {
    let mut c = controller();
    // Nothing live: follow only stages.
    c.apply(&Command::FollowScripture {
        reference: "Psalm 23:1".into(),
        translation: Some("ASV".into()),
    });
    assert!(history_pairs(&mut c).is_empty());
    c.apply(&Command::GoLive);
    // A scripture is live: the follow advances Live and is recorded in its translation.
    c.apply(&Command::FollowScripture {
        reference: "Psalm 23:2".into(),
        translation: Some("ASV".into()),
    });
    assert_eq!(
        history_pairs(&mut c),
        vec![pair("Psalms 23:2", "ASV"), pair("Psalms 23:1", "ASV")]
    );
}

#[test]
fn a_history_entry_re_presents_in_its_own_translation_in_two_actions() {
    let mut c = controller();
    stage(&mut c, "John 3:16", Some("WEB"));
    c.apply(&Command::GoLive);
    stage(&mut c, "Psalm 23:1", None);
    c.apply(&Command::GoLive);
    let entry = recall(&mut c).0.pop().unwrap();
    assert_eq!(entry.reference, "John 3:16");
    // Action 1: stage the entry exactly as listed. Action 2: Go Live.
    stage(&mut c, &entry.reference, Some(&entry.translation));
    assert_eq!(c.apply(&Command::GoLive), ControllerReply::Ack);
    assert_eq!(history_pairs(&mut c)[0], pair("John 3:16", "WEB"));
}

#[test]
fn recall_commands_never_change_preview_or_live() {
    let mut c = controller();
    stage(&mut c, "John 3:16", None);
    c.apply(&Command::GoLive);
    stage(&mut c, "Psalm 23:1", None);
    let preview = c.presenter().preview_output().clone();
    let live = c.presenter().live_output().clone();
    let cmds = [
        Command::ListScriptureRecall,
        Command::AddScriptureFavourite {
            reference: "Jude 1:24".into(),
            translation: "KJV".into(),
        },
        Command::ClearScriptureHistory,
    ];
    for cmd in cmds {
        assert!(
            matches!(c.apply(&cmd), ControllerReply::Message(_)),
            "{cmd:?}"
        );
        assert!(
            c.presenter().preview_output() == &preview,
            "{cmd:?} touched Preview"
        );
        assert!(c.presenter().live_output() == &live, "{cmd:?} touched Live");
    }
}

#[test]
fn favourites_add_canonically_reorder_remove_and_clear_history_keeps_them() {
    let mut c = controller();
    let add = |c: &mut LiveController, r: &str, t: &str| {
        c.apply(&Command::AddScriptureFavourite {
            reference: r.into(),
            translation: t.into(),
        })
    };
    assert!(matches!(
        add(&mut c, "jn 3:16", "KJV"),
        ControllerReply::Message(_)
    ));
    // The same passage spelled differently is the same favourite.
    add(&mut c, "John 3:16", "KJV");
    add(&mut c, "Psalm 23:1", "WEB");
    let favs = recall(&mut c).1;
    let names: Vec<_> = favs.iter().map(|f| f.reference.as_str()).collect();
    // Stored canonically: "jn" becomes "John", "Psalm" becomes "Psalms".
    assert_eq!(names, vec!["John 3:16", "Psalms 23:1"]);
    assert!(favs.iter().all(|f| f.presented_at_ms.is_none()));

    let psalm = favs[1].id;
    c.apply(&Command::MoveScriptureFavourite {
        id: psalm,
        to_index: 0,
    });
    assert_eq!(recall(&mut c).1[0].reference, "Psalms 23:1");

    stage(&mut c, "Jude 1:24", None);
    c.apply(&Command::GoLive);
    c.apply(&Command::ClearScriptureHistory);
    let (h, f) = recall(&mut c);
    assert!(h.is_empty(), "history cleared");
    assert_eq!(f.len(), 2, "favourites survive clearing the history");

    assert!(matches!(
        c.apply(&Command::RemoveScriptureFavourite { id: psalm }),
        ControllerReply::Message(_)
    ));
    assert_eq!(recall(&mut c).1.len(), 1);
}

#[test]
fn invalid_favourites_and_unknown_ids_are_denied_and_change_nothing() {
    let mut c = controller();
    let deny = ControllerReply::Deny(DenyReason::BadRequest);
    for (r, t) in [
        ("John 3:16", "NOPE"),
        ("not a reference", "KJV"),
        ("Hezekiah 1:1", "KJV"),
        ("John 99:1", "KJV"),
        ("", "KJV"),
    ] {
        let reply = c.apply(&Command::AddScriptureFavourite {
            reference: r.into(),
            translation: t.into(),
        });
        assert_eq!(reply, deny, "{r:?} {t:?}");
    }
    let long = format!("John 3:16{}", " ".repeat(200));
    assert_eq!(
        c.apply(&Command::AddScriptureFavourite {
            reference: long,
            translation: "KJV".into()
        }),
        deny
    );
    assert_eq!(c.apply(&Command::RemoveScriptureFavourite { id: 42 }), deny);
    assert_eq!(
        c.apply(&Command::MoveScriptureFavourite {
            id: 42,
            to_index: 0
        }),
        deny
    );
    assert!(recall(&mut c).1.is_empty());
}

#[test]
fn an_entry_that_no_longer_resolves_is_listed_as_unavailable_with_a_reason() {
    let mut store = MemoryScriptureRecallStore::new();
    store.record_presented("John 3:16", "KJV").unwrap();
    store.record_presented("John 3:16", "GONE").unwrap();
    store.record_presented("John 99:1", "KJV").unwrap();
    let mut c = controller();
    c.set_scripture_recall_store(Box::new(store));
    let (h, _) = recall(&mut c);
    let by = |r: &str, t: &str| {
        h.iter()
            .find(|v| v.reference == r && v.translation == t)
            .unwrap()
            .unavailable
            .clone()
    };
    assert_eq!(by("John 3:16", "KJV"), None, "positive control");
    assert!(by("John 3:16", "GONE").unwrap().contains("GONE"));
    assert!(by("John 99:1", "KJV").unwrap().contains("not found"));
}

/// A store that fails every call: a broken history must never block or undo Go Live.
struct FailingStore;
impl ScriptureRecallStore for FailingStore {
    fn record_presented(&mut self, _: &str, _: &str) -> Result<(), String> {
        Err("disk full".into())
    }
    fn history(&mut self) -> Result<Vec<RecallEntry>, String> {
        Err("disk full".into())
    }
    fn clear_history(&mut self) -> Result<(), String> {
        Err("disk full".into())
    }
    fn favourites(&mut self) -> Result<Vec<RecallEntry>, String> {
        Err("disk full".into())
    }
    fn add_favourite(&mut self, _: &str, _: &str) -> Result<FavouriteAdded, String> {
        Err("disk full".into())
    }
    fn remove_favourite(&mut self, _: i64) -> Result<bool, String> {
        Err("disk full".into())
    }
    fn move_favourite(&mut self, _: i64, _: usize) -> Result<bool, String> {
        Err("disk full".into())
    }
}

#[test]
fn a_failing_store_never_blocks_go_live_and_its_reads_are_denied() {
    let mut c = controller();
    c.set_scripture_recall_store(Box::new(FailingStore));
    stage(&mut c, "John 3:16", None);
    assert_eq!(c.apply(&Command::GoLive), ControllerReply::Ack);
    assert!(
        c.presenter().live_output().average_luminance() > 1e-6,
        "the verse is on Live despite the store failing"
    );
    assert_eq!(
        c.apply(&Command::ListScriptureRecall),
        ControllerReply::Deny(DenyReason::BadRequest)
    );
}

#[test]
fn the_in_memory_history_is_capped_keeping_the_newest() {
    const _: () = assert!(MAX_SCRIPTURE_HISTORY >= 2);
    let mut s = MemoryScriptureRecallStore::new();
    for i in 0..(MAX_SCRIPTURE_HISTORY + 5) {
        s.record_presented(&format!("Psalm {}:1", i + 1), "KJV")
            .unwrap();
    }
    let h = s.history().unwrap();
    assert_eq!(
        h.len(),
        MAX_SCRIPTURE_HISTORY,
        "the history grew past its bound"
    );
    assert_eq!(
        h[0].reference,
        format!("Psalm {}:1", MAX_SCRIPTURE_HISTORY + 5)
    );
    assert!(
        !h.iter().any(|e| e.reference == "Psalm 1:1"),
        "oldest pruned"
    );
    // Positive control: under the bound, nothing is pruned.
    let mut fresh = MemoryScriptureRecallStore::new();
    for i in 0..(MAX_SCRIPTURE_HISTORY - 1) {
        fresh
            .record_presented(&format!("Psalm {}:1", i + 1), "KJV")
            .unwrap();
    }
    assert_eq!(fresh.history().unwrap().len(), MAX_SCRIPTURE_HISTORY - 1);
}

#[test]
fn the_in_memory_favourites_refuse_past_the_cap() {
    const _: () = assert!(MAX_SCRIPTURE_FAVOURITES >= 1);
    let mut s = MemoryScriptureRecallStore::new();
    for i in 0..MAX_SCRIPTURE_FAVOURITES {
        assert_eq!(
            s.add_favourite(&format!("Psalm {}:1", i + 1), "KJV")
                .unwrap(),
            FavouriteAdded::Added
        );
    }
    assert_eq!(
        s.add_favourite("Jude 1:24", "KJV").unwrap(),
        FavouriteAdded::Full
    );
    assert_eq!(s.favourites().unwrap().len(), MAX_SCRIPTURE_FAVOURITES);
    // The controller turns a full list into a denial.
    let mut c = controller();
    c.set_scripture_recall_store(Box::new(s));
    assert_eq!(
        c.apply(&Command::AddScriptureFavourite {
            reference: "Jude 1:24".into(),
            translation: "KJV".into()
        }),
        ControllerReply::Deny(DenyReason::BadRequest)
    );
}

#[test]
fn history_is_recorded_in_canonical_spelling_so_spellings_do_not_duplicate() {
    let mut c = controller();
    stage(&mut c, "jn 3:16", None);
    c.apply(&Command::GoLive);
    stage(&mut c, "John 3:16", None);
    c.apply(&Command::GoLive);
    assert_eq!(history_pairs(&mut c), vec![pair("John 3:16", "KJV")]);
}

#[test]
fn a_range_or_chapter_favourite_is_saved_as_the_verse_it_stages() {
    let mut c = controller();
    for r in ["Psalm 23", "John 3:16-18"] {
        c.apply(&Command::AddScriptureFavourite {
            reference: r.into(),
            translation: "KJV".into(),
        });
    }
    let favs: Vec<String> = recall(&mut c).1.into_iter().map(|f| f.reference).collect();
    assert_eq!(
        favs,
        vec!["Psalms 23:1".to_string(), "John 3:16".to_string()]
    );
    // Staging a saved favourite shows exactly what it lists.
    stage(&mut c, &favs[0], Some("KJV"));
    c.apply(&Command::GoLive);
    assert_eq!(history_pairs(&mut c), vec![pair("Psalms 23:1", "KJV")]);
}
