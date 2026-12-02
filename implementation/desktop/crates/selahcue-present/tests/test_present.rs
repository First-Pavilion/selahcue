//! Preview→Live loop: the core isolation invariant, latency, and flash-safety.

#![allow(clippy::unwrap_used)]

use selahcue_engine::analysis::analyze_flashes;
use selahcue_engine::raster::FrameBuffer;
use selahcue_present::{
    AuthoredSlide, Background, Element, Fit, ImageBackground, LayerMask, LiveLayer, MediaRef,
    Presenter, Rgba, Slide, SlideId, StageDisplay, StageTheme, TextAlign, Theme, TimerView, VAlign,
};
use std::time::{Duration, Instant};

fn presenter() -> Presenter {
    Presenter::new(320, 180, Theme::dark())
}

fn is_black(fb: &FrameBuffer) -> bool {
    fb.average_luminance() < 1e-6
}

#[test]
fn staging_never_changes_live() {
    let mut p = presenter();
    assert!(is_black(p.live_output()), "live starts black");
    p.stage(Slide::title("Song 1"));
    // Preview shows the staged slide; LIVE stays black — staging must not touch it.
    assert!(
        !is_black(p.preview_output()),
        "preview should show the staged slide"
    );
    assert!(
        is_black(p.live_output()),
        "staging must not change live (FR-012)"
    );
    assert!(p.live_slide().is_none());
}

#[test]
fn go_live_pushes_preview_to_live() {
    let mut p = presenter();
    p.stage(Slide::title("Song 1"));
    let preview_before = p.preview_output().bytes().to_vec();
    assert!(p.go_live());
    assert_eq!(
        p.live_output().bytes(),
        preview_before.as_slice(),
        "live must match what preview was showing"
    );
    assert_eq!(p.live_slide().unwrap().title, "Song 1");
}

#[test]
fn present_authored_puts_the_slide_on_live_and_takes_over() {
    let mut p = presenter();
    // Go live with a normal title+body plan slide first, so we can prove the authored present
    // REPLACES it (the two live models are mutually exclusive on the single audience surface).
    p.stage(Slide::title("Song 1"));
    assert!(p.go_live());
    assert!(p.live_slide().is_some());

    // An authored deck slide with a distinctive solid background composes to that colour across
    // the whole frame (NFR-024: the background always fills the frame).
    let bg = Rgba::rgb(180, 40, 90);
    let mut slide = AuthoredSlide::new(SlideId(1));
    slide.background = Some(Background::Solid(bg));
    assert!(
        p.present_authored(&slide, &Theme::dark()),
        "presenting a valid authored slide succeeds"
    );

    // The audience output now shows the presented slide's pixels — byte-identical to the canvas
    // compositor — and it has TAKEN OVER: the title+body live slide is cleared.
    assert_eq!(
        p.live_output().pixel(160, 90).unwrap(),
        bg,
        "the audience output shows the presented authored slide"
    );
    assert!(
        p.live_slide().is_none(),
        "presenting an authored slide takes over live (no title+body live slide remains)"
    );

    // A later plan Go-Live cleanly replaces the presented authored slide (last writer wins on
    // the single live output).
    p.stage(Slide::title("Song 2"));
    assert!(p.go_live());
    assert_eq!(p.live_slide().unwrap().title, "Song 2");
    assert_ne!(
        p.live_output().pixel(160, 90).unwrap(),
        bg,
        "a later go-live replaces the presented authored slide"
    );
}

#[test]
fn authored_live_is_tracked_and_cleared_by_a_later_go_live() {
    let mut p = presenter();
    assert_eq!(
        p.authored_live_id(),
        None,
        "nothing authored is live initially"
    );

    let mut slide = AuthoredSlide::new(SlideId(7));
    slide.background = Some(Background::Solid(Rgba::rgb(180, 40, 90)));
    assert!(p.present_authored(&slide, &Theme::dark()));
    assert_eq!(
        p.authored_live_id(),
        Some(7),
        "presenting an authored slide records it as the live authored content"
    );

    // A later plan go-live takes over → the authored-live signal clears (mutual exclusion).
    p.stage(Slide::title("Song 2"));
    assert!(p.go_live());
    assert_eq!(
        p.authored_live_id(),
        None,
        "a plan go-live clears the authored-live signal"
    );
}

#[test]
fn secondary_screens_mirror_a_presented_authored_slide() {
    let mut p = Presenter::new(320, 180, Theme::classic());
    let mut slide = AuthoredSlide::new(SlideId(3));
    let bg = Rgba::rgb(180, 40, 90);
    slide.background = Some(Background::Solid(bg));
    assert!(p.present_authored(&slide, &Theme::dark()));

    // A secondary screen mirrors the SAME authored slide — not idle black.
    let secondary = p.compose_screen_live(Some(&Theme::lower_third()), LayerMask::ALL);
    assert!(
        !is_black(&secondary),
        "a secondary screen mirrors the presented authored slide (not idle black)"
    );
    assert_eq!(
        secondary.pixel(160, 90).unwrap(),
        bg,
        "the secondary screen shows the authored slide's own background"
    );
    // compose_screen_live(None) still equals the physical main output.
    assert_eq!(
        p.compose_screen_live(None, LayerMask::ALL).bytes(),
        p.live_output().bytes(),
        "compose_screen_live(None) mirrors the physical main output for an authored slide too"
    );
}

