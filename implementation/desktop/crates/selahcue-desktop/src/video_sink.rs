//! Per-output NDI video delivery — the host sink that broadcasts a composed audience feed as
//! an NDI source (Screens page "NDI OUTPUT"). FEATURE-GATED behind `ndi`: the default build
//! contains no NDI code at all (mirrors the `selahcue-stt` whisper/cpal precedent), so
//! `make ci` stays native-free. Even with the feature on, nothing is linked at build time:
//! grafton-ndi 3 loads the NDI runtime library when the first sender starts. The NDI *setup*
//! (name/enable, persisted + surfaced) works in every build; only the actual transmission
//! needs `--features ndi` plus NDI's official runtime, installed by the user and verified as
//! NDI-signed before it loads (see [`load_plan`]; no installer bundles NDI, 17tnw2bmc7j).
//!
//! Design: a tiny object-safe [`VideoSink`] seam. [`NdiOutput::new`] returns `None` when NDI is
//! unavailable (feature off, or the runtime failed to init), so the host creates no sender and
//! never composes a frame for it — zero cost in the default build. When the `ndi` feature is
//! on, it wraps a real `grafton-ndi` sender (Apache-2.0; NDI SDK 6). SelahCue's RGBA8
//! `FrameBuffer` maps straight to NDIlib RGBA — no pixel conversion.

use selahcue_engine::raster::FrameBuffer;

/// Whether THIS build can transmit NDI on the network — i.e. the `ndi` feature is compiled
/// in. It says nothing about whether a runtime library is present at run time: a missing
/// runtime makes [`NdiOutput::new`] return `None` (and logs why). The default build is `false`: the NDI
/// *setup* (name/enable) still persists and surfaces, but no source is broadcast, so the host
/// (and, via it, the operator) can tell the difference between "configured" and "on air"
/// instead of silently pretending to broadcast. Build to transmit: `--features ndi`.
pub const TRANSMIT_AVAILABLE: bool = cfg!(feature = "ndi");

/// Receives composed RGBA frames for one output and delivers them (e.g. as an NDI source).
/// Object-safe so the host holds a `Box<dyn VideoSink>` per enabled output.
pub trait VideoSink {
    /// Deliver one composed frame. `rgba` is row-major RGBA8 (`w * h * 4` bytes).
    fn send_frame(&mut self, w: u32, h: u32, rgba: &[u8]);
}

/// One managed NDI output: the source name it broadcasts + its live sink. Dropping it closes
/// the underlying NDI source (RAII), which is how the host keeps the sender set bounded as
/// screens are disabled / deleted / renamed.
pub struct NdiOutput {
    name: String,
    sink: Box<dyn VideoSink>,
}

impl NdiOutput {
    /// The NDI source name this output broadcasts.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Create an NDI output broadcasting `name` at `w×h` / `fps`, or `None` when NDI delivery
    /// is unavailable (the `ndi` feature is off, or the runtime/init failed). On `None` the host
    /// creates no sender and composes no frames for the screen.
    pub fn new(name: &str, w: u32, h: u32, fps: u16) -> Option<Self> {
        make_sink(name, w, h, fps).map(|sink| NdiOutput {
            name: name.to_string(),
            sink,
        })
    }

    /// Broadcast one composed frame.
    pub fn send(&mut self, fb: &FrameBuffer) {
        self.sink.send_frame(fb.width(), fb.height(), fb.bytes());
    }
}

#[cfg(feature = "ndi")]
fn make_sink(name: &str, w: u32, h: u32, fps: u16) -> Option<Box<dyn VideoSink>> {
    ndi_backend::NdiSink::new(name, w, h, fps).map(|s| Box::new(s) as Box<dyn VideoSink>)
}

#[cfg(not(feature = "ndi"))]
fn make_sink(_name: &str, _w: u32, _h: u32, _fps: u16) -> Option<Box<dyn VideoSink>> {
    // The `ndi` feature is off: there is no NDI code in this build, so no sink, and the host
    // creates no sender (the config still persists + surfaces). Build with `--features ndi`
    // against the NDI SDK to broadcast for real.
    None
}

/// Which NDI runtime library the output host loads, decided before anything is loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(feature = "ndi"), allow(dead_code))]
enum LoadPlan {
    /// Load exactly this file (NDI's official runtime, signature already verified). No search.
    Exact(std::path::PathBuf),
    /// Debug builds only: grafton-ndi's own search, which is how `make run`/`make output` find
    /// the vendored dev SDK through the Makefile's `NDI_RUNTIME_DIR_V6`. Never in release.
    DevSearch,
    /// NDI stays off; the string is the one log line saying why.
    Off(String),
}

