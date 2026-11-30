//! The plan bundle (FR-139, 86ak0qn15) end to end through the host: export from one controller,
//! write a real bundle, read it back, send it to a FRESH controller in frame-sized chunks, and
//! store the result in a FRESH database. Also the host's own import guarantees: nothing is
//! visible before Commit, a refusal discards the pending import, and live output is untouched.

#![allow(clippy::unwrap_used)]

use selahcue_app::{
    bundle_import_chunks, plan_document_items, plan_from_document, ControllerReply, LiveController,
    PlanDocumentPages, PlanExportError,
};
use selahcue_core::deck_ref::{DeckLinkMatch, PortableDeckLink};
use selahcue_core::plan::{
    stanzas_from_text, ItemContent, ItemKind, ServicePlan, MAX_IMPORT_STANZA_BYTES, MAX_PLAN_ITEMS,
};
use selahcue_data::{plan_repo, Database};
use selahcue_import::plan_bundle::{bind, read_bundle, write_bundle};
use selahcue_import::MemorySource;
use selahcue_lan::protocol::{Command, PlanDocumentItemView, ServerMessage};
use selahcue_present::Theme;

/// The control link's real frame cap (`selahcue_lan::MAX_MESSAGE_BYTES`).
const FRAME_CAP: usize = 64 * 1024;

fn controller(plan: ServicePlan) -> LiveController {
    LiveController::new(plan, 320, 180, Theme::dark())
}

fn ack(c: &mut LiveController, cmd: Command) -> bool {
    matches!(c.apply(&cmd), ControllerReply::Ack)
}

/// Export page by page, as an operator does, asserting every page fits one frame. Returns the
/// document and the number of pages it took.
fn export_paged(c: &mut LiveController) -> ((String, Vec<PlanDocumentItemView>), usize) {
    let mut pages = PlanDocumentPages::default();
    let mut n = 0;
    while let Some(from) = pages.next_from() {
        let page = match c.apply(&Command::ExportPlan { from }) {
            ControllerReply::Message(m @ ServerMessage::PlanDocument { .. }) => m,
            _ => panic!("ExportPlan must reply with a plan document page"),
        };
        let frame = selahcue_lan::protocol::to_json(&page).unwrap();
        assert!(
            frame.len() <= FRAME_CAP,
            "an export page is {} bytes, over the frame cap",
            frame.len()
        );
        pages.accept(page).unwrap();
        n += 1;
        assert!(
            n <= MAX_PLAN_ITEMS,
            "an export must make progress on every page"
        );
    }
    (pages.finish().unwrap(), n)
}

fn export_doc(c: &mut LiveController) -> (String, Vec<PlanDocumentItemView>) {
    export_paged(c).0
}

/// No presentation is in any library here: every deck link binds as missing.
fn not_in_library(l: &PortableDeckLink) -> (ItemContent, DeckLinkMatch) {
    selahcue_core::deck_ref::import_deck_link(l, |_| None)
}

/// 56 items of every kind, with big lyrics so the import cannot fit one frame.
fn source_plan() -> ServicePlan {
    let mut p = ServicePlan::new("Christmas Eve");
    let verse = "Silent night holy night all is calm all is bright\n".repeat(70);
    for i in 0..8 {
        p.add_item(ItemKind::Section, format!("Part {i}"));
        let a = p.add_item(ItemKind::Announcement, format!("Welcome {i}"));
        p.set_item_owner(a, Some("Host".into())).unwrap();
        p.set_item_planned_secs(a, Some(90)).unwrap();
        p.get_mut(a).unwrap().stanzas = stanzas_from_text(&verse);
        let s = p.add_item(ItemKind::Song, format!("Carol {i}"));
        p.get_mut(s).unwrap().stanzas = stanzas_from_text(&format!("{verse}\n\n{verse}"));
        p.set_item_theme(s, Some("song-center".into())).unwrap();
        let r = p.add_item(ItemKind::Scripture, format!("Luke {i}"));
        p.set_item_content(
            r,
            Some(ItemContent::Scripture {
                reference: "Luke 2:1-7".into(),
                translation: Some("KJV".into()),
                verses_per_slide: None,
                verse_numbers: None,
            }),
        )
        .unwrap();
        let d = p.add_item(ItemKind::SlideGroup, format!("Slides {i}"));
        p.set_item_content(
            d,
            Some(ItemContent::Deck {
                deck_id: 3,
                slide_count: Some(5),
                label: Some("Nativity".into()),
            }),
        )
        .unwrap();
        p.add_item(ItemKind::Media, format!("Video {i}"));
        let t = p.add_item(ItemKind::Timer, format!("Timer {i}"));
        p.set_item_planned_secs(t, Some(600)).unwrap();
    }
    p
}

