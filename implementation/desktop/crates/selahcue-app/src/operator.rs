//! The operator control surface: a UI-agnostic view-model + an ergonomic action
//! shell over the shared [`LiveController`].
//!
//! This is the "Rust core ↔ operator-UI" contract (ADR-0003). The Tauri operator
//! shell binds its buttons/plan-list to [`OperatorView`] and calls [`OperatorShell`]
//! methods; the same surface is exercised directly by unit tests, so the operator
//! logic is verified independently of any GUI (which can't be runtime-tested here).

use crate::controller::LiveController;
#[cfg(feature = "server")]
use crate::operator_reply as reply;
use selahcue_lan::protocol::{
    AutosaveSlotView, Command, ContentLinkView, DetectionView, ImportItemView, OperatorStateView,
    OutputHealthView, PlanDocumentItemView, PlanItemView, PlanSummaryView, PlanTemplateView,
    PublishStateView, SavedThemeView, ScaleFit, ScreenThemeView, ScreenView, SessionHealthView,
    StorageHealthView, TimerSnapshot, TranscriptSegmentView, ViewerView,
};
use selahcue_lan::Role;
use selahcue_present::FrameBuffer;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// One plan item as the operator UI renders it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemView {
    /// Stable plan-item id (what the UI sends back to `select`).
    pub id: u64,
    /// Stable item-kind tag (e.g. `"song"`, `"scripture"`), for an icon/label.
    pub kind: String,
    pub title: String,
    /// This item is currently on the audience (Live) output.
    pub is_live: bool,
    /// This item is currently staged in Preview.
    pub is_staged: bool,
    /// Slide count for multi-slide items (songs, S8-1); absent = single slide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_count: Option<u32>,
    /// Current within-item slide (0-based); the LIVE slide when this item is live, else the staged
    /// slide (drives the plan-row badge). Present for the live/staged item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_index: Option<u32>,
    /// The STAGED (Preview) within-item slide (0-based), present only when this item is staged.
    /// Distinct from `slide_index` so the Live Console slide picker can mark PREVIEW and LIVE on
    /// different slides of the same presentation (item both staged and live).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staged_slide_index: Option<u32>,
    /// Per-item theme override (built-in name), if this item overrides the global
    /// theme (S8-3d); absent = the global theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// The content this item links — scripture / deck / media (ADR-0020 follow-up);
    /// absent = an unlinked item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<ContentLinkView>,
    /// Responsible person/role for this item (FR-004); absent = unassigned. Skip-if-none
    /// keeps the run-sheet rows byte-stable for items without an owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Planned duration in seconds (FR-004); absent = unplanned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_secs: Option<u32>,
}

/// A serializable snapshot of everything the operator UI needs to render: the plan,
/// which item is Live vs staged in Preview, and the blackout state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OperatorView {
    pub plan_name: String,
    pub items: Vec<ItemView>,
    /// Plan-level roll-up for the Plan Summary panel (counts, assigned, planned total).
    /// `None` = this backend does not report it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<PlanSummaryView>,
    /// Index into `items` currently on Live, if any.
    pub live_index: Option<usize>,
    /// Index into `items` currently staged in Preview, if any (`None` when Preview
    /// holds a non-plan slide such as a staged scripture).
    pub staged_index: Option<usize>,
    pub blackout: bool,
    /// The active timer, if one is running (updated by [`LiveController::tick`]).
    pub timer: Option<TimerSnapshot>,
    /// The scripture reference staged in Preview, when Preview holds one.
    pub staged_scripture: Option<String>,
    /// The scripture reference on the Live output, when Live shows one.
    pub live_scripture: Option<String>,
    /// A removed-but-still-on-screen plan item's title on Live (a free slide).
    pub live_free_text: Option<String>,
    /// The id of the authored deck slide currently on Live (Design 2.0), if an authored slide is
    /// presented rather than plan/scripture content. Host-truth for the presentation grid's LIVE
    /// ring — the deck editor's local `live` annotation can go stale when the console drives plan
    /// content, so the grid rings THIS instead.
    pub live_authored_id: Option<u64>,
    /// Live layers currently cleared (per-layer clear), as tags in composite order.
    pub cleared_layers: Vec<String>,
    /// Physical outputs and their display assignments (desktop host only).
    pub outputs: Vec<selahcue_lan::protocol::OutputStatusView>,
    /// Attached physical displays for the assignment picker (desktop host only).
    pub displays: Vec<selahcue_lan::protocol::DisplayView>,
    /// Translation codes the HOST can stage/search (drives the picker).
    pub translations: Vec<String>,
    /// The active audience-output theme name (drives the picker's selection).
    pub theme: String,
    /// The theme names the HOST offers (drives the picker's options).
    pub themes: Vec<String>,
    /// The saved (named custom) themes in the library (86ajq4xmy). A `SavedThemeView`
    /// (not a tuple) so it serializes as `{name, theme_json}` — the shape the Theme
    /// Designer reads, and identical to the wire `OperatorStateView.saved_themes`.
    pub saved_themes: Vec<SavedThemeView>,
    /// The per-SCREEN theme map (86ajq321k): each Audience screen and its assigned theme,
    /// so the Screens page shows a distinct theme per screen.
    pub screen_themes: Vec<ScreenThemeView>,
    /// The screen registry (Screens page — dynamic registry): every managed screen with
    /// its role, enable state, deletability, and theme — drives the Enable toggle and the
    /// delete-on-virtual affordance.
    pub screens: Vec<ScreenView>,
    /// The recent live-transcript segments (bounded tail, oldest first) — the transcript
    /// panel (R3).
    pub transcript: Vec<TranscriptSegmentView>,
    pub transcript_storage_health: Option<selahcue_lan::protocol::TranscriptStorageHealthView>,
    /// The current streaming interim line (words for the utterance still being spoken), shown
    /// live below the finalised transcript; `None` when nothing is mid-utterance.
    pub partial_transcript: Option<String>,
    /// The pending scripture-detection approval queue (R4) — candidates to one-click stage.
    pub detections: Vec<DetectionView>,
    /// The stage/confidence template the confidence monitor renders
    /// (`worship`/`scripture`/`timer-only`) — drives the Live Console's Stage sub-tab.
    pub stage_template: String,
    /// The production message shown on the confidence monitor, if any (stage-only).
    pub stage_message: Option<String>,
    /// The LIVE output's fault/recovery health (NFR-024). `None` = this view was built
    /// without health (an older host over the wire); the UI must render that as *unknown*,
    /// never as a fault.
    pub output_health: Option<OutputHealthView>,
    /// The host's storage headroom for autosave. `None` = not reported by this host.
    pub storage: Option<StorageHealthView>,
    /// The host's session-recovery state. `None` = not reported by this host.
    pub session: Option<SessionHealthView>,
    /// Whether the connected host can actually transmit NDI (a build-time fact of the process
    /// driving the real output, `video_sink::TRANSMIT_AVAILABLE`). `None` = not reported — the
    /// in-process/Local shell (no real output) or an older host — and must render as *unknown*,
    /// never as unavailable (CON-158).
    pub ndi_available: Option<bool>,
    /// The plan's publish / hand-off state (FR-006) — the version label, the draft/published
    /// distinction, and the "Plan updated · Review changes" badge. `None` = not reported.
    pub publish: Option<PublishStateView>,
    /// Who this view was built for and what they may do (FR-006 view-only). `None` = the layer
    /// that built it does not know — which is NOT the same as "view only" and must never be
    /// rendered as a restriction.
    pub viewer: Option<ViewerView>,
    /// The starter templates this host offers (FR-005), in picker order.
    pub plan_templates: Vec<PlanTemplateView>,
    /// Every timer the host holds (at most `MAX_TIMERS`), in creation order (W3). `timer`
    /// above is the selected one's countdown.
    pub timers: Vec<selahcue_lan::protocol::TimerEntryView>,
}

/// Stamp a view built by the IN-PROCESS console with the console's own identity.
///
/// The Tauri operator shell drives this controller directly — it does not go through the LAN
/// server, so no session and no `authorize()` call stands between it and the plan. Naming it
/// `Operator` therefore records what is already true rather than granting anything: `server.rs`
/// refuses to hand Operator to any remotely-paired device (`ApprovePairing`/`SetSessionRole`
/// both clamp it) precisely so that the console remains the sole Operator.
///
/// `can_edit` still comes from [`ViewerView::for_role`] rather than being hardcoded to `true`,
/// so if the Operator role ever loses plan-editing the console's own affordances follow.
fn console_view(mut view: OperatorView) -> OperatorView {
    view.viewer = Some(ViewerView::for_role(Role::Operator));
    view
}

/// Whether `command` is one of the five timer-collection commands (W3) the operator shell's
/// single `timer_command` entry point accepts. The legacy timer commands keep their own entry
/// points and are not in this set.
pub fn is_timer_collection_command(command: &Command) -> bool {
    matches!(
        command,
        Command::CreateTimer { .. }
            | Command::RemoveTimer { .. }
            | Command::SelectTimer { .. }
            | Command::RenameTimer { .. }
            | Command::ConfigureTimer { .. }
    )
}

/// Scripture history (newest first) and favourites (operator order), as the host listed them
/// (FR-031; 86ak0qn2u).
pub type RecallLists = (
    Vec<selahcue_lan::protocol::ScriptureRecallView>,
    Vec<selahcue_lan::protocol::ScriptureRecallView>,
);

/// The controller refused a scripture history/favourites request: an invalid or full favourite,
/// an unknown id, or a store it could not read. Carries nothing the operator typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecallRefused;

/// The host refused a plan-bundle import step (FR-139), or the import could not be sent within
/// the control link's frame cap. The plan is unchanged: nothing is installed before Commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleImportRefused;

/// A fresh id for one plan-bundle import. Only has to differ from the previous import's, so a
/// stray append from an abandoned import can never land in a new one.
fn next_import_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    nanos
        ^ NEXT
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .rotate_left(48)
}

