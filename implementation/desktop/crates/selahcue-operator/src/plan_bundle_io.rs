//! The operator's half of the portable plan bundle (PRD FR-139, ClickUp 86ak0qn15): the native
//! file dialogs, the bounded file read, the deck-identity binding and the confirmed install.
//!
//! The FORMAT lives in `selahcue_import::plan_bundle` (pure, workspace-tested). This shell only:
//!
//! - **exports**: asks the host for the plan document (in frame-sized pages), turns every deck
//!   link into its identity (ADR-0031: never the local deck number), names media by the local
//!   library's display name, and writes the file through the same hardened save path the
//!   sermon-note PDF uses;
//! - **previews**: reads the picked file through `safe_import::read_picked_file` (bounded,
//!   single handle), parses it through the FR-138 extractor, binds each deck link with
//!   [`DeckLibrary::import_link`], and parks the result in ONE pending slot. Nothing changes;
//!
//! **No library lock is held while a bundle is parsed or built** (NFR-024: a deck command such
//! as fetching slides for Go Live must never wait on a 9 MiB file). The export takes the deck
//! and library locks only to copy out the identities and names its links need
//! ([`ExportIdentities`]); the preview takes the library lock only for [`bind`]. Parsing
//! ([`parse_bundle`]) and building ([`bundle_bytes`]) take no library at all, by signature, and
//! run on a blocking thread, never on an async worker.
//! - **confirms**: on the operator's explicit confirmation, sends the parked plan to the host,
//!   which installs it whole or not at all.
//!
//! The host's live output is never touched by any of this: export is a read, the preview is
//! operator-local, and the install replaces the plan document the way every other plan
//! lifecycle action does (whatever is on air keeps airing).

use crate::deck_library::DeckLibrary;
use crate::{AppState, Backend};
use selahcue_app::OperatorView;
use selahcue_core::deck_ref::DeckUid;
use selahcue_core::media::MediaId;
use selahcue_import::plan_bundle::{
    bind, read_bundle, write_bundle, BoundPlan, ImportPreview, ParsedBundle, BUNDLE_EXTENSION,
    MAX_BUNDLE_BYTES,
};
use selahcue_import::MemorySource;
use selahcue_lan::protocol::PlanDocumentItemView;
use selahcue_present::DeckId;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::State;

impl Backend {
    /// The host's whole plan document (FR-139).
    pub(crate) async fn export_plan(&self) -> Result<(String, Vec<PlanDocumentItemView>), String> {
        match self {
            Backend::Remote(m) => m
                .lock()
                .await
                .export_plan()
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string()),
            Backend::Local(s) => s.export_plan().map_err(|e| e.to_string()),
        }
    }

    /// Install a bound bundle on the host, whole. A refusal leaves the host's plan unchanged.
    pub(crate) async fn import_plan_bundle(
        &self,
        name: String,
        items: Vec<PlanDocumentItemView>,
    ) -> Result<OperatorView, String> {
        const REFUSED: &str = "the host refused the plan (nothing was changed)";
        match self {
            Backend::Remote(m) => match m
                .lock()
                .await
                .import_plan_bundle(&name, items)
                .await
                .map_err(|e| e.to_string())?
            {
                Ok(view) => Ok(view),
                Err(_) => Err(REFUSED.to_string()),
            },
            Backend::Local(s) => s
                .import_plan_bundle(&name, items)
                .map_err(|_| REFUSED.to_string()),
        }
    }
}

// --- export ------------------------------------------------------------------------------------

/// What an export needs from this machine's libraries, copied out under their locks so that
/// building the bundle holds none: each linked deck's identity (`None` when the library has no
/// identity for it, so the link travels unidentified) and each linked media asset's name.
/// Bounded by the plan: one entry per distinct linked id, at most `MAX_PLAN_ITEMS` of each.
#[derive(Debug, Default)]
pub(crate) struct ExportIdentities {
    deck_uids: HashMap<u64, Option<DeckUid>>,
    media_names: HashMap<u64, Option<String>>,
}

