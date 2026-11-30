//! The plan bundle (FR-139, ClickUp 86ak0qn15): format, round trip, refusal and bounds.
//!
//! **The bar every test here is written to:** it must FAIL if the control it names is removed.
//! The deck libraries are small fakes built on the same pure rule the operator's real
//! `DeckLibrary` uses (`selahcue_core::deck_ref::{export_deck_link, import_deck_link}`); the
//! operator crate repeats the overlapping-numbers case against two real libraries.

#![allow(clippy::unwrap_used)]

mod support;

use selahcue_core::deck_ref::{
    export_deck_link, import_deck_link, DeckLinkMatch, DeckUid, LocalDeck, PortableDeckLink,
    UNRESOLVED_DECK_ID,
};
use selahcue_core::plan::{
    stanzas_from_text, ItemContent, ItemKind, ServicePlan, VerseNumbers, MAX_IMPORT_STANZA_BYTES,
};
use selahcue_import::plan_bundle::{
    bind, read_bundle, write_bundle, BoundPlan, BundleError, Invalid, ParsedBundle,
    BUNDLE_FORMAT_VERSION, MANIFEST_ENTRY, MAX_BUNDLE_BYTES, MAX_BUNDLE_ENTRY_BYTES,
    MAX_BUNDLE_ITEMS, PLAN_ENTRY,
};
use selahcue_import::{ByteSource, MemorySource, RefusalReason, SourceError};
use support::{deflate_lowish_ratio, unix_symlink, zip, Entry};

// --- fake deck libraries over the real identity rule ------------------------------------------

/// `(local number, uid, name, slides)`.
struct Lib(Vec<(u64, &'static str, &'static str, u32)>);

impl Lib {
    fn export(&self, c: &ItemContent) -> Option<PortableDeckLink> {
        export_deck_link(c, |id| {
            self.0
                .iter()
                .find(|d| d.0 == id)
                .and_then(|d| DeckUid::parse(d.1))
        })
    }
    fn import(&self, l: &PortableDeckLink) -> (ItemContent, DeckLinkMatch) {
        import_deck_link(l, |uid| {
            self.0
                .iter()
                .find(|d| d.1 == uid.as_str())
                .map(|d| LocalDeck {
                    id: d.0,
                    slide_count: d.3,
                    name: d.2.to_string(),
                })
        })
    }
    fn link(&self, number: u64) -> ItemContent {
        let d = self.0.iter().find(|d| d.0 == number).unwrap();
        ItemContent::Deck {
            deck_id: d.0,
            slide_count: Some(d.3),
            label: Some(d.2.to_string()),
        }
    }
}

const UID_WELCOME: &str = "0123456789abcdef0123456789abcdef";
const UID_COMMUNION: &str = "fedcba9876543210fedcba9876543210";
const UID_GUEST: &str = "aaaaaaaaaaaaaaaabbbbbbbbbbbbbbbb";

/// Machine A: Welcome is deck 1 and Communion is deck 3.
fn machine_a() -> Lib {
    Lib(vec![
        (1, UID_WELCOME, "Welcome", 4),
        (3, UID_COMMUNION, "Communion", 7),
    ])
}

/// Machine B holds the SAME presentations under DIFFERENT numbers, and an unrelated deck 3.
fn machine_b_with_both() -> Lib {
    Lib(vec![
        (3, UID_GUEST, "Guest Speaker - Notes", 2),
        (8, UID_WELCOME, "Welcome", 4),
        (9, UID_COMMUNION, "Communion", 7),
    ])
}

/// Machine B with only its own deck 3: nothing from A is here.
fn machine_b_without() -> Lib {
    Lib(vec![(3, UID_GUEST, "Guest Speaker - Notes", 2)])
}

fn no_media(_: u64) -> Option<String> {
    None
}

fn never() -> impl Fn() -> bool {
    || false
}

fn read(bytes: Vec<u8>) -> Result<ParsedBundle, BundleError> {
    read_bundle(&mut MemorySource::new(bytes), &never())
}

// --- fixtures ----------------------------------------------------------------------------------

