//! FR-175 flash-safety measurement for the stage TIME-UP state.
//!
//! The TIME-UP word alternates bright/dim once per elapsed second (`stage::time_up_ink`),
//! which is a deliberate, owner-approved deviation from FR-059's "solid-inverted (static)"
//! default. `ARCH-UX-REVIEW-stage5.md` M4 allows exactly two ways to discharge the finding —
//! make the default static, **or** show that the flashing default satisfies the red-flash
//! and flash-**area** sub-criteria. The project took the first route; keeping the pulse means
//! discharging under the second, and this file is that evidence.
//!
//! It measures rather than argues: every TIME-UP template is rendered as a real frame
//! sequence and put through `selahcue_engine::analysis::analyze_flashes`, which is WCAG
//! worst-case over an 8×8 tile grid — so a small pulsing word inside a large tile dilutes
//! that tile's luminance and is correctly *not* counted as a full-area flash. That tiling is
//! the area sub-criterion; a bare frequency argument would not cover it.

use selahcue_engine::analysis::analyze_flashes;
use selahcue_engine::raster::FrameBuffer;
use selahcue_present::stage::StageTemplate;
use selahcue_present::{
    Slide, StageDisplay, StageTheme, TimeUpLabel, TimeUpMode, TimerView, WallClock,
    DEFAULT_TIME_UP_LABEL, MAX_TIME_UP_LABEL_CHARS,
};

/// Capture rate. The pulse has a 2-second period (one flip per elapsed second), so 12 fps
/// is ~24× Nyquist for it — far finer than the signal, while keeping the captured sequence
/// small enough to hold in memory at once (the analyzer takes the whole slice).
const FPS: f64 = 12.0;
/// 10 seconds — five full pulse cycles, so the worst one-second window is a real maximum
/// and not an artefact of a short capture.
const SECONDS: u32 = 10;
const FRAMES: usize = (FPS as u32 * SECONDS) as usize;

/// Capture resolution. The composer is fully proportional (every position and size is a
/// fraction of the frame), and `tile_stats` divides into 8×8 *fractional* tiles, so the
/// per-tile luminance and the flashing-**area** fraction are identical at any 16:9 size.
/// 640×360 keeps the whole 120-frame capture near 110 MB instead of 1 GB at 1080p; the
/// area figures are re-confirmed at true 1920×1080 in `pulsing_area_fraction`.
const CAP_W: u32 = 640;
const CAP_H: u32 = 360;

// A capture that does not span at least two full pulse cycles could report a low rate
// simply by ending early — the premise this whole measurement rests on.
const _: () = assert!(SECONDS >= 4);

fn slide(title: &str, body: &[&str]) -> Slide {
    Slide::new(title, body.iter().copied())
}

fn timed_up(elapsed: u32) -> TimerView {
    TimerView {
        elapsed_secs: elapsed,
        remaining_secs: Some(0),
        time_up: true,
        warn: false,
        progress: 0.0,
        // The value under test: the TIME-UP screens read `OVER 0:32` from here.
        overrun_secs: 32,
        ..TimerView::default()
    }
}

fn stage_at(template: StageTemplate, w: u32, h: u32) -> StageDisplay {
    let mut sd = StageDisplay::new(w, h, StageTheme::dark());
    sd.set_template(template);
    sd.set_clock(Some(WallClock::new("Sunday · August 3, 2026", "10:56 AM")));
    sd.set_song_position(Some((2, 4)));
    sd
}

/// Render `FRAMES` frames of a TIME-UP `template` at `FPS`, advancing the elapsed second
/// exactly as the live controller does.
fn capture(template: StageTemplate) -> Vec<FrameBuffer> {
    let cur = slide("Sermon", &["Amazing grace, how sweet the sound"]);
    let next = slide(
        "Isaiah 61:6",
        &["But ye shall be named the Priests of the LORD"],
    );
    let mut sd = stage_at(template, CAP_W, CAP_H);
    let mut frames = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        let elapsed = 900 + (i as f64 / FPS) as u32;
        sd.update(Some(&cur), Some(&next), Some(&timed_up(elapsed)));
        frames.push(sd.output().clone());
    }
    frames
}