#[test]
fn an_authored_slide_with_no_elements_mirrors_a_nonblank_background() {
    let mut p = Presenter::new(320, 180, Theme::classic());
    let mut slide = AuthoredSlide::new(SlideId(4));
    slide.background = Some(Background::Solid(Rgba::rgb(10, 90, 200)));
    assert!(p.present_authored(&slide, &Theme::dark()));
    // Never-blank (NFR-024): zero elements still mirrors the background, never black.
    assert!(!is_black(
        &p.compose_screen_live(Some(&Theme::classic()), LayerMask::ALL)
    ));
}

#[test]
fn a_theme_switch_keeps_a_live_authored_slide_and_recomposes_main() {
    // A background-LESS authored slide draws its background from the fallback theme, so a theme
    // switch must RECOMPOSE the retained MAIN live surface (secondaries recompute on demand) — and
    // must never DROP the authored slide from Live.
    let mut p = Presenter::new(320, 180, Theme::classic());
    let mut slide = AuthoredSlide::new(SlideId(9));
    slide.background = None; // fallback theme supplies the background
    assert!(p.present_authored(&slide, &Theme::classic()));
    let classic_px = p.live_output().bytes().to_vec();

    // (1) A GLOBAL theme switch recomposes the bg-less authored slide on the main live surface.
    p.set_theme(Theme::high_contrast());
    assert_eq!(
        p.authored_live_id(),
        Some(9),
        "authored slide still live after a global theme switch"
    );
    assert_ne!(
        p.live_output().bytes(),
        classic_px.as_slice(),
        "a global theme switch recomposes the bg-less authored slide on the main live surface"
    );

    // (2) per-screen theme and (3) layer-mask changes also keep it live (no drop, no panic).
    p.set_main_screen_theme(Some(Theme::lower_third()));
    assert_eq!(
        p.authored_live_id(),
        Some(9),
        "per-screen theme keeps the authored slide live"
    );
    p.set_main_layer_mask(LayerMask::ALL);
    assert_eq!(
        p.authored_live_id(),
        Some(9),
        "a layer-mask change keeps the authored slide live"
    );
}

#[test]
fn go_live_with_nothing_staged_is_a_noop() {
    let mut p = presenter();
    assert!(!p.go_live());
    assert!(is_black(p.live_output()));
}

#[test]
fn staging_next_while_live_does_not_disturb_live() {
    let mut p = presenter();
    p.stage(Slide::title("Slide A"));
    p.go_live();
    let live_a = p.live_output().bytes().to_vec();
    // Stage the next slide — live must keep showing A until Go Live.
    p.stage(Slide::title("Slide BBBB"));
    assert_eq!(
        p.live_output().bytes(),
        live_a.as_slice(),
        "live changed while only staging the next slide"
    );
    assert_eq!(p.staged().unwrap().title, "Slide BBBB");
    // Go Live -> live becomes B.
    p.go_live();
    assert_ne!(p.live_output().bytes(), live_a.as_slice());
    assert_eq!(p.live_slide().unwrap().title, "Slide BBBB");
}

#[test]
fn clear_blanks_live_but_not_preview() {
    let mut p = presenter();
    p.stage(Slide::title("Song 1"));
    p.go_live();
    assert!(!is_black(p.live_output()));
    p.clear_live();
    assert!(is_black(p.live_output()), "clear must blank live");
    assert!(
        !is_black(p.preview_output()),
        "clear must not touch preview"
    );
    assert!(p.live_slide().is_none());
}

#[test]
fn blackout_hides_then_restores_live() {
    let mut p = presenter();
    p.stage(Slide::title("Song 1"));
    p.go_live();
    let live_content = p.live_output().bytes().to_vec();
    p.blackout(true);
    assert!(
        is_black(p.live_output()),
        "blackout must black the audience output"
    );
    p.blackout(false);
    assert_eq!(
        p.live_output().bytes(),
        live_content.as_slice(),
        "un-blackout must restore the prior content"
    );
}

#[test]
fn go_live_slide_trigger_latency_is_within_budget() {
    // Time the synchronous compose+render of Go Live at a full-HD output. The 150 ms
    // slide-trigger budget is a RELEASE-build product NFR — enforcing it on an
    // unoptimized debug build running on oversubscribed CI shared runners measured the
    // runner, not the product (observed: 184–207 ms on GitHub's ubuntu/windows runners
    // vs well under budget locally). Debug builds keep a generous tripwire so a
    // catastrophic latency regression still fails everywhere; release builds enforce
    // the real budget.
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(1500)
    } else {
        Duration::from_millis(150)
    };
    let mut p = Presenter::new(1920, 1080, Theme::dark());
    p.stage(Slide::new(
        "Verse 1",
        ["Amazing grace, how sweet the sound"],
    ));
    let start = Instant::now();
    let went_live = p.go_live();
    let elapsed = start.elapsed();
    assert!(went_live);
    assert!(
        elapsed <= budget,
        "slide-trigger latency exceeded {budget:?}: {elapsed:?}"
    );
    // ...and the slide actually reached the live output.
    assert!(p.live_output().average_luminance() > 1e-6);
}

