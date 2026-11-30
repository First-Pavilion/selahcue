//! The bounded timer collection (W3; 17tnw2bawu7 / 17tnw2bawxj; FR-054/056/059/060/065,
//! NFR-022), driven through the controller's public command path like any client.

#![allow(clippy::unwrap_used)]

use selahcue_app::{ControllerReply, ControllerSnapshot, LiveController};
use selahcue_core::plan::{ItemKind, ServicePlan};
use selahcue_lan::protocol::{
    Command, DenyReason, TimeUpBehaviour, TimerEntryView, MAX_TIMERS, MAX_TIMER_NAME_LEN,
    MAX_TIME_UP_MESSAGE_LEN,
};
use selahcue_present::Theme;
use std::time::{Duration, Instant};

// The W3 acceptance criterion: at most 8 timers. Pinned here so changing the cap is a
// deliberate, reviewed edit of this test too, and so the bound test below cannot go vacuous.
const _: () = assert!(MAX_TIMERS == 8);

const ACK: ControllerReply = ControllerReply::Ack;
const DENY: ControllerReply = ControllerReply::Deny(DenyReason::BadRequest);

fn controller() -> LiveController {
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    plan.add_item(ItemKind::Section, "Sermon");
    LiveController::new(plan, 320, 180, Theme::dark())
}

fn timers(c: &LiveController) -> Vec<TimerEntryView> {
    c.operator_view().timers
}

fn ids(c: &LiveController) -> Vec<u32> {
    timers(c).into_iter().map(|t| t.id).collect()
}

fn selected(c: &LiveController) -> Option<u32> {
    timers(c).into_iter().find(|t| t.selected).map(|t| t.id)
}

fn entry(c: &LiveController, id: u32) -> TimerEntryView {
    timers(c).into_iter().find(|t| t.id == id).unwrap()
}

fn create(c: &mut LiveController, name: &str) -> u32 {
    let before = ids(c);
    assert_eq!(c.apply(&Command::CreateTimer { name: name.into() }), ACK);
    let after = ids(c);
    *after.iter().find(|id| !before.contains(id)).unwrap()
}

fn select(c: &mut LiveController, id: u32) {
    assert_eq!(c.apply(&Command::SelectTimer { timer_id: id }), ACK);
}

/// Put plan item 0 on Live so the audience output has content to compare.
fn go_live(c: &mut LiveController) {
    assert_eq!(c.apply(&Command::Next), ACK);
    assert_eq!(c.apply(&Command::GoLive), ACK);
}

#[test]
fn the_collection_is_bounded_at_max_timers() {
    let mut c = controller();
    for i in 0..MAX_TIMERS {
        assert_eq!(
            c.apply(&Command::CreateTimer {
                name: format!("T{i}")
            }),
            ACK,
            "timer {i} of {MAX_TIMERS} must be accepted"
        );
    }
    assert_eq!(timers(&c).len(), MAX_TIMERS);
    let before = c.operator_view();
    // The (MAX_TIMERS + 1)th is refused and changes nothing.
    assert_eq!(
        c.apply(&Command::CreateTimer {
            name: "one more".into()
        }),
        DENY
    );
    assert_eq!(timers(&c).len(), MAX_TIMERS, "the cap was exceeded");
    assert_eq!(c.operator_view().timers, before.timers);
    // The legacy StartTimer acts on the selected timer and never adds one at the cap.
    assert_eq!(c.apply(&Command::StartTimer { seconds: 60 }), ACK);
    assert_eq!(timers(&c).len(), MAX_TIMERS);
    // Positive control: the refusal is the cap, not a dead create path. Free one slot and
    // the same request is accepted again.
    let first = ids(&c)[0];
    assert_eq!(c.apply(&Command::RemoveTimer { timer_id: first }), ACK);
    assert_eq!(
        c.apply(&Command::CreateTimer {
            name: "one more".into()
        }),
        ACK
    );
    assert_eq!(timers(&c).len(), MAX_TIMERS);
}

#[test]
fn ids_are_stable_and_never_reused_and_create_does_not_change_the_selection() {
    let mut c = controller();
    let a = create(&mut c, "Worship");
    let b = create(&mut c, "Sermon");
    let d = create(&mut c, "");
    assert_eq!(
        selected(&c),
        Some(a),
        "the first timer is selected; later ones are not"
    );
    assert_eq!(
        entry(&c, d).name,
        format!("Timer {d}"),
        "a blank name is generated"
    );
    assert_eq!(c.apply(&Command::RemoveTimer { timer_id: b }), ACK);
    assert_eq!(ids(&c), vec![a, d], "removal never renumbers the others");
    let e = create(&mut c, "Announcements");
    assert!(
        ![a, b, d].contains(&e),
        "a removed id is never handed out again"
    );
    // Removing the selected timer selects the first remaining.
    select(&mut c, d);
    assert_eq!(c.apply(&Command::RemoveTimer { timer_id: d }), ACK);
    assert_eq!(selected(&c), Some(a));
}