/// A 63-item plan covering every `ItemKind` with every optional field somewhere, and deck links
/// to both of machine A's presentations. No media link (see `media_plan`).
fn big_plan(lib: &Lib) -> ServicePlan {
    let mut p = ServicePlan::new("Sunday Morning - Dec 14");
    for round in 0..9 {
        let s = p.add_item(ItemKind::Section, format!("Part {round}"));
        let _ = s;
        let a = p.add_item(ItemKind::Announcement, format!("Welcome {round}"));
        p.set_item_owner(a, Some("Host".into())).unwrap();
        p.set_item_planned_secs(a, Some(120 + round)).unwrap();
        let song = p.add_item(ItemKind::Song, format!("Great Are You Lord {round}"));
        p.get_mut(song).unwrap().stanzas =
            stanzas_from_text("You give life\nYou are love\n\nAll my days\nI will sing");
        p.set_item_theme(song, Some("song-center".into())).unwrap();
        p.set_item_owner(song, Some("Worship team".into())).unwrap();
        let sc = p.add_item(ItemKind::Scripture, format!("Reading {round}"));
        p.set_item_content(
            sc,
            Some(ItemContent::Scripture {
                reference: "Romans 8:28-30".into(),
                translation: Some("KJV".into()),
                verses_per_slide: Some(2),
                verse_numbers: Some(VerseNumbers::Inline),
            }),
        )
        .unwrap();
        let deck = p.add_item(ItemKind::SlideGroup, format!("Slides {round}"));
        p.set_item_content(deck, Some(lib.link(if round % 2 == 0 { 1 } else { 3 })))
            .unwrap();
        let m = p.add_item(ItemKind::Media, format!("Countdown video {round}"));
        p.set_item_planned_secs(m, Some(300)).unwrap();
        let t = p.add_item(ItemKind::Timer, format!("Sermon timer {round}"));
        p.set_item_planned_secs(t, Some(1800)).unwrap();
    }
    p
}

fn assert_all_kinds(plan: &ServicePlan) {
    for kind in [
        ItemKind::SlideGroup,
        ItemKind::Song,
        ItemKind::Scripture,
        ItemKind::Media,
        ItemKind::Announcement,
        ItemKind::Timer,
        ItemKind::Section,
    ] {
        assert!(
            plan.items().iter().any(|i| i.kind == kind),
            "fixture must cover {kind:?}"
        );
    }
}

fn export(plan: &ServicePlan, lib: &Lib) -> Vec<u8> {
    write_bundle(plan, |c| lib.export(c), no_media, "0.9.0-test").unwrap()
}

fn import(bytes: Vec<u8>, lib: &Lib) -> BoundPlan {
    let parsed = read(bytes).unwrap();
    bind(&parsed, |l| lib.import(l)).unwrap()
}

/// The deck number an item's link points at.
fn deck_number(c: &Option<ItemContent>) -> Option<u64> {
    match c {
        Some(ItemContent::Deck { deck_id, .. }) => Some(*deck_id),
        _ => None,
    }
}

// --- AC1 + AC3: round trip at >= 50 items, every kind ------------------------------------------

#[test]
fn a_63_item_plan_of_every_kind_round_trips_item_by_item_onto_a_clean_machine() {
    let src = machine_a();
    let plan = big_plan(&src);
    assert!(plan.len() >= 50);
    assert_all_kinds(&plan);
    let dst = machine_b_with_both();

    let bound = import(export(&plan, &src), &dst);
    assert_eq!(bound.plan.name, plan.name);
    assert_eq!(bound.plan.len(), plan.len());
    for (s, d) in plan.items().iter().zip(bound.plan.items()) {
        assert_eq!(d.kind, s.kind);
        assert_eq!(d.title, s.title);
        assert_eq!(d.planned_secs, s.planned_secs);
        assert_eq!(d.owner, s.owner);
        assert_eq!(d.theme, s.theme);
        assert_eq!(d.stanzas, s.stanzas);
        match (&s.content, &d.content) {
            (Some(ItemContent::Deck { deck_id, .. }), Some(ItemContent::Deck { .. })) => {
                // Bound by IDENTITY to B's copy of the same presentation, never by number.
                let uid = src.0.iter().find(|x| x.0 == *deck_id).unwrap().1;
                let want = dst.0.iter().find(|x| x.1 == uid).unwrap().0;
                assert_eq!(deck_number(&d.content), Some(want), "{}", s.title);
                assert_ne!(deck_number(&d.content), Some(*deck_id));
            }
            (a, b) => assert_eq!(a, b, "{}", s.title),
        }
    }
    assert!(bound.preview.decks.iter().all(|d| d.in_library));
    assert!(bound.preview.media_not_carried.is_empty());
}