#[test]
fn go_live_latency_holds_for_the_longest_verse_auto_fit() {
    // The auto-fit path (wrap-to-width + binary-search font sizing) shapes text many
    // times per compose. A long verse (Esther 8:9, the longest KJV verse — the case the
    // owner hit) must still trigger within budget — the short-verse test above would
    // otherwise hide an auto-fit latency regression. Debug keeps a generous tripwire.
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(1500)
    } else {
        Duration::from_millis(150)
    };
    let verse = "Then were the king's scribes called at that time in the third month, that \
        is, the month Sivan, on the three and twentieth day thereof; and it was written \
        according to all that Mordecai commanded unto the Jews, and to the lieutenants, and \
        the deputies and rulers of the provinces which are from India unto Ethiopia, an \
        hundred twenty and seven provinces, unto every province according to the writing \
        thereof, and unto every people after their language, and to the Jews according to \
        their writing, and according to their language.";
    let mut p = Presenter::new(1920, 1080, Theme::classic());
    p.stage(Slide::new("Esther 8:9 (KJV)", [verse]));
    let start = Instant::now();
    assert!(p.go_live());
    let elapsed = start.elapsed();
    assert!(
        elapsed <= budget,
        "long-verse auto-fit latency exceeded {budget:?}: {elapsed:?}"
    );
    assert!(p.live_output().average_luminance() > 1e-6);
}

#[test]
fn degenerate_dimensions_keep_tracked_state_consistent() {
    // Created before the output size is known (0×0): dimensions clamp to a valid
    // range, so go_live still projects and live_slide truthfully reflects it.
    let mut p = Presenter::new(0, 0, Theme::dark());
    p.stage(Slide::title("Song 1"));
    assert!(p.go_live(), "go_live must project after dimension clamping");
    assert_eq!(p.live_slide().unwrap().title, "Song 1");
}

#[test]
fn normal_slide_sequence_is_flash_safe() {
    // Advancing live through a few slides is not a seizure risk (FR-175 sanity).
    let mut p = presenter();
    let mut captures = Vec::new();
    for title in ["", "Slide 1", "Slide 2", "Slide 3"] {
        if !title.is_empty() {
            p.stage(Slide::title(title));
            p.go_live();
        }
        captures.push(p.live_output().clone());
    }
    assert!(
        analyze_flashes(&captures, 1.0).passes,
        "a normal slide sequence should be flash-safe"
    );
}

#[test]
fn presenter_state_is_bounded_over_many_cycles() {
    // No-leak: cycling many slides holds O(1) state (two output buffers + at most
    // one staged/live slide), never a growing history.
    let mut p = presenter();
    let expected = p.live_output().byte_len();
    for i in 0..2000u32 {
        p.stage(Slide::title(format!("Slide {i}")));
        p.go_live();
    }
    assert_eq!(p.live_output().byte_len(), expected);
    assert_eq!(p.preview_output().byte_len(), expected);
}

// --- Timer on the stage/confidence monitor (a speaker aid — NOT on the audience
// output). ---

fn timer_view(remaining: u32, total: u32, time_up: bool, warn: bool) -> TimerView {
    TimerView {
        elapsed_secs: total.saturating_sub(remaining),
        remaining_secs: Some(remaining),
        time_up,
        warn,
        // The helper never drives a timer past zero — `time_up` is passed in, not reached.
        overrun_secs: 0,
        progress: if total == 0 {
            1.0
        } else {
            remaining as f64 / total as f64
        },
        ..TimerView::default()
    }
}

/// Does the framebuffer contain a pixel close to `target` (per-channel tolerance)?
fn has_color(fb: &FrameBuffer, target: (u8, u8, u8)) -> bool {
    fb.bytes().as_chunks::<4>().0.iter().any(|px| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(px[0], target.0) + d(px[1], target.1) + d(px[2], target.2) < 900
    })
}

// The semantic token inks (tokens::PREVIEW.ink / tokens::LIVE.ink).
const TIMER_OK: (u8, u8, u8) = (0x2b, 0xb6, 0x73);
const TIMER_ALERT: (u8, u8, u8) = (0xef, 0x44, 0x44);

#[test]
fn stage_monitor_shows_the_timer_state() {
    let mut s = StageDisplay::new(320, 180, StageTheme::dark());
    // A running countdown → ok-green on the confidence monitor.
    s.update(
        Some(&Slide::title("Sermon")),
        None,
        Some(&timer_view(120, 300, false, false)),
    );
    assert!(
        has_color(s.output(), TIMER_OK),
        "ok-green timer on the stage monitor"
    );
    // TIME UP → the bar goes alert red.
    s.update(None, None, Some(&timer_view(0, 300, true, false)));
    assert!(
        has_color(s.output(), TIMER_ALERT),
        "TIME UP red on the stage monitor"
    );
}

#[test]
fn the_audience_output_never_shows_a_timer() {
    // The countdown is a speaker aid: the audience/program output shows the slide only.
    let mut p = presenter();
    p.stage(Slide::title("Sermon"));
    p.go_live();
    assert!(
        !has_color(p.live_output(), TIMER_OK),
        "no timer bar on the audience output"
    );
    assert!(
        !has_color(p.live_output(), TIMER_ALERT),
        "no TIME UP bar on the audience output"
    );
}

