//! The bounded timer collection (W3; FR-054/055/056/059/060/065, NFR-022; 17tnw2bawu7).
//!
//! The controller used to hold one `Option<Timer>`. It now holds a [`TimerBank`]: at most
//! [`MAX_TIMERS`] named timers, each with a stable id, its own TIME UP message and its own
//! behaviour at zero. Exactly one timer is **selected** whenever any exist; the legacy timer
//! commands (`StartTimer`/`StopTimer`/`AdjustTimer`/`PauseTimer`/`ResumeTimer`) act on it and
//! the stage/confidence monitor shows it, so a client that predates the collection (the Flutter
//! controller) drives exactly what it always drove.
//!
//! # Time
//!
//! Nothing here reads a clock. `apply`-side methods only latch intent (`pending_start`,
//! `pending_pause`); [`TimerBank::tick`] lands it with the injected render instant, exactly as
//! the single timer did (ADR-0015). Elapsed time is pure [`Timer`] arithmetic on that injected
//! monotonic `Instant`, so accuracy does not depend on the frame rate (NFR-022).
//!
//! # Bounds
//!
//! The collection never exceeds [`MAX_TIMERS`] (create is refused at the cap; restore keeps the
//! first [`MAX_TIMERS`] records). Names are at most [`MAX_TIMER_NAME_LEN`] characters and TIME
//! UP messages at most [`MAX_TIME_UP_MESSAGE_LEN`]; over-long text is refused on the command
//! path and truncated on the restore path (a damaged row must not block recovery).
//!
//! # Persistence and the compatibility rule
//!
//! [`TimerBank::to_json`] is the whole collection (ids, names, messages, behaviours, clocks,
//! selection, the next id) in the session row's `timers` column. The legacy single-timer
//! columns are still written, with the SELECTED timer, so the row stays readable by the legacy
//! decoder. On restore, a present and parseable `timers` value wins; otherwise (a row written
//! before this column existed, or an unreadable value) the legacy columns restore as a single
//! timer, id 1, named `Timer 1`, selected, with the default TIME UP.

use selahcue_core::timer::Timer;
use selahcue_lan::protocol::{
    TimeUpBehaviour, TimerEntryView, TimerSnapshot, MAX_TIMERS, MAX_TIMER_NAME_LEN,
    MAX_TIME_UP_MESSAGE_LEN,
};
use selahcue_present::{
    TimeUpLabel, TimeUpMode, TimerView, DEFAULT_TIME_UP_LABEL, MAX_TIME_UP_LABEL_CHARS,
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

// The wire limit and the composer's inline label capacity are one number: a message the
// command path accepts always fits the label the stage draws, uncut.
const _: () = assert!(MAX_TIME_UP_MESSAGE_LEN == MAX_TIME_UP_LABEL_CHARS);
// The bound this module enforces (the W3 acceptance criterion is "at most 8").
const _: () = assert!(MAX_TIMERS == 8);

/// Seconds-remaining threshold at which a countdown enters its amber "warning" state.
pub(crate) const TIMER_WARN_SECS: u32 = 30;

/// Why a timer command was refused. The controller maps every variant to
/// `DenyReason::BadRequest`; the variants keep the module's own tests precise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimerRefusal {
    /// [`MAX_TIMERS`] timers already exist.
    Full,
    /// No timer has this id.
    UnknownId,
    /// The command needs a running or paused countdown and there is none.
    NoCountdown,
    /// The name is blank (rename), too long, or holds a control character.
    BadName,
    /// The TIME UP message is too long or holds a control character.
    BadMessage,
    /// The countdown cannot be adjusted (a count-up timer).
    NotAdjustable,
}

/// One timer in the collection.
#[derive(Debug, Clone)]
struct Slot {
    id: u32,
    name: String,
    /// Canonical: never blank (blank input stores [`DEFAULT_TIME_UP_LABEL`]).
    time_up_message: String,
    behaviour: TimeUpBehaviour,
    /// The countdown, if one is set (`None` = idle: created, or stopped).
    clock: Option<Timer>,
    /// The countdown target (for the progress fraction and `total_secs`).
    total: Option<Duration>,
    /// Latched by start/resume; landed by the next tick with the injected instant.
    pending_start: bool,
    /// Latched by pause; banked by the next tick with the injected instant.
    pending_pause: bool,
    /// The countdown is paused (banked, not counting).
    paused: bool,
    /// The raw view the last tick computed (no TIME UP behaviour applied).
    last_view: Option<TimerView>,
}