#[test]
fn export_then_import_then_export_is_byte_identical_when_every_deck_link_binds() {
    let src = machine_a();
    let plan = big_plan(&src);
    let first = export(&plan, &src);
    let dst = machine_b_with_both();
    let bound = import(first.clone(), &dst);
    let second = export(&bound.plan, &dst);
    assert_eq!(first, second, "a stable round trip must not drift");
}

#[test]
fn exporting_the_same_plan_twice_gives_the_same_bytes() {
    let src = machine_a();
    let plan = big_plan(&src);
    assert_eq!(export(&plan, &src), export(&plan, &src));
}

#[test]
fn the_round_trip_is_qualified_only_for_links_that_imported_as_missing() {
    // Owner decision 2026-11-29: a deck link whose presentation is not in the destination imports
    // as "Presentation missing" and keeps only its name, so ITS second export carries no uid.
    let src = machine_a();
    let mut plan = ServicePlan::new("Qualified");
    let d = plan.add_item(ItemKind::SlideGroup, "Communion slides");
    plan.set_item_content(d, Some(src.link(3))).unwrap();
    let dst = machine_b_without();
    let bound = import(export(&plan, &src), &dst);
    let second = read(export(&bound.plan, &dst)).unwrap();
    match &second.items[0].link {
        Some(selahcue_import::plan_bundle::BundleLink::Deck(p)) => {
            assert_eq!(p.uid, None, "a missing link has no identity to re-export");
            assert_eq!(p.label.as_deref(), Some("Communion"), "its name survives");
        }
        other => panic!("expected a deck link, got {other:?}"),
    }
}

// --- the deck-number hazard (ADR-0031 · 86ak196cr) -------------------------------------------

#[test]
fn an_overlapping_destination_never_binds_a_link_to_a_different_presentation() {
    let src = machine_a();
    let plan = big_plan(&src);
    for dst in [machine_b_without(), machine_b_with_both()] {
        let bound = import(export(&plan, &src), &dst);
        for (s, d) in plan.items().iter().zip(bound.plan.items()) {
            let Some(src_no) = deck_number(&s.content) else {
                continue;
            };
            let src_uid = src.0.iter().find(|x| x.0 == src_no).unwrap().1;
            let got = deck_number(&d.content).unwrap();
            if got == UNRESOLVED_DECK_ID {
                continue; // explicitly missing is allowed
            }
            let dst_uid = dst.0.iter().find(|x| x.0 == got).unwrap().1;
            assert_eq!(
                dst_uid, src_uid,
                "{} bound to another presentation",
                s.title
            );
        }
    }
    // And the damaging case specifically: Communion is deck 3 on A, deck 3 on B is someone
    // else's presentation, and B does not hold Communion. The link must be missing, not 3.
    let mut one = ServicePlan::new("One");
    let id = one.add_item(ItemKind::SlideGroup, "Communion");
    one.set_item_content(id, Some(src.link(3))).unwrap();
    let bound = import(export(&one, &src), &machine_b_without());
    assert_eq!(
        deck_number(&bound.plan.items()[0].content),
        Some(UNRESOLVED_DECK_ID)
    );
    assert_eq!(
        bound.plan.items()[0].content,
        Some(ItemContent::Deck {
            deck_id: UNRESOLVED_DECK_ID,
            slide_count: None,
            label: Some("Communion".into())
        }),
        "it keeps the exported name for the 'not in this library' notice"
    );
    assert_eq!(bound.preview.decks.len(), 1);
    assert!(!bound.preview.decks[0].in_library);
}

#[test]
fn a_bundle_that_names_a_local_deck_number_is_refused_not_read() {
    let manifest = manifest_json(1, 1);
    let plan = br#"{"name":"P","items":[{"kind":"slide_group","title":"Slides",
        "link":{"type":"deck","deck_id":3,"label":"Communion"}}]}"#;
    let err = read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest.as_bytes()),
        Entry::stored(PLAN_ENTRY, plan),
    ]))
    .unwrap_err();
    assert_eq!(
        err,
        BundleError::Invalid {
            what: Invalid::Plan,
            item: None
        }
    );
    // Positive control: the same bundle without the number is read.
    let ok = br#"{"name":"P","items":[{"kind":"slide_group","title":"Slides",
        "link":{"type":"deck","label":"Communion"}}]}"#;
    read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest.as_bytes()),
        Entry::stored(PLAN_ENTRY, ok),
    ]))
    .unwrap();
}