#[test]
fn set_theme_restyles_both_outputs_without_losing_content() {
    // Switching a theme re-styles Preview + Live from the RETAINED slides — the
    // content is untouched, only its design (FR-010, zero content loss).
    let mut p = Presenter::new(320, 180, Theme::classic());
    p.stage(Slide::new("Grace", ["Amazing grace"]));
    assert!(p.go_live());
    assert!(has_color(p.live_output(), (8, 10, 20)), "classic navy bg");
    let staged_before = p.staged().cloned();
    let live_before = p.live_slide().cloned();

    p.set_theme(Theme::high_contrast());

    // CONTENT preserved — same staged + live slides, only the look changed.
    assert_eq!(
        p.staged().cloned(),
        staged_before,
        "staged content preserved"
    );
    assert_eq!(
        p.live_slide().cloned(),
        live_before,
        "live content preserved"
    );
    assert_eq!(p.theme(), Theme::high_contrast(), "active theme updated");
    // Both surfaces restyled to the high-contrast (pure black) background.
    assert!(
        has_color(p.live_output(), (0, 0, 0)),
        "live restyled to black bg"
    );
    assert!(
        has_color(p.preview_output(), (0, 0, 0)),
        "preview restyled too"
    );
}

#[test]
fn render_sample_previews_a_theme_deterministically() {
    // The Theme Designer preview (S8-3c) renders a sample slide with the theme via
    // this exact path — so the webview preview matches the audience output.
    let fb = selahcue_present::render_sample(&Theme::classic(), 480, 270);
    assert_eq!((fb.width(), fb.height()), (480, 270));
    // The classic background is present and some glyph ink renders (not blank).
    assert!(has_color(&fb, (8, 10, 20)), "classic background rendered");
    assert!(
        fb.average_luminance() > 1e-6,
        "sample text renders (not blank)"
    );
    // Deterministic + theme-sensitive: high-contrast (black bg) differs.
    let a = selahcue_present::render_sample(&Theme::classic(), 480, 270);
    let b = selahcue_present::render_sample(&Theme::classic(), 480, 270);
    assert_eq!(a.bytes(), b.bytes(), "preview is deterministic");
    let hc = selahcue_present::render_sample(&Theme::high_contrast(), 480, 270);
    assert_ne!(
        hc.bytes(),
        a.bytes(),
        "a different theme previews differently"
    );
}

#[test]
fn per_item_theme_override_is_independent_per_surface_and_survives_a_global_switch() {
    // S8-3d: Preview + Live can carry DIFFERENT per-item themes at once, and switching
    // the GLOBAL theme recomposes each surface with its own effective theme — never
    // clobbering an overridden item (FR-010, zero content loss).
    let mut p = Presenter::new(320, 180, Theme::classic());
    // A live item OVERRIDDEN to lower-third.
    p.stage_themed(
        Slide::new("John 3:16", ["For God so loved"]),
        Some(Theme::lower_third()),
    );
    assert!(p.go_live());
    let live_override = p.live_output().bytes().to_vec();
    // A staged item with NO override → the global (classic). Two themes on screen at once.
    p.stage(Slide::new("Psalm 23", ["The LORD is my shepherd"]));
    assert_ne!(
        p.preview_output().bytes(),
        p.live_output().bytes(),
        "Preview (global) and Live (override) show different themes at once"
    );

    // Switch the GLOBAL theme → the overridden LIVE surface is unchanged...
    p.set_theme(Theme::high_contrast());
    assert_eq!(
        p.live_output().bytes(),
        live_override.as_slice(),
        "a global theme switch must NOT clobber the live item's override"
    );
    // ...while the un-overridden PREVIEW follows the new global theme (high-contrast).
    let mut reference = Presenter::new(320, 180, Theme::high_contrast());
    reference.stage(Slide::new("Psalm 23", ["The LORD is my shepherd"]));
    assert_eq!(
        p.preview_output().bytes(),
        reference.preview_output().bytes(),
        "the un-overridden preview follows the global theme"
    );
    // The live content is preserved (zero content loss) — still the overridden verse.
    assert_eq!(p.live_slide().unwrap().title, "John 3:16");
}

#[test]
fn set_theme_does_not_fabricate_content_on_a_blank_output() {
    let mut p = Presenter::new(320, 180, Theme::classic());
    p.set_theme(Theme::lower_third());
    assert!(p.staged().is_none(), "no phantom staged slide");
    assert!(p.live_slide().is_none(), "no phantom live slide");
    assert!(is_black(p.live_output()), "blank live stays blank");
}

// --- Per-screen theme (86ajq321k) ------------------------------------------

#[test]
fn main_output_is_byte_identical_with_no_per_screen_theme() {
    // The per-screen `main` override defaults to None → the physical main output must be
    // exactly the pre-per-screen behaviour (S8-3d preserved, no regression).
    let mut a = Presenter::new(320, 180, Theme::classic());
    a.stage_themed(
        Slide::new("John 3:16", ["For God so loved"]),
        Some(Theme::lower_third()),
    );
    assert!(a.go_live());
    a.stage(Slide::new("Psalm 23", ["The LORD is my shepherd"]));

    // A reference presenter that never touches the per-screen theme API.
    let mut b = Presenter::new(320, 180, Theme::classic());
    b.stage_themed(
        Slide::new("John 3:16", ["For God so loved"]),
        Some(Theme::lower_third()),
    );
    assert!(b.go_live());
    b.stage(Slide::new("Psalm 23", ["The LORD is my shepherd"]));
    // Explicitly set + clear the main screen theme → back to the default, still identical.
    b.set_main_screen_theme(Some(Theme::high_contrast()));
    b.set_main_screen_theme(None);

    assert_eq!(
        a.live_output().bytes(),
        b.live_output().bytes(),
        "main live output byte-identical with no per-screen theme"
    );
    assert_eq!(a.preview_output().bytes(), b.preview_output().bytes());
}