/// Split `items` into [`Command::AppendPlanBundleItems`] commands, each of which serializes (in
/// its `Request` envelope, with the widest possible request id) to at most `cap` bytes. `None`
/// when one item alone would not fit (the import cannot be sent, so nothing is). Order is
/// preserved; every item is in exactly one chunk.
pub fn bundle_import_chunks(
    import_id: u64,
    items: Vec<PlanDocumentItemView>,
    cap: usize,
) -> Option<Vec<Command>> {
    let frame_len = |cmd: &Command| -> Option<usize> {
        selahcue_lan::protocol::to_json(&selahcue_lan::protocol::Request::new(
            u64::MAX,
            cmd.clone(),
        ))
        .ok()
        .map(|s| s.len())
    };
    let base = frame_len(&Command::AppendPlanBundleItems {
        import_id,
        items: Vec::new(),
    })?;
    let mut chunks: Vec<Vec<PlanDocumentItemView>> = Vec::new();
    let mut current: Vec<PlanDocumentItemView> = Vec::new();
    let mut current_len = base;
    for item in items {
        let item_len = selahcue_lan::protocol::to_json(&item).ok()?.len();
        if base + item_len > cap {
            return None;
        }
        // `[a,b]`: every item after the first adds a comma.
        if current_len + item_len + usize::from(!current.is_empty()) > cap {
            chunks.push(std::mem::take(&mut current));
            current_len = base;
        }
        current_len += item_len + usize::from(!current.is_empty());
        current.push(item);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    let mut commands = Vec::with_capacity(chunks.len());
    for items in chunks {
        let cmd = Command::AppendPlanBundleItems { import_id, items };
        // Belt to the arithmetic above: measure the real frame.
        if frame_len(&cmd)? > cap {
            return None;
        }
        commands.push(cmd);
    }
    Some(commands)
}

/// An ergonomic, UI-facing wrapper over the shared [`LiveController`]. Each action
/// applies the corresponding control command and returns the fresh [`OperatorView`]
/// so the UI can re-render from a single round trip.
///
/// Cloning yields another handle to the *same* controller (it is an `Arc`), so once an
/// output window is given a clone it and the operator shell would drive one live state.
/// (In this batch the Tauri shell drives its own in-process controller; wiring it to the
/// on-screen output window is a later slice.)
#[derive(Clone)]
pub struct OperatorShell {
    controller: Arc<Mutex<LiveController>>,
}

impl OperatorShell {
    /// Wrap a shared controller.
    pub fn new(controller: Arc<Mutex<LiveController>>) -> Self {
        OperatorShell { controller }
    }

    /// Run `f` under the controller lock, recovering from a poisoned lock (a prior
    /// panic elsewhere) rather than propagating it — the operator UI must stay usable.
    fn with<R>(&self, f: impl FnOnce(&mut LiveController) -> R) -> R {
        let mut guard = self.controller.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }

    fn act(&self, command: &Command) -> OperatorView {
        self.with(|c| {
            let _ = c.apply(command);
            // The stand-alone shell has no output window driving frames: tick
            // here so timers advance in Local/demo mode (the remote path's host
            // ticks every frame; an extra tick is harmless there).
            c.tick(std::time::Instant::now());
            console_view(c.operator_view())
        })
    }

    /// The current snapshot without changing anything (for initial render / refresh).
    pub fn view(&self) -> OperatorView {
        self.with(|c| {
            c.tick(std::time::Instant::now());
            console_view(c.operator_view())
        })
    }

    /// Downscaled **thumbnails of the current Preview and Live outputs** (86ajtwq28 — the
    /// operator console monitors), each fitted within `max_w × max_h`. A **read-only
    /// readback**: it applies NO command and does NOT tick, so it cannot change what is on
    /// air (rendering the preview must never affect the live output). The frames are
    /// whatever the last action/refresh composited — the true pixels the audience sees,
    /// including blackout / timer / the live scene.
    pub fn console_thumbnails(&self, max_w: u32, max_h: u32) -> (FrameBuffer, FrameBuffer) {
        self.with(|c| {
            let p = c.presenter();
            let preview = p.preview_output().thumbnail(max_w, max_h);
            // The Live monitor IS the `main` audience output — a disabled `main` screen mutes
            // it to black here too (matching the physical main window + the Screens preview),
            // so the local operator never sees "airing" content while main is muted.
            let live = if c.is_screen_enabled("main") {
                p.live_output().thumbnail(max_w, max_h)
            } else {
                let out = p.live_output();
                FrameBuffer::filled(out.width(), out.height(), selahcue_present::Rgba::BLACK)
                    .thumbnail(max_w, max_h)
            };
            (preview, live)
        })
    }

    /// The named Audience `screen`'s current LIVE content composed under ITS per-screen theme,
    /// downscaled — for the operator Screens-page preview (86ajq321k). `None` for an unknown
    /// screen id. A read — never changes the audience output.
    pub fn screen_frame(&self, screen: &str, max_w: u32, max_h: u32) -> Option<FrameBuffer> {
        self.with(|c| {
            c.compose_screen(screen)
                .map(|fb| fb.thumbnail(max_w, max_h))
        })
    }

    /// Stage the next plan item in Preview.
    pub fn next(&self) -> OperatorView {
        self.act(&Command::Next)
    }

    /// Stage the previous plan item in Preview.
    pub fn previous(&self) -> OperatorView {
        self.act(&Command::Previous)
    }

    /// Commit whatever is staged to the Live output.
    pub fn go_live(&self) -> OperatorView {
        self.act(&Command::GoLive)
    }

    /// Stage a specific plan item (by id) in Preview.
    pub fn select(&self, item_id: u64) -> OperatorView {
        self.act(&Command::SelectItem { item_id })
    }

    /// Stage a specific within-item slide of a plan item (by id) in Preview — the Live Console
    /// slide picker. Preview only; Live is untouched (FR-012). The index is clamped to the item's
    /// slide count by the controller.
    pub fn select_slide(&self, item_id: u64, slide_index: u32) -> OperatorView {
        self.act(&Command::SelectSlide {
            item_id,
            slide_index,
        })
    }

    /// Clear the Live output back to idle.
    pub fn clear(&self) -> OperatorView {
        self.act(&Command::Clear)
    }

    /// Clear one layer (`background`, `text`, `lower-third`, `logo`) of the Live slide.
    pub fn clear_layer(&self, layer: &str) -> OperatorView {
        self.act(&Command::ClearLayer {
            layer: layer.to_string(),
        })
    }

    /// Set the blackout state of the Live output.
    pub fn blackout(&self, on: bool) -> OperatorView {
        self.act(&Command::Blackout { on })
    }

    /// Start a countdown timer of `seconds` on the Live output.
    pub fn start_timer(&self, seconds: u32) -> OperatorView {
        self.act(&Command::StartTimer { seconds })
    }

    /// Stop and clear the active timer.
    pub fn stop_timer(&self) -> OperatorView {
        self.act(&Command::StopTimer)
    }

    /// Adjust the running countdown by `delta_secs` (e.g. +60 / -60).
    pub fn adjust_timer(&self, delta_secs: i64) -> OperatorView {
        self.act(&Command::AdjustTimer { delta_secs })
    }

    /// Pause the running countdown (banks elapsed; denied when no timer is active).
    pub fn pause_timer(&self) -> OperatorView {
        self.act(&Command::PauseTimer)
    }

    /// Resume a paused countdown from its banked elapsed.
    pub fn resume_timer(&self) -> OperatorView {
        self.act(&Command::ResumeTimer)
    }

    /// Apply one timer-collection command (W3: create / remove / select / rename / configure).
    /// Any other command is ignored and the current view returned, so this can never become a
    /// general command channel.
    pub fn timer_command(&self, command: &Command) -> OperatorView {
        if is_timer_collection_command(command) {
            self.act(command)
        } else {
            self.view()
        }
    }

    /// Append a plan item (Operator-only via RBAC on the remote path).
    /// `content` is the optional plain-text stanza body for songs (S8-1).
    pub fn add_item(&self, kind: &str, title: &str, content: Option<&str>) -> OperatorView {
        self.act(&Command::AddItem {
            kind: kind.into(),
            title: title.into(),
            content: content.map(Into::into),
        })
    }

    /// Remove a plan item by id.
    pub fn remove_item(&self, item_id: u64) -> OperatorView {
        self.act(&Command::RemoveItem { item_id })
    }

    /// Move a plan item to a new position.
    pub fn move_item(&self, item_id: u64, to: u32) -> OperatorView {
        self.act(&Command::MoveItem { item_id, to })
    }

    /// Rename a plan item.
    pub fn rename_item(&self, item_id: u64, title: &str) -> OperatorView {
        self.act(&Command::RenameItem {
            item_id,
            title: title.into(),
        })
    }

    /// Publish the plan — the coordinator→operator hand-off (FR-006). Marks the current
    /// revision as published; changes nothing in Preview and nothing on Live.
    pub fn publish_plan(&self) -> OperatorView {
        self.act(&Command::PublishPlan)
    }

    /// Replace the plan with a fresh empty one called `name` ("Create" on the empty-plan frame).
    pub fn new_plan(&self, name: &str) -> OperatorView {
        self.act(&Command::NewPlan { name: name.into() })
    }

    /// Replace the plan with one built from a starter `template` (the ids the view reports in
    /// `plan_templates`), called `name`.
    pub fn template_plan(&self, template: &str, name: &str) -> OperatorView {
        self.act(&Command::TemplatePlan {
            template: template.into(),
            name: name.into(),
        })
    }

    /// Replace the plan with an independent copy of the CURRENT plan under `name` (FR-005).
    pub fn duplicate_plan(&self, name: &str) -> OperatorView {
        self.act(&Command::DuplicatePlan { name: name.into() })
    }

    /// Replace the plan with an imported run sheet. Refused whole if any row is invalid.
    pub fn import_plan(&self, name: &str, items: Vec<ImportItemView>) -> OperatorView {
        self.act(&Command::ImportPlan {
            name: name.into(),
            items,
        })
    }

    /// The whole plan document for a plan-bundle export (FR-139): `(name, items)`. Read-only.
    ///
    /// Read page by page, exactly as a remote operator reads it, under ONE controller lock (so
    /// no page can come from a different plan).
    pub fn export_plan(
        &self,
    ) -> Result<(String, Vec<PlanDocumentItemView>), crate::PlanExportError> {
        self.with(|c| {
            let mut pages = crate::PlanDocumentPages::default();
            while let Some(from) = pages.next_from() {
                match c.apply(&Command::ExportPlan { from }) {
                    crate::ControllerReply::Message(page) => pages.accept(page)?,
                    _ => return Err(crate::PlanExportError::Refused),
                }
            }
            pages.finish().ok_or(crate::PlanExportError::Malformed)
        })
    }

    /// Install a bound plan bundle (FR-139) as the plan, whole: Begin, one Append, Commit, all
    /// under ONE controller lock, so nothing else can interleave. `Err(())` when the controller
    /// refused any step; the plan is then unchanged.
    pub fn import_plan_bundle(
        &self,
        name: &str,
        items: Vec<PlanDocumentItemView>,
    ) -> Result<OperatorView, BundleImportRefused> {
        self.with(|c| {
            let import_id = next_import_id();
            let total = u32::try_from(items.len()).map_err(|_| BundleImportRefused)?;
            for command in [
                Command::BeginPlanBundleImport {
                    import_id,
                    name: name.into(),
                    total,
                },
                Command::AppendPlanBundleItems { import_id, items },
                Command::CommitPlanBundleImport { import_id },
            ] {
                if !matches!(c.apply(&command), crate::ControllerReply::Ack) {
                    return Err(BundleImportRefused);
                }
            }
            c.tick(std::time::Instant::now());
            Ok(console_view(c.operator_view()))
        })
    }

    /// Undo the last Service-Plan edit (plan-editing · undo/redo). Restores the plan DOCUMENT
    /// only — never changes what is on the Live audience output. Returns the fresh view.
    pub fn plan_undo(&self) -> OperatorView {
        self.with(|c| {
            c.undo_plan();
            c.tick(std::time::Instant::now());
            console_view(c.operator_view())
        })
    }

    /// Redo the last undone Service-Plan edit (the inverse of [`plan_undo`](Self::plan_undo)).
    /// Restores the plan DOCUMENT only — never changes the Live audience output.
    pub fn plan_redo(&self) -> OperatorView {
        self.with(|c| {
            c.redo_plan();
            c.tick(std::time::Instant::now());
            console_view(c.operator_view())
        })
    }

    /// List the bounded autosave-slot history (FR-005 "last-3"; 86ajy0hxg / 86ak8467m frame 13),
    /// newest first. Read-only. `Vec::new()` when the shell's injected `AutosaveStore` reports
    /// none (the Local/demo shell's default has nothing to restore, which is a healthy answer,
    /// not a failure) — mirrors `active_transcript_id`'s "answer from whatever the host reports
    /// right now" shape, just over a list instead of an `Option`.
    pub fn list_autosave_slots(&self) -> Vec<AutosaveSlotView> {
        self.with(|c| match c.apply(&Command::ListAutosaveSlots) {
            crate::ControllerReply::Message(
                selahcue_lan::protocol::ServerMessage::AutosaveSlots { slots },
            ) => slots,
            _ => Vec::new(),
        })
    }

    /// Restore the plan + session position from a specific autosave slot (an id from
    /// [`Self::list_autosave_slots`]; FR-005/FR-079; 86ajy0hxg / 86ak8467m frame 13). Always
    /// returns the fresh view — an unknown slot or a failed integrity check is a silent no-op
    /// from the caller's point of view (the host logs the reason), exactly like
    /// `Command::RestoreAutosave`'s documented wire behaviour. Never changes the Live audience
    /// output on its own (NFR-024) beyond whatever the restored session position already was.
    ///
    /// **Honest limitation on THIS (Local/demo) shell:** resolving a pending restore (integrity
    /// check + reading the slot's plan from the real store, then `resume_preserved`) is
    /// `selahcue-desktop`'s own tick-loop responsibility — it needs `selahcue-data`, which this
    /// crate cannot depend on (same reason `FakeAutosaveStore` exists only in tests). The
    /// stand-alone/demo shell has no such loop and no durable store behind it (defaults to
    /// `NullAutosaveStore`, which never lists a slot — see [`Self::list_autosave_slots`]), so
    /// this call is accepted (`Ack`) and returns the view unchanged, exactly like
    /// `plan_undo`/`plan_redo`'s documented Remote no-op. This is safe rather than a hidden
    /// failure ONLY because `list_autosave_slots` is also always empty here — the frontend's own
    /// rule ("offer Restore only when a slot exists") never surfaces a control this would fail.
    pub fn restore_autosave(&self, slot: i64) -> OperatorView {
        self.act(&Command::RestoreAutosave { slot })
    }

    /// Scripture history + favourites (FR-031; 86ak0qn2u): send one recall command and return
    /// the lists, or [`RecallRefused`] when the controller refused it. Never touches Preview or
    /// Live. `command` must be one of the recall commands.
    pub fn scripture_recall(&self, command: &Command) -> Result<RecallLists, RecallRefused> {
        self.with(|c| match c.apply(command) {
            crate::ControllerReply::Message(
                selahcue_lan::protocol::ServerMessage::ScriptureRecall {
                    history,
                    favourites,
                },
            ) => Ok((history, favourites)),
            _ => Err(RecallRefused),
        })
    }

    /// Stage a scripture reference in Preview (its verse text composes from the
    /// chosen bundled translation; `None` = the KJV default).
    pub fn stage_scripture(&self, reference: &str, translation: Option<&str>) -> OperatorView {
        self.act(&Command::StageScripture {
            reference: reference.into(),
            translation: translation.map(Into::into),
        })
    }

    /// Stage a scripture verse in Preview AND advance Live to it **only when a scripture is
    /// already live** (86ajtwq2b — scrolling verses follows the audience). Preview-only when
    /// nothing / a non-scripture item is live.
    pub fn follow_scripture(&self, reference: &str, translation: Option<&str>) -> OperatorView {
        self.act(&Command::FollowScripture {
            reference: reference.into(),
            translation: translation.map(Into::into),
        })
    }

    /// Feed one live-transcript segment (the STT-provider ingestion channel — the default
    /// provider is operator/host-injected text). A final segment runs scripture detection; an
    /// interim (`is_final == false`) only updates the live partial line.
    pub fn ingest_transcript(
        &self,
        text: &str,
        start_ms: u64,
        end_ms: u64,
        is_final: bool,
    ) -> OperatorView {
        self.act(&Command::IngestTranscript {
            text: text.into(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            is_final,
        })
    }

    /// Open a new durable transcript session (86akcfftu) — the session-boundary sibling of
    /// [`ingest_transcript`](Self::ingest_transcript). Sent once when listening starts.
    pub fn start_transcript(&self, label: &str, provider: &str) -> OperatorView {
        self.act(&Command::StartTranscript {
            label: label.into(),
            provider: provider.into(),
        })
    }

    /// Close the current durable transcript session, if one is open. Sent once when
    /// listening stops normally.
    pub fn end_transcript(&self) -> OperatorView {
        self.act(&Command::EndTranscript)
    }

    /// Approve a queued scripture detection by id: stage its verse in Preview.
    pub fn approve_detection(&self, detection_id: u64) -> OperatorView {
        self.act(&Command::ApproveDetection { detection_id })
    }

    /// Dismiss a queued scripture detection by id without staging it.
    pub fn dismiss_detection(&self, detection_id: u64) -> OperatorView {
        self.act(&Command::DismissDetection { detection_id })
    }

    /// Show the identify overlay on every physical output.
    pub fn identify_outputs(&self) -> OperatorView {
        self.act(&Command::IdentifyOutputs)
    }

    /// Switch the audience-output theme by built-in name (see `Theme::BUILTIN_NAMES`).
    pub fn set_theme(&self, name: &str) -> OperatorView {
        self.act(&Command::SetTheme { name: name.into() })
    }

    /// Apply a custom audience theme (serialized JSON) from the Theme Designer.
    pub fn set_custom_theme(&self, theme_json: &str) -> OperatorView {
        self.act(&Command::SetCustomTheme {
            theme_json: theme_json.into(),
        })
    }
    /// Present a Design 2.0 authored deck slide on the LIVE audience output — the deck editor's
    /// "Present". `slide_json`/`theme_json` are a serialized `AuthoredSlide` and `Theme` (opaque;
    /// the controller deserializes + composes them with the same compositor as plan content).
    pub fn present_authored_slide(
        &self,
        slide_json: &str,
        theme_json: &str,
        next_slide_json: Option<&str>,
    ) -> OperatorView {
        self.act(&Command::PresentAuthoredSlide {
            slide_json: slide_json.into(),
            theme_json: theme_json.into(),
            next_slide_json: next_slide_json.map(Into::into),
        })
    }
    /// Set (or clear, with an empty name) a plan item's per-item theme override (S8-3d).
    pub fn set_item_theme(&self, item_id: u64, theme: Option<String>) -> OperatorView {
        self.act(&Command::SetItemTheme { item_id, theme })
    }

    /// Set (or clear, with `None`) a plan item's linked content — scripture / deck / media
    /// (ADR-0020 follow-up). A plan edit; never changes Live.
    pub fn set_item_content(&self, item_id: u64, link: Option<ContentLinkView>) -> OperatorView {
        self.act(&Command::SetItemContent { item_id, link })
    }

    /// Set (or clear, with `None`) a plan item's responsible owner/role (FR-004). Plan edit; never Live.
    pub fn set_item_owner(&self, item_id: u64, owner: Option<String>) -> OperatorView {
        self.act(&Command::SetItemOwner { item_id, owner })
    }

    /// Set (or clear, with `None`) a plan item's planned duration in seconds (FR-004). Plan edit; never Live.
    pub fn set_item_duration(&self, item_id: u64, secs: Option<u32>) -> OperatorView {
        self.act(&Command::SetItemDuration { item_id, secs })
    }

    /// Save a NAMED custom theme into the library (86ajq4xmy).
    pub fn save_theme(&self, name: &str, theme_json: &str) -> OperatorView {
        self.act(&Command::SaveTheme {
            name: name.into(),
            theme_json: theme_json.into(),
        })
    }

    /// Delete a saved theme from the library by name (86ajq4xmy).
    pub fn delete_theme(&self, name: &str) -> OperatorView {
        self.act(&Command::DeleteTheme { name: name.into() })
    }

    /// Set (or clear, with an empty name) an Audience screen's own theme (86ajq321k).
    pub fn set_screen_theme(&self, screen: &str, name: &str) -> OperatorView {
        self.act(&Command::SetScreenTheme {
            screen: screen.into(),
            name: name.into(),
        })
    }

    /// Assign an output role ("main"/"stage") to a physical display.
    pub fn assign_output(&self, role: &str, display_key: &str) -> OperatorView {
        self.act(&Command::AssignOutput {
            role: role.into(),
            display_key: display_key.into(),
        })
    }

    /// Enable or disable a screen by id (Screens page — dynamic registry).
    pub fn set_screen_enabled(&self, screen: &str, enabled: bool) -> OperatorView {
        self.act(&Command::SetScreenEnabled {
            screen: screen.into(),
            enabled,
        })
    }

    /// Add a virtual Audience-class screen (`role` is `lower-third`/`stream`).
    pub fn add_screen(&self, role: &str) -> OperatorView {
        self.act(&Command::AddScreen { role: role.into() })
    }

    /// Remove a virtual screen by id (a built-in is rejected by the controller).
    pub fn remove_screen(&self, screen: &str) -> OperatorView {
        self.act(&Command::RemoveScreen {
            screen: screen.into(),
        })
    }

    /// Set a screen's output orientation (quarter-turns clockwise, `0..=3`).
    pub fn set_output_orientation(&self, screen: &str, quarter_turns: u8) -> OperatorView {
        self.act(&Command::SetOutputOrientation {
            screen: screen.into(),
            quarter_turns,
        })
    }

    /// Set a screen's scaling/fit mode.
    pub fn set_output_scale_fit(&self, screen: &str, fit: ScaleFit) -> OperatorView {
        self.act(&Command::SetOutputScaleFit {
            screen: screen.into(),
            fit,
        })
    }

    /// Mirror a screen's output horizontally.
    pub fn set_output_mirror(&self, screen: &str, on: bool) -> OperatorView {
        self.act(&Command::SetOutputMirror {
            screen: screen.into(),
            on,
        })
    }

    /// Set a screen's output delay (ms; clamped by the controller).
    pub fn set_output_delay(&self, screen: &str, ms: u32) -> OperatorView {
        self.act(&Command::SetOutputDelay {
            screen: screen.into(),
            ms,
        })
    }

    /// Set a screen's target frame rate (fps; clamped by the controller).
    pub fn set_output_frame_rate(&self, screen: &str, fps: u16) -> OperatorView {
        self.act(&Command::SetOutputFrameRate {
            screen: screen.into(),
            fps,
        })
    }

    /// Toggle a screen's safe-area guides (operator preview overlay only).
    pub fn set_output_safe_area(&self, screen: &str, on: bool) -> OperatorView {
        self.act(&Command::SetOutputSafeArea {
            screen: screen.into(),
            on,
        })
    }

    /// Show/hide one compositing layer on a screen.
    pub fn set_screen_layer_visible(
        &self,
        screen: &str,
        layer: &str,
        visible: bool,
    ) -> OperatorView {
        self.act(&Command::SetScreenLayerVisible {
            screen: screen.into(),
            layer: layer.into(),
            visible,
        })
    }

    /// Configure a screen's NDI output (source name + enabled), atomically.
    pub fn set_ndi_output(&self, screen: &str, name: &str, enabled: bool) -> OperatorView {
        self.act(&Command::SetNdiOutput {
            screen: screen.into(),
            name: name.into(),
            enabled,
        })
    }

    /// Choose the stage/confidence template (`worship`/`scripture`/`timer-only`).
    pub fn set_stage_template(&self, template: &str) -> OperatorView {
        self.act(&Command::SetStageTemplate {
            template: template.into(),
        })
    }

    /// Set (or clear, with a blank string) the stage/confidence production message.
    pub fn set_stage_message(&self, text: &str) -> OperatorView {
        self.act(&Command::SetStageMessage { text: text.into() })
    }

    /// Resolve the transcript id new AI-derived content (a sermon-note draft) should attach to
    /// right now (86akgqdv0). `None` if no transcript has ever been recorded, or the sermon-note
    /// store is unavailable/unconfigured (the Local/demo shell's default).
    pub fn active_transcript_id(&self) -> Option<i64> {
        self.with(|c| match c.apply(&Command::GetActiveTranscriptId) {
            crate::ControllerReply::Message(
                selahcue_lan::protocol::ServerMessage::ActiveTranscriptId { transcript_id },
            ) => transcript_id,
            _ => None,
        })
    }

    /// Load the persisted sermon-note draft for `transcript_id`, if any (86akgqdv0).
    ///
    /// Three answers (17tnw2b9af5): `Ok(Some(_))` a draft, `Ok(None)` no draft, `Err(_)` the
    /// store could not be read. The last used to be folded into `None`, so a caller deciding
    /// whether it may save over an existing draft could not tell "nothing there" from "could
    /// not look". The error text is a fixed label (FR-082), never the store's own message.
    pub fn load_sermon_note_draft(
        &self,
        transcript_id: i64,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, String> {
        self.with(
            |c| match c.apply(&Command::LoadSermonNoteDraft { transcript_id }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteDraft { draft, .. },
                ) => Ok(draft),
                _ => Err("the sermon-note draft could not be read".to_string()),
            },
        )
    }

    /// Persist (upsert) a freshly generated draft against `transcript_id` (86akgqdv0). `None`
    /// on refusal (e.g. an oversized field, or no store configured).
    pub fn save_sermon_note_draft(
        &self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
    ) -> Option<selahcue_lan::protocol::SermonNoteDraftView> {
        self.save_sermon_note_draft_admitted(transcript_id, draft, || true)
    }
    /// Generated mutation admission is checked after the controller lock, before apply.
    pub fn save_sermon_note_draft_admitted(
        &self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: impl Fn() -> bool,
    ) -> Option<selahcue_lan::protocol::SermonNoteDraftView> {
        self.with(|c| {
            if !admit() {
                return None;
            }
            match c.apply(&Command::SaveSermonNoteDraft {
                transcript_id,
                draft,
            }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteDraft { draft, .. },
                ) => draft,
                _ => None,
            }
        })
    }

    /// Apply an operator edit to the persisted draft's text for `transcript_id` (86akgqdv0).
    /// `None` on refusal (no draft exists yet, an oversized field, or no store configured).
    pub fn update_sermon_note_draft(
        &self,
        transcript_id: i64,
        edit: selahcue_lan::protocol::SermonNoteEditInput,
    ) -> Option<selahcue_lan::protocol::SermonNoteDraftView> {
        self.with(|c| {
            match c.apply(&Command::UpdateSermonNoteDraft {
                transcript_id,
                edit,
            }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteDraft { draft, .. },
                ) => draft,
                _ => None,
            }
        })
    }

    /// Stage a freshly (re)generated draft against `transcript_id` WITHOUT replacing the
    /// currently-accepted draft (FR-129, 86akgqdx8). `None` on refusal (no accepted draft
    /// exists yet, an oversized field, or no store configured).
    pub fn stage_sermon_note_regeneration(
        &self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
    ) -> Option<crate::sermon_note_store::RegenerationSlot> {
        self.stage_sermon_note_regeneration_admitted(transcript_id, draft, || true)
    }
    /// Generated mutation admission is checked after the controller lock, before apply.
    pub fn stage_sermon_note_regeneration_admitted(
        &self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: impl Fn() -> bool,
    ) -> Option<crate::sermon_note_store::RegenerationSlot> {
        self.with(|c| {
            if !admit() {
                return None;
            }
            match c.apply(&Command::StageSermonNoteRegeneration {
                transcript_id,
                draft,
            }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteRegenerationState {
                        current,
                        pending,
                        ..
                    },
                ) => Some(crate::sermon_note_store::RegenerationSlot { current, pending }),
                _ => None,
            }
        })
    }

    /// Merge saved transcript `from_id` into `into_id` (17tnw2bm3y3). `None` when the store
    /// refuses (not consecutive, still recording) or none is configured.
    pub fn merge_transcripts(&self, into_id: i64, from_id: i64) -> Option<crate::MergeSummary> {
        self.with(|c| {
            match c.apply(&Command::MergeTranscripts {
                into_transcript_id: into_id,
                from_transcript_id: from_id,
            }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::TranscriptsMerged {
                        gap_ms,
                        moved_segments,
                        discarded_note,
                        ..
                    },
                ) => Some(crate::MergeSummary {
                    gap_ms,
                    moved_segments,
                    discarded_note,
                }),
                _ => None,
            }
        })
    }

    /// Accept the pending regeneration for `transcript_id` (FR-129), replacing the accepted
    /// draft with it. `None` on refusal (nothing pending, a would-be AI-generated-label
    /// downgrade, or no store configured).
    pub fn confirm_sermon_note_regeneration(
        &self,
        transcript_id: i64,
    ) -> Option<crate::sermon_note_store::RegenerationSlot> {
        self.with(
            |c| match c.apply(&Command::ConfirmSermonNoteRegeneration { transcript_id }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteRegenerationState {
                        current,
                        pending,
                        ..
                    },
                ) => Some(crate::sermon_note_store::RegenerationSlot { current, pending }),
                _ => None,
            },
        )
    }

    /// Discard the pending regeneration for `transcript_id` (FR-129), leaving the accepted
    /// draft unchanged. `None` only if no store is configured — discarding nothing pending
    /// is a harmless success, not a refusal.
    pub fn discard_sermon_note_regeneration(
        &self,
        transcript_id: i64,
    ) -> Option<crate::sermon_note_store::RegenerationSlot> {
        self.with(
            |c| match c.apply(&Command::DiscardSermonNoteRegeneration { transcript_id }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::SermonNoteRegenerationState {
                        current,
                        pending,
                        ..
                    },
                ) => Some(crate::sermon_note_store::RegenerationSlot { current, pending }),
                _ => None,
            },
        )
    }

    /// Search scripture: reference parse first, then keyword search over the
    /// bundled translation. Each hit carries its verse text (stage by reference).
    pub fn scripture_search(
        &self,
        query: &str,
        translation: Option<&str>,
    ) -> Vec<selahcue_lan::protocol::ScriptureHitView> {
        self.with(|c| {
            match c.apply(&Command::ScriptureSearch {
                query: query.into(),
                translation: translation.map(Into::into),
            }) {
                crate::ControllerReply::Message(
                    selahcue_lan::protocol::ServerMessage::ScriptureResults { hits, .. },
                ) => hits,
                _ => Vec::new(),
            }
        })
    }
}