#[test]
fn three_timers_run_concurrently_and_targeting_one_never_changes_another() {
    let mut c = controller();
    let t0 = Instant::now();
    let a = create(&mut c, "A");
    let b = create(&mut c, "B");
    let d = create(&mut c, "C");
    for (id, secs) in [(a, 600), (b, 300), (d, 120)] {
        select(&mut c, id);
        assert_eq!(c.apply(&Command::StartTimer { seconds: secs }), ACK);
    }
    c.tick(t0);
    c.tick(t0 + Duration::from_secs(10));
    for (id, secs) in [(a, 600), (b, 300), (d, 120)] {
        let s = entry(&c, id).state.unwrap();
        assert!(s.running, "timer {id} runs");
        assert_eq!(s.remaining_secs, Some(secs - 10), "timer {id}");
    }
    // Pause B only (select it, pause). A and C keep counting.
    select(&mut c, b);
    assert_eq!(c.apply(&Command::PauseTimer), ACK);
    assert_eq!(c.apply(&Command::AdjustTimer { delta_secs: 60 }), ACK);
    c.tick(t0 + Duration::from_secs(20));
    c.tick(t0 + Duration::from_secs(40));
    let sa = entry(&c, a).state.unwrap();
    let sb = entry(&c, b).state.unwrap();
    let sc = entry(&c, d).state.unwrap();
    assert_eq!(sa.remaining_secs, Some(560));
    assert!(sa.running && !sa.paused);
    assert_eq!(
        sb.remaining_secs,
        Some(340),
        "B's pause banks on the next tick (20 s in), and it was extended by 60"
    );
    assert!(sb.paused && !sb.running);
    assert_eq!(sc.remaining_secs, Some(80));
    // The legacy `timer` field is the selected timer (B).
    assert_eq!(c.operator_view().timer, Some(sb));
    // Stop B: its countdown clears, the timer and the others remain.
    assert_eq!(c.apply(&Command::StopTimer), ACK);
    assert!(entry(&c, b).state.is_none());
    assert!(
        c.operator_view().timer.is_none(),
        "legacy clients see no timer after Stop"
    );
    assert_eq!(ids(&c), vec![a, b, d]);
    c.tick(t0 + Duration::from_secs(41));
    assert_eq!(entry(&c, a).state.unwrap().remaining_secs, Some(559));
}

#[test]
fn unknown_ids_are_refused_without_changing_live_or_the_timers() {
    let mut c = controller();
    go_live(&mut c);
    let a = create(&mut c, "A");
    assert_eq!(c.apply(&Command::StartTimer { seconds: 60 }), ACK);
    let t0 = Instant::now();
    c.tick(t0);
    let live = c.presenter().live_output().bytes().to_vec();
    let before = timers(&c);
    let bogus = a + 1000;
    for cmd in [
        Command::RemoveTimer { timer_id: bogus },
        Command::SelectTimer { timer_id: bogus },
        Command::RenameTimer {
            timer_id: bogus,
            name: "X".into(),
        },
        Command::ConfigureTimer {
            timer_id: bogus,
            time_up_message: "X".into(),
            time_up_behaviour: TimeUpBehaviour::CountOver,
        },
    ] {
        assert_eq!(c.apply(&cmd), DENY, "{cmd:?}");
    }
    c.tick(t0);
    assert_eq!(timers(&c), before);
    assert_eq!(c.presenter().live_output().bytes(), live.as_slice());
}