#[test]
fn main_screen_theme_wins_over_item_and_global_and_survives_a_global_switch() {
    // Precedence: per-screen (main) ?? per-item ?? global. A main screen theme is the
    // strongest signal — it survives both a per-item-overridden item and a global switch.
    let mut p = Presenter::new(320, 180, Theme::classic());
    p.stage_themed(
        Slide::new("John 3:16", ["For God so loved"]),
        Some(Theme::lower_third()), // a per-item override…
    );
    assert!(p.go_live());
    // …but the main SCREEN theme (high-contrast, black bg) wins on the physical output.
    p.set_main_screen_theme(Some(Theme::high_contrast()));
    assert!(
        has_color(p.live_output(), (0, 0, 0)),
        "main screen theme (high-contrast black) overrides the item override"
    );
    // A GLOBAL theme switch does not disturb the explicitly per-screen-themed main.
    let before = p.live_output().bytes().to_vec();
    p.set_theme(Theme::classic());
    assert_eq!(
        p.live_output().bytes(),
        before.as_slice(),
        "a global switch never clobbers the main screen theme"
    );
    // Content preserved throughout.
    assert_eq!(p.live_slide().unwrap().title, "John 3:16");
}

#[test]
fn secondary_screens_render_the_same_live_content_under_different_themes_at_once() {
    // The heart of 86ajq321k: one live item composed for N Audience screens, each under
    // its OWN theme → different designs simultaneously, with zero content change.
    let mut p = Presenter::new(320, 180, Theme::classic());
    p.stage(Slide::new("John 3:16", ["For God so loved the world"]));
    assert!(p.go_live());

    // main (global classic) vs a lower-third screen vs a high-contrast stream screen.
    let main = p.compose_screen_live(None, LayerMask::ALL);
    let lower = p.compose_screen_live(Some(&Theme::lower_third()), LayerMask::ALL);
    let stream = p.compose_screen_live(Some(&Theme::high_contrast()), LayerMask::ALL);

    // main matches the physical live output exactly (same effective theme path).
    assert_eq!(
        main.bytes(),
        p.live_output().bytes(),
        "compose_screen_live(None) == the physical main output"
    );
    // Three DIFFERENT designs from the SAME live item, all at once.
    assert_ne!(main.bytes(), lower.bytes(), "main ≠ lower-third");
    assert_ne!(main.bytes(), stream.bytes(), "main ≠ stream");
    assert_ne!(lower.bytes(), stream.bytes(), "lower-third ≠ stream");
    assert!(
        has_color(&stream, (0, 0, 0)),
        "the stream screen renders its high-contrast (black) design"
    );

    // Isolation: changing the main screen theme leaves a secondary compose untouched.
    let lower_before = p
        .compose_screen_live(Some(&Theme::lower_third()), LayerMask::ALL)
        .bytes()
        .to_vec();
    p.set_main_screen_theme(Some(Theme::high_contrast()));
    assert_eq!(
        p.compose_screen_live(Some(&Theme::lower_third()), LayerMask::ALL)
            .bytes(),
        lower_before.as_slice(),
        "a secondary screen's render is independent of main's theme"
    );
}

#[test]
fn a_blank_live_composes_a_safe_black_secondary_screen() {
    let p = Presenter::new(320, 180, Theme::classic());
    let fb = p.compose_screen_live(Some(&Theme::classic()), LayerMask::ALL);
    assert_eq!((fb.width(), fb.height()), (320, 180));
    assert!(is_black(&fb), "nothing live → a safe black secondary frame");
}

fn authored_text(text: &str) -> Element {
    Element::Text {
        x_permille: 100,
        y_permille: 300,
        w_permille: 800,
        h_permille: 400,
        text: text.to_string(),
        color: Rgba::WHITE,
        size_permille: 80,
        line_height_permille: 1150,
        align_h: TextAlign::Center,
        align_v: VAlign::Middle,
        fit: Fit::ShrinkToFit,
        opacity: 255,
        z: 0,
        font: None,
        weight: 400,
        letter_spacing_permille: 0,
        visible: true,
    }
}

#[test]
fn confidence_slide_projects_the_live_authored_slide_instead_of_going_blank() {
    let mut p = presenter();

    // A plain plan/scripture live slide is the confidence source as usual.
    p.stage(Slide::new("Verse 1", ["line a"]));
    p.go_live();
    assert_eq!(
        p.confidence_slide().map(|s| s.title),
        Some("Verse 1".to_string()),
        "a plain live slide feeds the confidence monitor"
    );

    // Presenting an authored deck slide clears the plain live slide (mutual exclusion), but the
    // confidence monitor must NOT go blank — it projects the authored slide's own text + notes.
    let mut slide = AuthoredSlide::new(SlideId(1));
    slide.elements = vec![authored_text("Grace That Feeds")];
    slide.notes = "Emphasise verse 5".into();
    assert!(p.present_authored(&slide, &Theme::dark()));
    assert!(
        p.live_slide().is_none(),
        "authored present clears the plain live slide (unchanged invariant)"
    );

    let conf = p
        .confidence_slide()
        .expect("a live authored slide still feeds the confidence monitor");
    // Text + notes land in the BODY (shrink-to-fit band), never the fixed-header title.
    assert_eq!(conf.title, "");
    assert_eq!(
        conf.body,
        vec![
            "Grace That Feeds".to_string(),
            "Emphasise verse 5".to_string()
        ]
    );
}