impl Slot {
    fn idle(id: u32, name: String) -> Self {
        Slot {
            id,
            name,
            time_up_message: DEFAULT_TIME_UP_LABEL.to_string(),
            behaviour: TimeUpBehaviour::ShowMessage,
            clock: None,
            total: None,
            pending_start: false,
            pending_pause: false,
            paused: false,
            last_view: None,
        }
    }

    /// Drop the countdown and every latch (the legacy `StopTimer`).
    fn clear_clock(&mut self) {
        self.clock = None;
        self.total = None;
        self.pending_start = false;
        self.pending_pause = false;
        self.paused = false;
        self.last_view = None;
    }

    /// Whether the countdown is (or is about to be) counting. A paused timer, including the
    /// pending-pause window before the banking tick, reports NOT running.
    fn running(&self) -> bool {
        self.clock
            .as_ref()
            .is_some_and(|c| c.is_running() || self.pending_start)
            && !self.paused
    }

    fn snapshot(&self) -> Option<TimerSnapshot> {
        let v = self.last_view?;
        Some(TimerSnapshot {
            remaining_secs: v.remaining_secs,
            elapsed_secs: v.elapsed_secs,
            time_up: v.time_up,
            warn: v.warn,
            // Report NOT running the moment a pause is intended (paused), even before the
            // deferred `Timer::pause(now)` lands next tick: the wire never shows the
            // contradictory running && paused.
            running: self.clock.as_ref().is_some_and(Timer::is_running) && !self.paused,
            paused: self.paused,
            total_secs: self.total.map(|d| d.as_secs() as u32),
        })
    }

    fn mode(&self) -> TimeUpMode {
        match self.behaviour {
            TimeUpBehaviour::ShowMessage => TimeUpMode::ShowMessage,
            TimeUpBehaviour::HoldAtZero => TimeUpMode::HoldAtZero,
            TimeUpBehaviour::CountOver => TimeUpMode::CountOver,
        }
    }
}

/// A validated timer name: trimmed, at most [`MAX_TIMER_NAME_LEN`] characters, no control
/// characters. `Ok("")` for blank input (the caller decides whether blank is allowed).
fn clean_name(name: &str) -> Result<String, TimerRefusal> {
    let t = name.trim();
    if t.chars().count() > MAX_TIMER_NAME_LEN || t.chars().any(char::is_control) {
        return Err(TimerRefusal::BadName);
    }
    Ok(t.to_string())
}

/// A validated TIME UP message (blank = the default words).
fn clean_message(msg: &str) -> Result<String, TimerRefusal> {
    let t = msg.trim();
    if t.chars().count() > MAX_TIME_UP_MESSAGE_LEN || t.chars().any(char::is_control) {
        return Err(TimerRefusal::BadMessage);
    }
    Ok(if t.is_empty() {
        DEFAULT_TIME_UP_LABEL.to_string()
    } else {
        t.to_string()
    })
}

/// Restore-path text repair: cut to `max` characters and drop control characters, so a
/// damaged persisted value can never exceed the bound or block recovery.
fn repair(text: &str, max: usize) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// The persisted form of one timer (the `timers` column; see the module docs).
#[derive(Debug, Serialize, Deserialize)]
struct SlotRecord {
    id: u32,
    name: String,
    time_up_message: String,
    #[serde(default)]
    time_up_behaviour: TimeUpBehaviour,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    total_secs: Option<u32>,
    #[serde(default)]
    elapsed_secs: u32,
    #[serde(default)]
    running: bool,
}

/// The persisted form of the whole collection.
#[derive(Debug, Serialize, Deserialize)]
struct BankRecord {
    /// Format version of this record (1). A different value is treated as unreadable and the
    /// legacy columns are used instead.
    v: u32,
    next_id: u32,
    selected: Option<u32>,
    timers: Vec<SlotRecord>,
}

const BANK_RECORD_VERSION: u32 = 1;

/// The largest id a timer may carry. Far beyond any real session (ids are never reused, but a
/// service creates a handful), and low enough that `id + 1` can never overflow: a persisted
/// id or `next_id` above it is damage, and is dropped or repaired on restore.
pub(crate) const MAX_TIMER_ID: u32 = 1 << 30;