#[test]
fn names_and_messages_are_validated_and_bounded() {
    let mut c = controller();
    let a = create(&mut c, "A");
    let long_name = "n".repeat(MAX_TIMER_NAME_LEN + 1);
    let max_name = "n".repeat(MAX_TIMER_NAME_LEN);
    let long_msg = "m".repeat(MAX_TIME_UP_MESSAGE_LEN + 1);
    let max_msg = "m".repeat(MAX_TIME_UP_MESSAGE_LEN);
    let before = timers(&c);
    for cmd in [
        Command::CreateTimer {
            name: long_name.clone(),
        },
        Command::CreateTimer {
            name: "bad\nname".into(),
        },
        Command::RenameTimer {
            timer_id: a,
            name: long_name,
        },
        Command::RenameTimer {
            timer_id: a,
            name: "   ".into(),
        },
        Command::ConfigureTimer {
            timer_id: a,
            time_up_message: long_msg,
            time_up_behaviour: TimeUpBehaviour::ShowMessage,
        },
        Command::ConfigureTimer {
            timer_id: a,
            time_up_message: "bad\u{7}".into(),
            time_up_behaviour: TimeUpBehaviour::ShowMessage,
        },
    ] {
        assert_eq!(c.apply(&cmd), DENY, "{cmd:?}");
    }
    assert_eq!(timers(&c), before, "a refused edit changed a timer");
    // At the limit is accepted, trimmed.
    assert_eq!(
        c.apply(&Command::RenameTimer {
            timer_id: a,
            name: format!("  {max_name}  "),
        }),
        ACK
    );
    assert_eq!(entry(&c, a).name, max_name);
    assert_eq!(
        c.apply(&Command::ConfigureTimer {
            timer_id: a,
            time_up_message: max_msg.clone(),
            time_up_behaviour: TimeUpBehaviour::HoldAtZero,
        }),
        ACK
    );
    let e = entry(&c, a);
    assert_eq!(e.time_up_message, max_msg);
    assert_eq!(e.time_up_behaviour, TimeUpBehaviour::HoldAtZero);
    // A blank message is the default words, never nothing.
    assert_eq!(
        c.apply(&Command::ConfigureTimer {
            timer_id: a,
            time_up_message: " ".into(),
            time_up_behaviour: TimeUpBehaviour::ShowMessage,
        }),
        ACK
    );
    assert_eq!(entry(&c, a).time_up_message, "TIME UP");
}

#[test]
fn the_legacy_commands_still_work_with_no_timer_created() {
    let mut c = controller();
    let t0 = Instant::now();
    // As before W3: these are refused when there is no countdown.
    assert_eq!(c.apply(&Command::PauseTimer), DENY);
    assert_eq!(c.apply(&Command::ResumeTimer), DENY);
    assert_eq!(c.apply(&Command::AdjustTimer { delta_secs: 60 }), DENY);
    assert_eq!(c.apply(&Command::StopTimer), ACK);
    assert!(
        timers(&c).is_empty(),
        "the refused commands created nothing"
    );
    // StartTimer with no timer creates one, selected, exactly like the single timer did.
    assert_eq!(c.apply(&Command::StartTimer { seconds: 90 }), ACK);
    c.tick(t0);
    let all = timers(&c);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "Timer 1");
    assert!(all[0].selected);
    let snap = c.operator_view().timer.unwrap();
    assert_eq!(snap.remaining_secs, Some(90));
    assert!(snap.running);
    // A restart keeps the identity.
    assert_eq!(c.apply(&Command::StartTimer { seconds: 30 }), ACK);
    c.tick(t0 + Duration::from_secs(1));
    assert_eq!(ids(&c), vec![all[0].id]);
    assert_eq!(c.operator_view().timer.unwrap().remaining_secs, Some(30));
}

/// NFR-022 / FR-065: three timers, started at different instants, ticked at irregular frame
/// intervals (including long stalls) for an hour of injected time, read the true elapsed to
/// within 50 ms at the end: one tick 50 ms before each timer's hour mark reads 3599 s, one
/// 50 ms after reads 3600 s. Any drift above 50 ms in either direction fails.
#[test]
fn concurrent_timers_stay_within_100ms_over_an_hour_of_irregular_ticks() {
    let mut c = LiveController::new(ServicePlan::new("Drift"), 32, 18, Theme::dark());
    let t0 = Instant::now();
    let offsets = [0u64, 333, 1_717]; // ms: each timer starts on a different tick
    let mut idsv = vec![];
    for (i, off) in offsets.iter().enumerate() {
        let id = create(&mut c, &format!("T{i}"));
        select(&mut c, id);
        assert_eq!(c.apply(&Command::StartTimer { seconds: 7_200 }), ACK);
        c.tick(t0 + Duration::from_millis(*off));
        idsv.push(id);
    }
    // Irregular frame pacing: 16, 17, 33 ms and an occasional 2.5 s stall.
    let pattern = [16u64, 17, 33, 16, 2_500];
    let mut t = 1_717u64;
    let mut k = 0;
    while t < 3_600_000 - 200 {
        t += pattern[k % pattern.len()];
        k += 1;
        c.tick(t0 + Duration::from_millis(t));
    }
    for (id, off) in idsv.iter().zip(offsets) {
        let hour = 3_600_000 + off;
        c.tick(t0 + Duration::from_millis(hour - 50));
        assert_eq!(
            entry(&c, *id).state.unwrap().elapsed_secs,
            3_599,
            "timer {id} ran fast by more than 50 ms over an hour"
        );
        c.tick(t0 + Duration::from_millis(hour + 50));
        assert_eq!(
            entry(&c, *id).state.unwrap().elapsed_secs,
            3_600,
            "timer {id} ran slow by more than 50 ms over an hour"
        );
        // Rewind the check instant for the next timer (the controller only reads `now`).
        c.tick(t0 + Duration::from_millis(3_600_000 - 100));
    }
}