impl ExportIdentities {
    /// Look up every link in `items`. The caller holds the locks for exactly this call.
    pub(crate) fn collect(
        items: &[PlanDocumentItemView],
        deck_uid: impl Fn(u64) -> Option<DeckUid>,
        media_name: impl Fn(u64) -> Option<String>,
    ) -> Self {
        let mut ids = ExportIdentities::default();
        for link in items.iter().filter_map(|it| it.link.as_ref()) {
            let Some(id) = link.id else { continue };
            match link.kind.as_str() {
                "deck" => {
                    ids.deck_uids.entry(id).or_insert_with(|| deck_uid(id));
                }
                "media" => {
                    ids.media_names.entry(id).or_insert_with(|| media_name(id));
                }
                _ => {}
            }
        }
        ids
    }
}

/// Build the bundle bytes for the host's current plan from identities already copied out of
/// this machine's libraries. Takes no library: it runs with no lock held.
pub(crate) fn bundle_bytes(
    name: &str,
    items: &[PlanDocumentItemView],
    ids: &ExportIdentities,
) -> Result<(Vec<u8>, usize), String> {
    let plan = selahcue_app::plan_from_document(name, items)
        .ok_or_else(|| "the plan has an item this version can't export".to_string())?;
    let bytes = write_bundle(
        &plan,
        |c| {
            selahcue_core::deck_ref::export_deck_link(c, |id| {
                ids.deck_uids.get(&id).cloned().flatten()
            })
        },
        |id| ids.media_names.get(&id).cloned().flatten(),
        env!("CARGO_PKG_VERSION"),
    )
    .map_err(|e| e.to_string())?;
    Ok((bytes, plan.len()))
}

/// What an export did. Never carries the file's path or contents.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub(crate) enum ExportOutcome {
    Saved { items: usize, bytes: usize },
    Cancelled,
}

/// A file name for the save dialog: the plan's name with anything a file system dislikes
/// replaced, bounded, plus the bundle extension.
pub(crate) fn suggested_file_name(plan_name: &str) -> String {
    let stem: String = plan_name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .take(80)
        .collect();
    let stem = stem.trim();
    let stem = if stem.is_empty() {
        "service-plan"
    } else {
        stem
    };
    format!("{stem}.{BUNDLE_EXTENSION}")
}

/// "Export plan…": write the open plan to a bundle file the operator chooses.
#[tauri::command]
pub(crate) async fn export_plan_bundle(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ExportOutcome, String> {
    use tauri_plugin_dialog::DialogExt;
    let (name, items) = state.backend.export_plan().await?;
    // The locks are held only to copy out what the links name (deck before library, the
    // order used everywhere both are held), never while the bundle is built.
    let ids = {
        let ws = state.deck.lock().map_err(|e| format!("deck lock: {e}"))?;
        let library = state
            .library
            .lock()
            .map_err(|e| format!("library lock: {e}"))?;
        let media = ws.media();
        ExportIdentities::collect(
            &items,
            |id| library.uid_of(DeckId(id)),
            |id| media.get(MediaId(id)).and_then(|a| a.name.clone()),
        )
    };
    let file_name = suggested_file_name(&name);
    let (bytes, count) =
        tauri::async_runtime::spawn_blocking(move || bundle_bytes(&name, &items, &ids))
            .await
            .map_err(|e| format!("internal error building the plan bundle: {e}"))??;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("SelahCue plan bundle", &[BUNDLE_EXTENSION])
            .set_file_name(&file_name)
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
        else {
            return Ok(ExportOutcome::Cancelled);
        };
        crate::notes_export::save::save_file(&path, &bytes)
            .map_err(|_| "the plan bundle couldn't be saved there".to_string())?;
        Ok(ExportOutcome::Saved {
            items: count,
            bytes: bytes.len(),
        })
    })
    .await
    .map_err(|e| format!("internal error saving the plan bundle: {e}"))?
}

// --- import ------------------------------------------------------------------------------------

/// The one parked import: what the preview showed, waiting for the operator's answer. Bounded to
/// one plan (at most `MAX_PLAN_ITEMS` validated items); a new preview replaces it.
struct Pending {
    token: u64,
    bound: BoundPlan,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn next_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// What the preview returns to the console.
#[derive(serde::Serialize, Debug)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub(crate) enum PreviewOutcome {
    Ready {
        token: u64,
        preview: ImportPreview,
    },
    Cancelled,
    /// The file was refused; `reason` is fixed wording that never quotes the file.
    Rejected {
        reason: String,
    },
}