// --- Wire conversions: the local view-model <-> the protocol DTO carried over the LAN
// control link, so the same `OperatorView` type renders whether the operator drives an
// in-process controller or a remote host output window. ---

impl From<ItemView> for PlanItemView {
    fn from(i: ItemView) -> Self {
        PlanItemView {
            id: i.id,
            kind: i.kind,
            title: i.title,
            is_live: i.is_live,
            is_staged: i.is_staged,
            slide_count: i.slide_count,
            slide_index: i.slide_index,
            staged_slide_index: i.staged_slide_index,
            theme: i.theme,
            link: i.link,
            owner: i.owner,
            planned_secs: i.planned_secs,
        }
    }
}

impl From<PlanItemView> for ItemView {
    fn from(i: PlanItemView) -> Self {
        ItemView {
            id: i.id,
            kind: i.kind,
            title: i.title,
            is_live: i.is_live,
            is_staged: i.is_staged,
            slide_count: i.slide_count,
            slide_index: i.slide_index,
            staged_slide_index: i.staged_slide_index,
            theme: i.theme,
            link: i.link,
            owner: i.owner,
            planned_secs: i.planned_secs,
        }
    }
}

impl From<OperatorView> for OperatorStateView {
    fn from(v: OperatorView) -> Self {
        OperatorStateView {
            plan_name: v.plan_name,
            items: v.items.into_iter().map(Into::into).collect(),
            summary: v.summary,
            live_index: v.live_index,
            staged_index: v.staged_index,
            blackout: v.blackout,
            timer: v.timer,
            staged_scripture: v.staged_scripture,
            live_scripture: v.live_scripture,
            live_free_text: v.live_free_text,
            live_authored_id: v.live_authored_id,
            cleared_layers: v.cleared_layers,
            outputs: v.outputs,
            displays: v.displays,
            translations: v.translations,
            theme: v.theme,
            themes: v.themes,
            saved_themes: v.saved_themes,
            screen_themes: v.screen_themes,
            screens: v.screens,
            transcript: v.transcript,
            transcript_storage_health: v.transcript_storage_health,
            partial_transcript: v.partial_transcript,
            detections: v.detections,
            stage_template: v.stage_template,
            stage_message: v.stage_message,
            output_health: v.output_health,
            storage: v.storage,
            session: v.session,
            ndi_available: v.ndi_available,
            publish: v.publish,
            viewer: v.viewer,
            plan_templates: v.plan_templates,
            timers: v.timers,
        }
    }
}