#[test]
fn confidence_slide_is_none_when_nothing_is_live() {
    let p = presenter();
    assert!(
        p.confidence_slide().is_none(),
        "nothing live → no confidence content (the monitor shows only its chrome)"
    );
}

#[test]
fn authored_next_projects_the_coming_deck_slide_and_is_reset_correctly() {
    // Approach A: the host is deck-blind, so the operator supplies the COMING deck slide alongside
    // the present. The confidence/stage monitor's "next" projects that slide's text+notes via the
    // same shrink-to-fit projection, and it is reset by a fresh present and by a plan Go-Live.
    let mut p = presenter();
    let mut cur = AuthoredSlide::new(SlideId(1));
    cur.elements = vec![authored_text("Point One")];
    let mut next = AuthoredSlide::new(SlideId(2));
    next.elements = vec![authored_text("Point Two")];
    next.notes = "wrap up".into();

    // A present with no coming slide → no confidence "next".
    assert!(p.present_authored(&cur, &Theme::dark()));
    assert!(
        p.authored_next_confidence_slide().is_none(),
        "no coming slide supplied → no confidence next"
    );

    // The operator supplies the coming slide → the "next" projects its text then notes.
    p.set_authored_next(Some(next.clone()));
    let projected = p
        .authored_next_confidence_slide()
        .expect("a coming slide is set");
    assert_eq!(
        projected.body,
        vec!["Point Two".to_string(), "wrap up".to_string()]
    );

    // A FRESH present resets the stale next (the new slide may be last-in-deck).
    assert!(p.present_authored(&cur, &Theme::dark()));
    assert!(
        p.authored_next_confidence_slide().is_none(),
        "a new present clears the prior coming slide"
    );

    // A plan Go-Live takes over Live and clears the authored next too.
    p.set_authored_next(Some(next));
    p.stage(Slide::title("Song"));
    assert!(p.go_live());
    assert!(
        p.authored_next_confidence_slide().is_none(),
        "a plan go-live clears the authored next"
    );
}

#[test]
fn scripture_follow_burst_with_an_image_theme_is_within_budget() {
    // The live-service navigation path behind the owner's "select a scripture and the
    // congregation waits" defect: with an IMAGE-background theme, every verse selection
    // (follow = stage + go-live) used to re-scale and re-blit the background at full
    // output resolution — ~300 ms per compose on a debug host, ~4.8 s for a held-arrow
    // burst of eight verses. The engine's static-prefix cache makes repeat composes a
    // memcpy + text raster, byte-identically. This pins that flow: eight follow cycles
    // at full HD under an image theme. Budgets mirror the slide-trigger NFR convention
    // above: the real budget is enforced on release (`make nfr` / a release test run);
    // debug keeps a generous tripwire so a catastrophic regression still fails anywhere
    // without measuring an unoptimized build on an oversubscribed CI runner.
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(3000)
    } else {
        Duration::from_millis(300)
    };
    // A small PNG on disk — the engine resolves the theme background by path.
    let dir = std::env::temp_dir().join(format!("selahcue-follow-nfr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bg.png");
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, 64, 64);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..64u32 * 64)
            .flat_map(|i| [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8, 255])
            .collect();
        enc.write_header().unwrap().write_image_data(&data).unwrap();
    }
    std::fs::write(&path, bytes).unwrap();

    let mut theme = Theme::dark();
    theme.background = Background::Image(ImageBackground {
        source: MediaRef::new(path.to_str().unwrap()).unwrap(),
    });
    let mut p = Presenter::new(1920, 1080, theme);

    // Put the first verse on air OUTSIDE the timed burst: the one-off cold compose is the
    // slide-trigger budget above; the burst is the *navigation* path the operator holds.
    p.stage(Slide::new("John 3:1", ["There was a man of the Pharisees"]));
    assert!(p.go_live());

    let start = Instant::now();
    for i in 2..10 {
        p.stage(Slide::new(
            format!("John 3:{i}"),
            [format!("verse {i} of the reading, long enough to shape")],
        ));
        assert!(p.go_live(), "every followed verse must reach Live");
    }
    let elapsed = start.elapsed();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        elapsed <= budget,
        "8-verse follow burst exceeded {budget:?}: {elapsed:?}"
    );
    assert!(
        p.live_output().average_luminance() > 1e-6,
        "the last followed verse is actually on air"
    );
}

// ---- per-layer clear (live-only cleared layers) ----

fn layer_slide() -> Slide {
    Slide::new("Song 1", ["line one", "line two"])
}

fn raster_of(slide: &Slide, theme: &Theme, mask: LayerMask) -> Vec<u8> {
    selahcue_engine::raster::render(&selahcue_present::compose_slide_masked(
        slide, theme, 320, 180, mask,
    ))
    .bytes()
    .to_vec()
}

const TEXT_OFF: LayerMask = LayerMask {
    text: false,
    ..LayerMask::ALL
};