/// The exact fraction of the screen whose pixels change between the two pulse phases,
/// measured at true 1920×1080. This is the flashing **area** in the WCAG sense.
fn pulsing_area_fraction(template: StageTemplate) -> f64 {
    let cur = slide("Sermon", &["Amazing grace, how sweet the sound"]);
    let next = slide(
        "Isaiah 61:6",
        &["But ye shall be named the Priests of the LORD"],
    );
    let mut sd = stage_at(template, 1920, 1080);
    sd.update(Some(&cur), Some(&next), Some(&timed_up(900))); // even second: bright
    let bright = sd.output().clone();
    sd.update(Some(&cur), Some(&next), Some(&timed_up(901))); // odd second: base
    let base = sd.output();

    let mut changed = 0u64;
    for y in 0..1080 {
        for x in 0..1920 {
            if bright.pixel(x, y) != base.pixel(x, y) {
                changed += 1;
            }
        }
    }
    changed as f64 / (1920.0 * 1080.0)
}

/// The 8×8 tile with the largest luminance swing across the capture — "where" the analyzer
/// found its worst case, which its scalar report does not say.
fn worst_tile(frames: &[FrameBuffer]) -> (usize, usize, f64) {
    const COLS: u32 = 8;
    const ROWS: u32 = 8;
    let n = (COLS * ROWS) as usize;
    let mut lo = vec![f64::MAX; n];
    let mut hi = vec![f64::MIN; n];
    for f in frames {
        let (lum, _red) = f.tile_stats(COLS, ROWS);
        for t in 0..n {
            let v = lum.get(t).copied().unwrap_or(0.0);
            lo[t] = lo[t].min(v);
            hi[t] = hi[t].max(v);
        }
    }
    let mut best = (0usize, 0.0f64);
    for t in 0..n {
        let swing = hi[t] - lo[t];
        if swing > best.1 {
            best = (t, swing);
        }
    }
    (best.0 % COLS as usize, best.0 / COLS as usize, best.1)
}

#[test]
fn time_up_pulse_is_within_the_fr175_flash_limits_on_every_template() {
    // The analyzer's own bound (FR-175 / WCAG 2.3.1): ≤3 general and ≤3 red flashes/sec.
    const LIMIT: f64 = 3.0;
    let mut all_pass = true;
    for (name, template) in [
        ("worship", StageTemplate::Worship),
        ("scripture", StageTemplate::Scripture),
        ("timer-only", StageTemplate::TimerOnly),
    ] {
        let frames = capture(template);
        assert_eq!(frames.len(), FRAMES, "{name}: capture short");
        // The capture must actually VARY. If it did not — a flattened `time_up_ink`, a
        // frozen elapsed second, a harness that re-pushed one frame — the analyzer would
        // report 0.000 flashes/sec and this test would pass while measuring nothing.
        assert!(
            frames.iter().any(|f| f != &frames[0]),
            "{name}: all {FRAMES} captured frames are identical — the rate below is vacuous"
        );
        let report = analyze_flashes(&frames, FPS);
        let (tx, ty, swing) = worst_tile(&frames);
        let area = pulsing_area_fraction(template);
        println!(
            "FR-175 {name:>11}: luminance={:.3}/s red={:.3}/s passes={} \
             worst_tile=({tx},{ty}) swing={swing:.4} pulsing_area={:.4}% ({:.2}% of a tile)",
            report.luminance_flashes_per_sec,
            report.red_flashes_per_sec,
            report.passes,
            area * 100.0,
            area * 64.0 * 100.0,
        );
        all_pass &= report.passes;
        assert!(
            report.luminance_flashes_per_sec <= LIMIT,
            "{name}: {} general flashes/sec exceeds the FR-175 limit of {LIMIT}",
            report.luminance_flashes_per_sec
        );
        assert!(
            report.red_flashes_per_sec <= LIMIT,
            "{name}: {} RED flashes/sec exceeds the FR-175 limit of {LIMIT}",
            report.red_flashes_per_sec
        );
    }
    assert!(all_pass, "at least one template failed the analyzer");
}