impl From<OperatorStateView> for OperatorView {
    fn from(v: OperatorStateView) -> Self {
        OperatorView {
            plan_name: v.plan_name,
            items: v.items.into_iter().map(Into::into).collect(),
            summary: v.summary,
            live_index: v.live_index,
            staged_index: v.staged_index,
            blackout: v.blackout,
            timer: v.timer,
            staged_scripture: v.staged_scripture,
            live_scripture: v.live_scripture,
            live_free_text: v.live_free_text,
            live_authored_id: v.live_authored_id,
            cleared_layers: v.cleared_layers,
            outputs: v.outputs,
            displays: v.displays,
            translations: v.translations,
            theme: v.theme,
            themes: v.themes,
            saved_themes: v.saved_themes,
            screen_themes: v.screen_themes,
            screens: v.screens,
            transcript: v.transcript,
            transcript_storage_health: v.transcript_storage_health,
            partial_transcript: v.partial_transcript,
            detections: v.detections,
            stage_template: v.stage_template,
            stage_message: v.stage_message,
            output_health: v.output_health,
            storage: v.storage,
            session: v.session,
            ndi_available: v.ndi_available,
            publish: v.publish,
            // Carried straight through from the wire: on the remote path the HOST stamped this
            // with the authenticated session's role, and re-deriving it here from anything the
            // client knows would replace the host's verdict with a guess.
            viewer: v.viewer,
            plan_templates: v.plan_templates,
            timers: v.timers,
        }
    }
}