/// Decide the [`LoadPlan`] from what `selahcue_ndi_runtime::status` found. Pure: `dev_search`
/// is passed in so both arms are tested in one binary, and the only caller passes
/// [`dev_search_allowed`].
///
/// A release build loads NDI only from the official location after its signature verified as
/// NDI's; a missing runtime or a bad signature is `Off`, never a fallback to a search path
/// (17tnw2bmc7j). A debug build tries the verified runtime first and otherwise falls back to
/// the search, so a developer's vendored SDK still works.
#[cfg_attr(not(feature = "ndi"), allow(dead_code))]
fn load_plan(status: selahcue_ndi_runtime::RuntimeStatus, dev_search: bool) -> LoadPlan {
    use selahcue_ndi_runtime::RuntimeStatus;
    match status {
        RuntimeStatus::Ready(path) => LoadPlan::Exact(path),
        _ if dev_search => LoadPlan::DevSearch,
        other => LoadPlan::Off(format!("[ndi] NDI output is off: {}", other.describe())),
    }
}

/// Whether this build may fall back to grafton-ndi's library search: debug builds only. The one
/// place the build profile enters the decision, so the `--release` test run pins it.
#[cfg_attr(not(feature = "ndi"), allow(dead_code))]
fn dev_search_allowed() -> bool {
    cfg!(debug_assertions)
}

/// The real NDI backend (grafton-ndi 3.x → NDI SDK 6). Compiled ONLY under `--features ndi`,
/// so the default build never references the native runtime. The runtime library is loaded
/// when the first sender starts, from the path [`load_plan`] chose, so a missing or untrusted
/// runtime is a logged `None` here (NDI stays off) rather than a launch failure. The host
/// retries a failed sender every few seconds (main.rs `NDI_RETRY_BACKOFF`), and grafton-ndi
/// lets a failed selection be repeated, so a runtime the user installs from the Screens page is
/// picked up without restarting the app.
#[cfg(feature = "ndi")]
mod ndi_backend {
    use super::VideoSink;
    use grafton_ndi::{
        FrameRate, Ndi, PixelFormat, Runtime, RuntimeOptions, Sender, SenderOptions, VideoFrame,
    };
    use std::sync::Mutex;

    /// The last "why NDI is off" line logged, so the retry loop logs each distinct reason once
    /// instead of every few seconds. Bounded: one string.
    static LAST_FAILURE: Mutex<Option<String>> = Mutex::new(None);

    fn log_failure_once(line: String) {
        let mut last = LAST_FAILURE.lock().unwrap_or_else(|p| p.into_inner());
        if last.as_deref() != Some(line.as_str()) {
            eprintln!("{line}");
            *last = Some(line);
        }
    }

    /// Start the NDI runtime per [`super::load_plan`]: an exact, verified path (no search, no
    /// fallback), a debug-only search, or a refusal.
    fn start_runtime() -> Result<Ndi, String> {
        let plan = super::load_plan(selahcue_ndi_runtime::status(), super::dev_search_allowed());
        match plan {
            super::LoadPlan::Exact(path) => {
                Runtime::select(&RuntimeOptions::new().library_path(&path))
                    .and_then(|rt| rt.initialize())
                    .map_err(|e| {
                        format!(
                            "[ndi] NDI output is off: the verified runtime at {} did not load: {e}",
                            path.display()
                        )
                    })
            }
            super::LoadPlan::DevSearch => Ndi::new()
                .map_err(|e| format!("[ndi] NDI output is off (debug build, search path): {e}")),
            super::LoadPlan::Off(line) => Err(line),
        }
    }

    /// A live NDI video source. SelahCue's RGBA8 frames go out as NDIlib RGBA (no conversion).
    /// The source closes when this is dropped (RAII).
    pub struct NdiSink {
        // Field order matters for drop order: the frame + sender drop before the NDI runtime.
        frame: VideoFrame,
        sender: Sender,
        _ndi: Ndi,
        // Broadcast frame rate, kept so a mid-stream resolution change can rebuild the frame
        // without silently dropping back to grafton-ndi's 60 fps default.
        fps: FrameRate,
    }

    impl NdiSink {
        pub fn new(name: &str, w: u32, h: u32, fps: u16) -> Option<Self> {
            let ndi = match start_runtime() {
                Ok(ndi) => {
                    *LAST_FAILURE.lock().unwrap_or_else(|p| p.into_inner()) = None;
                    let path = ndi.info().library_path();
                    eprintln!(
                        "[ndi] runtime loaded from {}",
                        path.map_or_else(|| "(unknown)".into(), |p| p.display().to_string())
                    );
                    ndi
                }
                Err(line) => {
                    // grafton-ndi 2 linked the runtime, so a missing one stopped the process;
                    // now it is a quiet `None` unless we say why (17tnw2bm4bf review).
                    log_failure_once(line);
                    return None;
                }
            };
            // grafton-ndi 3 defaults to square pixels (aspect follows width:height); 2.x always
            // declared 16:9, which mislabelled 4:3 and 5:4 outputs.
            let opts = SenderOptions::new(name).clock_video(true);
            let sender = Sender::new(&ndi, &opts).ok()?;
            let fps = FrameRate::new(u32::from(fps.max(1)), 1).ok()?;
            let frame = VideoFrame::builder()
                .resolution(w, h)
                .frame_rate(fps)
                .pixel_format(PixelFormat::Rgba)
                .build()
                .ok()?;
            Some(NdiSink {
                frame,
                sender,
                _ndi: ndi,
                fps,
            })
        }
    }