fn live_with_text_cleared() -> Presenter {
    let mut p = presenter();
    p.stage(layer_slide());
    assert!(p.go_live());
    assert!(p.clear_live_layer(LiveLayer::Text));
    p
}

#[test]
fn clear_text_layer_keeps_background_on_live() {
    let mut p = presenter();
    p.stage(layer_slide());
    assert!(p.go_live());
    let full = p.live_output().bytes().to_vec();
    assert!(p.clear_live_layer(LiveLayer::Text));
    let expected = raster_of(&layer_slide(), &Theme::dark(), TEXT_OFF);
    assert_eq!(p.live_output().bytes(), expected.as_slice());
    assert_ne!(p.live_output().bytes(), full.as_slice());
    assert!(!is_black(p.live_output()), "background still renders");
    assert_eq!(p.cleared_live_layers(), vec![LiveLayer::Text]);
}

#[test]
fn clear_layer_leaves_preview_untouched() {
    let mut p = presenter();
    p.stage(layer_slide());
    assert!(p.go_live());
    let before = p.preview_output().bytes().to_vec();
    assert!(p.clear_live_layer(LiveLayer::Text));
    assert_eq!(p.preview_output().bytes(), before.as_slice());
}

#[test]
fn go_live_resets_cleared_layers() {
    let mut p = live_with_text_cleared();
    p.stage(Slide::new("Song 2", ["other"]));
    assert!(p.go_live());
    assert!(p.cleared_live_layers().is_empty());
    let full = raster_of(
        &Slide::new("Song 2", ["other"]),
        &Theme::dark(),
        LayerMask::ALL,
    );
    assert_eq!(p.live_output().bytes(), full.as_slice());
}

#[test]
fn cleared_layer_survives_theme_and_mask_changes() {
    let mut p = live_with_text_cleared();
    let other = Theme::classic();
    p.set_theme(other.clone());
    assert_eq!(
        p.live_output().bytes(),
        raster_of(&layer_slide(), &other, TEXT_OFF).as_slice()
    );
    let t = Theme::dark();
    p.set_live_theme(Some(t.clone()));
    assert_eq!(
        p.live_output().bytes(),
        raster_of(&layer_slide(), &t, TEXT_OFF).as_slice()
    );
    p.set_main_screen_theme(Some(other.clone()));
    assert_eq!(
        p.live_output().bytes(),
        raster_of(&layer_slide(), &other, TEXT_OFF).as_slice()
    );
    p.set_main_layer_mask(LayerMask {
        logo: false,
        ..LayerMask::ALL
    });
    assert_eq!(
        p.live_output().bytes(),
        raster_of(
            &layer_slide(),
            &other,
            LayerMask {
                text: false,
                logo: false,
                ..LayerMask::ALL
            }
        )
        .as_slice()
    );
}

#[test]
fn secondary_screen_drops_cleared_layer() {
    let p = live_with_text_cleared();
    let fb = p.compose_screen_live(None, LayerMask::ALL);
    assert_eq!(
        fb.bytes(),
        raster_of(&layer_slide(), &Theme::dark(), TEXT_OFF).as_slice()
    );
}

#[test]
fn clear_layer_with_nothing_live_is_noop() {
    let mut p = presenter();
    assert!(!p.clear_live_layer(LiveLayer::Text));
    assert!(p.cleared_live_layers().is_empty());
    assert!(is_black(p.live_output()));
}

#[test]
fn clear_layer_on_authored_slide_is_noop() {
    let mut p = presenter();
    let mut slide = AuthoredSlide::new(SlideId(7));
    slide.background = Some(Background::Solid(Rgba::rgb(200, 30, 30)));
    assert!(p.present_authored(&slide, &Theme::dark()));
    let before = p.live_output().bytes().to_vec();
    assert!(!p.clear_live_layer(LiveLayer::Text));
    assert_eq!(p.live_output().bytes(), before.as_slice());
    assert!(p.cleared_live_layers().is_empty());
}

#[test]
fn clear_live_resets_cleared_layers() {
    let mut p = live_with_text_cleared();
    p.clear_live();
    assert!(p.cleared_live_layers().is_empty());
}

#[test]
fn live_layer_tags_round_trip() {
    for l in LiveLayer::ALL {
        assert_eq!(LiveLayer::from_tag(l.tag()), Some(l));
    }
    assert_eq!(LiveLayer::from_tag("timer"), None);
}

// ---- per-layer clear: every layer, combinations, resets (review gap, 86ajpy59e) ----

/// A theme where EVERY clearable layer draws something distinct: a solid background, a
/// lower-third band along the bottom, and a logo-style shape element in the top-right corner
/// (clear of the band and of the text regions' centre). Without a band and an element the
/// LowerThird and Logo masks would be no-ops and the tests below vacuous.
fn rich_theme() -> Theme {
    let mut t = Theme::dark();
    t.background = Background::Solid(Rgba::rgb(20, 40, 90));
    t.band = Some(selahcue_present::Band {
        x_permille: 0,
        y_permille: 800,
        w_permille: 1000,
        h_permille: 200,
        fill: Rgba::rgb(200, 120, 10),
        border: Rgba::rgb(255, 255, 255),
        border_permille: 8,
    });
    t.elements.push(Element::Shape {
        x_permille: 820,
        y_permille: 30,
        w_permille: 130,
        h_permille: 130,
        fill: Rgba::rgb(10, 200, 60),
        border: Rgba::rgb(255, 255, 255),
        border_permille: 0,
        opacity: 255,
        z: 1,
        variant: selahcue_present::ShapeKind::Rect,
        corner_permille: 0,
        visible: true,
    });
    t
}