/// The host's Remote Control snapshot: (paired devices, outstanding pairing requests) — the
/// operator's device-management view (86ajxer8n).
#[cfg(feature = "server")]
pub type RemoteSnapshot = (
    Vec<selahcue_lan::protocol::RemoteDeviceView>,
    Vec<selahcue_lan::protocol::RemotePendingView>,
);

/// A remote operator: drives the **host's authoritative controller** over the pinned-TLS
/// control link and renders from the host's [`OperatorView`]. This is how the Tauri
/// operator shell (and, later, the mobile client) drive the on-screen output window —
/// the host owns the one live state; this is a thin, authenticated remote.
#[cfg(feature = "server")]
pub struct RemoteOperator {
    client: selahcue_lan::ControlClient,
}

#[cfg(feature = "server")]
impl RemoteOperator {
    /// Connect + authenticate to the host output window's control server, trusting it
    /// only if its certificate matches `pin`.
    pub async fn connect(
        addr: std::net::SocketAddr,
        server_name: &str,
        pin: selahcue_lan::CertPin,
        device_id: &str,
        token: &str,
    ) -> Result<Self, selahcue_lan::TransportError> {
        Ok(Self {
            client: selahcue_lan::ControlClient::connect(addr, server_name, pin, device_id, token)
                .await?,
        })
    }

    /// Fetch the current operator view from the host (no state change).
    pub async fn view(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.request_state().await
    }