/// Parse bundle bytes through the FR-138 extractor. Takes no library: it runs with no lock held.
pub(crate) fn parse_bundle(bytes: Vec<u8>) -> Result<ParsedBundle, String> {
    read_bundle(&mut MemorySource::new(bytes), &|| false).map_err(|e| e.to_string())
}

/// Bind a parsed bundle's deck links against `library`: the only step that needs the lock.
pub(crate) fn bind_parsed(
    parsed: &ParsedBundle,
    library: &DeckLibrary,
) -> Result<BoundPlan, String> {
    bind(parsed, |l| library.import_link(l)).map_err(|e| e.to_string())
}

/// Park a bound plan for confirmation, returning its token.
fn park(bound: BoundPlan) -> u64 {
    let token = next_token();
    let mut slot = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *slot = Some(Pending { token, bound });
    token
}

/// Take the parked plan if `token` names it. A stale token leaves nothing parked.
fn take_parked(token: u64) -> Option<BoundPlan> {
    let mut slot = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    match slot.take() {
        Some(p) if p.token == token => Some(p.bound),
        _ => None,
    }
}

/// "Import plan bundle…", step one: pick a file and show what it would create. Changes nothing.
#[tauri::command]
pub(crate) async fn preview_plan_bundle(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PreviewOutcome, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("SelahCue plan bundle", &[BUNDLE_EXTENSION])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| format!("internal error opening the file picker: {e}"))?;
    let Some(path) = picked else {
        return Ok(PreviewOutcome::Cancelled);
    };
    // The bounded read runs off the async workers; a slow or huge file must not stall them.
    let read = tauri::async_runtime::spawn_blocking(move || {
        crate::safe_import::read_picked_file(&path, MAX_BUNDLE_BYTES)
    })
    .await
    .map_err(|e| format!("internal error reading the plan bundle: {e}"))?;
    let bytes = match read {
        Ok(b) => b,
        Err(e) => {
            return Ok(PreviewOutcome::Rejected {
                reason: e.to_string(),
            })
        }
    };
    // Parse with no lock held, off the async workers (NFR-024): a deck command must not wait
    // on a 9 MiB file. Only the bind below takes the library lock.
    let parsed = tauri::async_runtime::spawn_blocking(move || parse_bundle(bytes))
        .await
        .map_err(|e| format!("internal error reading the plan bundle: {e}"))?;
    let bound = match parsed {
        Ok(parsed) => {
            let library = state
                .library
                .lock()
                .map_err(|e| format!("library lock: {e}"))?;
            bind_parsed(&parsed, &library)
        }
        Err(reason) => Err(reason),
    };
    match bound {
        Ok(bound) => {
            let preview = bound.preview.clone();
            Ok(PreviewOutcome::Ready {
                token: park(bound),
                preview,
            })
        }
        Err(reason) => Ok(PreviewOutcome::Rejected { reason }),
    }
}

/// "Import plan bundle…", step two: the operator confirmed. Installs the parked plan under
/// `name` (the bundle's own name unless the operator changed it), whole or not at all.
#[tauri::command]
pub(crate) async fn confirm_plan_bundle(
    token: u64,
    name: String,
    state: State<'_, AppState>,
) -> Result<OperatorView, String> {
    let Some(mut bound) = take_parked(token) else {
        return Err("that preview is out of date. Choose the file again".to_string());
    };
    let name = name.trim().to_string();
    if !selahcue_core::plan::plan_label_valid(&name) {
        return Err("enter a name for the service".to_string());
    }
    bound.plan.name = name.clone();
    let items = selahcue_app::plan_document_items(&bound.plan);
    state.backend.import_plan_bundle(name, items).await
}

#[cfg(test)]
mod tests {
    //! Two REAL deck libraries with overlapping numbering (the worked example is
    //! `deck_library/identity_tests.rs`), moved through the real bundle bytes.
    #![allow(clippy::unwrap_used)]
    use super::*;
    use selahcue_core::deck_ref::UNRESOLVED_DECK_ID;
    use selahcue_core::plan::{ItemContent, ItemKind, ServicePlan};