/// Positive control. Without this the test above cannot tell "the pulse is safe" from "the
/// harness renders 120 identical frames and measures nothing" — the failure mode that makes
/// a flash-safety test worthless. A synthetic 6 Hz full-screen strobe, pushed through the
/// SAME capture length and the SAME analyzer call, must be reported as over the limit.
#[test]
fn the_analyzer_would_have_caught_a_real_strobe_at_this_capture_length() {
    const LIMIT: f64 = 3.0;
    let mut sd = stage_at(StageTemplate::TimerOnly, CAP_W, CAP_H);
    let cur = slide("Sermon", &[]);
    let mut frames = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        // 6 Hz: flip the whole screen between the TIME-UP field and the running field
        // every frame at 12 fps. Same composer, same size, same frame count.
        let t = if i % 2 == 0 {
            timed_up(900)
        } else {
            TimerView {
                elapsed_secs: 100,
                remaining_secs: Some(765),
                time_up: false,
                warn: false,
                progress: 0.5,
                overrun_secs: 0,
                ..TimerView::default()
            }
        };
        sd.update(Some(&cur), None, Some(&t));
        frames.push(sd.output().clone());
    }
    let report = analyze_flashes(&frames, FPS);
    println!(
        "FR-175 positive control (6 Hz strobe): luminance={:.3}/s red={:.3}/s passes={}",
        report.luminance_flashes_per_sec, report.red_flashes_per_sec, report.passes
    );
    assert!(
        report.luminance_flashes_per_sec > LIMIT || report.red_flashes_per_sec > LIMIT,
        "the analyzer did not flag a 6 Hz full-screen strobe — the measurement above proves \
         nothing (luminance={}, red={})",
        report.luminance_flashes_per_sec,
        report.red_flashes_per_sec
    );
    assert!(
        !report.passes,
        "a 6 Hz full-screen strobe reported as passing"
    );
}

/// The pulse must actually be happening. If `time_up_ink` were flattened to a constant the
/// rate test above would report 0.0 flashes/sec and pass — vacuously. This pins the premise:
/// consecutive elapsed seconds render DIFFERENT pixels, and the region that differs is small.
#[test]
fn the_time_up_pulse_is_present_and_small_area_on_every_template() {
    for (name, template) in [
        ("worship", StageTemplate::Worship),
        ("scripture", StageTemplate::Scripture),
        ("timer-only", StageTemplate::TimerOnly),
    ] {
        let area = pulsing_area_fraction(template);
        assert!(
            area > 0.0,
            "{name}: nothing changes between pulse phases — the flash measurement is vacuous"
        );
        // WCAG's small-safe area is 25 % of the visual field; the analyzer enforces it by
        // tiling, and this records the raw figure the tiling acts on.
        assert!(
            area < 0.25,
            "{name}: the pulsing region covers {:.2}% of the screen, past the WCAG \
             small-safe area limit",
            area * 100.0
        );
    }
}

/// `StageContext::overrun_secs` reaches the TIME-UP readout — without it the capture above
/// would be measuring a screen that never shows the value this batch added.
/// Sensitivity check: the figures above are measured on a build that already replaces the
/// timer-only TIME-UP background with this batch's dark vignette. If the verdict depended on
/// that change it would be evidence about the vignette, not about the pulse. Re-running the
/// worst template against the PRE-change background — the flat `#2a1416` wash, reconstructed
/// by collapsing all three vignette stops onto `alert_wash` — must reach the same verdict.
#[test]
fn the_flash_verdict_does_not_depend_on_the_new_vignette() {
    const LIMIT: f64 = 3.0;
    let mut legacy = StageTheme::dark();
    legacy.alert_vignette_core = legacy.alert_wash;
    legacy.alert_vignette_mid = legacy.alert_wash;
    legacy.alert_vignette_edge = legacy.alert_wash;

    let cur = slide("Sermon", &[]);
    let mut sd = StageDisplay::new(CAP_W, CAP_H, legacy);
    sd.set_template(StageTemplate::TimerOnly);
    sd.set_clock(Some(WallClock::new("Sunday · August 3, 2026", "10:56 AM")));
    let mut frames = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        sd.update(
            Some(&cur),
            None,
            Some(&timed_up(900 + (i as f64 / FPS) as u32)),
        );
        frames.push(sd.output().clone());
    }
    let report = analyze_flashes(&frames, FPS);
    println!(
        "FR-175 timer-only on the PRE-change flat wash: luminance={:.3}/s red={:.3}/s passes={}",
        report.luminance_flashes_per_sec, report.red_flashes_per_sec, report.passes
    );
    assert!(
        report.luminance_flashes_per_sec <= LIMIT && report.red_flashes_per_sec <= LIMIT,
        "the pre-change background exceeds the FR-175 limit (luminance={}, red={}) — the \
         measurement above is an artefact of the new vignette, not a property of the pulse",
        report.luminance_flashes_per_sec,
        report.red_flashes_per_sec
    );
}