    /// Stage the next plan item in the host's Preview.
    pub async fn next(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::Next).await
    }

    /// Stage the previous plan item in the host's Preview.
    pub async fn previous(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::Previous).await
    }

    /// Commit whatever is staged to the host's Live output.
    pub async fn go_live(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::GoLive).await
    }

    // --- Remote Control device management (86ajxer8n): operator→host, all Operator-only.
    //     Each mutator returns the fresh (devices, pending) snapshot from the host. ---

    /// List the host's paired controller devices + outstanding pairing requests.
    pub async fn remote_devices(&mut self) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        self.remote_command(Command::ListRemoteDevices).await
    }

    /// Approve a pending pairing request, granting it `role`.
    pub async fn approve_pairing(
        &mut self,
        device_id: &str,
        role: selahcue_lan::Role,
    ) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        self.remote_command(Command::ApprovePairing {
            device_id: device_id.into(),
            role,
        })
        .await
    }

    /// Deny (drop) a pending pairing request.
    pub async fn deny_pairing(
        &mut self,
        device_id: &str,
    ) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        self.remote_command(Command::DenyPairing {
            device_id: device_id.into(),
        })
        .await
    }

    /// Revoke a paired device's session immediately.
    pub async fn revoke_session(
        &mut self,
        device_id: &str,
    ) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        self.remote_command(Command::RevokeSession {
            device_id: device_id.into(),
        })
        .await
    }

    /// Change a paired device's role.
    pub async fn set_session_role(
        &mut self,
        device_id: &str,
        role: selahcue_lan::Role,
    ) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        self.remote_command(Command::SetSessionRole {
            device_id: device_id.into(),
            role,
        })
        .await
    }

    /// Mint a fresh single-use pairing code + fingerprint for the "Pair a device" QR. The fourth
    /// element is the full `selahcue://pair?…` invite URI to encode as the scannable QR (`None`
    /// when the host did not supply its LAN endpoint).
    pub async fn new_pairing_code(
        &mut self,
    ) -> Result<(String, String, u64, Option<String>), selahcue_lan::TransportError> {
        reply::expect_pairing_code(self.client.command(Command::NewPairingCode).await?)
    }

    /// Send a device-management command and parse the host's `RemoteDevices` snapshot reply.
    async fn remote_command(
        &mut self,
        cmd: Command,
    ) -> Result<RemoteSnapshot, selahcue_lan::TransportError> {
        reply::expect_remote_devices(self.client.command(cmd).await?)
    }

    /// Stage a specific plan item (by id) in the host's Preview.
    pub async fn select(
        &mut self,
        item_id: u64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SelectItem { item_id }).await
    }

    /// Stage a specific within-item slide of a plan item (by id) in the host's Preview — the Live
    /// Console slide picker. Preview only; Live is untouched (FR-012).
    pub async fn select_slide(
        &mut self,
        item_id: u64,
        slide_index: u32,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SelectSlide {
            item_id,
            slide_index,
        })
        .await
    }

    /// Clear the host's Live output.
    pub async fn clear(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::Clear).await
    }

    /// Clear one layer of the host's Live slide.
    pub async fn clear_layer(
        &mut self,
        layer: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::ClearLayer {
            layer: layer.to_string(),
        })
        .await
    }

    /// Set the host's blackout state.
    pub async fn blackout(
        &mut self,
        on: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::Blackout { on }).await
    }

    /// Start a countdown timer of `seconds` on the host's Live output.
    pub async fn start_timer(
        &mut self,
        seconds: u32,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::StartTimer { seconds }).await
    }

    /// Stop and clear the host's active timer.
    pub async fn stop_timer(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::StopTimer).await
    }

    /// Adjust the host's running countdown by `delta_secs`.
    pub async fn adjust_timer(
        &mut self,
        delta_secs: i64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::AdjustTimer { delta_secs }).await
    }

    /// Pause the host's running countdown (banks elapsed; denied when no timer is active).
    pub async fn pause_timer(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::PauseTimer).await
    }

    /// Resume the host's paused countdown from its banked elapsed.
    pub async fn resume_timer(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::ResumeTimer).await
    }

    /// Send one timer-collection command (W3) to the host. Any other command is not sent and
    /// the host's current view is returned.
    pub async fn timer_command(
        &mut self,
        command: Command,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        if is_timer_collection_command(&command) {
            self.act(command).await
        } else {
            self.request_state().await
        }
    }

    /// Append a plan item on the host (requires the Operator role).
    /// `content` is the optional plain-text stanza body for songs (S8-1).
    /// Publish the plan on the HOST (FR-006). The host is authoritative for publish state, so
    /// this goes over the wire like any other command rather than being tracked locally.
    pub async fn publish_plan(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::PublishPlan).await
    }

    /// Replace the host's plan with a fresh empty one called `name`.
    pub async fn new_plan(
        &mut self,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::NewPlan { name: name.into() }).await
    }

    /// Replace the host's plan with one built from a starter `template`, called `name`.
    pub async fn template_plan(
        &mut self,
        template: &str,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::TemplatePlan {
            template: template.into(),
            name: name.into(),
        })
        .await
    }

    /// Replace the host's plan with an independent copy of it under `name` (FR-005).
    pub async fn duplicate_plan(
        &mut self,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::DuplicatePlan { name: name.into() }).await
    }

    /// The host's whole plan document for a plan-bundle export (FR-139), read in pages
    /// ([`Command::ExportPlan`]) of at most one frame each, so no reply exceeds the control
    /// link's cap however long the plan is. `Ok(Err(_))` is an export that cannot complete (the
    /// plan changed between pages, or the host refused one); `Err(_)` is a transport failure.
    pub async fn export_plan(
        &mut self,
    ) -> Result<
        Result<(String, Vec<PlanDocumentItemView>), crate::PlanExportError>,
        selahcue_lan::TransportError,
    > {
        let mut pages = crate::PlanDocumentPages::default();
        while let Some(from) = pages.next_from() {
            let Some(page) = reply::expect_plan_document(
                self.client.command(Command::ExportPlan { from }).await?,
            )?
            else {
                return Ok(Err(crate::PlanExportError::Refused));
            };
            if let Err(e) = pages.accept(page) {
                return Ok(Err(e));
            }
        }
        Ok(pages.finish().ok_or(crate::PlanExportError::Malformed))
    }

    /// Install a bound plan bundle (FR-139) on the host as the plan, whole.
    ///
    /// The items go in bounded chunks ([`bundle_import_chunks`]), each measured against the
    /// control link's frame cap, then one Commit. The host installs nothing until Commit, so a
    /// refusal or a dropped link part-way leaves the host's plan exactly as it was. `Ok(Err(_))`
    /// is a refusal (the host said no); `Err(_)` is a transport failure.
    pub async fn import_plan_bundle(
        &mut self,
        name: &str,
        items: Vec<PlanDocumentItemView>,
    ) -> Result<Result<OperatorView, BundleImportRefused>, selahcue_lan::TransportError> {
        let import_id = next_import_id();
        let Ok(total) = u32::try_from(items.len()) else {
            return Ok(Err(BundleImportRefused));
        };
        let Some(chunks) = bundle_import_chunks(import_id, items, selahcue_lan::MAX_MESSAGE_BYTES)
        else {
            return Ok(Err(BundleImportRefused));
        };
        let mut commands = Vec::with_capacity(chunks.len() + 2);
        commands.push(Command::BeginPlanBundleImport {
            import_id,
            name: name.into(),
            total,
        });
        commands.extend(chunks);
        commands.push(Command::CommitPlanBundleImport { import_id });
        for command in commands {
            if Self::would_exceed_wire_cap(&command)? {
                return Ok(Err(BundleImportRefused));
            }
            if !reply::expect_ack(self.client.command(command).await?)? {
                return Ok(Err(BundleImportRefused));
            }
        }
        Ok(Ok(self.request_state().await?))
    }

    /// Replace the host's plan with an imported run sheet.
    pub async fn import_plan(
        &mut self,
        name: &str,
        items: Vec<ImportItemView>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::ImportPlan {
            name: name.into(),
            items,
        })
        .await
    }

    pub async fn add_item(
        &mut self,
        kind: &str,
        title: &str,
        content: Option<&str>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::AddItem {
            kind: kind.into(),
            title: title.into(),
            content: content.map(Into::into),
        })
        .await
    }

    /// Remove a plan item on the host.
    pub async fn remove_item(
        &mut self,
        item_id: u64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::RemoveItem { item_id }).await
    }

    /// Move a plan item on the host.
    pub async fn move_item(
        &mut self,
        item_id: u64,
        to: u32,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::MoveItem { item_id, to }).await
    }

    /// Rename a plan item on the host.
    pub async fn rename_item(
        &mut self,
        item_id: u64,
        title: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::RenameItem {
            item_id,
            title: title.into(),
        })
        .await
    }

    /// List the host's bounded autosave-slot history (FR-005 "last-3"; 86ajy0hxg /
    /// 86ak8467m frame 13), newest first. Read-only — no state change.
    pub async fn list_autosave_slots(
        &mut self,
    ) -> Result<Vec<AutosaveSlotView>, selahcue_lan::TransportError> {
        reply::expect_autosave_slots(self.client.command(Command::ListAutosaveSlots).await?)
    }

    /// Restore the host's plan + session position from a specific autosave slot (an id from
    /// [`Self::list_autosave_slots`]; FR-005/FR-079; 86ajy0hxg / 86ak8467m frame 13). Always
    /// `Ack`s on the wire (the host resolves the slot on its own tick and logs the outcome), so
    /// this returns the fresh view like every other mutating command.
    pub async fn restore_autosave(
        &mut self,
        slot: i64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::RestoreAutosave { slot }).await
    }

    /// Scripture history + favourites on the host (FR-031; 86ak0qn2u): send one recall
    /// command and return the lists. `Ok(Err(RecallRefused))` when the host refused it (an
    /// invalid or full favourite, an unknown id); `Err` only for a transport fault.
    pub async fn scripture_recall(
        &mut self,
        command: Command,
    ) -> Result<Result<RecallLists, RecallRefused>, selahcue_lan::TransportError> {
        Ok(
            reply::expect_scripture_recall_or_denied(self.client.command(command).await?)?
                .ok_or(RecallRefused),
        )
    }

    /// Stage a scripture reference on the host (verse text from its bundle;
    /// `None` = the KJV default).
    pub async fn stage_scripture(
        &mut self,
        reference: &str,
        translation: Option<&str>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::StageScripture {
            reference: reference.into(),
            translation: translation.map(Into::into),
        })
        .await
    }

    /// Stage a scripture verse in Preview AND advance the host's Live to it **only when a
    /// scripture is already live** (86ajtwq2b). Preview-only otherwise. Requires `GoLive`.
    pub async fn follow_scripture(
        &mut self,
        reference: &str,
        translation: Option<&str>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::FollowScripture {
            reference: reference.into(),
            translation: translation.map(Into::into),
        })
        .await
    }

    /// Feed one live-transcript segment into the host's transcript stream (runs
    /// scripture detection on the host).
    pub async fn ingest_transcript(
        &mut self,
        text: &str,
        start_ms: u64,
        end_ms: u64,
        is_final: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::IngestTranscript {
            text: text.into(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            is_final,
        })
        .await
    }

    /// Open a new durable transcript session (86akcfftu) on the host — the session-boundary
    /// sibling of [`ingest_transcript`](Self::ingest_transcript). Sent once when listening
    /// starts, so the host (which owns the persistent transcript store) can open a
    /// transcript record with `started_at` before segments start arriving.
    pub async fn start_transcript(
        &mut self,
        label: &str,
        provider: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::StartTranscript {
            label: label.into(),
            provider: provider.into(),
        })
        .await
    }

    /// Close the current durable transcript session on the host, if one is open. Sent once
    /// when listening stops normally.
    pub async fn end_transcript(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::EndTranscript).await
    }

    /// Approve a queued scripture detection on the host (stages its verse in Preview).
    pub async fn approve_detection(
        &mut self,
        detection_id: u64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::ApproveDetection { detection_id }).await
    }

    /// Dismiss a queued scripture detection on the host without staging it.
    pub async fn dismiss_detection(
        &mut self,
        detection_id: u64,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::DismissDetection { detection_id }).await
    }

    /// Show the identify overlay on the host's physical outputs.
    pub async fn identify_outputs(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::IdentifyOutputs).await
    }

    /// Assign an output role to a physical display on the host.
    pub async fn assign_output(
        &mut self,
        role: &str,
        display_key: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::AssignOutput {
            role: role.into(),
            display_key: display_key.into(),
        })
        .await
    }

    /// Switch the host's audience-output theme by built-in name.
    pub async fn set_theme(
        &mut self,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetTheme { name: name.into() }).await
    }

    /// Apply a custom audience theme (serialized JSON) on the host.
    pub async fn set_custom_theme(
        &mut self,
        theme_json: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetCustomTheme {
            theme_json: theme_json.into(),
        })
        .await
    }
    /// Present a Design 2.0 authored deck slide on the host's LIVE audience output — the deck
    /// editor's "Present". `slide_json`/`theme_json` are opaque serialized values.
    pub async fn present_authored_slide(
        &mut self,
        slide_json: String,
        theme_json: String,
        next_slide_json: Option<String>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::PresentAuthoredSlide {
            slide_json,
            theme_json,
            next_slide_json,
        })
        .await
    }
    /// Set (or clear, with an empty name) a plan item's per-item theme override (S8-3d).
    pub async fn set_item_theme(
        &mut self,
        item_id: u64,
        theme: Option<String>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetItemTheme { item_id, theme }).await
    }

    /// Set (or clear) a plan item's linked content on the host (ADR-0020 follow-up).
    pub async fn set_item_content(
        &mut self,
        item_id: u64,
        link: Option<ContentLinkView>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetItemContent { item_id, link }).await
    }

    /// Set (or clear, with `None`) a plan item's responsible owner/role over the host link (FR-004).
    pub async fn set_item_owner(
        &mut self,
        item_id: u64,
        owner: Option<String>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetItemOwner { item_id, owner }).await
    }

    /// Set (or clear, with `None`) a plan item's planned duration (seconds) over the host link (FR-004).
    pub async fn set_item_duration(
        &mut self,
        item_id: u64,
        secs: Option<u32>,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetItemDuration { item_id, secs }).await
    }

    /// Save a NAMED custom theme into the host's library (86ajq4xmy).
    pub async fn save_theme(
        &mut self,
        name: &str,
        theme_json: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SaveTheme {
            name: name.into(),
            theme_json: theme_json.into(),
        })
        .await
    }

    /// Delete a saved theme from the host's library by name (86ajq4xmy).
    pub async fn delete_theme(
        &mut self,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::DeleteTheme { name: name.into() }).await
    }

    /// Set (or clear) an Audience screen's own theme on the host (86ajq321k).
    pub async fn set_screen_theme(
        &mut self,
        screen: &str,
        name: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetScreenTheme {
            screen: screen.into(),
            name: name.into(),
        })
        .await
    }

    /// Enable or disable a screen by id on the host (Screens page — dynamic registry).
    pub async fn set_screen_enabled(
        &mut self,
        screen: &str,
        enabled: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetScreenEnabled {
            screen: screen.into(),
            enabled,
        })
        .await
    }

    /// Add a virtual Audience-class screen on the host (`role` is `lower-third`/`stream`).
    pub async fn add_screen(
        &mut self,
        role: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::AddScreen { role: role.into() }).await
    }

    /// Remove a virtual screen by id on the host (a built-in is rejected).
    pub async fn remove_screen(
        &mut self,
        screen: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::RemoveScreen {
            screen: screen.into(),
        })
        .await
    }

    /// Set a screen's output orientation on the host (quarter-turns clockwise).
    pub async fn set_output_orientation(
        &mut self,
        screen: &str,
        quarter_turns: u8,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputOrientation {
            screen: screen.into(),
            quarter_turns,
        })
        .await
    }

    /// Set a screen's scaling/fit mode on the host.
    pub async fn set_output_scale_fit(
        &mut self,
        screen: &str,
        fit: ScaleFit,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputScaleFit {
            screen: screen.into(),
            fit,
        })
        .await
    }

    /// Mirror a screen's output horizontally on the host.
    pub async fn set_output_mirror(
        &mut self,
        screen: &str,
        on: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputMirror {
            screen: screen.into(),
            on,
        })
        .await
    }

    /// Set a screen's output delay (ms) on the host.
    pub async fn set_output_delay(
        &mut self,
        screen: &str,
        ms: u32,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputDelay {
            screen: screen.into(),
            ms,
        })
        .await
    }

    /// Set a screen's target frame rate (fps) on the host.
    pub async fn set_output_frame_rate(
        &mut self,
        screen: &str,
        fps: u16,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputFrameRate {
            screen: screen.into(),
            fps,
        })
        .await
    }

    /// Toggle a screen's safe-area guides on the host (operator preview overlay only).
    pub async fn set_output_safe_area(
        &mut self,
        screen: &str,
        on: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetOutputSafeArea {
            screen: screen.into(),
            on,
        })
        .await
    }

    /// Show/hide one compositing layer on a screen on the host.
    pub async fn set_screen_layer_visible(
        &mut self,
        screen: &str,
        layer: &str,
        visible: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetScreenLayerVisible {
            screen: screen.into(),
            layer: layer.into(),
            visible,
        })
        .await
    }

    /// Configure a screen's NDI output (source name + enabled) on the host.
    pub async fn set_ndi_output(
        &mut self,
        screen: &str,
        name: &str,
        enabled: bool,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetNdiOutput {
            screen: screen.into(),
            name: name.into(),
            enabled,
        })
        .await
    }

    /// Choose the stage/confidence template on the host.
    pub async fn set_stage_template(
        &mut self,
        template: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetStageTemplate {
            template: template.into(),
        })
        .await
    }

    /// Set (or clear) the stage/confidence production message on the host.
    pub async fn set_stage_message(
        &mut self,
        text: &str,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        self.act(Command::SetStageMessage { text: text.into() })
            .await
    }

    /// Resolve the transcript id new AI-derived content (a sermon-note draft) should attach to
    /// right now, on the HOST (86akgqdv0; PR #33 review, Sana F1 remediation — this replaces the
    /// operator's former local, wrong-file query). `None` if no transcript has ever been
    /// recorded.
    pub async fn active_transcript_id(
        &mut self,
    ) -> Result<Option<i64>, selahcue_lan::TransportError> {
        reply::expect_active_transcript_id(
            self.client.command(Command::GetActiveTranscriptId).await?,
        )
    }

    /// Load the persisted sermon-note draft for `transcript_id` on the host, if any
    /// (86akgqdv0). `Ok(None)` is the common, expected case, not an error.
    pub async fn load_sermon_note_draft(
        &mut self,
        transcript_id: i64,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, selahcue_lan::TransportError>
    {
        reply::expect_sermon_note_draft(
            self.client
                .command(Command::LoadSermonNoteDraft { transcript_id })
                .await?,
        )
    }

    /// Whether sending `command` right now would build a wire frame the host's control-link
    /// transport will refuse (86akgqdv0 PR #33 review — Vera F5 / Sana N1, High). Measures the
    /// EXACT bytes [`selahcue_lan::ControlClient::command`] would put on the wire — the same
    /// `Request` envelope, serialized the same way (`selahcue_lan::protocol::to_json`) — against
    /// [`selahcue_lan::MAX_MESSAGE_BYTES`], the single source of truth for the frame cap the
    /// host's WebSocket transport actually enforces (`selahcue-lan/src/server.rs`). This is a
    /// measurement, not an estimate: sending an over-cap frame does not fail cleanly —
    /// tungstenite refuses it at the socket level, `request_loop` (server.rs) reads that as an
    /// error and drops the TCP connection outright, and this shell never re-dials
    /// (`selahcue-operator`'s `build_backend` runs once) — so EVERY other command sharing this
    /// link (GO LIVE, Next, Blackout, Clear) fails until the console restarts. The request id
    /// used for measurement is `u64::MAX` (the widest a real id can ever be) rather than this
    /// connection's real next id, which `ControlClient` does not expose — deliberately
    /// conservative: it can only OVER-estimate the frame size by a few bytes, never under.
    fn would_exceed_wire_cap(command: &Command) -> Result<bool, selahcue_lan::TransportError> {
        let request = selahcue_lan::protocol::Request::new(u64::MAX, command.clone());
        let wire = selahcue_lan::protocol::to_json(&request)?;
        Ok(wire.len() > selahcue_lan::MAX_MESSAGE_BYTES)
    }

    /// Persist (upsert) a freshly generated draft against `transcript_id` on the host
    /// (86akgqdv0) — `transcript_generate_notes`'s persist-on-success path. `Ok(None)` (not an
    /// `Err`) when the host refuses it (e.g. an oversized field) OR when this frame is never
    /// sent because it would exceed the control link's frame cap (86akgqdv0 PR #33 review,
    /// Vera F5 / Sana N1 — see [`Self::would_exceed_wire_cap`]) — fails soft exactly like a
    /// host-side `Denied`: the draft stays shown/editable locally, the link stays up. An `Err`
    /// is a genuine transport/protocol failure.
    pub async fn save_sermon_note_draft(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, selahcue_lan::TransportError>
    {
        self.save_sermon_note_draft_with_admission(transcript_id, draft, None)
            .await
    }
    /// Keep the admitted exchange intact, checking after sink readiness before dispatch.
    pub async fn save_sermon_note_draft_admitted(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: impl Fn() -> bool + Send + Sync,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, selahcue_lan::TransportError>
    {
        self.save_sermon_note_draft_with_admission(transcript_id, draft, Some(&admit))
            .await
    }
    async fn save_sermon_note_draft_with_admission(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: Option<&(dyn Fn() -> bool + Send + Sync)>,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, selahcue_lan::TransportError>
    {
        let command = Command::SaveSermonNoteDraft {
            transcript_id,
            draft,
        };
        if Self::would_exceed_wire_cap(&command)? {
            return Ok(None);
        }
        match admit {
            Some(admit) => reply::expect_sermon_note_draft_or_denied(
                self.client.command_if_admitted(command, admit).await?,
            ),
            None => reply::expect_sermon_note_draft_or_denied(self.client.command(command).await?),
        }
    }

    /// Apply an operator edit to the persisted draft's text for `transcript_id` on the host
    /// (86akgqdv0). `Ok(None)` when the host refuses it (no draft exists yet, an oversized
    /// field) OR when this frame is never sent because it would exceed the control link's
    /// frame cap (see [`Self::would_exceed_wire_cap`]) — the in-progress edit stays in the
    /// form, never silently dropped. An `Err` is a transport/protocol failure.
    pub async fn update_sermon_note_draft(
        &mut self,
        transcript_id: i64,
        edit: selahcue_lan::protocol::SermonNoteEditInput,
    ) -> Result<Option<selahcue_lan::protocol::SermonNoteDraftView>, selahcue_lan::TransportError>
    {
        let command = Command::UpdateSermonNoteDraft {
            transcript_id,
            edit,
        };
        if Self::would_exceed_wire_cap(&command)? {
            return Ok(None);
        }
        reply::expect_sermon_note_draft_or_denied(self.client.command(command).await?)
    }

    /// Stage a freshly (re)generated draft against `transcript_id` on the host WITHOUT
    /// replacing the currently-accepted draft (FR-129, 86akgqdx8). `Ok(None)` when the host
    /// refuses it (no accepted draft exists yet, an oversized field) OR when this frame is
    /// never sent because it would exceed the control link's frame cap (see
    /// [`Self::would_exceed_wire_cap`]) — fails soft exactly like [`Self::save_sermon_note_draft`].
    pub async fn stage_sermon_note_regeneration(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
    ) -> Result<Option<crate::sermon_note_store::RegenerationSlot>, selahcue_lan::TransportError>
    {
        self.stage_sermon_note_regeneration_with_admission(transcript_id, draft, None)
            .await
    }
    /// Keep the admitted exchange intact, checking after sink readiness before dispatch.
    pub async fn stage_sermon_note_regeneration_admitted(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: impl Fn() -> bool + Send + Sync,
    ) -> Result<Option<crate::sermon_note_store::RegenerationSlot>, selahcue_lan::TransportError>
    {
        self.stage_sermon_note_regeneration_with_admission(transcript_id, draft, Some(&admit))
            .await
    }
    async fn stage_sermon_note_regeneration_with_admission(
        &mut self,
        transcript_id: i64,
        draft: selahcue_lan::protocol::SermonNoteDraftInput,
        admit: Option<&(dyn Fn() -> bool + Send + Sync)>,
    ) -> Result<Option<crate::sermon_note_store::RegenerationSlot>, selahcue_lan::TransportError>
    {
        let command = Command::StageSermonNoteRegeneration {
            transcript_id,
            draft,
        };
        if Self::would_exceed_wire_cap(&command)? {
            return Ok(None);
        }
        match admit {
            Some(admit) => reply::expect_regeneration_state(
                self.client.command_if_admitted(command, admit).await?,
            ),
            None => reply::expect_regeneration_state(self.client.command(command).await?),
        }
    }

    /// Merge saved transcript `from_id` into `into_id` on the host (17tnw2bm3y3). `Ok(None)`
    /// when the host refuses; `Err` only for a transport/protocol failure.
    pub async fn merge_transcripts(
        &mut self,
        into_id: i64,
        from_id: i64,
    ) -> Result<Option<crate::MergeSummary>, selahcue_lan::TransportError> {
        reply::expect_transcripts_merged_or_denied(
            self.client
                .command(Command::MergeTranscripts {
                    into_transcript_id: into_id,
                    from_transcript_id: from_id,
                })
                .await?,
        )
    }

    /// Accept the pending regeneration for `transcript_id` on the host (FR-129), replacing
    /// the accepted draft with it. `Ok(None)` when the host refuses it (nothing pending, a
    /// would-be AI-generated-label downgrade) — never a hard error for a normal refusal.
    pub async fn confirm_sermon_note_regeneration(
        &mut self,
        transcript_id: i64,
    ) -> Result<Option<crate::sermon_note_store::RegenerationSlot>, selahcue_lan::TransportError>
    {
        reply::expect_regeneration_state(
            self.client
                .command(Command::ConfirmSermonNoteRegeneration { transcript_id })
                .await?,
        )
    }

    /// Discard the pending regeneration for `transcript_id` on the host (FR-129), leaving
    /// the accepted draft unchanged.
    pub async fn discard_sermon_note_regeneration(
        &mut self,
        transcript_id: i64,
    ) -> Result<Option<crate::sermon_note_store::RegenerationSlot>, selahcue_lan::TransportError>
    {
        reply::expect_regeneration_state(
            self.client
                .command(Command::DiscardSermonNoteRegeneration { transcript_id })
                .await?,
        )
    }

    /// Search scripture on the host; returns stageable display references.
    pub async fn scripture_search(
        &mut self,
        query: &str,
        translation: Option<&str>,
    ) -> Result<Vec<selahcue_lan::protocol::ScriptureHitView>, selahcue_lan::TransportError> {
        reply::expect_scripture_results(
            self.client
                .command(Command::ScriptureSearch {
                    query: query.into(),
                    translation: translation.map(Into::into),
                })
                .await?,
        )
    }

    /// Fetch the host's current Preview + Live output as downscaled thumbnails (86ajtwq28),
    /// so the operator console monitors show the TRUE composited pixels the audience sees
    /// (not a text placeholder) when driving the output over the loopback link. A **read** —
    /// never changes what is on air.
    pub async fn console_thumbnails(
        &mut self,
        max_w: u32,
        max_h: u32,
    ) -> Result<
        (
            Option<selahcue_lan::protocol::ThumbView>,
            Option<selahcue_lan::protocol::ThumbView>,
        ),
        selahcue_lan::TransportError,
    > {
        reply::expect_console_thumbnails(
            self.client
                .command(Command::GetConsoleThumbnails { max_w, max_h })
                .await?,
        )
    }

    /// Fetch a named Audience screen's LIVE content rendered under its per-screen theme, as a
    /// downscaled thumbnail (86ajq321k) — for the operator Screens-page preview. `None` for an
    /// unknown screen (or no live content). A read (RBAC `Monitor`).
    pub async fn screen_frame(
        &mut self,
        screen: &str,
        max_w: u32,
        max_h: u32,
    ) -> Result<Option<selahcue_lan::protocol::ThumbView>, selahcue_lan::TransportError> {
        reply::expect_screen_frame(
            self.client
                .command(Command::GetScreenFrame {
                    screen: screen.to_string(),
                    max_w,
                    max_h,
                })
                .await?,
        )
    }

    /// Send a mutating command, then read back the fresh authoritative view. A command
    /// the host denies (RBAC/app) is **not** an error — the returned view simply shows
    /// the unchanged state, which the UI reflects.
    async fn act(
        &mut self,
        command: Command,
    ) -> Result<OperatorView, selahcue_lan::TransportError> {
        reply::expect_ack_or_denied(self.client.command(command).await?)?;
        self.request_state().await
    }

    async fn request_state(&mut self) -> Result<OperatorView, selahcue_lan::TransportError> {
        Ok(
            reply::expect_operator_state(self.client.command(Command::GetOperatorState).await?)?
                .into(),
        )
    }
}

#[cfg(test)]
mod plan_undo_shell_tests {
    //! The operator shell's Service-Plan undo/redo actions (plan-editing · undo/redo) — a thin
    //! wrapper over the controller's `undo_plan`/`redo_plan` that returns the fresh view.
    use super::*;
    use selahcue_core::plan::ServicePlan;
    use selahcue_present::Theme;

    fn shell() -> OperatorShell {
        let c = LiveController::new(ServicePlan::new("Test"), 320, 180, Theme::dark());
        OperatorShell::new(Arc::new(Mutex::new(c)))
    }

    #[test]
    fn plan_undo_and_redo_restore_the_plan_via_the_shell() {
        let sh = shell();
        sh.add_item("song", "One", None);
        sh.add_item("song", "Two", None);
        let original = sh.view();
        assert_eq!(original.items.len(), 2);
        let v = sh.plan_undo();
        assert_eq!(v.items.len(), 1, "undo peels back the last add");
        let v = sh.plan_redo();
        assert_eq!(v.items.len(), 2, "redo restores it");
        // Cody (PR #108 code review, Low): a count match alone would still pass if redo silently
        // renamed, reordered or re-linked an item while restoring the count. Full `OperatorView`
        // equality is a step too far here — `publish.revision` legitimately advances on every
        // undo/redo by design (app.js's own comment: "revision bumps on every plan edit, undo
        // and redo"), so comparing the WHOLE view would fail on that field alone even when redo
        // is correct (confirmed: the only diff was `revision: 2` vs `revision: 4`). Comparing
        // `items` directly is the strictly-stronger-than-`.len()` check that's actually sound.
        assert_eq!(
            v.items, original.items,
            "redo must restore the EXACT original items (ids, titles, links), not merely the same COUNT of them"
        );
    }

    // 86ak8467m frame 13 — the shell's autosave-slot plumbing. The stand-alone/demo shell has no
    // durable store, so both of these document an HONEST empty/inert answer rather than a hidden
    // failure — see `restore_autosave`'s doc comment for why that is safe.
    #[test]
    fn local_shell_reports_no_autosave_slots_by_default() {
        let sh = shell();
        assert!(
            sh.list_autosave_slots().is_empty(),
            "the demo/stand-alone shell has no durable AutosaveStore behind it"
        );
    }

    #[test]
    fn local_shell_restore_autosave_is_accepted_and_leaves_the_plan_unchanged() {
        let sh = shell();
        sh.add_item("song", "One", None);
        let before = sh.view();
        let after = sh.restore_autosave(1);
        // Cody (PR #108 code review, Low): a count match alone would still pass if this silently
        // relinked or retitled the item while keeping the count the same. Comparing `items`
        // directly (not the whole `OperatorView` — see the sibling test above for why full
        // equality is the wrong bar here) is the strictly-stronger, still-safe check.
        assert_eq!(
            after.items, before.items,
            "nothing to restore FROM (no store, no in-process drain loop) — the items are honestly unchanged, not just the same count of them"
        );
    }
}