#[test]
fn the_bundle_parser_and_importer_never_name_a_local_deck_number_in_code() {
    let src = include_str!("../src/plan_bundle.rs");
    let code: Vec<&str> = src
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect();
    // Positive control: the filter keeps real code (so an empty file cannot pass).
    assert!(code.iter().any(|l| l.contains("pub fn read_bundle")));
    for (n, line) in code.iter().enumerate() {
        assert!(
            !line.contains("deck_id"),
            "plan_bundle.rs code line {n} names a local deck number: {line}"
        );
        assert!(
            !line.contains("ItemContent::Deck"),
            "plan_bundle.rs code line {n} builds or reads a deck link by number: {line}"
        );
    }
}

// --- media (17tnw2b9ahh): referenced by name, imported unlinked and reported -----------------

#[test]
fn a_media_link_travels_by_name_imports_unlinked_and_is_reported_as_missing_media() {
    let src = machine_a();
    let mut plan = ServicePlan::new("Media");
    let m = plan.add_item(ItemKind::Media, "Countdown");
    plan.set_item_content(m, Some(ItemContent::Media { media_id: 5 }))
        .unwrap();
    let bytes = write_bundle(
        &plan,
        |c| src.export(c),
        |id| (id == 5).then(|| "countdown.mp4".to_string()),
        "t",
    )
    .unwrap();
    // No media number is in the file at all.
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("countdown.mp4"));
    assert!(!text.contains("media_id"));
    let bound = import(bytes, &machine_b_with_both());
    assert_eq!(bound.plan.items()[0].kind, ItemKind::Media);
    assert_eq!(bound.plan.items()[0].title, "Countdown");
    assert_eq!(bound.plan.items()[0].content, None, "never bound by number");
    assert_eq!(bound.preview.media_not_carried.len(), 1);
    assert_eq!(
        bound.preview.media_not_carried[0].name.as_deref(),
        Some("countdown.mp4")
    );
}

// --- AC4: a newer bundle is refused cleanly ---------------------------------------------------

fn manifest_json(version: u64, count: usize) -> String {
    format!(
        r#"{{"format":"selahcue.plan-bundle","format_version":{version},"item_count":{count},"media":"not_carried","app_version":"x"}}"#
    )
}

#[test]
fn a_bundle_from_a_newer_format_is_refused_before_its_plan_is_read() {
    // A future manifest may add fields, and its plan may be in a shape this build cannot parse:
    // both must produce "too new", never "damaged".
    let manifest = r#"{"format":"selahcue.plan-bundle","format_version":2,"item_count":1,
        "media":"embedded","app_version":"2.0","signature":"abc"}"#;
    let err = read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest.as_bytes()),
        Entry::stored(PLAN_ENTRY, b"{ not json at all"),
    ]))
    .unwrap_err();
    assert_eq!(
        err,
        BundleError::VersionTooNew {
            found: 2,
            supported: BUNDLE_FORMAT_VERSION
        }
    );
    assert!(err.to_string().contains("newer version of SelahCue"));
    // Positive control: the current version with a readable plan is accepted.
    let ok = read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest_json(1, 1).as_bytes()),
        Entry::stored(
            PLAN_ENTRY,
            br#"{"name":"P","items":[{"kind":"song","title":"A"}]}"#,
        ),
    ]));
    assert!(ok.is_ok(), "{ok:?}");
}

#[test]
fn version_zero_and_a_foreign_format_are_refused() {
    let plan = br#"{"name":"P","items":[]}"#;
    let v0 = read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest_json(0, 0).as_bytes()),
        Entry::stored(PLAN_ENTRY, plan),
    ]));
    assert!(matches!(
        v0,
        Err(BundleError::Invalid {
            what: Invalid::Version,
            ..
        })
    ));
    let other = read(zip(&[
        Entry::stored(
            MANIFEST_ENTRY,
            br#"{"format":"something.else","format_version":1}"#,
        ),
        Entry::stored(PLAN_ENTRY, plan),
    ]));
    assert_eq!(other, Err(BundleError::WrongFormat));
}

// --- AC5: corrupt, truncated and hostile bundles are rejected whole, without panicking --------

#[test]
fn every_truncation_of_a_real_bundle_is_refused_and_never_panics() {
    let src = machine_a();
    let full = export(&big_plan(&src), &src);
    assert!(read(full.clone()).is_ok(), "positive control");
    let step = (full.len() / 400).max(1);
    let mut cut = 0;
    while cut < full.len() {
        let r = read(full[..cut].to_vec());
        assert!(
            r.is_err(),
            "a bundle cut at {cut} of {} was accepted",
            full.len()
        );
        cut += step;
    }
}