    fn preview_bytes(bytes: Vec<u8>, library: &DeckLibrary) -> Result<BoundPlan, String> {
        bind_parsed(&parse_bundle(bytes)?, library)
    }

    fn bundle_with(name: &str, items: &[PlanDocumentItemView], lib: &DeckLibrary) -> Vec<u8> {
        let ids = ExportIdentities::collect(items, |id| lib.uid_of(DeckId(id)), |_| None);
        bundle_bytes(name, items, &ids).unwrap().0
    }

    fn library_with(names: &[&str]) -> DeckLibrary {
        let mut lib = DeckLibrary::load(None);
        for n in names {
            lib.create(n);
        }
        lib
    }

    fn id_of(lib: &DeckLibrary, name: &str) -> DeckId {
        lib.list().into_iter().find(|m| m.name == name).unwrap().id
    }

    fn link(lib: &DeckLibrary, name: &str) -> ItemContent {
        ItemContent::Deck {
            deck_id: id_of(lib, name).0,
            slide_count: lib.get(id_of(lib, name)).map(|d| d.len() as u32),
            label: Some(name.to_string()),
        }
    }

    /// Plan on machine A -> document rows -> bundle bytes -> preview on machine B.
    fn move_plan(names: &[&str], a: &DeckLibrary, b: &DeckLibrary) -> BoundPlan {
        let mut plan = ServicePlan::new("Sunday");
        for n in names {
            let id = plan.add_item(ItemKind::SlideGroup, *n);
            plan.set_item_content(id, Some(link(a, n))).unwrap();
        }
        let items = selahcue_app::plan_document_items(&plan);
        preview_bytes(bundle_with("Sunday", &items, a), b).unwrap()
    }

    fn deck_no(c: &Option<ItemContent>) -> u64 {
        match c {
            Some(ItemContent::Deck { deck_id, .. }) => *deck_id,
            other => panic!("expected a deck link, got {other:?}"),
        }
    }

    #[test]
    fn an_overlapping_destination_binds_by_identity_or_shows_missing_never_another_deck() {
        let a = library_with(&["Welcome", "Songs", "Communion"]);
        // B: unrelated decks, with "Guest Speaker - Notes" ALSO deck number 3.
        let mut b = library_with(&["Youth Night", "Baptism", "Guest Speaker - Notes"]);
        assert_eq!(id_of(&a, "Communion"), id_of(&b, "Guest Speaker - Notes"));
        let bound = move_plan(&["Communion"], &a, &b);
        assert_eq!(
            deck_no(&bound.plan.items()[0].content),
            UNRESOLVED_DECK_ID,
            "Communion is not on B, so the link is missing - never B's deck 3"
        );
        assert!(!bound.preview.decks[0].in_library);
        assert_eq!(bound.preview.decks[0].label.as_deref(), Some("Communion"));

        // Now B really holds Communion (same identity, a different number): it binds to it.
        let on_b = b.adopt_trusted_identity(a.get(id_of(&a, "Communion")).unwrap());
        assert_ne!(on_b.id(), id_of(&a, "Communion"));
        let bound = move_plan(&["Communion", "Welcome"], &a, &b);
        assert_eq!(deck_no(&bound.plan.items()[0].content), on_b.id().0);
        assert!(bound.preview.decks[0].in_library);
        assert_eq!(
            deck_no(&bound.plan.items()[1].content),
            UNRESOLVED_DECK_ID,
            "Welcome (deck 1 on both) is not B's Welcome"
        );
    }

    #[test]
    fn the_preview_parks_one_plan_and_a_stale_token_installs_nothing() {
        let a = library_with(&["Welcome"]);
        let first = park(move_plan(&["Welcome"], &a, &a));
        let second = park(move_plan(&["Welcome"], &a, &a));
        assert!(take_parked(first).is_none(), "a newer preview replaced it");
        assert!(
            take_parked(second).is_none(),
            "the stale take emptied the slot"
        );
        let third = park(move_plan(&["Welcome"], &a, &a));
        assert!(take_parked(third).is_some());
        assert!(take_parked(third).is_none(), "a parked plan is taken once");
    }