/// What the receiving machine's operator does: read, bind and send in chunks.
fn import_into(dst: &mut LiveController, bundle: Vec<u8>) -> (usize, ServicePlan) {
    let parsed = read_bundle(&mut MemorySource::new(bundle), &|| false).unwrap();
    let bound = bind(&parsed, not_in_library).unwrap();
    let items = plan_document_items(&bound.plan);
    let chunks = bundle_import_chunks(7, items.clone(), FRAME_CAP).unwrap();
    let n_chunks = chunks.len();
    assert!(ack(
        dst,
        Command::BeginPlanBundleImport {
            import_id: 7,
            name: bound.plan.name.clone(),
            total: items.len() as u32,
        }
    ));
    for chunk in chunks {
        let frame = selahcue_lan::protocol::to_json(&selahcue_lan::protocol::Request::new(
            u64::MAX,
            chunk.clone(),
        ))
        .unwrap();
        assert!(frame.len() <= FRAME_CAP, "a chunk is over the frame cap");
        assert!(ack(dst, chunk));
    }
    assert!(ack(dst, Command::CommitPlanBundleImport { import_id: 7 }));
    (n_chunks, bound.plan)
}

fn bundle_of(src: &mut LiveController) -> Vec<u8> {
    let (name, items) = export_doc(src);
    let plan = plan_from_document(&name, &items).unwrap();
    // The source machine's deck library: deck 3 has no identity it can name here, so the link
    // travels unidentified (and can only import as missing).
    write_bundle(
        &plan,
        |c| selahcue_core::deck_ref::export_deck_link(c, |_| None),
        |_| None,
        "test",
    )
    .unwrap()
}

#[test]
fn a_bundle_moves_a_56_item_plan_to_a_fresh_host_in_chunks_item_by_item() {
    let source = source_plan();
    assert!(source.len() >= 50);
    let mut src = controller(source.clone());
    let mut dst = controller(ServicePlan::new("Empty"));
    let (chunks, bound) = import_into(&mut dst, bundle_of(&mut src));
    assert!(
        chunks > 1,
        "the plan must need several frames, or the chunking was not exercised"
    );
    let got = dst.plan();
    assert_eq!(got.name, source.name);
    assert_eq!(got.len(), source.len());
    for (s, d) in source.items().iter().zip(got.items()) {
        assert_eq!(d.kind, s.kind);
        assert_eq!(d.title, s.title);
        assert_eq!(d.planned_secs, s.planned_secs);
        assert_eq!(d.owner, s.owner);
        assert_eq!(d.theme, s.theme);
        assert_eq!(d.stanzas, s.stanzas);
        match &s.content {
            // Deck 3 on the source is NOT deck 3 here: the link is the missing state, by name.
            Some(ItemContent::Deck { .. }) => assert_eq!(
                d.content,
                Some(ItemContent::Deck {
                    deck_id: selahcue_core::deck_ref::UNRESOLVED_DECK_ID,
                    slide_count: None,
                    label: Some("Nativity".into())
                })
            ),
            other => assert_eq!(&d.content, other),
        }
    }
    assert_eq!(
        got.items(),
        bound.items(),
        "the host installed exactly what was bound"
    );
}

#[test]
fn a_clean_install_imports_into_a_fresh_database_item_by_item() {
    let mut src = controller(source_plan());
    let mut dst = controller(ServicePlan::new("Empty"));
    import_into(&mut dst, bundle_of(&mut src));
    let db = Database::open_in_memory().unwrap();
    assert!(plan_repo::list(&db).unwrap().is_empty(), "a clean install");
    let id = plan_repo::insert(&db, dst.plan()).unwrap();
    let loaded = plan_repo::load(&db, id).unwrap();
    assert_eq!(loaded.name, dst.plan().name);
    assert_eq!(loaded.items(), dst.plan().items());
}

#[test]
fn nothing_is_visible_before_commit_and_a_short_import_cannot_commit() {
    let before = source_plan();
    let mut c = controller(before.clone());
    let items = plan_document_items(&before);
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 1,
            name: "Incoming".into(),
            total: items.len() as u32,
        }
    ));
    assert!(ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 1,
            items: items[..10].to_vec(),
        }
    ));
    assert_eq!(c.pending_bundle_items(), Some(10));
    assert_eq!(c.plan(), &before, "a pending import is invisible");
    assert!(
        !ack(&mut c, Command::CommitPlanBundleImport { import_id: 1 }),
        "10 of 56 items must not commit"
    );
    assert_eq!(c.plan(), &before);
    assert_eq!(c.pending_bundle_items(), None);
}

