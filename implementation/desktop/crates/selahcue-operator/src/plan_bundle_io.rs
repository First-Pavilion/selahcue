//! The operator's half of the portable plan bundle (PRD FR-139, ClickUp 86ak0qn15): the native
//! file dialogs, the bounded file read, the deck-identity binding and the confirmed install.
//!
//! The FORMAT lives in `selahcue_import::plan_bundle` (pure, workspace-tested). This shell only:
//!
//! - **exports**: asks the host for the whole plan document, turns every deck link into its
//!   identity with [`DeckLibrary::export_link`] (ADR-0031: never the local deck number), names
//!   media by the local library's display name, and writes the file through the same hardened
//!   save path the sermon-note PDF uses;
//! - **previews**: reads the picked file through `safe_import::read_picked_file` (bounded,
//!   single handle), parses it through the FR-138 extractor, binds each deck link with
//!   [`DeckLibrary::import_link`], and parks the result in ONE pending slot. Nothing changes;
//! - **confirms**: on the operator's explicit confirmation, sends the parked plan to the host,
//!   which installs it whole or not at all.
//!
//! The host's live output is never touched by any of this: export is a read, the preview is
//! operator-local, and the install replaces the plan document the way every other plan
//! lifecycle action does (whatever is on air keeps airing).

use crate::deck_library::DeckLibrary;
use crate::{AppState, Backend};
use selahcue_app::OperatorView;
use selahcue_core::media::MediaId;
use selahcue_import::plan_bundle::{
    bind, read_bundle, write_bundle, BoundPlan, ImportPreview, BUNDLE_EXTENSION, MAX_BUNDLE_BYTES,
};
use selahcue_import::MemorySource;
use selahcue_lan::protocol::PlanDocumentItemView;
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
                .map_err(|e| e.to_string()),
            Backend::Local(s) => s
                .export_plan()
                .ok_or_else(|| "the plan could not be read".to_string()),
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

/// Build the bundle bytes for the host's current plan, with this machine's libraries.
pub(crate) fn bundle_bytes(
    name: &str,
    items: &[PlanDocumentItemView],
    library: &DeckLibrary,
    media_name: impl Fn(u64) -> Option<String>,
) -> Result<(Vec<u8>, usize), String> {
    let plan = selahcue_app::plan_from_document(name, items)
        .ok_or_else(|| "the plan has an item this version can't export".to_string())?;
    let bytes = write_bundle(
        &plan,
        |c| library.export_link(c),
        media_name,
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
    let (bytes, count) = {
        let ws = state.deck.lock().map_err(|e| format!("deck lock: {e}"))?;
        let library = state
            .library
            .lock()
            .map_err(|e| format!("library lock: {e}"))?;
        let media = ws.media();
        bundle_bytes(&name, &items, &library, |id| {
            media.get(MediaId(id)).and_then(|a| a.name.clone())
        })?
    };
    let file_name = suggested_file_name(&name);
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

/// Parse and bind bundle bytes against `library`. Pure apart from the library read.
pub(crate) fn preview_bytes(bytes: Vec<u8>, library: &DeckLibrary) -> Result<BoundPlan, String> {
    let parsed =
        read_bundle(&mut MemorySource::new(bytes), &|| false).map_err(|e| e.to_string())?;
    bind(&parsed, |l| library.import_link(l)).map_err(|e| e.to_string())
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
    let bound = {
        let library = state
            .library
            .lock()
            .map_err(|e| format!("library lock: {e}"))?;
        preview_bytes(bytes, &library)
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
    use selahcue_present::DeckId;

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
        let (bytes, _) = bundle_bytes("Sunday", &items, a, |_| None).unwrap();
        preview_bytes(bytes, b).unwrap()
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