    /// Live check on a machine with NDI's official runtime installed: the real backend loads
    /// it by its exact verified path (run with `--release --features ndi -- --ignored`, so the
    /// search fallback is compiled out and only the verified path can succeed).
    #[cfg(test)]
    #[test]
    #[ignore = "needs NDI's official runtime installed on this machine"]
    fn the_installed_official_runtime_loads_by_its_exact_path() {
        let status = selahcue_ndi_runtime::status();
        let selahcue_ndi_runtime::RuntimeStatus::Ready(expected) = status else {
            panic!("NDI's official runtime is not installed and verified here: {status:?}");
        };
        let ndi = start_runtime().expect("the verified runtime must load");
        assert_eq!(
            ndi.info().library_path(),
            Some(expected.as_path()),
            "loaded a different file than the verified one"
        );
    }

    impl VideoSink for NdiSink {
        fn send_frame(&mut self, w: u32, h: u32, rgba: &[u8]) {
            // A resolution drift (rare) rebuilds the frame; a build failure keeps the old size
            // and simply skips this frame rather than panicking (never-blank discipline).
            if self.frame.width() != w || self.frame.height() != h {
                match VideoFrame::builder()
                    .resolution(w, h)
                    .frame_rate(self.fps)
                    .pixel_format(PixelFormat::Rgba)
                    .build()
                {
                    Ok(f) => self.frame = f,
                    Err(_) => return,
                }
            }
            let dst = self.frame.data_mut();
            let n = dst.len().min(rgba.len());
            dst[..n].copy_from_slice(&rgba[..n]);
            // A failed send drops this one frame; the next frame tries again (never-blank).
            let _ = self.sender.send_video(&self.frame);
        }
    }
}

#[cfg(test)]
mod load_plan_tests {
    use super::{dev_search_allowed, load_plan, LoadPlan};
    use selahcue_ndi_runtime::RuntimeStatus;
    use std::path::PathBuf;

    fn refusals() -> Vec<RuntimeStatus> {
        vec![
            RuntimeStatus::NotInstalled {
                expected: PathBuf::from("/usr/local/lib/libndi.dylib"),
            },
            RuntimeStatus::Untrusted {
                path: PathBuf::from("/usr/local/lib/libndi.dylib"),
                reason: "not signed by NDI's Developer ID".into(),
            },
            RuntimeStatus::Unsupported,
        ]
    }

    #[test]
    fn a_verified_runtime_is_loaded_by_exact_path_in_every_profile() {
        let path = PathBuf::from("/usr/local/lib/libndi.dylib");
        for dev in [false, true] {
            assert_eq!(
                load_plan(RuntimeStatus::Ready(path.clone()), dev),
                LoadPlan::Exact(path.clone())
            );
        }
    }

    #[test]
    fn without_dev_search_a_missing_or_untrusted_runtime_turns_ndi_off_with_one_line() {
        for status in refusals() {
            let why = status.describe();
            match load_plan(status, false) {
                LoadPlan::Off(line) => {
                    assert!(line.starts_with("[ndi] NDI output is off: "), "{line}");
                    assert!(line.contains(&why), "{line}");
                    assert!(!line.contains('\n'), "one line: {line:?}");
                }
                other => panic!("release policy must refuse, got {other:?}"),
            }
        }
    }

    #[test]
    fn dev_search_is_the_only_way_to_reach_the_search_path() {
        for status in refusals() {
            assert_eq!(load_plan(status, true), LoadPlan::DevSearch);
        }
    }

    /// Pins the wiring, not just the rule: this runs in debug (`make test`) and in the
    /// `--release` run, and fails in whichever profile the call site's answer is wrong for.
    #[test]
    fn this_build_allows_the_search_path_iff_it_is_a_debug_build() {
        assert_eq!(dev_search_allowed(), cfg!(debug_assertions));
        let plan = load_plan(RuntimeStatus::Unsupported, dev_search_allowed());
        if cfg!(debug_assertions) {
            assert_eq!(plan, LoadPlan::DevSearch);
        } else {
            assert!(
                matches!(plan, LoadPlan::Off(_)),
                "a release build must never search: {plan:?}"
            );
        }
    }
}
