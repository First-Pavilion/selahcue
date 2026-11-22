//! End-to-end: a remote operator (as the Tauri operator shell will) drives the HOST's
//! authoritative controller over the pinned-TLS link and renders from the host's
//! operator view. This is the operator↔output-window loop, verified headlessly (the
//! host controller here stands in for the one the output window renders).

#![cfg(feature = "server")]
#![allow(clippy::unwrap_used)]

use selahcue_app::{handler_for, LiveController, RemoteOperator};
use selahcue_core::plan::{ItemKind, ServicePlan};
use selahcue_lan::protocol::{Command, ServerMessage};
use selahcue_lan::session::{DeviceId, SessionRegistry, SessionToken};
use selahcue_lan::{CertPin, ControlServer, Role, SelfSigned};
use selahcue_present::{AuthoredSlide, Element, Rgba, ShapeKind, SlideId, Theme};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;

async fn setup() -> (SocketAddr, CertPin, Arc<Mutex<LiveController>>) {
    // `selahcue_scripture::warm()` pays its one-time, process-wide cold-start cost (gzip-
    // decode the bundled KJV corpus + build the fuzzy quote-match inverted index over ~31k
    // verses) HERE, before any test below opens a `ControlClient`, whose `COMMAND_TIMEOUT`
    // is a fixed 2s. Without this, whichever `ingest_transcript` call happens to be first
    // in this binary's process to touch the scripture crate eats that cold-start cost
    // (~1.7s in a local debug-profile measurement) INSIDE its own timed round trip — on a
    // slow/shared CI runner that can exceed the 2s budget and time out (observed once on
    // `rust (windows-latest)`, GitHub Actions run 36785087393).
    selahcue_scripture::warm();
    let identity = SelfSigned::generate(vec!["localhost".into()]).unwrap();
    let pin = identity.pin;

    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    plan.add_item(ItemKind::Scripture, "Romans 8:28");
    plan.add_item(ItemKind::Section, "Sermon");
    let controller = Arc::new(Mutex::new(LiveController::new(
        plan,
        320,
        180,
        Theme::dark(),
    )));

    let registry = Arc::new(AsyncMutex::new(SessionRegistry::new()));
    {
        let now = Instant::now();
        let mut reg = registry.lock().await;
        reg.offer_pairing("p", Role::Producer, now, Duration::from_secs(300));
        reg.redeem(
            "p",
            DeviceId("producer".into()),
            SessionToken::new("tok-prod"),
            now,
        )
        .unwrap();
        reg.offer_pairing("a", Role::Assistant, now, Duration::from_secs(300));
        reg.redeem(
            "a",
            DeviceId("assistant".into()),
            SessionToken::new("tok-asst"),
            now,
        )
        .unwrap();
    }

    let server =
        Arc::new(ControlServer::new(&identity, registry, handler_for(controller.clone())).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let running = server.clone();
    tokio::spawn(async move {
        let _ = running.run(listener).await;
    });
    (addr, pin, controller)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_operator_drives_the_host_and_sees_authoritative_state() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    // Initial view mirrors the host plan.
    let v = op.view().await.unwrap();
    assert_eq!(v.plan_name, "Sunday");
    assert_eq!(v.items.len(), 3);
    assert_eq!(v.live_index, None);

    // Next stages Preview on the HOST — Live untouched (FR-012).
    let v = op.next().await.unwrap();
    assert_eq!(v.staged_index, Some(0));
    assert!(v.items[0].is_staged);
    assert_eq!(v.live_index, None);
    assert_eq!(
        controller.lock().unwrap().live_index(),
        None,
        "host Live unchanged by Next"
    );

    // Go Live commits on the host — the host controller reflects it.
    let v = op.go_live().await.unwrap();
    assert_eq!(v.live_index, Some(0));
    assert!(v.items[0].is_live);
    assert_eq!(
        controller.lock().unwrap().live_index(),
        Some(0),
        "host controller is now live"
    );

    // Select the 3rd item (Sermon) by id stages it in Preview.
    let id = v.items[2].id;
    let v = op.select(id).await.unwrap();
    assert_eq!(v.staged_index, Some(2));

    // Blackout is reflected on the host.
    let v = op.blackout(true).await.unwrap();
    assert!(v.blackout);
    assert!(controller.lock().unwrap().is_blackout());

    // Clear returns Live to idle on the host.
    let v = op.clear().await.unwrap();
    assert_eq!(v.live_index, None);
    assert_eq!(controller.lock().unwrap().live_index(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_present_authored_slide_drives_the_host_live_output() {
    // The deck editor's "Present" over the loopback link: an authored Design 2.0 slide is
    // composed on the HOST with the same compositor as plan content and shown on the physical
    // audience output — the fix for "clicking Present does nothing on the output".
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    // Put a plan item live first, so we prove the deck present REPLACES it on the host.
    op.next().await.unwrap();
    op.go_live().await.unwrap();
    assert_eq!(controller.lock().unwrap().live_index(), Some(0));

    // Present an authored slide (a full-frame red shape) over the wire.
    let red = Rgba::rgb(210, 30, 40);
    let mut slide = AuthoredSlide::new(SlideId(1));
    slide.elements = vec![Element::Shape {
        x_permille: 0,
        y_permille: 0,
        w_permille: 1000,
        h_permille: 1000,
        fill: red,
        border: Rgba::new(0, 0, 0, 0),
        border_permille: 0,
        opacity: 255,
        z: 0,
        variant: ShapeKind::Rect,
        corner_permille: 0,
        visible: true,
    }];
    let slide_json = serde_json::to_string(&slide).unwrap();
    let theme_json = serde_json::to_string(&Theme::dark()).unwrap();
    op.present_authored_slide(slide_json, theme_json, None)
        .await
        .unwrap();

    // The HOST's audience output now shows the deck slide, and no plan item is live (the
    // authored slide took over the single live surface).
    let c = controller.lock().unwrap();
    assert_eq!(
        c.presenter().live_output().pixel(160, 90).unwrap(),
        red,
        "the host audience output shows the presented deck slide"
    );
    assert_eq!(
        c.live_index(),
        None,
        "presenting a deck slide is not a plan item going live"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_operator_fetches_the_hosts_console_thumbnails() {
    // 86ajtwq28: the owner's real setup — the operator drives the output app over the loopback
    // link (multi-monitor, one machine, no network). Its console monitors fetch the host's
    // Preview + Live output as thumbnails (the TRUE composited pixels) over that same link.
    // A READ — the host's on-air state is unchanged. This exercises the exact path that showed
    // only the reference text before this fix.
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();
    op.next().await.unwrap();
    op.go_live().await.unwrap(); // real content on the host's Preview + Live

    let (preview, live) = op.console_thumbnails(160, 90).await.unwrap();
    let pv = preview.expect("a preview thumbnail from the host");
    let lv = live.expect("a live thumbnail from the host");
    assert!(
        pv.w <= 160 && pv.h <= 90 && !pv.rgba.is_empty(),
        "preview within the bound + non-empty: {}x{}",
        pv.w,
        pv.h
    );
    assert!(
        lv.w <= 160 && lv.h <= 90 && !lv.rgba.is_empty(),
        "live within the bound + non-empty: {}x{}",
        lv.w,
        lv.h
    );

    // Read-only: fetching the thumbnails did not change the host's on-air (Live) state.
    assert_eq!(
        controller.lock().unwrap().live_index(),
        Some(0),
        "the thumbnail fetch must not change what is on air"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_follow_scripture_advances_live_only_when_already_live() {
    // 86ajtwq2b over the loopback link (the owner's setup): a Producer stages a scripture,
    // goes live, then scrolling to the next verse (follow) advances BOTH Preview and Live;
    // but following with nothing live only previews (preview⟂live isolation).
    let (addr, pin, _controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    // Nothing live yet → follow previews only.
    let v = op.follow_scripture("John 3:16", None).await.unwrap();
    assert_eq!(
        v.staged_scripture.as_deref(),
        Some("John 3:16"),
        "preview staged"
    );
    assert_eq!(v.live_scripture, None, "nothing promoted to Live");

    // Put it live, then follow to the next verse → Live follows.
    op.go_live().await.unwrap();
    let v = op.follow_scripture("John 3:17", None).await.unwrap();
    assert_eq!(
        v.staged_scripture.as_deref(),
        Some("John 3:17"),
        "preview follows"
    );
    assert_eq!(
        v.live_scripture.as_deref(),
        Some("John 3:17"),
        "Live follows the scrolled verse (already live)"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_assistant_cannot_follow_scripture_to_live() {
    // RBAC over the wire: an Assistant (SearchScripture, no GoLive) is DENIED FollowScripture,
    // so it cannot escalate to Live via the follow path. A denied command is not an error —
    // the returned view simply shows the unchanged (idle) state.
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "assistant", "tok-asst")
        .await
        .unwrap();
    let v = op.follow_scripture("John 3:16", None).await.unwrap();
    assert_eq!(
        v.staged_scripture, None,
        "an assistant's follow is denied — nothing staged"
    );
    assert_eq!(v.live_scripture, None, "and certainly nothing on Live");
    assert_eq!(
        controller.lock().unwrap().live_index(),
        None,
        "host Live untouched"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_start_timer_is_reflected_after_a_host_tick() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    // StartTimer is accepted; the overlay/snapshot appears once the host ticks (the
    // output window ticks every frame — here we drive one tick explicitly).
    op.start_timer(120).await.unwrap();
    controller.lock().unwrap().tick(Instant::now());

    let t = op
        .view()
        .await
        .unwrap()
        .timer
        .expect("timer visible after a host tick");
    assert_eq!(t.remaining_secs, Some(120));
    assert!(t.running && !t.time_up);

    // Stop clears it immediately (no tick needed).
    assert!(op.stop_timer().await.unwrap().timer.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_pause_and_resume_are_reflected_after_a_host_tick() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    op.start_timer(120).await.unwrap();
    controller.lock().unwrap().tick(Instant::now());
    assert!(op.view().await.unwrap().timer.unwrap().running);

    // Pause banks on the next host tick: the snapshot reports paused + not running.
    op.pause_timer().await.unwrap();
    controller.lock().unwrap().tick(Instant::now());
    let t = op.view().await.unwrap().timer.expect("timer still present");
    assert!(t.paused && !t.running);

    // Resume returns it to running on the next host tick.
    op.resume_timer().await.unwrap();
    controller.lock().unwrap().tick(Instant::now());
    let t = op.view().await.unwrap().timer.expect("timer still present");
    assert!(t.running && !t.paused);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_denied_command_is_not_an_error_and_the_view_reflects_unchanged_state() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "assistant", "tok-asst")
        .await
        .unwrap();

    // An Assistant may navigate (stage Preview).
    let v = op.next().await.unwrap();
    assert_eq!(v.staged_index, Some(0));

    // ...but GoLive is denied by RBAC. The remote operator does NOT surface an error —
    // it returns the fresh view, which shows Live still empty.
    let v = op.go_live().await.unwrap();
    assert_eq!(v.live_index, None, "denied GoLive left Live empty");
    assert_eq!(controller.lock().unwrap().live_index(), None);
}

/// The full demo-script chain as ONE wire flow: redeem a pairing code over the wire
/// (as a QR-scanning phone would), then — on the same paired connection — advance and
/// go live, asserting the HOST controller's state actually changed. (The pairing E2E
/// in selahcue-lan runs against a stub handler; this closes the pair→advance gap.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wire_paired_device_advances_the_live_output() {
    use selahcue_lan::session::{DeviceId, SessionToken};

    let identity = SelfSigned::generate(vec!["localhost".into()]).unwrap();
    let pin = identity.pin;
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    plan.add_item(ItemKind::Scripture, "Romans 8:28");
    let controller = Arc::new(Mutex::new(LiveController::new(
        plan,
        320,
        180,
        Theme::dark(),
    )));

    let registry = Arc::new(AsyncMutex::new(SessionRegistry::new()));
    {
        let now = Instant::now();
        let mut reg = registry.lock().await;
        reg.offer_pairing(
            "QRCODE23",
            selahcue_lan::Role::Producer,
            now,
            Duration::from_secs(300),
        );
        // A pre-paired Operator drives the approval on a second connection.
        reg.offer_pairing(
            "op-code",
            selahcue_lan::Role::Operator,
            now,
            Duration::from_secs(300),
        );
        reg.redeem(
            "op-code",
            DeviceId("operator".into()),
            SessionToken::new("tok-op"),
            now,
        )
        .unwrap();
    }
    let server = Arc::new(
        ControlServer::new(&identity, registry, handler_for(controller.clone()))
            .unwrap()
            .with_pairing_requests(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let running = server.clone();
    tokio::spawn(async move {
        let _ = running.run(listener).await;
    });

    // A phone parks awaiting approval; the operator approves it Producer over a second connection.
    let device = tokio::spawn(async move {
        selahcue_lan::ControlClient::pair(addr, "localhost", pin, "QRCODE23", "Demo Phone", "iOS")
            .await
    });
    let mut op = selahcue_lan::ControlClient::connect(addr, "localhost", pin, "operator", "tok-op")
        .await
        .unwrap();
    let device_id = loop {
        if let ServerMessage::RemoteDevices { pending, .. } =
            op.command(Command::ListRemoteDevices).await.unwrap()
        {
            if let Some(p) = pending.first() {
                break p.device_id.clone();
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    op.command(Command::ApprovePairing {
        device_id,
        role: selahcue_lan::Role::Producer,
    })
    .await
    .unwrap();

    // The approved connection then drives the REAL controller.
    let (mut client, _creds) = device.await.unwrap().unwrap();
    assert!(matches!(
        client.command(Command::Next).await.unwrap(),
        ServerMessage::Ack { .. }
    ));
    assert_eq!(
        controller.lock().unwrap().live_index(),
        None,
        "Next staged Preview only"
    );
    assert!(matches!(
        client.command(Command::GoLive).await.unwrap(),
        ServerMessage::Ack { .. }
    ));
    assert_eq!(
        controller.lock().unwrap().live_index(),
        Some(0),
        "a wire-paired device changed the host's live output"
    );
    client.close().await.ok();
}

/// Plan editing over the wire is Operator-only: the host shell's Operator session
/// edits (and the host plan changes); a Producer's edit is RBAC-denied.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plan_editing_is_operator_only_over_the_wire() {
    let identity = SelfSigned::generate(vec!["localhost".into()]).unwrap();
    let pin = identity.pin;
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    let controller = Arc::new(Mutex::new(LiveController::new(
        plan,
        320,
        180,
        Theme::dark(),
    )));

    let registry = Arc::new(AsyncMutex::new(SessionRegistry::new()));
    {
        let now = Instant::now();
        let mut reg = registry.lock().await;
        reg.offer_pairing("o", Role::Operator, now, Duration::from_secs(300));
        reg.redeem("o", DeviceId("op".into()), SessionToken::new("tok-op"), now)
            .unwrap();
        reg.offer_pairing("p", Role::Producer, now, Duration::from_secs(300));
        reg.redeem(
            "p",
            DeviceId("prod".into()),
            SessionToken::new("tok-prod"),
            now,
        )
        .unwrap();
    }
    let server =
        Arc::new(ControlServer::new(&identity, registry, handler_for(controller.clone())).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let running = server.clone();
    tokio::spawn(async move {
        let _ = running.run(listener).await;
    });

    // The Operator adds + renames + moves over the wire; the host plan reflects it.
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "op", "tok-op")
        .await
        .unwrap();
    let view = op.add_item("song", "Closing Song", None).await.unwrap();
    assert_eq!(view.items.len(), 2);
    let new_id = view.items[1].id;
    let view = op.rename_item(new_id, "Benediction").await.unwrap();
    assert_eq!(view.items[1].title, "Benediction");
    let view = op.move_item(new_id, 0).await.unwrap();
    assert_eq!(view.items[0].title, "Benediction");
    assert_eq!(
        controller.lock().unwrap().plan().len(),
        2,
        "host plan edited"
    );
    assert!(
        controller.lock().unwrap().take_plan_dirty(),
        "persist signal raised"
    );

    // A Producer's edit is DENIED and changes nothing (view shows unchanged plan).
    let mut prod = RemoteOperator::connect(addr, "localhost", pin, "prod", "tok-prod")
        .await
        .unwrap();
    let view = prod.add_item("song", "Sneaky", None).await.unwrap();
    assert_eq!(view.items.len(), 2, "Producer edit denied — plan unchanged");
}

/// Story 86ajpew05 acceptance, over the wire: a remote client searches
/// scripture, stages the hit, goes live — and the HOST's audience output shows
/// the verse text from the bundled translation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wire_scripture_search_stage_golive_shows_verse_text() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    // Keyword search (not a reference) finds the verse in the bundled WEB text.
    let hits = op
        .scripture_search("work together for good", None)
        .await
        .unwrap();
    assert!(
        hits.iter().any(|h| h.reference == "Romans 8:28"),
        "keyword search over the wire: {hits:?}"
    );
    // The hit carries its verse text (the operator sees WHY it matched).
    assert!(
        hits[0].text.contains("work together for good"),
        "hit snippet present: {}",
        hits[0].text
    );

    // Stage the hit: Preview holds the scripture (not a plan index) and the
    // operator view says so.
    let view = op.stage_scripture(&hits[0].reference, None).await.unwrap();
    assert_eq!(view.staged_index, None);
    assert_eq!(view.staged_scripture.as_deref(), Some("Romans 8:28"));

    // Go Live: the host's audience output now carries the VERSE TEXT.
    let view = op.go_live().await.unwrap();
    assert_eq!(view.live_scripture.as_deref(), Some("Romans 8:28"));
    let c = controller.lock().unwrap();
    let live = c.presenter().live_slide().expect("live slide");
    assert!(
        live.title.contains("Romans 8:28 (KJV)"),
        "default translation is KJV"
    );
    let body = live.body.join(" ");
    assert!(
        body.contains("all things work together for good"),
        "audience output shows the KJV verse text, got: {body}"
    );
}

/// Output configuration is Operator-only over the wire: the Operator identifies
/// and assigns; a Producer's attempts are RBAC-denied; the injected output
/// status travels the wire into the remote operator view.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn output_configuration_is_operator_only_and_status_travels_the_wire() {
    use selahcue_lan::protocol::{DisplayView, OutputStatusView};

    let identity = SelfSigned::generate(vec!["localhost".into()]).unwrap();
    let pin = identity.pin;
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    let controller = Arc::new(Mutex::new(LiveController::new(
        plan,
        320,
        180,
        Theme::dark(),
    )));
    controller.lock().unwrap().set_output_status(
        vec![OutputStatusView {
            role: "main".into(),
            display: Some("Projector".into()),
            width: 1920,
            height: 1080,
            assigned: true,
            assigned_key: Some("Projector|1920x1080".into()),
            fps: None,
            dropped_frames: None,
            signal: None,
        }],
        vec![DisplayView {
            key: "Projector|1920x1080".into(),
            name: "Projector".into(),
            width: 1920,
            height: 1080,
        }],
    );

    let registry = Arc::new(AsyncMutex::new(SessionRegistry::new()));
    {
        let now = Instant::now();
        let mut reg = registry.lock().await;
        reg.offer_pairing("o", Role::Operator, now, Duration::from_secs(300));
        reg.redeem("o", DeviceId("op".into()), SessionToken::new("tok-op"), now)
            .unwrap();
        reg.offer_pairing("p", Role::Producer, now, Duration::from_secs(300));
        reg.redeem(
            "p",
            DeviceId("prod".into()),
            SessionToken::new("tok-prod"),
            now,
        )
        .unwrap();
    }
    let server =
        Arc::new(ControlServer::new(&identity, registry, handler_for(controller.clone())).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let running = server.clone();
    tokio::spawn(async move {
        let _ = running.run(listener).await;
    });

    // The Operator sees the outputs, identifies, and assigns.
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "op", "tok-op")
        .await
        .unwrap();
    let view = op.view().await.unwrap();
    assert_eq!(view.outputs.len(), 1);
    assert_eq!(view.outputs[0].display.as_deref(), Some("Projector"));
    assert_eq!(view.displays.len(), 1);
    op.identify_outputs().await.unwrap();
    controller.lock().unwrap().tick(Instant::now());
    assert!(controller.lock().unwrap().identify_until().is_some());
    op.assign_output("stage", "Projector|1920x1080")
        .await
        .unwrap();
    assert_eq!(
        controller.lock().unwrap().take_pending_assignments(),
        vec![("stage".to_string(), "Projector|1920x1080".to_string())]
    );

    // A Producer's identify/assign are DENIED (no pending change appears).
    let mut prod = RemoteOperator::connect(addr, "localhost", pin, "prod", "tok-prod")
        .await
        .unwrap();
    prod.identify_outputs().await.unwrap();
    prod.assign_output("main", "Projector|1920x1080")
        .await
        .unwrap();
    assert!(
        controller
            .lock()
            .unwrap()
            .take_pending_assignments()
            .is_empty(),
        "Producer assignment denied"
    );
}

/// Timer live-adjust over the wire (owner story 86ajphu98): +1:00 on a running
/// countdown extends the host's readout; RBAC = the Timer permission.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_adjust_timer_extends_the_running_countdown() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();
    op.start_timer(300).await.unwrap();
    controller.lock().unwrap().tick(Instant::now());

    op.adjust_timer(60).await.unwrap();
    controller.lock().unwrap().tick(Instant::now());
    let t = op.view().await.unwrap().timer.expect("timer");
    assert!(
        t.remaining_secs.is_some_and(|r| r > 300 && r <= 360),
        "extended past the original 5:00: {:?}",
        t.remaining_secs
    );
}

/// Live transcript + scripture detection over the wire (R3/R4). A Producer ingests a
/// spoken reference; the host detects it and surfaces it in the operator view; approving
/// stages the verse on the host's Preview.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_transcription_detects_and_approves_over_the_wire() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    let v = op
        .ingest_transcript("please turn to John chapter 3 verse 16", 0, 2_000, true)
        .await
        .unwrap();
    assert_eq!(v.transcript.len(), 1, "the utterance streamed to the host");
    assert_eq!(v.detections.len(), 1);
    assert_eq!(v.detections[0].reference, "John 3:16");
    assert!(
        v.detections[0].text.to_lowercase().contains("god so loved"),
        "the detection carries verse text: {:?}",
        v.detections[0].text
    );
    let id = v.detections[0].id;

    let v = op.approve_detection(id).await.unwrap();
    assert_eq!(
        v.staged_scripture.as_deref(),
        Some("John 3:16"),
        "approve staged the verse on the host Preview"
    );
    assert!(v.detections.is_empty(), "the queue drained on approval");
    assert_eq!(
        controller.lock().unwrap().live_index(),
        None,
        "the host Live output was never touched by the AI path"
    );
}

/// 86ak8467m frame 13: the operator's autosave-slot plumbing over the wire. This proves the
/// ROUND TRIP — the host genuinely receives `ListAutosaveSlots`/`RestoreAutosave` and answers —
/// not the resolve-a-slot-into-a-plan-swap behaviour, which is `selahcue-desktop`'s own tick-loop
/// job (needs `selahcue-data`, unavailable to this bare `LiveController` host double) and is
/// already proven against a real store by `test_service_plan_resilience.rs` +
/// `selahcue-desktop`'s own `autosave_restore_tests`. `RestoreAutosave` deliberately never
/// resolves inline (Vera, PR #102 perf review) — it only records `pending_restore_slot` for the
/// host to drain on its own tick, so draining it here manually is the correct way to observe
/// that the wire command actually reached and was recorded by the host.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_operator_lists_and_restores_an_autosave_slot() {
    use selahcue_app::{AutosaveSlotSummary, AutosaveStore};

    struct FakeAutosaveStore {
        slots: Vec<AutosaveSlotSummary>,
    }
    impl AutosaveStore for FakeAutosaveStore {
        fn list_slots(&mut self) -> Result<Vec<AutosaveSlotSummary>, String> {
            Ok(self.slots.clone())
        }
    }

    // RestoreAutosave is EditPlan-tier (Operator-only, rbac.rs) — the shared `setup()` helper only
    // pairs Producer/Assistant, so this test builds its own Operator connection (mirrors
    // `plan_editing_is_operator_only_over_the_wire`).
    let identity = SelfSigned::generate(vec!["localhost".into()]).unwrap();
    let pin = identity.pin;
    let mut plan = ServicePlan::new("Sunday");
    plan.add_item(ItemKind::Song, "Opening Song");
    let controller = Arc::new(Mutex::new(LiveController::new(
        plan,
        320,
        180,
        Theme::dark(),
    )));
    controller
        .lock()
        .unwrap()
        .set_autosave_store(Box::new(FakeAutosaveStore {
            slots: vec![
                AutosaveSlotSummary {
                    slot: 3,
                    saved_at_ms: 5_000,
                    label: None,
                },
                AutosaveSlotSummary {
                    slot: 2,
                    saved_at_ms: 4_000,
                    label: Some("before sermon".into()),
                },
            ],
        }));

    let registry = Arc::new(AsyncMutex::new(SessionRegistry::new()));
    {
        let now = Instant::now();
        let mut reg = registry.lock().await;
        reg.offer_pairing("o", Role::Operator, now, Duration::from_secs(300));
        reg.redeem("o", DeviceId("op".into()), SessionToken::new("tok-op"), now)
            .unwrap();
    }
    let server =
        Arc::new(ControlServer::new(&identity, registry, handler_for(controller.clone())).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let running = server.clone();
    tokio::spawn(async move {
        let _ = running.run(listener).await;
    });

    let mut op = RemoteOperator::connect(addr, "localhost", pin, "op", "tok-op")
        .await
        .unwrap();

    let slots = op.list_autosave_slots().await.unwrap();
    assert_eq!(
        slots.len(),
        2,
        "the host's injected store slots travel the wire"
    );
    assert_eq!(slots[0].slot, 3);
    assert_eq!(slots[1].label.as_deref(), Some("before sermon"));

    // Restoring is Ack'd immediately and records the intent for the host's own tick to drain —
    // never resolved inline.
    op.restore_autosave(3).await.unwrap();
    assert_eq!(
        controller.lock().unwrap().take_pending_restore_slot(),
        Some(3),
        "the RestoreAutosave command reached the host and recorded the pending slot"
    );
}

/// RBAC negative control, same shape as `plan_editing_is_operator_only_over_the_wire`: a
/// Producer's `RestoreAutosave` is DENIED, so the wire command is never even recorded as
/// pending — confirms `remote_operator_lists_and_restores_an_autosave_slot`'s Operator-role
/// choice above is load-bearing, not incidental.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_a_producer_cannot_restore_an_autosave_slot() {
    let (addr, pin, controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();
    op.restore_autosave(1).await.unwrap();
    assert_eq!(
        controller.lock().unwrap().take_pending_restore_slot(),
        None,
        "a Producer lacks EditPlan — the restore must be denied, not recorded"
    );
}

/// RBAC over the wire: transcription ingestion needs the `Transcribe` permission. An
/// Assistant is denied ingest (the denial is not an error — the view simply shows no
/// transcript), but MAY approve/dismiss a detection a Producer created.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn assistant_cannot_ingest_but_can_action_detections_over_the_wire() {
    let (addr, pin, _controller) = setup().await;

    // Assistant's ingest is denied → no transcript, no detection appears.
    let mut asst = RemoteOperator::connect(addr, "localhost", pin, "assistant", "tok-asst")
        .await
        .unwrap();
    let v = asst
        .ingest_transcript("First Corinthians 13", 0, 1_000, true)
        .await
        .unwrap();
    assert!(
        v.transcript.is_empty() && v.detections.is_empty(),
        "an Assistant lacks the Transcribe permission — ingest is refused"
    );

    // A Producer ingests; the detection is now on the host.
    let mut prod = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();
    let v = prod
        .ingest_transcript("First Corinthians 13", 0, 1_000, true)
        .await
        .unwrap();
    assert_eq!(v.detections.len(), 1);
    let id = v.detections[0].id;

    // The Assistant (who CAN stage scripture) may approve it — staging Preview. A whole-chapter
    // detection stages just its first verse (never a full chapter of text on one slide).
    let v = asst.approve_detection(id).await.unwrap();
    assert_eq!(v.staged_scripture.as_deref(), Some("1 Corinthians 13:1"));
    assert!(v.detections.is_empty());
}

/// Scripture history + favourites over the real pinned-TLS link (FR-031; 86ak0qn2u): the host
/// records what reached Live, the remote console reads and edits the lists, and a refused edit
/// is an answer (`Ok(Err(RecallRefused))`), not a transport fault.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_operator_reads_and_edits_scripture_recall_on_the_host() {
    use selahcue_app::RecallRefused;
    let (addr, pin, _controller) = setup().await;
    let mut op = RemoteOperator::connect(addr, "localhost", pin, "producer", "tok-prod")
        .await
        .unwrap();

    op.stage_scripture("John 3:16", Some("WEB")).await.unwrap();
    op.go_live().await.unwrap();
    let (history, favourites) = op
        .scripture_recall(Command::ListScriptureRecall)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(
        (
            history[0].reference.as_str(),
            history[0].translation.as_str()
        ),
        ("John 3:16", "WEB")
    );
    assert!(favourites.is_empty());

    let (_, favourites) = op
        .scripture_recall(Command::AddScriptureFavourite {
            reference: "Psalm 23:1".into(),
            translation: "KJV".into(),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(favourites.len(), 1);

    // Removing is Operator-only (EditPlan): a Producer's request is refused by RBAC before the
    // controller sees it, and the refusal is an answer, not a transport fault. (The unknown-id
    // path is covered at the controller in test_scripture_recall.rs.)
    let fav_id = favourites[0].id;
    let refused = op
        .scripture_recall(Command::RemoveScriptureFavourite { id: fav_id })
        .await
        .unwrap();
    assert_eq!(
        refused,
        Err(RecallRefused),
        "a Producer cannot remove a favourite"
    );

    // The Assistant tier may use the panel too (SearchScripture).
    let mut asst = RemoteOperator::connect(addr, "localhost", pin, "assistant", "tok-asst")
        .await
        .unwrap();
    let (history, favourites) = asst
        .scripture_recall(Command::ListScriptureRecall)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((history.len(), favourites.len()), (1, 1));
}