fn mask_without(layers: &[LiveLayer]) -> LayerMask {
    let mut m = LayerMask::ALL;
    for l in layers {
        match l {
            LiveLayer::Background => m.background = false,
            LiveLayer::Text => m.text = false,
            LiveLayer::LowerThird => m.lower_third = false,
            LiveLayer::Logo => m.logo = false,
        }
    }
    m
}

fn rich_live() -> Presenter {
    let mut p = presenter();
    p.set_theme(rich_theme());
    p.stage(layer_slide());
    assert!(p.go_live());
    p
}

#[test]
fn clear_each_layer_matches_its_own_mask() {
    let theme = rich_theme();
    let full_expected = raster_of(&layer_slide(), &theme, LayerMask::ALL);
    let mut seen: Vec<(LiveLayer, Vec<u8>)> = Vec::new();
    for layer in [
        LiveLayer::Background,
        LiveLayer::LowerThird,
        LiveLayer::Logo,
    ] {
        let expected = raster_of(&layer_slide(), &theme, mask_without(&[layer]));
        // Positive control: the layer really draws, so the masked frame differs from the full one.
        assert_ne!(
            expected, full_expected,
            "{layer:?}: the rich theme must draw this layer (else the test is vacuous)"
        );
        let mut p = rich_live();
        assert_eq!(
            p.live_output().bytes(),
            full_expected.as_slice(),
            "{layer:?} full"
        );
        assert!(p.clear_live_layer(layer), "{layer:?}");
        assert_eq!(
            p.live_output().bytes(),
            expected.as_slice(),
            "{layer:?}: live frame must equal the frame with only this layer masked off"
        );
        assert_ne!(
            p.live_output().bytes(),
            full_expected.as_slice(),
            "{layer:?}"
        );
        assert_eq!(p.cleared_live_layers(), vec![layer], "{layer:?}");
        seen.push((layer, expected));
    }
    // Text too, under the same theme.
    let text_expected = raster_of(&layer_slide(), &theme, mask_without(&[LiveLayer::Text]));
    assert_ne!(text_expected, full_expected, "text positive control");
    let mut p = rich_live();
    assert!(p.clear_live_layer(LiveLayer::Text));
    assert_eq!(p.live_output().bytes(), text_expected.as_slice());
    assert_eq!(p.cleared_live_layers(), vec![LiveLayer::Text]);
    seen.push((LiveLayer::Text, text_expected));
    // Every layer's masked frame is distinct, so swapped match arms cannot pass.
    for i in 0..seen.len() {
        for j in (i + 1)..seen.len() {
            assert_ne!(
                seen[i].1, seen[j].1,
                "{:?} and {:?} must clear different pixels",
                seen[i].0, seen[j].0
            );
        }
    }
}

#[test]
fn clear_two_layers_reports_all_order_and_combined_mask() {
    let theme = rich_theme();
    let mut p = rich_live();
    // Cleared in the "wrong" order on purpose: the report is in LiveLayer::ALL order.
    assert!(p.clear_live_layer(LiveLayer::Text));
    assert!(p.clear_live_layer(LiveLayer::Logo));
    assert_eq!(
        p.cleared_live_layers(),
        vec![LiveLayer::Logo, LiveLayer::Text]
    );
    let expected = raster_of(
        &layer_slide(),
        &theme,
        mask_without(&[LiveLayer::Logo, LiveLayer::Text]),
    );
    assert_ne!(
        expected,
        raster_of(&layer_slide(), &theme, mask_without(&[LiveLayer::Text])),
        "the logo contributes to the combined mask"
    );
    assert_eq!(p.live_output().bytes(), expected.as_slice());
}

#[test]
fn clear_all_four_layers_keeps_slide_live_on_black() {
    let theme = rich_theme();
    let mut p = rich_live();
    for l in LiveLayer::ALL {
        assert!(p.clear_live_layer(l), "{l:?}");
    }
    assert_eq!(p.cleared_live_layers(), LiveLayer::ALL.to_vec());
    assert!(p.live_slide().is_some(), "the slide stays live");
    let expected = raster_of(&layer_slide(), &theme, LayerMask::NONE);
    assert_eq!(p.live_output().bytes(), expected.as_slice());
    assert!(
        is_black(p.live_output()),
        "all layers off is the black frame"
    );
}

#[test]
fn present_authored_resets_cleared_layers() {
    let mut p = rich_live();
    assert!(p.clear_live_layer(LiveLayer::Text));
    assert_eq!(p.cleared_live_layers(), vec![LiveLayer::Text]);
    let mut slide = AuthoredSlide::new(SlideId(9));
    slide.background = Some(Background::Solid(Rgba::rgb(10, 90, 30)));
    assert!(p.present_authored(&slide, &Theme::dark()));
    assert!(p.cleared_live_layers().is_empty());
}

#[test]
fn identify_resets_cleared_layers() {
    let mut p = rich_live();
    assert!(p.clear_live_layer(LiveLayer::Text));
    assert_eq!(p.cleared_live_layers(), vec![LiveLayer::Text]);
    p.identify(2);
    assert!(p.cleared_live_layers().is_empty());
}