#[test]
fn one_bad_item_discards_the_whole_pending_import() {
    let mut c = controller(ServicePlan::new("Keep"));
    let mut items = plan_document_items(&source_plan());
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 2,
            name: "Incoming".into(),
            total: items.len() as u32,
        }
    ));
    let (good, rest) = items.split_at_mut(5);
    assert!(ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 2,
            items: good.to_vec(),
        }
    ));
    rest[0].lyrics = Some("x".repeat(MAX_IMPORT_STANZA_BYTES + 1));
    assert!(!ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 2,
            items: rest.to_vec(),
        }
    ));
    assert_eq!(c.pending_bundle_items(), None, "the refusal discarded it");
    assert!(!ack(
        &mut c,
        Command::CommitPlanBundleImport { import_id: 2 }
    ));
    assert_eq!(c.plan().name, "Keep");
    assert!(c.plan().is_empty());
}

#[test]
fn the_host_refuses_wrong_ids_and_more_items_than_announced_or_allowed() {
    let mut c = controller(ServicePlan::new("Keep"));
    assert!(!ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 3,
            name: "Big".into(),
            total: (MAX_PLAN_ITEMS + 1) as u32,
        }
    ));
    // Positive control: exactly the cap opens.
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 3,
            name: "Big".into(),
            total: MAX_PLAN_ITEMS as u32,
        }
    ));
    let one = plan_document_items(&source_plan())[1..2].to_vec();
    assert!(!ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 4,
            items: one.clone(),
        }
    ));
    assert_eq!(c.pending_bundle_items(), None);
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 5,
            name: "Small".into(),
            total: 1,
        }
    ));
    let two = vec![one[0].clone(), one[0].clone()];
    assert!(!ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 5,
            items: two,
        }
    ));
    assert_eq!(c.plan().name, "Keep");
}

#[test]
fn committing_an_import_never_changes_the_live_output_and_can_be_undone() {
    let before = source_plan();
    let mut c = controller(before.clone());
    let live_id = before.items()[1].id.0;
    assert!(ack(&mut c, Command::SelectItem { item_id: live_id }));
    assert!(ack(&mut c, Command::GoLive));
    let on_air = c.presenter().live_slide().cloned();
    assert!(on_air.is_some());
    let mut other = ServicePlan::new("Other");
    other.add_item(ItemKind::Song, "Something else");
    let items = plan_document_items(&other);
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 9,
            name: "Other".into(),
            total: 1,
        }
    ));
    assert!(ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 9,
            items,
        }
    ));
    assert!(ack(
        &mut c,
        Command::CommitPlanBundleImport { import_id: 9 }
    ));
    assert_eq!(c.plan().name, "Other");
    assert_eq!(
        c.presenter().live_slide().cloned(),
        on_air,
        "the audience output is untouched by an import (NFR-024)"
    );
    c.undo_plan();
    assert_eq!(
        c.plan(),
        &before,
        "an import is undoable like any plan replacement"
    );
}

#[test]
fn a_theme_the_host_does_not_have_is_dropped_not_refused() {
    let mut c = controller(ServicePlan::new("Keep"));
    let mut p = ServicePlan::new("Themed");
    let s = p.add_item(ItemKind::Song, "Song");
    p.set_item_theme(s, Some("a-theme-from-another-church".into()))
        .unwrap();
    let items = plan_document_items(&p);
    assert!(ack(
        &mut c,
        Command::BeginPlanBundleImport {
            import_id: 1,
            name: "Themed".into(),
            total: 1,
        }
    ));
    assert!(ack(
        &mut c,
        Command::AppendPlanBundleItems {
            import_id: 1,
            items
        }
    ));
    assert!(ack(
        &mut c,
        Command::CommitPlanBundleImport { import_id: 1 }
    ));
    assert_eq!(c.plan().items()[0].theme, None);
}

#[test]
fn an_item_too_large_for_one_frame_cannot_be_sent_at_all() {
    let mut p = ServicePlan::new("Huge");
    let s = p.add_item(ItemKind::Song, "Song");
    p.get_mut(s).unwrap().stanzas = stanzas_from_text(&"y".repeat(4000));
    let items = plan_document_items(&p);
    assert!(bundle_import_chunks(1, items.clone(), FRAME_CAP).is_some());
    assert!(
        bundle_import_chunks(1, items, 1000).is_none(),
        "an item that alone exceeds the cap must refuse the send, not truncate"
    );
}