#[test]
fn the_stage_shows_the_selected_timer_with_its_own_time_up_and_never_the_audience() {
    let mut c = controller();
    go_live(&mut c);
    let t0 = Instant::now();
    c.tick(t0);
    let audience = c.presenter().live_output().bytes().to_vec();

    let a = create(&mut c, "A");
    let b = create(&mut c, "B");
    assert_eq!(c.apply(&Command::StartTimer { seconds: 1 }), ACK); // A (selected)
    select(&mut c, b);
    assert_eq!(c.apply(&Command::StartTimer { seconds: 600 }), ACK);
    select(&mut c, a);
    c.tick(t0);
    let past = t0 + Duration::from_secs(5); // A is at TIME UP, B is not
    c.tick(past);
    let default_time_up = c.stage_output().bytes().to_vec();

    // A's own message replaces the default words on stage.
    assert_eq!(
        c.apply(&Command::ConfigureTimer {
            timer_id: a,
            time_up_message: "Please wrap up".into(),
            time_up_behaviour: TimeUpBehaviour::ShowMessage,
        }),
        ACK
    );
    c.tick(past);
    let custom = c.stage_output().bytes().to_vec();
    assert_ne!(
        custom, default_time_up,
        "the timer's own TIME UP message is not on stage"
    );

    // Hold-at-zero: no TIME UP screen, and it holds still second to second.
    assert_eq!(
        c.apply(&Command::ConfigureTimer {
            timer_id: a,
            time_up_message: "Please wrap up".into(),
            time_up_behaviour: TimeUpBehaviour::HoldAtZero,
        }),
        ACK
    );
    c.tick(past);
    let hold = c.stage_output().bytes().to_vec();
    c.tick(past + Duration::from_secs(1));
    assert_eq!(
        c.stage_output().bytes(),
        hold.as_slice(),
        "hold-at-zero moved"
    );
    assert_ne!(hold, custom);
    // The operator still sees the truth: the timer is up.
    assert!(entry(&c, a).state.unwrap().time_up);

    // Count-over: keeps counting on stage.
    assert_eq!(
        c.apply(&Command::ConfigureTimer {
            timer_id: a,
            time_up_message: "".into(),
            time_up_behaviour: TimeUpBehaviour::CountOver,
        }),
        ACK
    );
    c.tick(past + Duration::from_secs(2));
    let over = c.stage_output().bytes().to_vec();
    c.tick(past + Duration::from_secs(3));
    assert_ne!(
        c.stage_output().bytes(),
        over.as_slice(),
        "count-over froze"
    );
    assert_ne!(over, hold);

    // Selecting B puts B (not up) on stage.
    select(&mut c, b);
    c.tick(past + Duration::from_secs(3));
    assert_ne!(c.stage_output().bytes(), over.as_slice());

    // None of it ever touched the audience output.
    assert_eq!(
        c.presenter().live_output().bytes(),
        audience.as_slice(),
        "a timer reached the audience output"
    );
}