/// The bounded timer collection. See the module docs.
#[derive(Debug, Clone)]
pub(crate) struct TimerBank {
    /// Creation order; never longer than [`MAX_TIMERS`].
    slots: Vec<Slot>,
    /// `Some` exactly when `slots` is non-empty, and always the id of a slot in it.
    selected: Option<u32>,
    /// The next id to hand out. Only ever grows (ids are never reused within a session).
    next_id: u32,
}

impl Default for TimerBank {
    fn default() -> Self {
        TimerBank {
            slots: Vec::new(),
            selected: None,
            next_id: 1,
        }
    }
}

impl TimerBank {
    /// Whether any timer has a countdown set (the autosave loop refreshes the persisted
    /// elapsed periodically while one runs).
    pub(crate) fn any_active(&self) -> bool {
        self.slots.iter().any(|s| s.clock.is_some())
    }

    fn slot_mut(&mut self, id: u32) -> Result<&mut Slot, TimerRefusal> {
        self.slots
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(TimerRefusal::UnknownId)
    }

    fn selected_slot(&self) -> Option<&Slot> {
        let id = self.selected?;
        self.slots.iter().find(|s| s.id == id)
    }

    fn selected_slot_mut(&mut self) -> Option<&mut Slot> {
        let id = self.selected?;
        self.slots.iter_mut().find(|s| s.id == id)
    }

    /// Add an idle timer. Refused at [`MAX_TIMERS`]. Blank names become `Timer N`. The new
    /// timer is selected only if it is the only one, so creating never changes the stage.
    pub(crate) fn create(&mut self, name: &str) -> Result<u32, TimerRefusal> {
        if self.slots.len() >= MAX_TIMERS {
            return Err(TimerRefusal::Full);
        }
        let name = clean_name(name)?;
        let id = self.next_id;
        // `next_id` only grows, so it can be exhausted (a session would need four billion
        // creates, or a damaged restore). An exhausted or already-used id is refused rather
        // than handed out twice: ids are identities.
        if id == 0 || id > MAX_TIMER_ID || self.slots.iter().any(|s| s.id == id) {
            return Err(TimerRefusal::Full);
        }
        self.next_id = id + 1;
        let name = if name.is_empty() {
            format!("Timer {id}")
        } else {
            name
        };
        self.slots.push(Slot::idle(id, name));
        if self.selected.is_none() {
            self.selected = Some(id);
        }
        Ok(id)
    }

    /// Remove a timer. Removing the selected one selects [`Self::successor`]: the legacy
    /// commands (a phone's Start/Stop) and the stage then follow that timer, so an idle one is
    /// preferred over silently handing them a running countdown.
    pub(crate) fn remove(&mut self, id: u32) -> Result<(), TimerRefusal> {
        let pos = self
            .slots
            .iter()
            .position(|s| s.id == id)
            .ok_or(TimerRefusal::UnknownId)?;
        self.slots.remove(pos);
        if self.selected == Some(id) {
            self.selected = self.successor();
        }
        Ok(())
    }

    /// The timer that takes over when the selected one is removed: the first idle timer (no
    /// countdown set), else the first remaining one, else none. The console's remove confirm
    /// mirrors this rule to name it (`dist/app.js` `successor`).
    fn successor(&self) -> Option<u32> {
        self.slots
            .iter()
            .find(|s| s.clock.is_none())
            .or_else(|| self.slots.first())
            .map(|s| s.id)
    }

    pub(crate) fn select(&mut self, id: u32) -> Result<(), TimerRefusal> {
        self.slot_mut(id)?;
        self.selected = Some(id);
        Ok(())
    }

    pub(crate) fn rename(&mut self, id: u32, name: &str) -> Result<(), TimerRefusal> {
        let name = clean_name(name)?;
        if name.is_empty() {
            return Err(TimerRefusal::BadName);
        }
        self.slot_mut(id)?.name = name;
        Ok(())
    }

    pub(crate) fn configure(
        &mut self,
        id: u32,
        message: &str,
        behaviour: TimeUpBehaviour,
    ) -> Result<(), TimerRefusal> {
        let message = clean_message(message)?;
        let slot = self.slot_mut(id)?;
        slot.time_up_message = message;
        slot.behaviour = behaviour;
        Ok(())
    }