/// The overrun readout is part of the screen these figures were measured on — without it the
/// capture would be of a screen that never shows the value this batch added.
#[test]
fn the_overrun_readout_is_part_of_the_measured_time_up_screen() {
    let mut sd = stage_at(StageTemplate::TimerOnly, 1920, 1080);
    let cur = slide("Sermon", &[]);
    sd.update(Some(&cur), None, Some(&timed_up(900)));
    let at_32 = sd.output().clone();
    let further = TimerView {
        overrun_secs: 300,
        ..timed_up(900)
    };
    sd.update(Some(&cur), None, Some(&further));
    assert_ne!(
        &at_32,
        sd.output(),
        "0:32 over and 5:00 over rendered the same screen"
    );
}

// --- Per-timer TIME UP configuration (W3, 17tnw2bawxj): the message and the behaviour. ---

/// The widest message the limit admits: every character is a wide capital, so it is the
/// largest pulsing area any configured message can produce.
fn widest_label() -> TimeUpLabel {
    TimeUpLabel::new(&"W".repeat(MAX_TIME_UP_LABEL_CHARS))
}

/// Capture `FRAMES` frames of `template` with `view(elapsed)` as the timer, exactly like
/// [`capture`] but for any configured view.
fn capture_with(template: StageTemplate, view: impl Fn(u32) -> TimerView) -> Vec<FrameBuffer> {
    let cur = slide("Sermon", &["Amazing grace, how sweet the sound"]);
    let next = slide(
        "Isaiah 61:6",
        &["But ye shall be named the Priests of the LORD"],
    );
    let mut sd = stage_at(template, CAP_W, CAP_H);
    let mut frames = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        let elapsed = 900 + (i as f64 / FPS) as u32;
        sd.update(Some(&cur), Some(&next), Some(&view(elapsed)));
        frames.push(sd.output().clone());
    }
    frames
}

const TEMPLATES: [(&str, StageTemplate); 3] = [
    ("worship", StageTemplate::Worship),
    ("scripture", StageTemplate::Scripture),
    ("timer-only", StageTemplate::TimerOnly),
];

/// The fraction of a `w`x`h` stage whose pixels change between the bright and the dim second
/// of `label`'s TIME UP pulse: the flashing area. The peak search runs at true 1080p: where a
/// message starts to shrink depends on the integer pixel size, so the peak length found at the
/// small capture size need not be the 1080p one.
fn label_pulse_area(template: StageTemplate, label: TimeUpLabel, w: u32, h: u32) -> f64 {
    let cur = slide("Sermon", &["Amazing grace, how sweet the sound"]);
    let mut sd = stage_at(template, w, h);
    let view = |e: u32| timed_up(e).with_time_up(TimeUpMode::ShowMessage, label);
    sd.update(Some(&cur), None, Some(&view(900)));
    let bright = sd.output().clone();
    sd.update(Some(&cur), None, Some(&view(901)));
    let base = sd.output();
    let mut changed = 0u64;
    for y in 0..h {
        for x in 0..w {
            if bright.pixel(x, y) != base.pixel(x, y) {
                changed += 1;
            }
        }
    }
    changed as f64 / (f64::from(w) * f64::from(h))
}

/// The label that pulses the LARGEST area on `template`. It is not the longest one: a message
/// is drawn at the design size until it no longer fits and is shrunk from then on, so the area
/// peaks at a message that still fits at (or near) full size and falls after it. Every length
/// of wide capitals the limit admits is measured at 1080p, so the peak is found, not assumed.
fn largest_area_label(template: StageTemplate) -> (TimeUpLabel, f64) {
    (1..=MAX_TIME_UP_LABEL_CHARS)
        .map(|n| {
            let label = TimeUpLabel::new(&"W".repeat(n));
            (label, label_pulse_area(template, label, 1920, 1080))
        })
        .fold((TimeUpLabel::default(), 0.0), |best, (l, a)| {
            if a > best.1 {
                (l, a)
            } else {
                best
            }
        })
}

