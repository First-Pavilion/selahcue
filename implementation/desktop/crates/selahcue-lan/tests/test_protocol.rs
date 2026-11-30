//! Wire-protocol serialization tests — the JSON shapes are a compatibility contract.

#![allow(clippy::unwrap_used)]

use selahcue_lan::protocol::{
    from_json, to_json, AuthRequest, AuthResponse, Command, DenyReason, LayerVisibility,
    OutputConfigView, PairResponse, RemoteDeviceView, RemotePendingView, Request, ScaleFit,
    ScreenView, ServerMessage, ThumbView, VerseView, VERSION,
};
use selahcue_lan::rbac::Role;

#[test]
fn command_tag_encoding_is_stable() {
    // The `cmd` discriminator and snake_case names are a wire contract.
    assert_eq!(to_json(&Command::GoLive).unwrap(), r#"{"cmd":"go_live"}"#);
    assert_eq!(
        to_json(&Command::Blackout { on: true }).unwrap(),
        r#"{"cmd":"blackout","on":true}"#
    );
    assert_eq!(
        to_json(&Command::SelectItem { item_id: 7 }).unwrap(),
        r#"{"cmd":"select_item","item_id":7}"#
    );
    // SelectSlide (Live Console slide picker) — additive; pinned cross-language (protocol_test.dart).
    assert_eq!(
        to_json(&Command::SelectSlide {
            item_id: 7,
            slide_index: 2
        })
        .unwrap(),
        r#"{"cmd":"select_slide","item_id":7,"slide_index":2}"#
    );
    assert_eq!(
        from_json::<Command>(r#"{"cmd":"select_slide","item_id":7,"slide_index":2}"#).unwrap(),
        Command::SelectSlide {
            item_id: 7,
            slide_index: 2
        },
        "wire form round-trips back to the command"
    );
    // ClearLayer (per-layer clear, 86ajpy59e) — additive; the `layer` tag is a string.
    assert_eq!(
        to_json(&Command::ClearLayer {
            layer: "text".into()
        })
        .unwrap(),
        r#"{"cmd":"clear_layer","layer":"text"}"#
    );
    assert_eq!(
        from_json::<Command>(r#"{"cmd":"clear_layer","layer":"text"}"#).unwrap(),
        Command::ClearLayer {
            layer: "text".into()
        },
        "wire form round-trips back to the command"
    );
}

#[test]
fn console_thumbnails_round_trip_and_additive() {
    // 86ajtwq28: the command + reply serde round-trip with stable tags, and the addition is
    // ADDITIVE — VERSION is unchanged and existing messages encode byte-identically.
    assert_eq!(
        to_json(&Command::GetConsoleThumbnails {
            max_w: 480,
            max_h: 270
        })
        .unwrap(),
        r#"{"cmd":"get_console_thumbnails","max_w":480,"max_h":270}"#
    );
    // ThumbView base64-encodes the raw RGBA (8 bytes → 12 base64 chars).
    let thumb = ThumbView::from_rgba(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!((thumb.w, thumb.h), (2, 1));
    assert_eq!(
        thumb.rgba.len(),
        12,
        "8 RGBA bytes → 12 base64 chars: {}",
        thumb.rgba
    );

    let msg = ServerMessage::ConsoleThumbnails {
        preview: Some(thumb.clone()),
        live: None,
    };
    let json = to_json(&msg).unwrap();
    assert!(json.contains(r#""event":"console_thumbnails""#), "{json}");
    assert!(
        json.contains(r#""w":2"#) && json.contains(r#""rgba":"#),
        "{json}"
    );
    assert!(
        !json.contains("\"live\""),
        "a None live surface is skipped: {json}"
    );
    assert_eq!(from_json::<ServerMessage>(&json).unwrap(), msg);

    // Additive: the wire VERSION is unchanged and a pre-existing command is byte-identical.
    assert_eq!(VERSION, 2);
    assert_eq!(to_json(&Command::GoLive).unwrap(), r#"{"cmd":"go_live"}"#);
}

#[test]
fn screen_frame_round_trips_and_is_additive() {
    // 86ajq321k: the GetScreenFrame command + ScreenFrame reply round-trip with stable tags;
    // additive (VERSION unchanged); a None frame is skipped.
    assert_eq!(
        to_json(&Command::GetScreenFrame {
            screen: "lower-third".into(),
            max_w: 96,
            max_h: 54
        })
        .unwrap(),
        r#"{"cmd":"get_screen_frame","screen":"lower-third","max_w":96,"max_h":54}"#
    );
    let thumb = ThumbView::from_rgba(2, 1, &[9, 8, 7, 6, 5, 4, 3, 2]);
    let msg = ServerMessage::ScreenFrame {
        screen: "stream".into(),
        frame: Some(thumb.clone()),
    };
    let json = to_json(&msg).unwrap();
    assert!(json.contains(r#""event":"screen_frame""#), "{json}");
    assert!(json.contains(r#""screen":"stream""#), "{json}");
    assert!(json.contains(r#""rgba":"#), "{json}");
    assert_eq!(from_json::<ServerMessage>(&json).unwrap(), msg);
    // A None frame is skipped on the wire.
    let empty = ServerMessage::ScreenFrame {
        screen: "main".into(),
        frame: None,
    };
    let ej = to_json(&empty).unwrap();
    assert!(!ej.contains("\"frame\""), "a None frame is skipped: {ej}");
    assert_eq!(from_json::<ServerMessage>(&ej).unwrap(), empty);
    assert_eq!(VERSION, 2);
}

#[test]
fn screen_registry_commands_round_trip_and_are_additive() {
    // Screens page — dynamic registry: the three management commands + the ScreenView
    // registry entry round-trip with stable snake_case tags; additive (VERSION unchanged).
    assert_eq!(
        to_json(&Command::SetScreenEnabled {
            screen: "lower-third".into(),
            enabled: false,
        })
        .unwrap(),
        r#"{"cmd":"set_screen_enabled","screen":"lower-third","enabled":false}"#
    );
    assert_eq!(
        to_json(&Command::AddScreen {
            role: "stream".into()
        })
        .unwrap(),
        r#"{"cmd":"add_screen","role":"stream"}"#
    );
    assert_eq!(
        to_json(&Command::RemoveScreen {
            screen: "stream-2".into()
        })
        .unwrap(),
        r#"{"cmd":"remove_screen","screen":"stream-2"}"#
    );
    for cmd in [
        Command::SetScreenEnabled {
            screen: "main".into(),
            enabled: true,
        },
        Command::AddScreen {
            role: "lower-third".into(),
        },
        Command::RemoveScreen { screen: "x".into() },
    ] {
        let json = to_json(&cmd).unwrap();
        assert_eq!(from_json::<Command>(&json).unwrap(), cmd, "{json}");
    }

    // ScreenView (the registry entry in OperatorStateView.screens) round-trips; the theme
    // is skipped when None so a stage/global-following screen stays compact.
    let audience = ScreenView {
        screen: "lower-third".into(),
        role: "lower-third".into(),
        enabled: true,
        deletable: false,
        theme: Some("high-contrast".into()),
        config: OutputConfigView::default(),
    };
    let aj = to_json(&audience).unwrap();
    assert!(aj.contains(r#""deletable":false"#), "{aj}");
    assert!(aj.contains(r#""theme":"high-contrast""#), "{aj}");
    // A DEFAULT per-output config is omitted on the wire (byte-identical to a pre-config
    // peer / the pinned v2 fixtures).
    assert!(
        !aj.contains("\"config\""),
        "default config is skipped: {aj}"
    );
    assert_eq!(from_json::<ScreenView>(&aj).unwrap(), audience);
    let stage = ScreenView {
        screen: "stage".into(),
        role: "stage".into(),
        enabled: false,
        deletable: false,
        theme: None,
        config: OutputConfigView::default(),
    };
    let sj = to_json(&stage).unwrap();
    assert!(!sj.contains("\"theme\""), "a None theme is skipped: {sj}");
    assert!(
        !sj.contains("\"config\""),
        "default config is skipped: {sj}"
    );
    assert_eq!(from_json::<ScreenView>(&sj).unwrap(), stage);
    assert_eq!(VERSION, 2);

    // A NON-default per-output config round-trips and IS carried on the wire (additive).
    let configured = ScreenView {
        screen: "main".into(),
        role: "main".into(),
        enabled: true,
        deletable: false,
        theme: None,
        config: OutputConfigView {
            orientation: 1,
            scale_fit: ScaleFit::Fit,
            mirror: true,
            delay_ms: 40,
            frame_rate: 30,
            safe_area_guides: true,
            layers: LayerVisibility {
                lower_third: false,
                ..LayerVisibility::default()
            },
            ndi_enabled: true,
            ndi_name: "SelahCue Program".into(),
        },
    };
    let cj = to_json(&configured).unwrap();
    assert!(
        cj.contains("\"config\""),
        "a non-default config is carried: {cj}"
    );
    assert!(cj.contains("\"scale_fit\":\"fit\""), "{cj}");
    assert_eq!(from_json::<ScreenView>(&cj).unwrap(), configured);
    assert_eq!(VERSION, 2);
}

#[test]
fn follow_scripture_round_trips_and_is_additive() {
    // 86ajtwq2b: the follow command round-trips with a stable tag; additive (VERSION 2, a
    // pre-existing command byte-identical); skip-if-none translation keeps fixtures lean.
    assert_eq!(
        to_json(&Command::FollowScripture {
            reference: "John 3:16".into(),
            translation: None
        })
        .unwrap(),
        r#"{"cmd":"follow_scripture","reference":"John 3:16"}"#
    );
    let with_t = Command::FollowScripture {
        reference: "Ps 23:1".into(),
        translation: Some("WEB".into()),
    };
    assert_eq!(
        from_json::<Command>(&to_json(&with_t).unwrap()).unwrap(),
        with_t
    );
    assert_eq!(VERSION, 2);
    assert_eq!(to_json(&Command::GoLive).unwrap(), r#"{"cmd":"go_live"}"#);
}

#[test]
fn request_round_trips_and_stamps_version() {
    let req = Request::new(
        42,
        Command::ScriptureSearch {
            query: "love".into(),
            translation: None,
        },
    );
    assert_eq!(req.v, VERSION);
    let json = to_json(&req).unwrap();
    let back: Request = from_json(&json).unwrap();
    assert_eq!(back, req);
    assert_eq!(back.request_id, 42);
}

#[test]
fn present_authored_slide_round_trips_and_is_additive() {
    // Deck "Present" (Design 2.0): a slide + theme carried as opaque JSON, mirroring
    // SetCustomTheme so the wire layer never depends on the presentation crate.
    let cmd = Command::PresentAuthoredSlide {
        slide_json: r#"{"id":1}"#.into(),
        theme_json: "{}".into(),
        next_slide_json: None,
    };
    let json = to_json(&cmd).unwrap();
    // Byte-stable: `next_slide_json` is skip-if-none, so a present WITHOUT a coming deck slide
    // serialises byte-identically to the pinned v2 fixture (existing operators/hosts unaffected).
    assert_eq!(
        json,
        r#"{"cmd":"present_authored_slide","slide_json":"{\"id\":1}","theme_json":"{}"}"#
    );
    assert_eq!(from_json::<Command>(&json).unwrap(), cmd);

    // Additive: a present WITH the next deck slide carries it as opaque JSON (for the
    // confidence/stage monitor's "next" line) and round-trips.
    let with_next = Command::PresentAuthoredSlide {
        slide_json: r#"{"id":1}"#.into(),
        theme_json: "{}".into(),
        next_slide_json: Some(r#"{"id":2}"#.into()),
    };
    let jn = to_json(&with_next).unwrap();
    assert_eq!(
        jn,
        r#"{"cmd":"present_authored_slide","slide_json":"{\"id\":1}","theme_json":"{}","next_slide_json":"{\"id\":2}"}"#
    );
    assert_eq!(from_json::<Command>(&jn).unwrap(), with_next);

    // A pre-existing command stays byte-identical (the pinned v2 fixtures hold).
    assert_eq!(to_json(&Command::GoLive).unwrap(), r#"{"cmd":"go_live"}"#);
}

#[test]
fn every_command_round_trips() {
    let cmds = [
        Command::GoLive,
        Command::Next,
        Command::Previous,
        Command::Clear,
        Command::SelectItem { item_id: 9 },
        Command::Blackout { on: false },
        Command::StartTimer { seconds: 300 },
        Command::StopTimer,
        Command::AdjustTimer { delta_secs: 60 },
        Command::PauseTimer,
        Command::ResumeTimer,
        Command::ScriptureSearch {
            query: "grace".into(),
            translation: None,
        },
        Command::StageScripture {
            reference: "Rom 8:28".into(),
            translation: None,
        },
        Command::GetChapter {
            reference: "Romans 8".into(),
            translation: None,
        },
        Command::GetChapter {
            reference: "Romans 8".into(),
            translation: Some("WEB".into()),
        },
        Command::GetState,
        Command::SetTheme {
            name: "classic".into(),
        },
        Command::SetCustomTheme {
            theme_json: r#"{"background":{"r":1,"g":2,"b":3,"a":255}}"#.into(),
        },
        Command::SetItemTheme {
            item_id: 3,
            theme: Some("lower-third".into()),
        },
        // Clearing an override (theme: None) skip-serializes the field.
        Command::SetItemTheme {
            item_id: 5,
            theme: None,
        },
        Command::SaveTheme {
            name: "Sermon Bold".into(),
            theme_json: r#"{"background":{"r":1,"g":2,"b":3,"a":255}}"#.into(),
        },
        Command::DeleteTheme {
            name: "Sermon Bold".into(),
        },
        Command::SetScreenTheme {
            screen: "lower-third".into(),
            name: "lower-third".into(),
        },
        // The clear form (empty name) still round-trips.
        Command::SetScreenTheme {
            screen: "main".into(),
            name: String::new(),
        },
        // Live transcript + scripture detection (R3/R4). Timestamps skip-serialize when None.
        Command::IngestTranscript {
            text: "turn to John chapter 3 verse 16".into(),
            start_ms: Some(1_500),
            end_ms: Some(3_200),
            is_final: true,
        },
        Command::IngestTranscript {
            text: "no timestamps".into(),
            start_ms: None,
            end_ms: None,
            is_final: true,
        },
        Command::ApproveDetection { detection_id: 7 },
        Command::DismissDetection { detection_id: 7 },
        Command::PresentAuthoredSlide {
            slide_json: r#"{"id":1}"#.into(),
            theme_json: "{}".into(),
            next_slide_json: Some(r#"{"id":2}"#.into()),
        },
        // Sermon-note draft persistence (86akgqdv0; PR #33 review, Sana F1 remediation) — the
        // operator↔desktop LAN commands replacing the operator's former direct (and
        // wrong-file) `sermon_note_repo` access.
        Command::GetActiveTranscriptId,
        Command::LoadSermonNoteDraft { transcript_id: 7 },
        Command::SaveSermonNoteDraft {
            transcript_id: 7,
            draft: selahcue_lan::protocol::SermonNoteDraftInput {
                title: "Faith that Endures".into(),
                summary: Some("A short summary.".into()),
                sections_json: r#"[{"heading":"Points","items":["one"],"points":[]}]"#.into(),
                scriptures_json: r#"["Romans 8:28"]"#.into(),
                ai_generated: true,
                disclosure: Some("AI-generated. Check every reference.".into()),
                provider: "SelahCue AI".into(),
                model: None,
            },
        },
        // The clear/absent-optional-fields form still round-trips (skip-if-none fields).
        Command::SaveSermonNoteDraft {
            transcript_id: 7,
            draft: selahcue_lan::protocol::SermonNoteDraftInput {
                title: "Faith that Endures".into(),
                summary: None,
                sections_json: "[]".into(),
                scriptures_json: "[]".into(),
                ai_generated: false,
                disclosure: None,
                provider: "Local (offline)".into(),
                model: None,
            },
        },
        Command::UpdateSermonNoteDraft {
            transcript_id: 7,
            edit: selahcue_lan::protocol::SermonNoteEditInput {
                title: "Faith that Endures (edited)".into(),
                summary: None,
                sections_json: r#"[{"heading":"Points","items":["one","two"],"points":[]}]"#.into(),
                scriptures_json: r#"["Romans 8:28"]"#.into(),
            },
        },
        // Regenerate-with-retention (FR-129, 86akgqdx8): stage a new draft without
        // replacing the accepted one, then either confirm or discard it.
        Command::StageSermonNoteRegeneration {
            transcript_id: 7,
            draft: selahcue_lan::protocol::SermonNoteDraftInput {
                title: "Faith that Endures (regenerated)".into(),
                summary: Some("A fresh summary.".into()),
                sections_json: r#"[{"heading":"Points","items":["fresh"],"points":[]}]"#.into(),
                scriptures_json: r#"["Romans 8:28"]"#.into(),
                ai_generated: true,
                disclosure: Some("AI-generated. Check every reference.".into()),
                provider: "SelahCue AI".into(),
                model: None,
            },
        },
        Command::ConfirmSermonNoteRegeneration { transcript_id: 7 },
        Command::DiscardSermonNoteRegeneration { transcript_id: 7 },
        // Merging a cut-off transcript into the one before it (17tnw2bm3y3).
        Command::MergeTranscripts {
            into_transcript_id: 7,
            from_transcript_id: 8,
        },
        // 86ajy0hxg: item Undo/Redo, autosave slots + restore, crash-loop Resume/StartClean.
        Command::UndoPlan,
        Command::RedoPlan,
        Command::ListAutosaveSlots,
        Command::RestoreAutosave { slot: 7 },
        Command::Resume,
        Command::StartClean,
        // 86ak0qn2u: scripture history + favourites (FR-031).
        Command::ListScriptureRecall,
        Command::AddScriptureFavourite {
            reference: "Romans 8:28".into(),
            translation: "WEB".into(),
        },
        Command::RemoveScriptureFavourite { id: 3 },
        Command::MoveScriptureFavourite { id: 3, to_index: 0 },
        Command::ClearScriptureHistory,
        // 86ak0qn15: the plan bundle (FR-139) — a paged export and a chunked import.
        Command::ExportPlan { from: 12 },
        Command::BeginPlanBundleImport {
            import_id: 9,
            name: "Christmas Eve".into(),
            total: 3,
        },
        Command::AppendPlanBundleItems {
            import_id: 9,
            items: vec![plan_bundle_row(), plan_bundle_bare_row()],
        },
        Command::CommitPlanBundleImport { import_id: 9 },
    ];
    for c in cmds {
        let json = to_json(&c).unwrap();
        let back: Command = from_json(&json).unwrap();
        assert_eq!(back, c, "round-trip failed for {json}");
    }
    // SetScreenTheme is pinned serialize-side (the Screens page emits this exact shape).
    assert_eq!(
        to_json(&Command::SetScreenTheme {
            screen: "stream".into(),
            name: "high-contrast".into(),
        })
        .unwrap(),
        r#"{"cmd":"set_screen_theme","screen":"stream","name":"high-contrast"}"#
    );
    // The clear form omits `theme` entirely (additive skip-if-none — keeps peers lean).
    assert_eq!(
        to_json(&Command::SetItemTheme {
            item_id: 5,
            theme: None
        })
        .unwrap(),
        r#"{"cmd":"set_item_theme","item_id":5}"#
    );
    // IngestTranscript: timestamps skip-serialize when absent (additive, lean peers).
    assert_eq!(
        to_json(&Command::IngestTranscript {
            text: "hi".into(),
            start_ms: None,
            end_ms: None,
            is_final: true,
        })
        .unwrap(),
        r#"{"cmd":"ingest_transcript","text":"hi"}"#
    );
    assert_eq!(
        to_json(&Command::ApproveDetection { detection_id: 3 }).unwrap(),
        r#"{"cmd":"approve_detection","detection_id":3}"#
    );
    // StartTranscript/EndTranscript (86akcfftu): new, additive commands — they do not
    // change any fixture pinned above. Pinned here so their own wire shape cannot drift
    // silently either.
    assert_eq!(
        to_json(&Command::StartTranscript {
            label: "Sunday Service".into(),
            provider: "on-device-whisper".into(),
        })
        .unwrap(),
        r#"{"cmd":"start_transcript","label":"Sunday Service","provider":"on-device-whisper"}"#
    );
    assert_eq!(
        to_json(&Command::EndTranscript).unwrap(),
        r#"{"cmd":"end_transcript"}"#
    );
    // Sermon-note draft persistence (86akgqdv0): new, additive commands — pinned so their wire
    // shape cannot drift silently, and so optional fields are proven skip-if-none on the wire.
    assert_eq!(
        to_json(&Command::GetActiveTranscriptId).unwrap(),
        r#"{"cmd":"get_active_transcript_id"}"#
    );
    assert_eq!(
        to_json(&Command::LoadSermonNoteDraft { transcript_id: 7 }).unwrap(),
        r#"{"cmd":"load_sermon_note_draft","transcript_id":7}"#
    );
    assert_eq!(
        to_json(&Command::SaveSermonNoteDraft {
            transcript_id: 7,
            draft: selahcue_lan::protocol::SermonNoteDraftInput {
                title: "Faith that Endures".into(),
                summary: None,
                sections_json: "[]".into(),
                scriptures_json: "[]".into(),
                ai_generated: true,
                disclosure: None,
                provider: "SelahCue AI".into(),
                model: None,
            },
        })
        .unwrap(),
        r#"{"cmd":"save_sermon_note_draft","transcript_id":7,"draft":{"title":"Faith that Endures","sections_json":"[]","scriptures_json":"[]","ai_generated":true,"provider":"SelahCue AI"}}"#
    );
    assert_eq!(
        to_json(&Command::UpdateSermonNoteDraft {
            transcript_id: 7,
            edit: selahcue_lan::protocol::SermonNoteEditInput {
                title: "Faith that Endures".into(),
                summary: None,
                sections_json: "[]".into(),
                scriptures_json: "[]".into(),
            },
        })
        .unwrap(),
        r#"{"cmd":"update_sermon_note_draft","transcript_id":7,"edit":{"title":"Faith that Endures","sections_json":"[]","scriptures_json":"[]"}}"#
    );
}

/// The sermon-note draft persistence replies (86akgqdv0) round-trip and skip-if-none their
/// optional fields, mirroring `every_command_round_trips`'s discipline for the request side.
#[test]
fn sermon_note_server_messages_round_trip() {
    use selahcue_lan::protocol::{SermonNoteDraftView, ServerMessage};

    let msgs = [
        ServerMessage::ActiveTranscriptId {
            transcript_id: Some(7),
        },
        ServerMessage::ActiveTranscriptId {
            transcript_id: None,
        },
        ServerMessage::SermonNoteDraft {
            transcript_id: 7,
            draft: None,
        },
        ServerMessage::SermonNoteDraft {
            transcript_id: 7,
            draft: Some(SermonNoteDraftView {
                title: "Faith that Endures".into(),
                summary: Some("A short summary.".into()),
                sections_json: r#"[{"heading":"Points","items":["one"],"points":[]}]"#.into(),
                scriptures_json: r#"["Romans 8:28"]"#.into(),
                ai_generated: true,
                disclosure: Some("AI-generated. Check every reference.".into()),
                provider: "SelahCue AI".into(),
                model: None,
                created_at_ms: 1_000,
                edited_at_ms: 1_000,
            }),
        },
    ];
    for m in msgs {
        let json = to_json(&m).unwrap();
        let back: ServerMessage = from_json(&json).unwrap();
        assert_eq!(back, m, "round-trip failed for {json}");
    }
    // `transcript_id: None` skip-serializes (additive, lean peers).
    assert_eq!(
        to_json(&ServerMessage::ActiveTranscriptId {
            transcript_id: None
        })
        .unwrap(),
        r#"{"event":"active_transcript_id"}"#
    );
    // `draft: None` skip-serializes too.
    assert_eq!(
        to_json(&ServerMessage::SermonNoteDraft {
            transcript_id: 7,
            draft: None,
        })
        .unwrap(),
        r#"{"event":"sermon_note_draft","transcript_id":7}"#
    );
}

/// [`ServerMessage::SermonNoteRegenerationState`] (FR-129, 86akgqdx8) round-trips and
/// skip-if-nones its two optional fields independently, mirroring the discipline above for
/// `SermonNoteDraft`. A DEDICATED message, not a reuse of `SermonNoteDraft` — so this test
/// existing at all, alongside `sermon_note_server_messages_round_trip` staying byte-for-byte
/// unchanged, is itself the proof that adding regenerate-with-retention did not disturb the
/// existing Load/Save/Update wire shape.
#[test]
fn sermon_note_regeneration_state_round_trips_and_skips_if_none() {
    use selahcue_lan::protocol::{SermonNoteDraftView, ServerMessage};

    let accepted = SermonNoteDraftView {
        title: "Faith that Endures".into(),
        summary: Some("A short summary.".into()),
        sections_json: r#"[{"heading":"Points","items":["one"],"points":[]}]"#.into(),
        scriptures_json: r#"["Romans 8:28"]"#.into(),
        ai_generated: true,
        disclosure: Some("AI-generated. Check every reference.".into()),
        provider: "SelahCue AI".into(),
        model: None,
        created_at_ms: 1_000,
        edited_at_ms: 1_000,
    };
    let pending = SermonNoteDraftView {
        title: "Faith that Endures (regenerated)".into(),
        ..accepted.clone()
    };

    let msgs = [
        // Immediately after Stage: both current and pending are populated.
        ServerMessage::SermonNoteRegenerationState {
            transcript_id: 7,
            current: Some(accepted.clone()),
            pending: Some(pending.clone()),
        },
        // Immediately after Confirm/Discard: pending is gone.
        ServerMessage::SermonNoteRegenerationState {
            transcript_id: 7,
            current: Some(accepted.clone()),
            pending: None,
        },
        // The honest (should-not-happen) case: no accepted draft at all.
        ServerMessage::SermonNoteRegenerationState {
            transcript_id: 7,
            current: None,
            pending: None,
        },
    ];
    for m in msgs {
        let json = to_json(&m).unwrap();
        let back: ServerMessage = from_json(&json).unwrap();
        assert_eq!(back, m, "round-trip failed for {json}");
    }
    // Both `current: None` and `pending: None` skip-serialize independently.
    assert_eq!(
        to_json(&ServerMessage::SermonNoteRegenerationState {
            transcript_id: 7,
            current: None,
            pending: None,
        })
        .unwrap(),
        r#"{"event":"sermon_note_regeneration_state","transcript_id":7}"#
    );
}

/// The transcript + detection view fields are additive: empty omits them entirely
/// (pinned bytes above unchanged), non-empty serializes under these exact names the
/// operator webview reads.
#[test]
fn transcript_and_detection_view_fields_are_additive() {
    use selahcue_lan::protocol::{DetectionView, OperatorStateView, TranscriptSegmentView};
    let view = OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![TranscriptSegmentView {
            id: 0,
            start_ms: 0,
            end_ms: 1_500,
            text: "turn to John 3:16".into(),
        }],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![DetectionView {
            id: 4,
            reference: "John 3:16".into(),
            text: "For God so loved the world".into(),
            confidence: None,
            translation: String::new(),
            source_segment: None,
        }],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"transcript":[{"id":0,"start_ms":0,"end_ms":1500,"text":"turn to John 3:16"}],"detections":[{"id":4,"reference":"John 3:16","text":"For God so loved the world"}]}}"#
    );
    // A detection with no resolved verse text omits `text` (skip-if-empty).
    let bare = DetectionView {
        id: 1,
        reference: "Jude 3".into(),
        text: String::new(),
        confidence: None,
        translation: String::new(),
        source_segment: None,
    };
    assert_eq!(to_json(&bare).unwrap(), r#"{"id":1,"reference":"Jude 3"}"#);
}

/// The detection `confidence` (match %) is additive: `None` is omitted (older frames +
/// today's honest-empty detector stay byte-identical), `Some(pct)` serializes under the
/// exact name the operator webview reads, and an older host's frame (no key) parses to `None`.
#[test]
fn detection_confidence_is_additive() {
    use selahcue_lan::protocol::DetectionView;
    let scored = DetectionView {
        id: 7,
        reference: "Romans 8:28".into(),
        text: "And we know".into(),
        confidence: Some(94),
        translation: String::new(),
        source_segment: None,
    };
    assert_eq!(
        to_json(&scored).unwrap(),
        r#"{"id":7,"reference":"Romans 8:28","text":"And we know","confidence":94}"#
    );
    // An older host omits the key entirely — it must parse to None (serde default).
    let legacy: DetectionView =
        from_json(r#"{"id":7,"reference":"Romans 8:28","text":"And we know"}"#).unwrap();
    assert_eq!(legacy.confidence, None);
}

#[test]
fn server_messages_round_trip() {
    let msgs = [
        ServerMessage::Ack { request_id: 1 },
        ServerMessage::Denied {
            request_id: 2,
            reason: DenyReason::Forbidden,
        },
        ServerMessage::State {
            live_item: Some(5),
            blackout: true,
        },
        ServerMessage::ScriptureResults {
            query: "peace".into(),
            references: vec!["John 14:27".into(), "Phil 4:7".into()],
            hits: vec![],
        },
        ServerMessage::Chapter {
            book_name: "Romans".into(),
            chapter: 8,
            translation: "KJV".into(),
            verses: vec![VerseView {
                number: 28,
                text: "And we know that all things work together for good…".into(),
            }],
            prev_ref: Some("Romans 7".into()),
            next_ref: Some("Romans 9".into()),
        },
        // A canon-edge chapter: no neighbours, empty verse fixture allowed.
        ServerMessage::Chapter {
            book_name: "Genesis".into(),
            chapter: 1,
            translation: "KJV".into(),
            verses: vec![],
            prev_ref: None,
            next_ref: Some("Genesis 2".into()),
        },
        ServerMessage::Error {
            message: "boom".into(),
        },
    ];
    for m in msgs {
        let json = to_json(&m).unwrap();
        let back: ServerMessage = from_json(&json).unwrap();
        assert_eq!(back, m, "round-trip failed for {json}");
    }
}

#[test]
fn auth_frames_round_trip() {
    let req = AuthRequest {
        v: VERSION,
        device_id: "ipad-01".into(),
        token: "deadbeef".into(),
    };
    let back: AuthRequest = from_json(&to_json(&req).unwrap()).unwrap();
    assert_eq!(back, req);

    let granted = AuthResponse::Granted {
        role: Role::Producer,
    };
    assert_eq!(
        to_json(&granted).unwrap(),
        r#"{"auth":"granted","role":"producer"}"#
    );
    let rejected = AuthResponse::Rejected {
        reason: DenyReason::Unauthenticated,
    };
    let back: AuthResponse = from_json(&to_json(&rejected).unwrap()).unwrap();
    assert_eq!(back, rejected);
}

/// Host verdicts are literal cross-language fixtures, not only round trips:
/// changing both serde directions must still fail these byte assertions.
/// Keep the same bytes in mobile's protocol_test.dart verdict fixture matrix.
#[test]
fn auth_verdict_wire_fixtures_are_stable() {
    let fixtures = [
        (
            AuthResponse::Granted {
                role: Role::Producer,
            },
            r#"{"auth":"granted","role":"producer"}"#,
        ),
        (
            AuthResponse::Rejected {
                reason: DenyReason::Forbidden,
            },
            r#"{"auth":"rejected","reason":"forbidden"}"#,
        ),
        (
            AuthResponse::Rejected {
                reason: DenyReason::Unauthenticated,
            },
            r#"{"auth":"rejected","reason":"unauthenticated"}"#,
        ),
        (
            AuthResponse::Rejected {
                reason: DenyReason::BadRequest,
            },
            r#"{"auth":"rejected","reason":"bad_request"}"#,
        ),
    ];
    for (verdict, bytes) in fixtures {
        assert_eq!(to_json(&verdict).unwrap(), bytes, "auth fixture: {bytes}");
        assert_eq!(from_json::<AuthResponse>(bytes).unwrap(), verdict);
    }
}

#[test]
fn pair_verdict_wire_fixtures_are_stable() {
    let fixtures = [
        (PairResponse::Parked, r#"{"pair":"parked"}"#),
        (
            PairResponse::Granted {
                device_id: "dev-9".into(),
                token: "t9".into(),
                role: Role::Producer,
            },
            r#"{"pair":"granted","device_id":"dev-9","token":"t9","role":"producer"}"#,
        ),
        (
            PairResponse::Rejected {
                reason: DenyReason::Forbidden,
            },
            r#"{"pair":"rejected","reason":"forbidden"}"#,
        ),
        (
            PairResponse::Rejected {
                reason: DenyReason::Unauthenticated,
            },
            r#"{"pair":"rejected","reason":"unauthenticated"}"#,
        ),
        (
            PairResponse::Rejected {
                reason: DenyReason::BadRequest,
            },
            r#"{"pair":"rejected","reason":"bad_request"}"#,
        ),
    ];
    for (verdict, bytes) in fixtures {
        assert_eq!(to_json(&verdict).unwrap(), bytes, "pair fixture: {bytes}");
        assert_eq!(from_json::<PairResponse>(bytes).unwrap(), verdict);
    }
}

#[test]
fn unknown_command_tag_is_rejected() {
    // Forward-compat/robustness: an unknown command must fail to parse, not panic.
    let res: Result<Command, _> = from_json(r#"{"cmd":"launch_missiles"}"#);
    assert!(res.is_err());
}

#[test]
fn auth_request_debug_redacts_the_token() {
    // The auth frame carries a live credential — its Debug must not leak it.
    let req = AuthRequest {
        v: VERSION,
        device_id: "ipad-01".into(),
        token: "super-secret-bearer-token".into(),
    };
    let shown = format!("{req:?}");
    assert!(
        !shown.contains("super-secret-bearer-token"),
        "auth token leaked via Debug: {shown}"
    );
    // Non-secret fields are still visible for diagnostics.
    assert!(shown.contains("ipad-01"));
}

#[test]
fn version_support_check() {
    assert!(Request::new(1, Command::GoLive).version_supported());
    let stale = Request {
        v: VERSION + 1,
        request_id: 1,
        command: Command::GoLive,
    };
    assert!(!stale.version_supported());
    let auth = AuthRequest {
        v: VERSION,
        device_id: "d".into(),
        token: "t".into(),
    };
    assert!(auth.version_supported());
}

#[test]
fn wire_fixtures_are_stable_for_cross_language_clients() {
    // These EXACT strings are mirrored by the Flutter client's protocol tests
    // (implementation/mobile/selahcue_controller/test/models/protocol_test.dart). If this
    // test needs changing, the Dart fixtures must change with it (and VERSION bump).
    use selahcue_lan::protocol::{to_json, AuthRequest, Hello, PairRequest, PairResponse};

    let auth = Hello::Auth(AuthRequest {
        v: 2,
        device_id: "dev-1".into(),
        token: "tok".into(),
    });
    assert_eq!(
        to_json(&auth).unwrap(),
        r#"{"hello":"auth","v":2,"device_id":"dev-1","token":"tok"}"#
    );

    let pair = Hello::Pair(PairRequest {
        v: 2,
        code: "ABCD2345".into(),
        device_name: "Phone".into(),
        platform: String::new(),
    });
    // An omitted platform is skipped — byte-identical to the pinned cross-language fixture.
    assert_eq!(
        to_json(&pair).unwrap(),
        r#"{"hello":"pair","v":2,"code":"ABCD2345","device_name":"Phone"}"#
    );
    // With a platform present it is appended LAST (the additive, optional field).
    let pair_p = Hello::Pair(PairRequest {
        v: 2,
        code: "ABCD2345".into(),
        device_name: "Phone".into(),
        platform: "ios".into(),
    });
    assert_eq!(
        to_json(&pair_p).unwrap(),
        r#"{"hello":"pair","v":2,"code":"ABCD2345","device_name":"Phone","platform":"ios"}"#
    );
    // Interim pairing frame (86ajxhv0q): additive `parked` — Granted/Rejected fixtures unchanged.
    assert_eq!(
        to_json(&PairResponse::Parked).unwrap(),
        r#"{"pair":"parked"}"#
    );
    assert_eq!(
        selahcue_lan::protocol::from_json::<PairResponse>(r#"{"pair":"parked"}"#).unwrap(),
        PairResponse::Parked
    );

    // The operator_state frame WITH the batch-7y scripture fields, pinned on the
    // serialize side (the skip-if-none fields must keep these exact names — the
    // Dart test parses THIS string; review 7y-D).
    let view = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: Some("Romans 8:28".into()),
        live_scripture: Some("John 3:16".into()),
        live_free_text: Some("Removed Song".into()),
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        // Empty theme/themes (S8-3b) + saved_themes (86ajq4xmy) are skip-if-empty —
        // the pinned bytes below are UNCHANGED, proving the new fields are additive.
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"staged_scripture":"Romans 8:28","live_scripture":"John 3:16","live_free_text":"Removed Song"}}"#
    );

    // Output health (NFR-024). The assertion ABOVE is the proof that the field is additive:
    // it is the pre-existing pinned fixture, still byte-identical with `output_health: None`
    // in the struct, so no cross-language client has to change. This second assertion pins
    // the POPULATED shape, so the field names the operator UI reads are contract-locked from
    // the day the field ships rather than after something starts depending on them.
    let held = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        detections: vec![],
        output_health: Some(selahcue_lan::protocol::OutputHealthView {
            held: true,
            fault: Some("gpu_device_lost".into()),
            holds: 2,
            recoveries: 1,
        }),
        storage: None,
        session: None,
        ndi_available: None,
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view: held }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"output_health":{"held":true,"fault":"gpu_device_lost","holds":2,"recoveries":1}}}"#
    );

    // A HEALTHY host still reports health — `held:false` is a positive statement that the
    // output is fine, and is deliberately NOT the same frame as a host that omits the field
    // entirely (which means "cannot say"). The zero counters skip, keeping the frame small.
    let healthy = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        detections: vec![],
        output_health: Some(selahcue_lan::protocol::OutputHealthView {
            held: false,
            fault: None,
            holds: 0,
            recoveries: 0,
        }),
        storage: None,
        session: None,
        ndi_available: None,
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    let healthy_json = to_json(&ServerMessage::OperatorState { view: healthy }).unwrap();
    assert_eq!(
        healthy_json,
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"output_health":{"held":false}}}"#
    );
    // The distinction the whole seam rests on: "healthy" and "cannot say" must not produce
    // the same bytes, or a client cannot tell a working output from an unreported one.
    assert!(
        healthy_json.contains("output_health"),
        "a host that CAN report health must always say so, even when the news is good"
    );

    // The outputs/displays wire surface (batch 7aa): pinned serialize-side; the
    // operator webview reads these exact field names.
    let view = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![selahcue_lan::protocol::OutputStatusView {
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
        displays: vec![selahcue_lan::protocol::DisplayView {
            key: "Projector|1920x1080".into(),
            name: "Projector".into(),
            width: 1920,
            height: 1080,
        }],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"outputs":[{"role":"main","display":"Projector","width":1920,"height":1080,"assigned":true,"assigned_key":"Projector|1920x1080"}],"displays":[{"key":"Projector|1920x1080","name":"Projector","width":1920,"height":1080}]}}"#
    );

    // The theme wire surface (S8-3b): the SetTheme command + a view carrying the
    // active theme + offered themes. Pinned serialize-side; the Dart test mirrors
    // BOTH strings exactly.
    assert_eq!(
        to_json(&Command::SetTheme {
            name: "high-contrast".into()
        })
        .unwrap(),
        r#"{"cmd":"set_theme","name":"high-contrast"}"#
    );
    let themed = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: "lower-third".into(),
        themes: vec![
            "classic".into(),
            "high-contrast".into(),
            "lower-third".into(),
        ],
        saved_themes: vec![],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view: themed }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"theme":"lower-third","themes":["classic","high-contrast","lower-third"]}}"#
    );
    // The saved-theme LIBRARY (86ajq4xmy) on the wire: when non-empty it serializes
    // as `saved_themes: [{name, theme_json}]`. Pinned serialize-side; the Theme
    // Designer parses these exact field names to list + load the library.
    let library = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![selahcue_lan::protocol::SavedThemeView {
            name: "Sermon Bold".into(),
            theme_json: r#"{"background":{"r":1,"g":2,"b":3,"a":255}}"#.into(),
        }],
        screen_themes: vec![],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view: library }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"saved_themes":[{"name":"Sermon Bold","theme_json":"{\"background\":{\"r\":1,\"g\":2,\"b\":3,\"a\":255}}"}]}}"#
    );
    // The per-SCREEN theme map (86ajq321k) on the wire: when non-empty it serializes as
    // `screen_themes: [{screen, theme}]`. Pinned serialize-side; the Screens page parses
    // these exact field names to show a distinct theme per screen.
    let screens = selahcue_lan::protocol::OperatorStateView {
        plan_name: "Sunday".into(),
        items: vec![],
        live_index: None,
        staged_index: None,
        blackout: false,
        timer: None,
        staged_scripture: None,
        live_scripture: None,
        live_free_text: None,
        live_authored_id: None,
        cleared_layers: vec![],
        outputs: vec![],
        displays: vec![],
        translations: vec![],
        theme: String::new(),
        themes: vec![],
        saved_themes: vec![],
        screen_themes: vec![
            selahcue_lan::protocol::ScreenThemeView {
                screen: "main".into(),
                theme: "classic".into(),
            },
            selahcue_lan::protocol::ScreenThemeView {
                screen: "lower-third".into(),
                theme: "lower-third".into(),
            },
        ],
        screens: vec![],
        transcript: vec![],
        partial_transcript: None,
        transcript_storage_health: None,
        stage_template: String::new(),
        stage_message: None,
        output_health: None,
        storage: None,
        session: None,
        ndi_available: None,
        detections: vec![],
        summary: None,
        // Publish/hand-off (FR-006) + starter templates (FR-005) absent: the pinned
        // bytes below are UNCHANGED, which is the proof these fields are additive.
        viewer: None,
        publish: None,
        plan_templates: vec![],
        timers: vec![],
    };
    assert_eq!(
        to_json(&ServerMessage::OperatorState { view: screens }).unwrap(),
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"screen_themes":[{"screen":"main","theme":"classic"},{"screen":"lower-third","theme":"lower-third"}]}}"#
    );
    // The output-config commands, pinned like every other command.
    assert_eq!(
        to_json(&Command::AdjustTimer { delta_secs: -60 }).unwrap(),
        r#"{"cmd":"adjust_timer","delta_secs":-60}"#
    );
    assert_eq!(
        to_json(&Command::IdentifyOutputs).unwrap(),
        r#"{"cmd":"identify_outputs"}"#
    );
    assert_eq!(
        to_json(&Command::AssignOutput {
            role: "stage".into(),
            display_key: "Projector|1920x1080".into()
        })
        .unwrap(),
        r#"{"cmd":"assign_output","role":"stage","display_key":"Projector|1920x1080"}"#
    );

    let req = Request::new(7, Command::SelectItem { item_id: 3 });
    assert_eq!(
        to_json(&req).unwrap(),
        r#"{"v":2,"request_id":7,"command":{"cmd":"select_item","item_id":3}}"#
    );

    // Every command the mobile app sends, pinned on THIS side too (symmetric with
    // the Dart `command shapes are internally tagged` test).
    assert_eq!(to_json(&Command::Next).unwrap(), r#"{"cmd":"next"}"#);
    assert_eq!(
        to_json(&Command::Previous).unwrap(),
        r#"{"cmd":"previous"}"#
    );
    assert_eq!(to_json(&Command::GoLive).unwrap(), r#"{"cmd":"go_live"}"#);
    assert_eq!(to_json(&Command::Clear).unwrap(), r#"{"cmd":"clear"}"#);
    assert_eq!(
        to_json(&Command::Blackout { on: true }).unwrap(),
        r#"{"cmd":"blackout","on":true}"#
    );
    assert_eq!(
        to_json(&Command::StartTimer { seconds: 300 }).unwrap(),
        r#"{"cmd":"start_timer","seconds":300}"#
    );
    assert_eq!(
        to_json(&Command::StopTimer).unwrap(),
        r#"{"cmd":"stop_timer"}"#
    );
    assert_eq!(
        to_json(&Command::PauseTimer).unwrap(),
        r#"{"cmd":"pause_timer"}"#
    );
    assert_eq!(
        to_json(&Command::ResumeTimer).unwrap(),
        r#"{"cmd":"resume_timer"}"#
    );
    assert_eq!(
        to_json(&Command::GetOperatorState).unwrap(),
        r#"{"cmd":"get_operator_state"}"#
    );
    // The chapter-fetch command (batch 7al refine) — the Dart client sends THESE
    // exact shapes; translation is skip-if-none.
    assert_eq!(
        to_json(&Command::GetChapter {
            reference: "Romans 8".into(),
            translation: None,
        })
        .unwrap(),
        r#"{"cmd":"get_chapter","reference":"Romans 8"}"#
    );
    assert_eq!(
        to_json(&Command::GetChapter {
            reference: "Romans 8".into(),
            translation: Some("WEB".into()),
        })
        .unwrap(),
        r#"{"cmd":"get_chapter","reference":"Romans 8","translation":"WEB"}"#
    );
    // The chapter reply the Dart client parses — verses + neighbour refs.
    assert_eq!(
        to_json(&ServerMessage::Chapter {
            book_name: "Romans".into(),
            chapter: 8,
            translation: "KJV".into(),
            verses: vec![VerseView {
                number: 28,
                text: "And we know…".into(),
            }],
            prev_ref: Some("Romans 7".into()),
            next_ref: Some("Romans 9".into()),
        })
        .unwrap(),
        r#"{"event":"chapter","book_name":"Romans","chapter":8,"translation":"KJV","verses":[{"number":28,"text":"And we know…"}],"prev_ref":"Romans 7","next_ref":"Romans 9"}"#
    );

    let granted: PairResponse = selahcue_lan::protocol::from_json(
        r#"{"pair":"granted","device_id":"dev-9","token":"t9","role":"producer"}"#,
    )
    .unwrap();
    assert!(matches!(granted, PairResponse::Granted { .. }));

    let denied: ServerMessage = selahcue_lan::protocol::from_json(
        r#"{"event":"denied","request_id":7,"reason":"forbidden"}"#,
    )
    .unwrap();
    assert!(matches!(
        denied,
        ServerMessage::Denied {
            request_id: 7,
            reason: DenyReason::Forbidden
        }
    ));

    let state: ServerMessage = selahcue_lan::protocol::from_json(
        r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[{"id":1,"kind":"song","title":"Opening","is_live":true,"is_staged":false}],"live_index":0,"staged_index":null,"blackout":false,"timer":{"remaining_secs":90,"elapsed_secs":30,"time_up":false,"warn":false,"running":true}}}"#,
    )
    .unwrap();
    match state {
        ServerMessage::OperatorState { view } => {
            assert_eq!(view.plan_name, "Sunday");
            assert_eq!(view.items.len(), 1);
            assert_eq!(view.timer.unwrap().remaining_secs, Some(90));
        }
        other => panic!("expected operator_state, got {other:?}"),
    }
}

#[test]
fn timer_snapshot_total_secs_is_a_pinned_wire_shape_for_reset_and_time_up() {
    // MOB-009: the mobile `Reset` control composes the EXISTING `start_timer` command with the
    // host's own `total_secs` (rather than a new `reset_timer` command) — exactly how the
    // desktop operator console's own Reset button already works (`selahcue-operator/dist/
    // app.js`'s `timer-reset` handler). `total_secs`/`paused` landed with the Design 2.0
    // operator console (desktop-only at the time) and were never mirrored into the Dart
    // client's `TimerSnapshot` or into this pinned fixture; this test (and its Dart twin in
    // `protocol_test.dart`) close that gap so a field the desktop has reported for a while is
    // now contract-locked for the client that has started reading it.
    use selahcue_lan::protocol::TimerSnapshot;

    // to_json: the POPULATED shape. `paused` is skip-if-false, so it stays absent here.
    assert_eq!(
        to_json(&TimerSnapshot {
            remaining_secs: Some(90),
            elapsed_secs: 30,
            time_up: false,
            warn: false,
            running: true,
            paused: false,
            total_secs: Some(300),
        })
        .unwrap(),
        r#"{"remaining_secs":90,"elapsed_secs":30,"time_up":false,"warn":false,"running":true,"total_secs":300}"#
    );
    // Paused mid-countdown: `paused` now serializes too (skip-if-false only omits it when
    // false — it is not "omitted therefore assumed false").
    assert_eq!(
        to_json(&TimerSnapshot {
            remaining_secs: Some(90),
            elapsed_secs: 30,
            time_up: false,
            warn: false,
            running: false,
            paused: true,
            total_secs: Some(300),
        })
        .unwrap(),
        r#"{"remaining_secs":90,"elapsed_secs":30,"time_up":false,"warn":false,"running":false,"paused":true,"total_secs":300}"#
    );

    // The SAME string the Dart `TimerSnapshot.fromJson` test parses
    // (`operator_state timer parses total_secs for Reset (Rust fixture)` in
    // `protocol_test.dart`) — this is the fixture Reset actually reads `total_secs` from.
    let fixture = r#"{"event":"operator_state","view":{"plan_name":"Sunday","items":[{"id":1,"kind":"song","title":"Opening","is_live":true,"is_staged":false}],"live_index":0,"staged_index":null,"blackout":false,"timer":{"remaining_secs":90,"elapsed_secs":30,"time_up":false,"warn":false,"running":true,"total_secs":300}}}"#;
    let state: ServerMessage = from_json(fixture).unwrap();
    match state {
        ServerMessage::OperatorState { view } => {
            let timer = view.timer.expect("fixture carries a timer");
            assert_eq!(timer.remaining_secs, Some(90));
            assert_eq!(timer.total_secs, Some(300));
        }
        other => panic!("expected operator_state, got {other:?}"),
    }
}

// --- Songs: additive PlanItemView slide fields + AddItem content (S8-1) ---

#[test]
fn plan_item_view_omits_slide_fields_when_none_keeping_old_fixtures() {
    use selahcue_lan::protocol::PlanItemView;
    // A title-only item serializes EXACTLY as the pre-8a shape (skip-if-none).
    let title_only = PlanItemView {
        id: 1,
        kind: "scripture".into(),
        title: "Romans 8:28".into(),
        is_live: false,
        is_staged: true,
        slide_count: None,
        slide_index: None,
        staged_slide_index: None,
        theme: None,
        link: None,
        owner: None,
        planned_secs: None,
    };
    assert_eq!(
        to_json(&title_only).unwrap(),
        r#"{"id":1,"kind":"scripture","title":"Romans 8:28","is_live":false,"is_staged":true}"#,
        "no slide/theme/link/owner/duration fields emitted → byte-identical to a v5 host's item"
    );
    // A multi-slide song emits the two fields.
    let song = PlanItemView {
        id: 2,
        kind: "song".into(),
        title: "Way Maker".into(),
        is_live: true,
        is_staged: false,
        slide_count: Some(6),
        slide_index: Some(2),
        staged_slide_index: None,
        theme: Some("lower-third".into()),
        link: None,
        owner: None,
        planned_secs: None,
    };
    let json = to_json(&song).unwrap();
    assert!(json.contains(r#""theme":"lower-third""#), "{json}");
    assert!(json.contains(r#""slide_count":6"#), "{json}");
    assert!(json.contains(r#""slide_index":2"#), "{json}");
    // Round-trips.
    let back: PlanItemView = from_json(&json).unwrap();
    assert_eq!(back, song);
}

#[test]
fn old_plan_item_json_without_slide_fields_still_parses() {
    use selahcue_lan::protocol::PlanItemView;
    // A pre-8a host's item JSON (no slide fields) must parse via serde(default).
    let v: PlanItemView =
        from_json(r#"{"id":9,"kind":"song","title":"Old","is_live":false,"is_staged":false}"#)
            .unwrap();
    assert_eq!(v.slide_count, None);
    assert_eq!(v.slide_index, None);
}

#[test]
fn add_item_command_carries_optional_song_content() {
    // Without content: identical to the pre-8a AddItem wire form.
    assert_eq!(
        to_json(&Command::AddItem {
            kind: "section".into(),
            title: "Sermon".into(),
            content: None,
        })
        .unwrap(),
        r#"{"cmd":"add_item","kind":"section","title":"Sermon"}"#,
    );
    // With content: the stanza text rides along and round-trips.
    let cmd = Command::AddItem {
        kind: "song".into(),
        title: "Hymn".into(),
        content: Some("v1\n\nv2".into()),
    };
    let back: Command = from_json(&to_json(&cmd).unwrap()).unwrap();
    assert_eq!(back, cmd);
}

// --- Linked content reference on a plan item (ADR-0020 follow-up) ---

#[test]
fn plan_item_view_carries_a_content_link_additively() {
    use selahcue_lan::protocol::{ContentLinkView, PlanItemView};
    // A scripture-linked item emits the nested `link` object (skip-if-none inner fields).
    let scr = PlanItemView {
        id: 3,
        kind: "scripture".into(),
        title: "Romans 8:28-30".into(),
        is_live: false,
        is_staged: false,
        slide_count: None,
        slide_index: None,
        staged_slide_index: None,
        theme: None,
        link: Some(ContentLinkView {
            kind: "scripture".into(),
            reference: Some("Romans 8:28-30".into()),
            translation: Some("WEB".into()),
            verses_per_slide: Some(2),
            id: None,
            slide_count: None,
            verse_numbers: None,
            status: None,
            label: None,
        }),
        owner: None,
        planned_secs: None,
    };
    assert_eq!(
        to_json(&scr).unwrap(),
        r#"{"id":3,"kind":"scripture","title":"Romans 8:28-30","is_live":false,"is_staged":false,"link":{"kind":"scripture","reference":"Romans 8:28-30","translation":"WEB","verses_per_slide":2}}"#,
    );
    assert_eq!(
        from_json::<PlanItemView>(&to_json(&scr).unwrap()).unwrap(),
        scr
    );
    // A deck link carries just kind + id.
    let deck = ContentLinkView {
        kind: "deck".into(),
        reference: None,
        translation: None,
        verses_per_slide: None,
        id: Some(17),
        slide_count: None,
        verse_numbers: None,
        status: None,
        label: None,
    };
    assert_eq!(to_json(&deck).unwrap(), r#"{"kind":"deck","id":17}"#);
}

#[test]
fn plan_item_view_carries_owner_and_duration_additively() {
    use selahcue_lan::protocol::PlanItemView;
    // Unassigned/unplanned → the fields are omitted (byte-stable for an old client).
    let bare = PlanItemView {
        id: 5,
        kind: "song".into(),
        title: "Hymn".into(),
        is_live: false,
        is_staged: false,
        slide_count: None,
        slide_index: None,
        staged_slide_index: None,
        theme: None,
        link: None,
        owner: None,
        planned_secs: None,
    };
    assert_eq!(
        to_json(&bare).unwrap(),
        r#"{"id":5,"kind":"song","title":"Hymn","is_live":false,"is_staged":false}"#,
    );
    // Assigned + planned → both ride along and round-trip.
    let full = PlanItemView {
        id: 6,
        kind: "scripture".into(),
        title: "Call to Worship".into(),
        is_live: false,
        is_staged: true,
        slide_count: None,
        slide_index: None,
        staged_slide_index: None,
        theme: None,
        link: None,
        owner: Some("Grace".into()),
        planned_secs: Some(180),
    };
    let json = to_json(&full).unwrap();
    assert!(json.contains(r#""owner":"Grace""#), "{json}");
    assert!(json.contains(r#""planned_secs":180"#), "{json}");
    assert_eq!(from_json::<PlanItemView>(&json).unwrap(), full);
}

#[test]
fn set_item_content_command_round_trips_and_clears() {
    use selahcue_lan::protocol::ContentLinkView;
    // Setting a deck link.
    let set = Command::SetItemContent {
        item_id: 4,
        link: Some(ContentLinkView {
            kind: "deck".into(),
            reference: None,
            translation: None,
            verses_per_slide: None,
            id: Some(17),
            slide_count: None,
            verse_numbers: None,
            status: None,
            label: None,
        }),
    };
    assert_eq!(
        to_json(&set).unwrap(),
        r#"{"cmd":"set_item_content","item_id":4,"link":{"kind":"deck","id":17}}"#,
    );
    assert_eq!(from_json::<Command>(&to_json(&set).unwrap()).unwrap(), set);
    // Clearing a link omits the `link` key entirely.
    let clear = Command::SetItemContent {
        item_id: 4,
        link: None,
    };
    assert_eq!(
        to_json(&clear).unwrap(),
        r#"{"cmd":"set_item_content","item_id":4}"#,
    );
    assert_eq!(
        from_json::<Command>(&to_json(&clear).unwrap()).unwrap(),
        clear
    );
}

#[test]
fn set_item_owner_and_duration_commands_round_trip_and_clear() {
    // Owner: set carries the string; clear omits the key.
    let set_owner = Command::SetItemOwner {
        item_id: 4,
        owner: Some("Grace".into()),
    };
    assert_eq!(
        to_json(&set_owner).unwrap(),
        r#"{"cmd":"set_item_owner","item_id":4,"owner":"Grace"}"#,
    );
    assert_eq!(
        from_json::<Command>(&to_json(&set_owner).unwrap()).unwrap(),
        set_owner
    );
    assert_eq!(
        to_json(&Command::SetItemOwner {
            item_id: 4,
            owner: None,
        })
        .unwrap(),
        r#"{"cmd":"set_item_owner","item_id":4}"#,
    );
    // Duration: set carries the seconds; clear omits the key.
    let set_dur = Command::SetItemDuration {
        item_id: 7,
        secs: Some(240),
    };
    assert_eq!(
        to_json(&set_dur).unwrap(),
        r#"{"cmd":"set_item_duration","item_id":7,"secs":240}"#,
    );
    assert_eq!(
        from_json::<Command>(&to_json(&set_dur).unwrap()).unwrap(),
        set_dur
    );
    assert_eq!(
        to_json(&Command::SetItemDuration {
            item_id: 7,
            secs: None,
        })
        .unwrap(),
        r#"{"cmd":"set_item_duration","item_id":7}"#,
    );
}

#[test]
fn set_ndi_output_round_trips_and_is_additive() {
    // NDI output config: the command round-trips with a stable snake_case tag; additive
    // (VERSION unchanged, a new tag not in any pinned fixture).
    assert_eq!(
        to_json(&Command::SetNdiOutput {
            screen: "stream".into(),
            name: "SelahCue Program".into(),
            enabled: true,
        })
        .unwrap(),
        r#"{"cmd":"set_ndi_output","screen":"stream","name":"SelahCue Program","enabled":true}"#
    );
    let cmd = Command::SetNdiOutput {
        screen: "stream-2".into(),
        name: "".into(),
        enabled: false,
    };
    assert_eq!(from_json::<Command>(&to_json(&cmd).unwrap()).unwrap(), cmd);

    // The NDI fields on OutputConfigView are additive: default (off/empty) is skipped, a
    // configured NDI output is carried.
    let mut cfg = OutputConfigView::default();
    assert!(
        !to_json(&cfg).unwrap().contains("ndi_"),
        "default NDI is off the wire"
    );
    cfg.ndi_enabled = true;
    cfg.ndi_name = "Cam 1".into();
    let j = to_json(&cfg).unwrap();
    assert!(
        j.contains(r#""ndi_enabled":true"#) && j.contains(r#""ndi_name":"Cam 1""#),
        "{j}"
    );
    assert_eq!(from_json::<OutputConfigView>(&j).unwrap(), cfg);
    assert_eq!(VERSION, 2);
}

#[test]
fn remote_device_management_wire_is_stable() {
    // Operator→host device-management commands (86ajxer8n). These are operator-only and never sent
    // by the Dart controller, but the operator client depends on these exact tags/fields.
    assert_eq!(
        to_json(&Command::ListRemoteDevices).unwrap(),
        r#"{"cmd":"list_remote_devices"}"#
    );
    assert_eq!(
        to_json(&Command::ApprovePairing {
            device_id: "dev-ab12".into(),
            role: Role::Assistant,
        })
        .unwrap(),
        r#"{"cmd":"approve_pairing","device_id":"dev-ab12","role":"assistant"}"#
    );
    assert_eq!(
        to_json(&Command::DenyPairing {
            device_id: "dev-ab12".into()
        })
        .unwrap(),
        r#"{"cmd":"deny_pairing","device_id":"dev-ab12"}"#
    );
    assert_eq!(
        to_json(&Command::RevokeSession {
            device_id: "dev-ab12".into()
        })
        .unwrap(),
        r#"{"cmd":"revoke_session","device_id":"dev-ab12"}"#
    );
    assert_eq!(
        to_json(&Command::SetSessionRole {
            device_id: "dev-ab12".into(),
            role: Role::Producer,
        })
        .unwrap(),
        r#"{"cmd":"set_session_role","device_id":"dev-ab12","role":"producer"}"#
    );
    assert_eq!(
        to_json(&Command::NewPairingCode).unwrap(),
        r#"{"cmd":"new_pairing_code"}"#
    );

    // Replies round-trip and carry the `event` discriminator.
    let devices = ServerMessage::RemoteDevices {
        devices: vec![RemoteDeviceView {
            device_id: "dev-ab12".into(),
            name: "Booth iPad".into(),
            platform: "iPadOS".into(),
            role: Role::Producer,
            idle_secs: 4,
            pinned: false,
        }],
        pending: vec![RemotePendingView {
            device_id: "dev-cd34".into(),
            name: "Anna's iPhone".into(),
            platform: "iOS".into(),
            fingerprint: "A1 · B2 · C3 · D4".into(),
            waiting_secs: 12,
        }],
    };
    let json = to_json(&devices).unwrap();
    assert!(json.contains(r#""event":"remote_devices""#), "{json}");
    assert_eq!(
        from_json::<ServerMessage>(&json).unwrap(),
        devices,
        "{json}"
    );

    let code = ServerMessage::PairingCode {
        code: "ab12cd34".into(),
        fingerprint: "A1 · B2".into(),
        expires_in_secs: 120,
        uri: Some("selahcue://pair?host=192.168.1.5&port=8443&pin=abcd&code=ab12cd34".into()),
    };
    let cj = to_json(&code).unwrap();
    assert!(cj.contains(r#""event":"pairing_code""#), "{cj}");
    assert_eq!(from_json::<ServerMessage>(&cj).unwrap(), code, "{cj}");
    // The `uri` is omitted from the wire when absent (older hosts stay forward-compatible).
    let no_uri = ServerMessage::PairingCode {
        code: "ab12cd34".into(),
        fingerprint: "A1 · B2".into(),
        expires_in_secs: 120,
        uri: None,
    };
    let nj = to_json(&no_uri).unwrap();
    assert!(
        !nj.contains("uri"),
        "absent invite must not serialize a uri field: {nj}"
    );
    assert_eq!(from_json::<ServerMessage>(&nj).unwrap(), no_uri, "{nj}");
    assert_eq!(VERSION, 2);
}

// --- Design 2.0 Service Plan builder: link status, label, verse numbers, plan summary ---

#[test]
fn new_content_link_fields_are_omitted_when_unset_and_round_trip_when_set() {
    use selahcue_lan::protocol::ContentLinkView;
    // A healthy deck link is byte-identical to a pre-status host's frame. This is the whole
    // reason `resolved` is the ABSENT case: the common frame must not grow a key.
    let healthy = ContentLinkView {
        kind: "deck".into(),
        reference: None,
        translation: None,
        verses_per_slide: None,
        id: Some(17),
        slide_count: None,
        verse_numbers: None,
        status: None,
        label: None,
    };
    assert_eq!(to_json(&healthy).unwrap(), r#"{"kind":"deck","id":17}"#);

    // A missing deck carries its status AND the name it had when it still existed — without
    // the label there is nothing to put in "X was deleted from the library".
    let gone = ContentLinkView {
        kind: "deck".into(),
        reference: None,
        translation: None,
        verses_per_slide: None,
        id: Some(17),
        slide_count: Some(24),
        verse_numbers: None,
        status: Some("missing".into()),
        label: Some("Sunday Service \u{2014} Aug 4".into()),
    };
    let json = to_json(&gone).unwrap();
    assert_eq!(
        json,
        r#"{"kind":"deck","id":17,"slide_count":24,"status":"missing","label":"Sunday Service — Aug 4"}"#
    );
    assert_eq!(from_json::<ContentLinkView>(&json).unwrap(), gone);

    // `unknown` is a distinct value on the wire, not a synonym for absent. A client that
    // treated the two alike would render an unchecked deck as healthy.
    let unchecked = ContentLinkView {
        status: Some("unknown".into()),
        ..gone.clone()
    };
    assert_ne!(
        to_json(&unchecked).unwrap(),
        to_json(&healthy).unwrap(),
        "an unchecked link must not serialize like a healthy one"
    );
    assert!(to_json(&unchecked)
        .unwrap()
        .contains(r#""status":"unknown""#));

    // Scripture carries the verse-numbers mode.
    let scr = ContentLinkView {
        kind: "scripture".into(),
        reference: Some("Romans 8:28-30".into()),
        translation: Some("WEB".into()),
        verses_per_slide: Some(2),
        id: None,
        slide_count: None,
        verse_numbers: Some("superscript".into()),
        status: None,
        label: None,
    };
    let sj = to_json(&scr).unwrap();
    assert_eq!(
        sj,
        r#"{"kind":"scripture","reference":"Romans 8:28-30","translation":"WEB","verses_per_slide":2,"verse_numbers":"superscript"}"#
    );
    assert_eq!(from_json::<ContentLinkView>(&sj).unwrap(), scr);
}

#[test]
fn plan_summary_is_omitted_when_absent_and_keeps_missing_and_unknown_apart() {
    use selahcue_lan::protocol::PlanSummaryView;
    let s = PlanSummaryView {
        items: 6,
        songs: 2,
        scripture: 1,
        presentations: 1,
        media: 1,
        announcements: 1,
        timers: 0,
        sections: 0,
        assigned: 6,
        missing: 1,
        unknown: 2,
        planned_total_secs: 3192,
        planned_items: 5,
        partial: true,
    };
    let json = to_json(&s).unwrap();
    assert_eq!(from_json::<PlanSummaryView>(&json).unwrap(), s);
    // The two problem totals are separate keys. Collapsing them into one "problems" number
    // would report decks the host never checked as confirmed-missing.
    assert!(json.contains(r#""missing":1"#), "{json}");
    assert!(json.contains(r#""unknown":2"#), "{json}");

    // The completeness flag rides WITH the total. A client rendering `planned_total_secs`
    // without it shows a floor as though it were the whole service.
    assert!(json.contains(r#""partial":true"#), "{json}");
    assert!(
        json.contains(r#""planned_items":5"#),
        "the contributing count travels with the total, so a client can say 5 of 6: {json}"
    );

    // A COMPLETE total omits the flag entirely (skip-if-false), which is also what an empty
    // plan produces — nothing is missing from a total of nothing.
    let complete = to_json(&PlanSummaryView {
        partial: false,
        ..s
    })
    .unwrap();
    assert!(
        !complete.contains("partial"),
        "a complete total must not emit the key at all: {complete}"
    );

    // An older host omits the whole object rather than sending a zeroed one — a zeroed summary
    // would read as "checked, nothing wrong", which is a different claim from "not reported".
    let default_state = to_json(&PlanSummaryView::default()).unwrap();
    assert!(
        default_state.contains(r#""items":0"#),
        "a present-but-empty summary is still explicit: {default_state}"
    );
}

#[test]
fn plan_publish_and_lifecycle_commands_have_a_pinned_wire_shape() {
    // Pins the command names and field names the operator shell and any future cross-language
    // client send for FR-006 / FR-005. Pinned from the day they ship rather than after something
    // starts depending on them — the Dart client does not send these today, so nothing else would
    // catch a rename.
    use selahcue_lan::protocol::{to_json, ImportItemView};

    assert_eq!(
        to_json(&Command::PublishPlan).unwrap(),
        r#"{"cmd":"publish_plan"}"#
    );
    assert_eq!(
        to_json(&Command::NewPlan {
            name: "Sunday 2nd Service".into()
        })
        .unwrap(),
        r#"{"cmd":"new_plan","name":"Sunday 2nd Service"}"#
    );
    assert_eq!(
        to_json(&Command::TemplatePlan {
            template: "sunday-morning".into(),
            name: "Sunday 2nd Service".into()
        })
        .unwrap(),
        r#"{"cmd":"template_plan","template":"sunday-morning","name":"Sunday 2nd Service"}"#
    );
    assert_eq!(
        to_json(&Command::DuplicatePlan {
            name: "Sunday (copy)".into()
        })
        .unwrap(),
        r#"{"cmd":"duplicate_plan","name":"Sunday (copy)"}"#
    );
    // A minimal import row omits the two optional fields entirely (skip-if-none), so the common
    // frame stays compact.
    assert_eq!(
        to_json(&Command::ImportPlan {
            name: "Imported".into(),
            items: vec![ImportItemView {
                kind: "song".into(),
                title: "Opening".into(),
                owner: None,
                planned_secs: None,
            }]
        })
        .unwrap(),
        r#"{"cmd":"import_plan","name":"Imported","items":[{"kind":"song","title":"Opening"}]}"#
    );
    // With them present they append LAST, in declaration order.
    assert_eq!(
        to_json(&Command::ImportPlan {
            name: "Imported".into(),
            items: vec![ImportItemView {
                kind: "song".into(),
                title: "Opening".into(),
                owner: Some("Ada".into()),
                planned_secs: Some(300),
            }]
        })
        .unwrap(),
        r#"{"cmd":"import_plan","name":"Imported","items":[{"kind":"song","title":"Opening","owner":"Ada","planned_secs":300}]}"#
    );
}

#[test]
fn service_plan_resilience_commands_have_a_pinned_wire_shape() {
    // Ticket 86ajy0hxg: item Undo/Redo, autosave slots + restore, and crash-loop Resume/
    // StartClean. All additive — none of these are commands any existing client sends today,
    // so nothing else would catch a rename; pinned from the day they ship, mirroring the plan
    // lifecycle commands' own test just above.
    use selahcue_lan::protocol::{to_json, AutosaveSlotView};

    assert_eq!(
        to_json(&Command::UndoPlan).unwrap(),
        r#"{"cmd":"undo_plan"}"#
    );
    assert_eq!(
        to_json(&Command::RedoPlan).unwrap(),
        r#"{"cmd":"redo_plan"}"#
    );
    assert_eq!(
        to_json(&Command::ListAutosaveSlots).unwrap(),
        r#"{"cmd":"list_autosave_slots"}"#
    );
    assert_eq!(
        to_json(&Command::RestoreAutosave { slot: 7 }).unwrap(),
        r#"{"cmd":"restore_autosave","slot":7}"#
    );
    assert_eq!(to_json(&Command::Resume).unwrap(), r#"{"cmd":"resume"}"#);
    assert_eq!(
        to_json(&Command::StartClean).unwrap(),
        r#"{"cmd":"start_clean"}"#
    );

    // AutosaveSlotView: `label` is skip-if-none, so a minimal (automatic, unlabelled) slot
    // stays compact.
    assert_eq!(
        to_json(&AutosaveSlotView {
            slot: 7,
            saved_at_ms: 1_700_000_000_000,
            label: None
        })
        .unwrap(),
        r#"{"slot":7,"saved_at_ms":1700000000000}"#
    );
    // With a label present it appends LAST.
    assert_eq!(
        to_json(&AutosaveSlotView {
            slot: 7,
            saved_at_ms: 1_700_000_000_000,
            label: Some("before sermon".into())
        })
        .unwrap(),
        r#"{"slot":7,"saved_at_ms":1700000000000,"label":"before sermon"}"#
    );
}

/// A plan-bundle document row with every optional field set.
fn plan_bundle_row() -> selahcue_lan::protocol::PlanDocumentItemView {
    selahcue_lan::protocol::PlanDocumentItemView {
        kind: "slide_group".into(),
        title: "Nativity".into(),
        planned_secs: Some(300),
        owner: Some("Ama".into()),
        theme: Some("song-center".into()),
        lyrics: Some("Silent night".into()),
        link: Some(selahcue_lan::protocol::ContentLinkView {
            kind: "deck".into(),
            reference: None,
            translation: None,
            verses_per_slide: None,
            id: Some(0),
            slide_count: Some(5),
            verse_numbers: None,
            status: None,
            label: Some("Nativity".into()),
        }),
    }
}

/// A plan-bundle document row with no optional field.
fn plan_bundle_bare_row() -> selahcue_lan::protocol::PlanDocumentItemView {
    selahcue_lan::protocol::PlanDocumentItemView {
        kind: "section".into(),
        title: "Welcome".into(),
        planned_secs: None,
        owner: None,
        theme: None,
        lyrics: None,
        link: None,
    }
}

#[test]
fn plan_bundle_commands_and_messages_have_a_pinned_wire_shape() {
    // 86ak0qn15 (FR-139): additive commands and a reply no existing client sends, pinned from the
    // day they ship so a rename cannot go unnoticed (the Flutter controller does not use them).
    use selahcue_lan::protocol::{from_json, to_json};
    let pin_cmd = |c: Command, json: &str| {
        assert_eq!(to_json(&c).unwrap(), json);
        assert_eq!(from_json::<Command>(json).unwrap(), c);
    };
    pin_cmd(
        Command::ExportPlan { from: 40 },
        r#"{"cmd":"export_plan","from":40}"#,
    );
    pin_cmd(
        Command::BeginPlanBundleImport {
            import_id: 9,
            name: "Christmas Eve".into(),
            total: 3,
        },
        r#"{"cmd":"begin_plan_bundle_import","import_id":9,"name":"Christmas Eve","total":3}"#,
    );
    pin_cmd(
        Command::AppendPlanBundleItems {
            import_id: 9,
            items: vec![plan_bundle_row(), plan_bundle_bare_row()],
        },
        concat!(
            r#"{"cmd":"append_plan_bundle_items","import_id":9,"items":["#,
            r#"{"kind":"slide_group","title":"Nativity","planned_secs":300,"owner":"Ama","#,
            r#""theme":"song-center","lyrics":"Silent night","#,
            r#""link":{"kind":"deck","id":0,"slide_count":5,"label":"Nativity"}},"#,
            r#"{"kind":"section","title":"Welcome"}]}"#
        ),
    );
    pin_cmd(
        Command::CommitPlanBundleImport { import_id: 9 },
        r#"{"cmd":"commit_plan_bundle_import","import_id":9}"#,
    );
    // The export page: name, revision, total and from always present, so a client can check
    // every page belongs to the same plan.
    let page = ServerMessage::PlanDocument {
        name: "Christmas Eve".into(),
        revision: 7,
        total: 2,
        from: 1,
        items: vec![plan_bundle_bare_row()],
    };
    let json = concat!(
        r#"{"event":"plan_document","name":"Christmas Eve","revision":7,"total":2,"from":1,"#,
        r#""items":[{"kind":"section","title":"Welcome"}]}"#
    );
    assert_eq!(to_json(&page).unwrap(), json);
    assert_eq!(from_json::<ServerMessage>(json).unwrap(), page);
    // A page cap is never above the frame cap a link can carry (also asserted against
    // `MAX_MESSAGE_BYTES` itself in the crate root, with the `server` feature).
    const _: () = assert!(selahcue_lan::protocol::MAX_PLAN_DOCUMENT_PAGE_BYTES <= 64 * 1024);
}

#[test]
fn scripture_recall_commands_have_a_pinned_wire_shape() {
    // 86ak0qn2u (FR-031): additive commands no existing client sends, pinned from the day they
    // ship so a rename cannot go unnoticed.
    use selahcue_lan::protocol::{to_json, ScriptureRecallView};

    assert_eq!(
        to_json(&Command::ListScriptureRecall).unwrap(),
        r#"{"cmd":"list_scripture_recall"}"#
    );
    assert_eq!(
        to_json(&Command::AddScriptureFavourite {
            reference: "Romans 8:28".into(),
            translation: "KJV".into()
        })
        .unwrap(),
        r#"{"cmd":"add_scripture_favourite","reference":"Romans 8:28","translation":"KJV"}"#
    );
    assert_eq!(
        to_json(&Command::RemoveScriptureFavourite { id: 3 }).unwrap(),
        r#"{"cmd":"remove_scripture_favourite","id":3}"#
    );
    assert_eq!(
        to_json(&Command::MoveScriptureFavourite { id: 3, to_index: 1 }).unwrap(),
        r#"{"cmd":"move_scripture_favourite","id":3,"to_index":1}"#
    );
    assert_eq!(
        to_json(&Command::ClearScriptureHistory).unwrap(),
        r#"{"cmd":"clear_scripture_history"}"#
    );
    // A favourite that re-stages normally carries neither optional field.
    let fav = ScriptureRecallView {
        id: 2,
        reference: "Psalm 23:1".into(),
        translation: "KJV".into(),
        presented_at_ms: None,
        unavailable: None,
    };
    assert_eq!(
        to_json(&fav).unwrap(),
        r#"{"id":2,"reference":"Psalm 23:1","translation":"KJV"}"#
    );
    let hist = ScriptureRecallView {
        id: 9,
        reference: "John 3:16".into(),
        translation: "ASV".into(),
        presented_at_ms: Some(1_700_000_000_000),
        unavailable: Some("ASV is not installed".into()),
    };
    assert_eq!(
        to_json(&ServerMessage::ScriptureRecall {
            history: vec![hist],
            favourites: vec![fav],
        })
        .unwrap(),
        concat!(
            r#"{"event":"scripture_recall","history":[{"id":9,"reference":"John 3:16","#,
            r#""translation":"ASV","presented_at_ms":1700000000000,"#,
            r#""unavailable":"ASV is not installed"}],"#,
            r#""favourites":[{"id":2,"reference":"Psalm 23:1","translation":"KJV"}]}"#
        )
    );
}

#[test]
fn the_publish_viewer_and_template_view_fields_have_a_pinned_wire_shape() {
    // The fixture in `wire_fixtures_are_stable_for_cross_language_clients` is the proof that
    // these fields are ADDITIVE: it still produces byte-identical JSON with all three absent.
    // This pins the POPULATED shape, so the field names a client reads are contract-locked now
    // rather than after a client starts depending on them.
    use selahcue_lan::protocol::{to_json, PlanTemplateView, PublishStateView, ViewerView};
    use selahcue_lan::Role;

    // A view-only session: `can_edit` is reported as the HOST's verdict, so no client has to
    // re-derive it from `role`.
    assert_eq!(
        to_json(&ViewerView::for_role(Role::Viewer)).unwrap(),
        r#"{"role":"viewer","can_edit":false}"#
    );
    assert_eq!(
        to_json(&ViewerView::for_role(Role::Operator)).unwrap(),
        r#"{"role":"operator","can_edit":true}"#
    );

    // A draft: never published, so no baseline, no version, and — critically — no badge.
    assert_eq!(
        to_json(&PublishStateView {
            revision: 3,
            published_revision: None,
            version: 0,
            changed: false,
        })
        .unwrap(),
        r#"{"revision":3}"#
    );
    // Published and since edited: the badge state the "Plan updated · Review changes" frame reads.
    assert_eq!(
        to_json(&PublishStateView {
            revision: 7,
            published_revision: Some(5),
            version: 4,
            changed: true,
        })
        .unwrap(),
        r#"{"revision":7,"published_revision":5,"version":4,"changed":true}"#
    );
    // Touched but not different — revisions apart, no badge. A client must render this as
    // published-and-clean, not as a change to review.
    assert_eq!(
        to_json(&PublishStateView {
            revision: 7,
            published_revision: Some(5),
            version: 4,
            changed: false,
        })
        .unwrap(),
        r#"{"revision":7,"published_revision":5,"version":4}"#
    );

    assert_eq!(
        to_json(&PlanTemplateView {
            id: "sunday-morning".into(),
            name: "Sunday Morning".into(),
            items: 5,
        })
        .unwrap(),
        r#"{"id":"sunday-morning","name":"Sunday Morning","items":5}"#
    );
}

// --- FR-082: `ServerMessage::kind()` is a payload-free label (17tnw2axppb) ---

/// The number of `ServerMessage` variants, tied to the enum by the exhaustive, wildcard-free
/// `match` in [`variant_index`]: adding a variant stops this file compiling until it has an arm;
/// bump this with it, and [`every_server_message_with_marker`] then refuses to build until its
/// sample list has an entry for the new variant too.
const VARIANT_COUNT: usize = 18;

fn variant_index(m: &ServerMessage) -> usize {
    match m {
        ServerMessage::Ack { .. } => 0,
        ServerMessage::Denied { .. } => 1,
        ServerMessage::State { .. } => 2,
        ServerMessage::ScriptureResults { .. } => 3,
        ServerMessage::Chapter { .. } => 4,
        ServerMessage::OperatorState { .. } => 5,
        ServerMessage::ConsoleThumbnails { .. } => 6,
        ServerMessage::ScreenFrame { .. } => 7,
        ServerMessage::RemoteDevices { .. } => 8,
        ServerMessage::PairingCode { .. } => 9,
        ServerMessage::ActiveTranscriptId { .. } => 10,
        ServerMessage::SermonNoteDraft { .. } => 11,
        ServerMessage::SermonNoteRegenerationState { .. } => 12,
        ServerMessage::AutosaveSlots { .. } => 13,
        ServerMessage::Error { .. } => 14,
        ServerMessage::ScriptureRecall { .. } => 15,
        ServerMessage::TranscriptsMerged { .. } => 16,
        ServerMessage::PlanDocument { .. } => 17,
    }
}

/// One sample of EVERY `ServerMessage` variant, each carrying a recognisable marker in every
/// free-text field it has. Panics unless the list holds exactly one sample per variant.
fn every_server_message_with_marker(marker: &str) -> Vec<ServerMessage> {
    use selahcue_lan::protocol::{
        AutosaveSlotView, ScriptureHitView, ScriptureRecallView, SermonNoteDraftView,
        ServerMessage as M,
    };
    let draft = SermonNoteDraftView {
        title: format!("{marker}-title"),
        summary: Some(format!("{marker}-summary")),
        sections_json: format!(r#"[{{"heading":"{marker}"}}]"#),
        scriptures_json: "[]".into(),
        ai_generated: true,
        disclosure: Some(format!("{marker}-disclosure")),
        provider: format!("{marker}-provider"),
        model: Some(format!("{marker}-model")),
        created_at_ms: 1,
        edited_at_ms: 2,
    };
    // `OperatorState` is built from the wire JSON (its view has ~30 fields, all but four
    // defaulted) with the live transcript, partial transcript and a detection planted in it.
    let operator_state: ServerMessage = from_json(&format!(
        r#"{{"event":"operator_state","view":{{"plan_name":"{marker}-plan","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null,"transcript":[{{"id":0,"start_ms":0,"end_ms":1,"text":"{marker}-transcript"}}],"partial_transcript":"{marker}-partial","detections":[{{"id":1,"reference":"{marker}-ref","text":"{marker}-detection"}}]}}}}"#
    ))
    .unwrap();
    let samples = vec![
        M::Ack { request_id: 1 },
        M::Denied {
            request_id: 2,
            reason: DenyReason::Forbidden,
        },
        M::State {
            live_item: Some(5),
            blackout: false,
        },
        M::ScriptureResults {
            query: format!("{marker}-query"),
            references: vec![format!("{marker}-reference")],
            hits: vec![ScriptureHitView {
                reference: format!("{marker}-hit-ref"),
                text: format!("{marker}-hit-text"),
            }],
        },
        M::Chapter {
            book_name: format!("{marker}-book"),
            chapter: 1,
            translation: "KJV".into(),
            verses: vec![VerseView {
                number: 1,
                text: format!("{marker}-verse"),
            }],
            prev_ref: None,
            next_ref: None,
        },
        operator_state,
        M::ConsoleThumbnails {
            preview: Some(ThumbView::from_rgba(1, 1, &[1, 2, 3, 4])),
            live: None,
        },
        M::ScreenFrame {
            screen: format!("{marker}-screen"),
            frame: None,
        },
        M::RemoteDevices {
            devices: vec![RemoteDeviceView {
                device_id: format!("{marker}-device"),
                name: format!("{marker}-name"),
                platform: "iOS".into(),
                role: Role::Viewer,
                idle_secs: 0,
                pinned: false,
            }],
            pending: vec![],
        },
        M::PairingCode {
            code: format!("{marker}-code"),
            fingerprint: format!("{marker}-fingerprint"),
            expires_in_secs: 120,
            uri: Some(format!("selahcue://pair?code={marker}")),
        },
        M::ActiveTranscriptId {
            transcript_id: Some(7),
        },
        M::SermonNoteDraft {
            transcript_id: 7,
            draft: Some(draft.clone()),
        },
        M::SermonNoteRegenerationState {
            transcript_id: 7,
            current: Some(draft.clone()),
            pending: Some(draft),
        },
        M::AutosaveSlots {
            slots: vec![AutosaveSlotView {
                slot: 1,
                saved_at_ms: 1,
                label: Some(format!("{marker}-label")),
            }],
        },
        M::Error {
            message: format!("{marker}-error"),
        },
        M::TranscriptsMerged {
            transcript_id: 7,
            gap_ms: 30_000,
            moved_segments: 2,
            discarded_note: true,
        },
        M::PlanDocument {
            name: format!("{marker}-plan"),
            revision: 3,
            total: 1,
            from: 0,
            items: vec![selahcue_lan::protocol::PlanDocumentItemView {
                kind: "song".into(),
                title: format!("{marker}-title"),
                planned_secs: None,
                owner: Some(format!("{marker}-owner")),
                theme: None,
                lyrics: Some(format!("{marker}-lyrics")),
                link: None,
            }],
        },
        M::ScriptureRecall {
            history: vec![ScriptureRecallView {
                id: 1,
                reference: format!("{marker}-history-ref"),
                translation: format!("{marker}-history-tr"),
                presented_at_ms: Some(1),
                unavailable: Some(format!("{marker}-history-why")),
            }],
            favourites: vec![ScriptureRecallView {
                id: 2,
                reference: format!("{marker}-fav-ref"),
                translation: format!("{marker}-fav-tr"),
                presented_at_ms: None,
                unavailable: Some(format!("{marker}-fav-why")),
            }],
        },
    ];
    let mut seen = [0usize; VARIANT_COUNT];
    for m in &samples {
        seen[variant_index(m)] += 1;
    }
    assert_eq!(
        seen, [1; VARIANT_COUNT],
        "exactly one sample per ServerMessage variant"
    );
    samples
}

/// `kind()` must be exactly the `event` tag the variant serializes under, for EVERY variant:
/// a stable, human-meaningful label that matches the wire spelling the docs and logs already
/// use. (A wrong or copy-pasted arm, e.g. `Chapter` labelled `"state"`, fails here.)
#[test]
fn server_message_kind_is_the_wire_event_tag_for_every_variant() {
    let msgs = every_server_message_with_marker("MARK");
    // One sample per variant (enforced by the builder against the exhaustive `variant_index`).
    assert_eq!(msgs.len(), VARIANT_COUNT);

    let mut seen = std::collections::BTreeSet::new();
    for m in &msgs {
        let json = to_json(m).unwrap();
        let expected_prefix = format!(r#"{{"event":"{}""#, m.kind());
        assert!(
            json.starts_with(&expected_prefix),
            "kind() {:?} is not the wire event tag of {json}",
            m.kind()
        );
        assert!(seen.insert(m.kind()), "duplicate label {}", m.kind());
    }
}

/// Labels are plain lower_snake_case identifiers: no spaces, quotes, braces, digits or other
/// punctuation that a formatted payload (or a `Debug` dump) would introduce. (That a label cannot
/// carry payload TEXT is already guaranteed by `kind()` returning `&'static str`; this pins its
/// shape so a future "helpful" arm cannot return something formatted-looking.)
#[test]
fn server_message_kind_labels_are_plain_snake_case_identifiers() {
    for m in every_server_message_with_marker("SECRET-MARK") {
        let label = m.kind();
        assert!(!label.is_empty());
        assert!(
            label.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "label {label:?} is not a plain snake_case identifier"
        );
    }
}

#[test]
fn transcript_storage_health_is_additive_and_unknown_on_old_hosts() {
    use selahcue_lan::protocol::{OperatorStateView, TranscriptStorageHealthView};
    let old = r#"{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null}"#;
    let mut view: OperatorStateView = serde_json::from_str(old).unwrap();
    assert!(view.transcript_storage_health.is_none());
    view.transcript_storage_health = Some(TranscriptStorageHealthView {
        available: false,
        pending_segments: 64,
        dropped_segments: 1,
        truncated_segments: 2,
    });
    let wire = serde_json::to_value(&view).unwrap();
    assert_eq!(
        wire["transcript_storage_health"],
        serde_json::json!({
            "available": false, "pending_segments":64, "dropped_segments":1, "truncated_segments":2
        })
    );
    let roundtrip: OperatorStateView = serde_json::from_value(wire).unwrap();
    assert_eq!(
        roundtrip.transcript_storage_health,
        view.transcript_storage_health
    );
}

#[test]
fn operator_state_cleared_layers_is_additive() {
    use selahcue_lan::protocol::OperatorStateView;
    let old = r#"{"plan_name":"Sunday","items":[],"live_index":null,"staged_index":null,"blackout":false,"timer":null}"#;
    let mut view: OperatorStateView = serde_json::from_str(old).unwrap();
    assert!(view.cleared_layers.is_empty());
    let wire = serde_json::to_value(&view).unwrap();
    assert!(
        wire.get("cleared_layers").is_none(),
        "an empty set is omitted so the pinned fixtures stay byte-identical"
    );
    view.cleared_layers = vec!["text".into()];
    let json = serde_json::to_string(&view).unwrap();
    assert!(json.contains(r#""cleared_layers":["text"]"#), "{json}");
    let back: OperatorStateView = serde_json::from_str(&json).unwrap();
    assert_eq!(back.cleared_layers, vec!["text".to_string()]);
}

/// Merging a cut-off transcript into the one before it (17tnw2bm3y3): the command and its reply
/// are operator-console-only (the mobile controller never sends them), pinned here so their wire
/// shape cannot drift silently.
#[test]
fn merge_transcripts_wire_is_stable() {
    assert_eq!(
        to_json(&Command::MergeTranscripts {
            into_transcript_id: 7,
            from_transcript_id: 8,
        })
        .unwrap(),
        r#"{"cmd":"merge_transcripts","into_transcript_id":7,"from_transcript_id":8}"#
    );
    let reply = ServerMessage::TranscriptsMerged {
        transcript_id: 7,
        gap_ms: 30_000,
        moved_segments: 2,
        discarded_note: true,
    };
    let json = to_json(&reply).unwrap();
    assert_eq!(
        json,
        r#"{"event":"transcripts_merged","transcript_id":7,"gap_ms":30000,"moved_segments":2,"discarded_note":true}"#
    );
    assert_eq!(from_json::<ServerMessage>(&json).unwrap(), reply);
    assert_eq!(reply.kind(), "transcripts_merged");
}

/// The timer-collection commands and view (W3) have pinned wire shapes, and the legacy timer
/// commands and an operator view with no timers stay byte-identical (the Dart controller is
/// unchanged: `timers` is skip-if-empty and `state` is skip-if-none).
#[test]
fn timer_collection_wire_shapes_are_pinned_and_additive() {
    use selahcue_lan::protocol::{TimeUpBehaviour, TimerEntryView, TimerSnapshot};
    let cases = [
        (
            Command::CreateTimer {
                name: "Sermon".into(),
            },
            r#"{"cmd":"create_timer","name":"Sermon"}"#,
        ),
        (
            Command::RemoveTimer { timer_id: 3 },
            r#"{"cmd":"remove_timer","timer_id":3}"#,
        ),
        (
            Command::SelectTimer { timer_id: 2 },
            r#"{"cmd":"select_timer","timer_id":2}"#,
        ),
        (
            Command::RenameTimer {
                timer_id: 2,
                name: "Talk".into(),
            },
            r#"{"cmd":"rename_timer","timer_id":2,"name":"Talk"}"#,
        ),
        (
            Command::ConfigureTimer {
                timer_id: 2,
                time_up_message: "Wrap up".into(),
                time_up_behaviour: TimeUpBehaviour::HoldAtZero,
            },
            r#"{"cmd":"configure_timer","timer_id":2,"time_up_message":"Wrap up","time_up_behaviour":"hold_at_zero"}"#,
        ),
    ];
    for (cmd, json) in cases {
        assert_eq!(to_json(&cmd).unwrap(), json);
        assert_eq!(from_json::<Command>(json).unwrap(), cmd);
    }
    for (b, s) in [
        (TimeUpBehaviour::ShowMessage, "\"show_message\""),
        (TimeUpBehaviour::HoldAtZero, "\"hold_at_zero\""),
        (TimeUpBehaviour::CountOver, "\"count_over\""),
    ] {
        assert_eq!(to_json(&b).unwrap(), s);
    }
    assert_eq!(TimeUpBehaviour::default(), TimeUpBehaviour::ShowMessage);

    let idle = TimerEntryView {
        id: 1,
        name: "Sermon".into(),
        time_up_message: "TIME UP".into(),
        time_up_behaviour: TimeUpBehaviour::ShowMessage,
        selected: true,
        state: None,
    };
    let j = to_json(&idle).unwrap();
    assert_eq!(
        j,
        r#"{"id":1,"name":"Sermon","time_up_message":"TIME UP","time_up_behaviour":"show_message","selected":true}"#
    );
    assert_eq!(from_json::<TimerEntryView>(&j).unwrap(), idle);
    let running = TimerEntryView {
        state: Some(TimerSnapshot {
            remaining_secs: Some(10),
            elapsed_secs: 50,
            time_up: false,
            warn: true,
            running: true,
            paused: false,
            total_secs: Some(60),
        }),
        ..idle
    };
    let j = to_json(&running).unwrap();
    assert_eq!(from_json::<TimerEntryView>(&j).unwrap(), running);
}