    /// The legacy `StartTimer`: (re)start the SELECTED timer as a fresh countdown of
    /// `seconds`, keeping its id, name and TIME UP configuration. With no timer at all, one
    /// is created and selected first (exactly the single-timer behaviour).
    pub(crate) fn start_selected(&mut self, seconds: u32) -> Result<(), TimerRefusal> {
        if self.selected.is_none() {
            self.create("")?;
        }
        let slot = self.selected_slot_mut().ok_or(TimerRefusal::UnknownId)?;
        let duration = Duration::from_secs(u64::from(seconds));
        slot.clear_clock();
        slot.clock = Some(Timer::count_down(duration));
        slot.total = Some(duration);
        // The countdown starts on the next tick (which supplies the start instant).
        slot.pending_start = true;
        Ok(())
    }

    /// The legacy `StopTimer`: clear the selected timer's countdown (the timer itself, its
    /// name and its TIME UP configuration stay). A no-op with no timer, as before.
    pub(crate) fn stop_selected(&mut self) {
        if let Some(slot) = self.selected_slot_mut() {
            slot.clear_clock();
        }
    }

    pub(crate) fn pause_selected(&mut self) -> Result<(), TimerRefusal> {
        let slot = self.selected_slot_mut().ok_or(TimerRefusal::NoCountdown)?;
        if slot.clock.is_none() {
            return Err(TimerRefusal::NoCountdown);
        }
        slot.pending_pause = true;
        slot.paused = true;
        // Clear a latched pending-start so a pause-immediately-after-start can never be
        // snapshotted or recovered as RUNNING.
        slot.pending_start = false;
        Ok(())
    }

    pub(crate) fn resume_selected(&mut self) -> Result<(), TimerRefusal> {
        let slot = self.selected_slot_mut().ok_or(TimerRefusal::NoCountdown)?;
        if slot.clock.is_none() {
            return Err(TimerRefusal::NoCountdown);
        }
        slot.pending_start = true;
        slot.pending_pause = false;
        slot.paused = false;
        Ok(())
    }

    pub(crate) fn adjust_selected(&mut self, delta_secs: i64) -> Result<(), TimerRefusal> {
        let slot = self.selected_slot_mut().ok_or(TimerRefusal::NoCountdown)?;
        let clock = slot.clock.as_mut().ok_or(TimerRefusal::NoCountdown)?;
        let total = clock
            .adjust(delta_secs)
            .ok_or(TimerRefusal::NotAdjustable)?;
        slot.total = Some(total);
        Ok(())
    }

    /// Land every latched start/pause with the injected instant and refresh every timer's
    /// view. Called once per render frame by the controller's tick.
    pub(crate) fn tick(&mut self, now: Instant) {
        for slot in &mut self.slots {
            slot.last_view = match slot.clock.as_mut() {
                Some(clock) => {
                    if slot.pending_start {
                        clock.start(now);
                        slot.pending_start = false;
                    }
                    // A paused Timer has `running_since == None`, so the view reads the
                    // frozen `accumulated`: remaining/elapsed/warn/time_up all freeze.
                    if slot.pending_pause {
                        clock.pause(now);
                        slot.pending_pause = false;
                    }
                    Some(TimerView::from_timer(
                        clock,
                        now,
                        slot.total,
                        TIMER_WARN_SECS,
                    ))
                }
                None => None,
            };
        }
    }

    /// The selected timer's view for the stage/confidence monitor, with its own TIME UP
    /// message and behaviour applied. `None` when no timer is selected or it is idle.
    pub(crate) fn stage_view(&self) -> Option<TimerView> {
        let slot = self.selected_slot()?;
        let view = slot.last_view?;
        Some(view.with_time_up(slot.mode(), TimeUpLabel::new(&slot.time_up_message)))
    }

    /// The selected timer's operator snapshot (the legacy `OperatorStateView.timer`).
    pub(crate) fn selected_snapshot(&self) -> Option<TimerSnapshot> {
        self.selected_slot()?.snapshot()
    }

    /// Every timer, in creation order, for the operator console.
    pub(crate) fn entries(&self) -> Vec<TimerEntryView> {
        self.slots
            .iter()
            .map(|s| TimerEntryView {
                id: s.id,
                name: s.name.clone(),
                time_up_message: s.time_up_message.clone(),
                time_up_behaviour: s.behaviour,
                selected: self.selected == Some(s.id),
                state: s.snapshot(),
            })
            .collect()
    }

    /// The selected timer in the legacy snapshot shape `(total, elapsed, running)`.
    pub(crate) fn legacy_snapshot(&self, now: Instant) -> (Option<u32>, Option<u32>, bool) {
        match self.selected_slot() {
            Some(s) => match (&s.clock, s.total) {
                (Some(clock), Some(total)) => (
                    Some(total.as_secs() as u32),
                    Some(clock.elapsed(now).as_secs() as u32),
                    s.running(),
                ),
                _ => (None, None, false),
            },
            None => (None, None, false),
        }
    }