#[test]
fn the_worst_custom_time_up_messages_stay_within_the_fr175_limits_on_every_template() {
    const LIMIT: f64 = 3.0;
    let longest = widest_label();
    assert_eq!(longest.as_str().chars().count(), MAX_TIME_UP_LABEL_CHARS);
    for (name, template) in TEMPLATES {
        let (peak, peak_area) = largest_area_label(template);
        let default_area = label_pulse_area(template, TimeUpLabel::default(), 1920, 1080);
        println!(
            "FR-175 {name:>11} largest-area message: {} chars, area={:.3}% (default {:.3}%)",
            peak.as_str().chars().count(),
            peak_area * 100.0,
            default_area * 100.0
        );
        // The search is not vacuous: the peak pulses at least as much as the default words and
        // the longest message do (it is the maximum over a set containing the longest).
        assert!(
            peak_area >= default_area && peak_area > 0.0,
            "{name}: peak search found nothing"
        );
        for (what, label) in [("longest", longest), ("largest-area", peak)] {
            let view = |e: u32| timed_up(e).with_time_up(TimeUpMode::ShowMessage, label);
            let frames = capture_with(template, view);
            // Not vacuous: the message pulses, so the capture varies.
            assert!(
                frames.iter().any(|f| f != &frames[0]),
                "{name}/{what}: the capture never changes — the rate below is vacuous"
            );
            let report = analyze_flashes(&frames, FPS);
            println!(
                "FR-175 {name:>11} {what} message: luminance={:.3}/s red={:.3}/s passes={}",
                report.luminance_flashes_per_sec, report.red_flashes_per_sec, report.passes
            );
            assert!(
                report.passes,
                "{name}/{what}: the TIME UP message fails the analyzer"
            );
            assert!(report.luminance_flashes_per_sec <= LIMIT);
            assert!(report.red_flashes_per_sec <= LIMIT);

            // The area half, at true 1080p: under WCAG's small-safe 25 %.
            let area = label_pulse_area(template, label, 1920, 1080);
            println!(
                "FR-175 {name:>11} {what} message pulsing area={:.3}%",
                area * 100.0
            );
            assert!(
                area > 0.0,
                "{name}/{what}: the message does not pulse at all"
            );
            assert!(
                area < 0.25,
                "{name}/{what}: the message pulses over {:.2}% of the screen",
                area * 100.0
            );
        }
        // The default words still render their own (different) screen.
        let default_frames = capture(template);
        let long_frames = capture_with(template, |e| {
            timed_up(e).with_time_up(TimeUpMode::ShowMessage, longest)
        });
        assert!(
            long_frames[0] != default_frames[0],
            "{name}: the custom message rendered the same screen as the default"
        );
    }
}

/// Hold-at-zero and count-over draw no wash and no pulse. Hold-at-zero draws a frozen screen,
/// so the analyzer must report ZERO flashes (a stronger claim than "under 3"). Count-over keeps
/// changing its red digits once a second; the analyzer registers that as at most the same
/// 0.5 red transitions/sec as the default TIME UP pulse, and it must stay within the FR-175
/// limits on every template.
#[test]
fn hold_at_zero_and_count_over_stay_within_the_fr175_limits_on_every_template() {
    const LIMIT: f64 = 3.0;
    for (name, template) in TEMPLATES {
        let at = |mode: TimeUpMode| {
            move |e: u32| {
                TimerView {
                    overrun_secs: e - 868,
                    ..timed_up(e)
                }
                .with_time_up(mode, TimeUpLabel::default())
            }
        };
        let hold = capture_with(template, at(TimeUpMode::HoldAtZero));
        let report = analyze_flashes(&hold, FPS);
        println!(
            "FR-175 {name:>11} hold-at-zero: luminance={:.3}/s red={:.3}/s",
            report.luminance_flashes_per_sec, report.red_flashes_per_sec
        );
        assert!(
            hold.iter().all(|f| f == &hold[0]),
            "{name}: hold-at-zero changed between frames — it must hold still"
        );
        assert_eq!(
            report.luminance_flashes_per_sec, 0.0,
            "{name}: hold-at-zero flashed"
        );
        assert_eq!(
            report.red_flashes_per_sec, 0.0,
            "{name}: hold-at-zero red flash"
        );

        let over = capture_with(template, at(TimeUpMode::CountOver));
        assert!(
            over.iter().any(|f| f != &over[0]),
            "{name}: count-over never changed — it must keep counting"
        );
        let report = analyze_flashes(&over, FPS);
        println!(
            "FR-175 {name:>11} count-over: luminance={:.3}/s red={:.3}/s passes={}",
            report.luminance_flashes_per_sec, report.red_flashes_per_sec, report.passes
        );
        assert!(report.passes, "{name}: count-over fails the analyzer");
        assert!(report.luminance_flashes_per_sec <= LIMIT);
        assert!(report.red_flashes_per_sec <= LIMIT);
    }
}