#[test]
fn garbage_and_empty_files_are_not_bundles() {
    assert_eq!(read(Vec::new()), Err(BundleError::NotABundle));
    assert_eq!(
        read(b"hello, this is a text file".to_vec()),
        Err(BundleError::NotABundle)
    );
}

fn valid_entries() -> Vec<Entry> {
    vec![
        Entry::stored(MANIFEST_ENTRY, manifest_json(1, 1).as_bytes()),
        Entry::stored(
            PLAN_ENTRY,
            br#"{"name":"P","items":[{"kind":"song","title":"A"}]}"#,
        ),
    ]
}

#[test]
fn a_bundle_carrying_any_name_from_the_shared_hostile_corpus_is_refused_whole() {
    for name in support::HOSTILE_ENTRY_NAMES {
        let mut entries = valid_entries();
        entries.push(Entry::stored(name, b"payload"));
        assert_eq!(
            read(zip(&entries)),
            Err(BundleError::Unsafe(RefusalReason::UnsafeName)),
            "{name:?}"
        );
    }
    assert!(read(zip(&valid_entries())).is_ok(), "positive control");
}

#[test]
fn a_symlink_or_an_unknown_entry_rejects_the_bundle() {
    let mut entries = valid_entries();
    entries.push(unix_symlink("media/x.png", "/etc/passwd"));
    assert_eq!(
        read(zip(&entries)),
        Err(BundleError::Unsafe(RefusalReason::Symlink))
    );
    let mut entries = valid_entries();
    entries.push(Entry::stored("media/x.png", b"\x89PNG"));
    assert_eq!(
        read(zip(&entries)),
        Err(BundleError::Invalid {
            what: Invalid::UnexpectedEntry,
            item: None
        })
    );
}