    /// The non-test source of this module.
    fn module_source() -> &'static str {
        let src = include_str!("plan_bundle_io.rs");
        &src[..src.find("#[cfg(test)]").unwrap()]
    }

    /// The body of `fn name` (up to the next top-level item), with its signature.
    fn fn_text<'a>(src: &'a str, name: &str) -> &'a str {
        let start = src.find(&format!("fn {name}(")).unwrap();
        let rest = &src[start..];
        let end = rest.find("\n}\n").map_or(rest.len(), |e| e + 3);
        &rest[..end]
    }

    #[test]
    fn no_library_lock_is_held_while_a_bundle_is_parsed_or_built() {
        // NFR-024 (86ak0qn15 review): structural, because a lock held across a parse is
        // invisible to a functional test. The ONLY parse and the ONLY build are in functions
        // that take no library and no guard, and both run on a blocking thread.
        let src = module_source();
        assert_eq!(src.matches("read_bundle(").count(), 1, "one parse site");
        assert_eq!(src.matches("write_bundle(").count(), 1, "one build site");
        let parse = fn_text(src, "parse_bundle");
        let build = fn_text(src, "bundle_bytes");
        assert!(parse.contains("read_bundle(") && build.contains("write_bundle("));
        for (name, body) in [("parse_bundle", parse), ("bundle_bytes", build)] {
            let signature = &body[..body.find('{').unwrap()];
            for forbidden in [
                "DeckLibrary",
                "DeckWorkspace",
                "MediaLibrary",
                "Guard",
                "AppState",
                "State<",
            ] {
                assert!(
                    !signature.contains(forbidden),
                    "{name} must not take {forbidden}: it would run under a library lock"
                );
            }
        }
        let preview = fn_text(src, "preview_plan_bundle");
        let export = fn_text(src, "export_plan_bundle");
        assert!(preview.contains("spawn_blocking(move || parse_bundle(bytes))"));
        assert!(export.contains("spawn_blocking(move || bundle_bytes("));
        // And the lock in each command comes AFTER the parse / is released BEFORE the build.
        let parse_at = preview.find("parse_bundle(bytes)").unwrap();
        assert!(
            preview.find(".library").unwrap() > parse_at,
            "the preview locks only after parsing"
        );
        let build_at = export.find("bundle_bytes(").unwrap();
        assert!(
            export.rfind(".lock()").unwrap() < build_at,
            "the export unlocks before building"
        );
    }

    #[test]
    fn export_identities_copy_only_what_the_links_name() {
        let a = library_with(&["Welcome", "Songs"]);
        let mut plan = ServicePlan::new("Sunday");
        let d = plan.add_item(ItemKind::SlideGroup, "Songs");
        plan.set_item_content(d, Some(link(&a, "Songs"))).unwrap();
        let d2 = plan.add_item(ItemKind::SlideGroup, "Songs again");
        plan.set_item_content(d2, Some(link(&a, "Songs"))).unwrap();
        plan.add_item(ItemKind::Song, "Opening");
        let items = selahcue_app::plan_document_items(&plan);
        let asked = std::cell::Cell::new(0);
        let ids = ExportIdentities::collect(
            &items,
            |id| {
                asked.set(asked.get() + 1);
                a.uid_of(DeckId(id))
            },
            |_| None,
        );
        assert_eq!(
            asked.get(),
            1,
            "one lookup per distinct linked deck, none for unlinked items"
        );
        assert_eq!(ids.deck_uids.len(), 1);
        assert!(ids.deck_uids.values().all(|u| u.is_some()));
        assert!(ids.media_names.is_empty());
        // The lock-free composition is the library's own export rule, deck by deck.
        for it in plan.items() {
            let Some(c) = it.content.as_ref() else {
                continue;
            };
            let composed = selahcue_core::deck_ref::export_deck_link(c, |id| {
                ids.deck_uids.get(&id).cloned().flatten()
            });
            assert_eq!(composed, a.export_link(c));
        }
    }

    #[test]
    fn a_suggested_file_name_is_safe_and_carries_the_extension() {
        assert_eq!(
            suggested_file_name("Sunday 14/12"),
            "Sunday 14-12.selahplan"
        );
        assert_eq!(suggested_file_name("../../x"), "------x.selahplan");
        assert_eq!(suggested_file_name("   "), "service-plan.selahplan");
    }
}