    /// The whole collection for the session row's `timers` column, `None` when there are no
    /// timers (so a session that never used one persists exactly the pre-W3 shape).
    pub(crate) fn to_json(&self, now: Instant) -> Option<String> {
        if self.slots.is_empty() {
            return None;
        }
        let record = BankRecord {
            v: BANK_RECORD_VERSION,
            next_id: self.next_id,
            selected: self.selected,
            timers: self
                .slots
                .iter()
                .map(|s| SlotRecord {
                    id: s.id,
                    name: s.name.clone(),
                    time_up_message: s.time_up_message.clone(),
                    time_up_behaviour: s.behaviour,
                    total_secs: s.total.map(|d| d.as_secs() as u32),
                    elapsed_secs: s
                        .clock
                        .as_ref()
                        .map(|c| c.elapsed(now).as_secs() as u32)
                        .unwrap_or(0),
                    running: s.running(),
                })
                .collect(),
        };
        serde_json::to_string(&record).ok()
    }

    /// Rebuild the collection from a persisted session (see the compatibility rule in the
    /// module docs). A recovered countdown that was running resumes on the next tick; one that
    /// was not running is recovered paused (only Pause yields a non-running countdown).
    pub(crate) fn restore(
        json: Option<&str>,
        legacy_total: Option<u32>,
        legacy_elapsed: Option<u32>,
        legacy_running: bool,
    ) -> Self {
        if let Some(bank) = json.and_then(Self::from_json) {
            return bank;
        }
        let mut bank = TimerBank::default();
        if let Some(total) = legacy_total {
            let mut slot = Slot::idle(1, "Timer 1".to_string());
            Self::restore_clock(
                &mut slot,
                total,
                legacy_elapsed.unwrap_or(0),
                legacy_running,
            );
            bank.slots.push(slot);
            bank.selected = Some(1);
            bank.next_id = 2;
        }
        bank
    }

    fn restore_clock(slot: &mut Slot, total: u32, elapsed: u32, running: bool) {
        let total = Duration::from_secs(u64::from(total));
        let elapsed = Duration::from_secs(u64::from(elapsed));
        slot.clock = Some(Timer::count_down(total).with_elapsed(elapsed));
        slot.total = Some(total);
        slot.pending_start = running;
        slot.paused = !running;
        slot.pending_pause = false;
        slot.last_view = None;
    }

    fn from_json(json: &str) -> Option<Self> {
        let record: BankRecord = serde_json::from_str(json).ok()?;
        if record.v != BANK_RECORD_VERSION {
            return None;
        }
        let mut bank = TimerBank::default();
        for r in record.timers {
            if bank.slots.len() >= MAX_TIMERS {
                break;
            }
            // Ids are identities: a damaged record with a zero or repeated id is dropped
            // rather than allowed to alias another timer.
            if r.id == 0 || r.id > MAX_TIMER_ID || bank.slots.iter().any(|s| s.id == r.id) {
                continue;
            }
            let name = repair(&r.name, MAX_TIMER_NAME_LEN);
            let name = if name.is_empty() {
                format!("Timer {}", r.id)
            } else {
                name
            };
            let mut slot = Slot::idle(r.id, name);
            let msg = repair(&r.time_up_message, MAX_TIME_UP_MESSAGE_LEN);
            if !msg.is_empty() {
                slot.time_up_message = msg;
            }
            slot.behaviour = r.time_up_behaviour;
            if let Some(total) = r.total_secs {
                Self::restore_clock(&mut slot, total, r.elapsed_secs, r.running);
            }
            bank.slots.push(slot);
        }
        let max_id = bank.slots.iter().map(|s| s.id).max().unwrap_or(0);
        // Every kept id is at most MAX_TIMER_ID, so `max_id + 1` cannot overflow; an
        // out-of-range persisted `next_id` is repaired down to the first free id.
        let next = record.next_id.max(max_id + 1).max(1);
        bank.next_id = if next > MAX_TIMER_ID {
            max_id + 1
        } else {
            next
        };
        bank.selected = match record.selected {
            Some(id) if bank.slots.iter().any(|s| s.id == id) => Some(id),
            _ => bank.slots.first().map(|s| s.id),
        };
        Some(bank)
    }
}