/// A full-size plan: `MAX_PLAN_ITEMS` songs, each with lyrics at the per-item cap.
fn full_plan() -> ServicePlan {
    let mut p = ServicePlan::new("Conference week");
    let line = "Great is thy faithfulness morning by morning new mercies I see\n";
    let mut lyrics = line.repeat(MAX_IMPORT_STANZA_BYTES / line.len());
    lyrics.truncate(MAX_IMPORT_STANZA_BYTES - 1);
    for i in 0..MAX_PLAN_ITEMS {
        let s = p.add_item(ItemKind::Song, format!("Hymn {i}"));
        p.set_item_owner(s, Some("Worship team".into())).unwrap();
        p.get_mut(s).unwrap().stanzas = stanzas_from_text(&lyrics);
    }
    p
}

#[test]
fn a_500_item_plan_with_full_lyrics_exports_in_pages_that_each_fit_one_frame() {
    let plan = full_plan();
    let whole = plan_document_items(&plan);
    let whole_len: usize = whole
        .iter()
        .map(|r| selahcue_lan::protocol::to_json(r).unwrap().len())
        .sum();
    assert!(
        whole_len > 60 * FRAME_CAP,
        "premise: the document is many frames long ({whole_len} bytes)"
    );
    let mut c = controller(plan);
    let ((name, items), pages) = export_paged(&mut c);
    assert_eq!(name, "Conference week");
    assert_eq!(items.len(), MAX_PLAN_ITEMS);
    assert_eq!(
        items, whole,
        "the pages reassemble the document exactly, in order"
    );
    assert!(
        pages >= whole_len / FRAME_CAP,
        "it really was paged ({pages} pages)"
    );
}

#[test]
fn an_empty_plan_exports_as_one_empty_page() {
    let mut c = controller(ServicePlan::new("Blank"));
    let ((name, items), pages) = export_paged(&mut c);
    assert_eq!((name.as_str(), items.len(), pages), ("Blank", 0, 1));
}

#[test]
fn an_export_whose_plan_changes_between_pages_is_refused_not_spliced() {
    let mut c = controller(full_plan());
    let mut pages = PlanDocumentPages::default();
    let first = match c.apply(&Command::ExportPlan { from: 0 }) {
        ControllerReply::Message(m) => m,
        _ => panic!("first page"),
    };
    pages.accept(first).unwrap();
    // Someone edits the plan between the two pages.
    let id = c.plan().items()[0].id;
    assert!(ack(
        &mut c,
        Command::RenameItem {
            item_id: id.0,
            title: "Changed".into(),
        }
    ));
    let next = pages.next_from().unwrap();
    let second = match c.apply(&Command::ExportPlan { from: next }) {
        ControllerReply::Message(m) => m,
        _ => panic!("second page"),
    };
    assert_eq!(pages.accept(second), Err(PlanExportError::Changed));
}

#[test]
fn pages_that_do_not_continue_the_export_are_refused() {
    let mut c = controller(full_plan());
    let page_at = |c: &mut LiveController, from: u32| match c.apply(&Command::ExportPlan { from }) {
        ControllerReply::Message(m) => m,
        _ => panic!("page"),
    };
    // A page that does not start where the export is.
    let mut pages = PlanDocumentPages::default();
    assert_eq!(
        pages.accept(page_at(&mut c, 3)),
        Err(PlanExportError::Malformed)
    );
    // The same page twice.
    let mut pages = PlanDocumentPages::default();
    let first = page_at(&mut c, 0);
    pages.accept(first.clone()).unwrap();
    assert_eq!(pages.accept(first), Err(PlanExportError::Malformed));
    // A page claiming more items than its total.
    let mut pages = PlanDocumentPages::default();
    let bogus = ServerMessage::PlanDocument {
        name: "x".into(),
        revision: 0,
        total: 1,
        from: 0,
        items: plan_document_items(&source_plan())[..2].to_vec(),
    };
    assert_eq!(pages.accept(bogus), Err(PlanExportError::Malformed));
    // A page of a non-empty plan that makes no progress.
    let mut pages = PlanDocumentPages::default();
    let stalled = ServerMessage::PlanDocument {
        name: "x".into(),
        revision: 0,
        total: 4,
        from: 0,
        items: Vec::new(),
    };
    assert_eq!(pages.accept(stalled), Err(PlanExportError::Malformed));
    // The host refuses a page past the end.
    assert!(matches!(
        c.apply(&Command::ExportPlan {
            from: MAX_PLAN_ITEMS as u32 + 1
        }),
        ControllerReply::Deny(_)
    ));
}