#[test]
fn the_whole_collection_survives_crash_recovery() {
    let t0 = Instant::now();
    let mut a = controller();
    let x = create(&mut a, "Worship");
    let y = create(&mut a, "Sermon");
    let z = create(&mut a, "Spare");
    assert_eq!(a.apply(&Command::StartTimer { seconds: 300 }), ACK); // x running
    select(&mut a, y);
    assert_eq!(a.apply(&Command::StartTimer { seconds: 1_800 }), ACK);
    assert_eq!(
        a.apply(&Command::ConfigureTimer {
            timer_id: y,
            time_up_message: "Land the plane".into(),
            time_up_behaviour: TimeUpBehaviour::CountOver,
        }),
        ACK
    );
    a.tick(t0);
    assert_eq!(a.apply(&Command::PauseTimer), ACK); // y paused, banked by the next tick
    a.tick(t0);
    a.tick(t0 + Duration::from_secs(40));
    assert_eq!(a.apply(&Command::RemoveTimer { timer_id: z }), ACK);
    let snap = a.snapshot(t0 + Duration::from_secs(40));
    assert!(snap.timers.is_some(), "the collection is persisted");
    // The legacy columns still carry the selected timer (y, paused at 0 s elapsed).
    assert_eq!(snap.timer_total_secs, Some(1_800));
    assert!(!snap.timer_running);

    let mut b = controller();
    b.restore(&snap);
    let t1 = Instant::now();
    b.tick(t1);
    b.tick(t1 + Duration::from_secs(5));
    let got = timers(&b);
    assert_eq!(got.iter().map(|t| t.id).collect::<Vec<_>>(), vec![x, y]);
    assert_eq!(got[0].name, "Worship");
    assert_eq!(got[1].name, "Sermon");
    assert_eq!(got[1].time_up_message, "Land the plane");
    assert_eq!(got[1].time_up_behaviour, TimeUpBehaviour::CountOver);
    assert!(got[1].selected);
    let sx = got[0].state.unwrap();
    assert!(sx.running, "a running timer resumes");
    assert_eq!(sx.elapsed_secs, 45, "40 s banked + 5 s since recovery");
    let sy = got[1].state.unwrap();
    assert!(sy.paused && !sy.running, "a paused timer recovers paused");
    assert_eq!(sy.elapsed_secs, 0);
    // The id counter survives: the removed id (z) is not reused after recovery.
    let w = create(&mut b, "New");
    assert!(w > z, "id {w} reuses a pre-crash id");
}

#[test]
fn a_legacy_snapshot_restores_as_one_selected_timer() {
    let snap = ControllerSnapshot {
        timer_total_secs: Some(300),
        timer_elapsed_secs: Some(37),
        timer_running: true,
        timers: None,
        ..Default::default()
    };
    let mut c = controller();
    c.restore(&snap);
    let t0 = Instant::now();
    c.tick(t0);
    let all = timers(&c);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].id, all[0].name.as_str()), (1, "Timer 1"));
    assert!(all[0].selected);
    assert_eq!(all[0].time_up_message, "TIME UP");
    let s = c.operator_view().timer.unwrap();
    assert_eq!(s.elapsed_secs, 37);
    assert!(s.running);
    // A snapshot with no timer at all restores none.
    let mut c = controller();
    c.restore(&ControllerSnapshot::default());
    assert!(timers(&c).is_empty());
}

#[test]
fn restore_bounds_and_repairs_a_damaged_collection() {
    let long = "n".repeat(MAX_TIMER_NAME_LEN * 3);
    let records: Vec<String> = (1..=(MAX_TIMERS as u32 + 5))
        .map(|id| {
            format!(
                r#"{{"id":{id},"name":"{long}","time_up_message":"{long}","elapsed_secs":0,"running":false}}"#
            )
        })
        .collect();
    let json = format!(
        r#"{{"v":1,"next_id":99,"selected":13,"timers":[{}]}}"#,
        records.join(",")
    );
    let mut c = controller();
    c.restore(&ControllerSnapshot {
        timers: Some(json),
        ..Default::default()
    });
    let all = timers(&c);
    assert_eq!(all.len(), MAX_TIMERS, "restore must cap the collection");
    for e in &all {
        assert!(e.name.chars().count() <= MAX_TIMER_NAME_LEN);
        assert!(e.time_up_message.chars().count() <= MAX_TIME_UP_MESSAGE_LEN);
    }
    // The persisted selection (id 13) was dropped by the cap: the first timer is selected.
    assert_eq!(selected(&c), Some(1));

    // Duplicate and zero ids never alias a timer; the id counter skips every id in use.
    let json = r#"{"v":1,"next_id":1,"selected":2,"timers":[
        {"id":2,"name":"A","time_up_message":"X"},
        {"id":2,"name":"B","time_up_message":"Y"},
        {"id":0,"name":"C","time_up_message":"Z"}]}"#;
    let mut c = controller();
    c.restore(&ControllerSnapshot {
        timers: Some(json.into()),
        ..Default::default()
    });
    assert_eq!(
        timers(&c).into_iter().map(|e| e.name).collect::<Vec<_>>(),
        ["A"]
    );
    assert_eq!(create(&mut c, "next"), 3);

    // An unreadable value, or another record version, falls back to the legacy columns.
    for bad in [
        "not json",
        r#"{"v":2,"next_id":1,"selected":null,"timers":[]}"#,
    ] {
        let mut c = controller();
        c.restore(&ControllerSnapshot {
            timers: Some(bad.into()),
            timer_total_secs: Some(300),
            timer_elapsed_secs: Some(10),
            timer_running: true,
            ..Default::default()
        });
        let all = timers(&c);
        assert_eq!(all.len(), 1, "{bad}");
        assert_eq!(all[0].name, "Timer 1");
    }
}