#[test]
fn malformed_plans_are_refused_naming_the_item_and_never_partially_returned() {
    let cases: &[(&str, Invalid)] = &[
        (r#"{"kind":"hymn","title":"A"}"#, Invalid::Kind),
        (r#"{"kind":"song","title":"   "}"#, Invalid::Label),
        (r#"{"kind":"song","title":"A\u0007"}"#, Invalid::Label),
        (
            r#"{"kind":"section","title":"S","owner":"Bob"}"#,
            Invalid::Divider,
        ),
        (
            r#"{"kind":"section","title":"S","planned_secs":5}"#,
            Invalid::Divider,
        ),
        (
            r#"{"kind":"scripture","title":"R","link":{"type":"scripture","reference":"Hezekiah 99"}}"#,
            Invalid::Reference,
        ),
    ];
    for (bad, what) in cases {
        let plan = format!(r#"{{"name":"P","items":[{{"kind":"song","title":"ok"}},{bad}]}}"#);
        let err = read(zip(&[
            Entry::stored(MANIFEST_ENTRY, manifest_json(1, 2).as_bytes()),
            Entry::stored(PLAN_ENTRY, plan.as_bytes()),
        ]))
        .unwrap_err();
        assert_eq!(
            err,
            BundleError::Invalid {
                what: *what,
                item: Some(2)
            },
            "{bad}"
        );
    }
    // A manifest whose count disagrees with the plan.
    let err = read(zip(&[
        Entry::stored(MANIFEST_ENTRY, manifest_json(1, 3).as_bytes()),
        Entry::stored(
            PLAN_ENTRY,
            br#"{"name":"P","items":[{"kind":"song","title":"A"}]}"#,
        ),
    ]))
    .unwrap_err();
    assert_eq!(
        err,
        BundleError::Invalid {
            what: Invalid::ItemCount,
            item: None
        }
    );
}

#[test]
fn over_long_lyrics_are_refused_on_import_and_on_export() {
    let lyrics = "a".repeat(MAX_IMPORT_STANZA_BYTES + 1);
    let plan =
        format!(r#"{{"name":"P","items":[{{"kind":"song","title":"S","lyrics":"{lyrics}"}}]}}"#);
    assert_eq!(
        read(zip(&[
            Entry::stored(MANIFEST_ENTRY, manifest_json(1, 1).as_bytes()),
            Entry::stored(PLAN_ENTRY, plan.as_bytes()),
        ])),
        Err(BundleError::Invalid {
            what: Invalid::Lyrics,
            item: Some(1)
        })
    );
    let mut p = ServicePlan::new("P");
    let s = p.add_item(ItemKind::Song, "S");
    p.get_mut(s).unwrap().stanzas = stanzas_from_text(&lyrics);
    assert_eq!(
        write_bundle(&p, |_| None, no_media, "t"),
        Err(BundleError::Invalid {
            what: Invalid::Lyrics,
            item: Some(1)
        }),
        "the exporter refuses what its own importer would"
    );
    // Positive control: lyrics AT the cap export and import.
    p.get_mut(s).unwrap().stanzas = stanzas_from_text(&"a".repeat(MAX_IMPORT_STANZA_BYTES));
    let bytes = write_bundle(&p, |_| None, no_media, "t").unwrap();
    assert!(read(bytes).is_ok());
}

// --- AC7: bounds -------------------------------------------------------------------------------

/// A source that claims a length and counts every byte anyone reads from it.
struct CountingSource {
    len: u64,
    read: std::rc::Rc<std::cell::Cell<u64>>,
}

impl ByteSource for CountingSource {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_exact_at(&mut self, _offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        self.read.set(self.read.get() + buf.len() as u64);
        buf.fill(0);
        Ok(())
    }
}

#[test]
fn an_over_size_bundle_is_refused_before_a_single_byte_is_read() {
    let read_count = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut huge = CountingSource {
        len: MAX_BUNDLE_BYTES + 1,
        read: read_count.clone(),
    };
    assert_eq!(
        read_bundle(&mut huge, &never()),
        Err(BundleError::TooLarge {
            limit: MAX_BUNDLE_BYTES
        })
    );
    assert_eq!(read_count.get(), 0, "the size cap must act before any read");
    // Positive control: a source AT the cap is read (and found not to be a bundle).
    let mut at = CountingSource {
        len: MAX_BUNDLE_BYTES,
        read: read_count.clone(),
    };
    assert_eq!(read_bundle(&mut at, &never()), Err(BundleError::NotABundle));
    assert!(read_count.get() > 0, "the at-cap source was actually read");
}

#[test]
fn a_plan_entry_that_inflates_past_the_bundle_cap_is_refused_and_never_held() {
    // Pinned so a cap change cannot silently make this test vacuous: the generic reader would
    // admit this entry, so only the bundle's own budget can refuse it.
    const _: () =
        assert!(MAX_BUNDLE_ENTRY_BYTES + 1 < selahcue_import::limits::MAX_ENTRY_INFLATED_BYTES);
    let over = MAX_BUNDLE_ENTRY_BYTES + 1;
    let bomb = |n: usize| {
        zip(&[
            Entry::stored(MANIFEST_ENTRY, manifest_json(1, 1).as_bytes()),
            Entry::raw_deflated(PLAN_ENTRY, deflate_lowish_ratio(n), n as u32),
        ])
    };
    let bytes = bomb(over);
    assert!(
        (bytes.len() as u64) < MAX_BUNDLE_BYTES,
        "the FILE is small; only its output is big"
    );
    assert_eq!(
        read(bytes),
        Err(BundleError::Unsafe(RefusalReason::EntryTooLarge))
    );
    // Positive control: the same shape under the cap IS read in full (and then refused as a plan
    // that is not JSON), so the refusal above is the cap and not a reader that reads nothing.
    assert_eq!(
        read(bomb(MAX_BUNDLE_ENTRY_BYTES - 1024)),
        Err(BundleError::Invalid {
            what: Invalid::Plan,
            item: None
        })
    );
}

#[test]
fn the_item_count_is_capped_at_the_plan_cap() {
    let item = r#"{"kind":"song","title":"A"}"#;
    let build = |n: usize| {
        let items = vec![item; n].join(",");
        zip(&[
            Entry::stored(MANIFEST_ENTRY, manifest_json(1, n).as_bytes()),
            Entry::stored(
                PLAN_ENTRY,
                format!(r#"{{"name":"P","items":[{items}]}}"#).as_bytes(),
            ),
        ])
    };
    assert_eq!(
        read(build(MAX_BUNDLE_ITEMS + 1)),
        Err(BundleError::TooManyItems {
            limit: MAX_BUNDLE_ITEMS
        })
    );
    // Positive control: exactly the cap is accepted.
    assert_eq!(
        read(build(MAX_BUNDLE_ITEMS)).unwrap().items.len(),
        MAX_BUNDLE_ITEMS
    );
}

#[test]
fn cancellation_stops_the_read() {
    let src = machine_a();
    let bytes = export(&big_plan(&src), &src);
    let r = read_bundle(&mut MemorySource::new(bytes), &|| true);
    assert_eq!(r, Err(BundleError::Cancelled));
}