/// Each behaviour renders a DIFFERENT screen at the same instant past zero: without this the
/// two steady modes could silently collapse into the TIME UP screen (or into each other) and
/// every test above would still pass.
#[test]
fn each_time_up_behaviour_renders_its_own_screen() {
    for (name, template) in TEMPLATES {
        let mut sd = stage_at(template, CAP_W, CAP_H);
        let cur = slide("Sermon", &[]);
        let mut render = |v: TimerView| {
            sd.update(Some(&cur), None, Some(&v));
            sd.output().clone()
        };
        let label = TimeUpLabel::default();
        let show = render(timed_up(900).with_time_up(TimeUpMode::ShowMessage, label));
        let hold = render(timed_up(900).with_time_up(TimeUpMode::HoldAtZero, label));
        let over = render(timed_up(900).with_time_up(TimeUpMode::CountOver, label));
        assert!(show != hold, "{name}: hold-at-zero drew the TIME UP screen");
        assert!(show != over, "{name}: count-over drew the TIME UP screen");
        assert!(
            hold != over,
            "{name}: hold-at-zero and count-over drew the same screen"
        );
    }
}

#[test]
fn a_time_up_label_is_bounded_and_never_blank() {
    let long = "x".repeat(MAX_TIME_UP_LABEL_CHARS * 10);
    assert_eq!(
        TimeUpLabel::new(&long).as_str().chars().count(),
        MAX_TIME_UP_LABEL_CHARS
    );
    // Multi-byte characters are cut on a character boundary, never mid-encoding.
    let wide = "é".repeat(MAX_TIME_UP_LABEL_CHARS + 3);
    assert_eq!(
        TimeUpLabel::new(&wide).as_str(),
        "é".repeat(MAX_TIME_UP_LABEL_CHARS)
    );
    assert_eq!(TimeUpLabel::new("   ").as_str(), DEFAULT_TIME_UP_LABEL);
    assert_eq!(TimeUpLabel::new("\n\t").as_str(), DEFAULT_TIME_UP_LABEL);
    assert_eq!(TimeUpLabel::new("  Wrap up \u{7}").as_str(), "Wrap up");
    assert_eq!(TimeUpLabel::default().as_str(), "TIME UP");
}

/// The longest message is shrunk to fit: on the full-width timer-only screen it leaves the
/// outer 4 % of each side exactly as the default TIME UP screen leaves it. Unfitted, 24 wide
/// capitals at the design size run off both edges of the frame.
#[test]
fn the_longest_custom_message_is_fitted_inside_the_frame() {
    let cur = slide("Sermon", &[]);
    let mut sd = stage_at(StageTemplate::TimerOnly, 1920, 1080);
    sd.update(Some(&cur), None, Some(&timed_up(900)));
    let default_screen = sd.output().clone();
    let long = timed_up(900).with_time_up(TimeUpMode::ShowMessage, widest_label());
    sd.update(Some(&cur), None, Some(&long));
    let long_screen = sd.output().clone();
    assert!(
        long_screen != default_screen,
        "premise: the long message is drawn"
    );
    let margin = 1920 * 4 / 100;
    for y in 0..1080 {
        for x in (0..margin).chain(1920 - margin..1920) {
            assert_eq!(
                long_screen.pixel(x, y),
                default_screen.pixel(x, y),
                "the longest TIME UP message reaches the frame edge at ({x},{y})"
            );
        }
    }
}