/// Removing the selected timer hands the stage and the legacy commands (a phone's Start/Stop)
/// to an IDLE timer when one exists, so the next legacy Stop cannot silently clear another
/// running countdown; only when every remaining timer is set does the first one take over.
#[test]
fn removing_the_selected_timer_prefers_an_idle_successor() {
    let mut c = controller();
    let worship = create(&mut c, "Worship");
    let sermon = create(&mut c, "Sermon");
    let spare = create(&mut c, "Spare");
    // Sermon is counting down; Worship is selected and counting down too.
    select(&mut c, sermon);
    assert_eq!(c.apply(&Command::StartTimer { seconds: 1800 }), ACK);
    select(&mut c, worship);
    assert_eq!(c.apply(&Command::StartTimer { seconds: 300 }), ACK);
    c.tick(Instant::now());
    assert!(entry(&c, sermon).state.is_some(), "premise: Sermon is set");
    assert!(entry(&c, spare).state.is_none(), "premise: Spare is idle");

    assert_eq!(c.apply(&Command::RemoveTimer { timer_id: worship }), ACK);
    assert_eq!(
        selected(&c),
        Some(spare),
        "the idle timer takes over, not the first (running) one"
    );
    // A legacy Stop now acts on the idle successor: the Sermon countdown is untouched.
    assert_eq!(c.apply(&Command::StopTimer), ACK);
    assert!(
        entry(&c, sermon).state.is_some(),
        "Sermon must keep counting"
    );

    // With no idle timer left, the first remaining one takes over.
    select(&mut c, spare);
    assert_eq!(c.apply(&Command::StartTimer { seconds: 60 }), ACK);
    let late = create(&mut c, "Late");
    select(&mut c, late);
    assert_eq!(c.apply(&Command::StartTimer { seconds: 60 }), ACK);
    c.tick(Instant::now());
    assert_eq!(c.apply(&Command::RemoveTimer { timer_id: late }), ACK);
    assert_eq!(
        selected(&c),
        Some(sermon),
        "every timer is set: the first takes over"
    );
}

/// A damaged restore with ids or an id counter at the top of the range never makes a later
/// create hand out an id that is already in use: the out-of-range id is dropped, the counter is
/// repaired, and an exhausted counter refuses the create instead of duplicating.
#[test]
fn a_damaged_id_counter_never_duplicates_an_id() {
    let max = u32::MAX;
    for json in [
        format!(
            r#"{{"v":1,"next_id":{max},"selected":1,"timers":[{{"id":1,"name":"A","time_up_message":"X"}},{{"id":{max},"name":"B","time_up_message":"Y"}}]}}"#
        ),
        format!(
            r#"{{"v":1,"next_id":{max},"selected":5,"timers":[{{"id":5,"name":"A","time_up_message":"X"}}]}}"#
        ),
    ] {
        let mut c = controller();
        c.restore(&ControllerSnapshot {
            timers: Some(json.clone()),
            ..Default::default()
        });
        assert!(
            !timers(&c).is_empty(),
            "premise: the readable timer restored: {json}"
        );
        while timers(&c).len() < MAX_TIMERS {
            create(&mut c, "");
        }
        let mut all = ids(&c);
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), MAX_TIMERS, "an id was handed out twice: {json}");
    }

    // The counter exhausted at the top of the valid range: create is refused, nothing changes.
    let top = 1u32 << 30;
    let json = format!(
        r#"{{"v":1,"next_id":{top},"selected":{top},"timers":[{{"id":{top},"name":"A","time_up_message":"X"}}]}}"#
    );
    let mut c = controller();
    c.restore(&ControllerSnapshot {
        timers: Some(json),
        ..Default::default()
    });
    assert_eq!(ids(&c), vec![top], "premise: the top valid id restores");
    assert_eq!(c.apply(&Command::CreateTimer { name: "B".into() }), DENY);
    assert_eq!(ids(&c), vec![top]);
}
