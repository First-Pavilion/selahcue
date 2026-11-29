//! Per-output NDI video delivery — the host sink that broadcasts a composed audience feed as
//! an NDI source (Screens page "NDI OUTPUT"). FEATURE-GATED behind `ndi`: the default build
//! contains no NDI code at all (mirrors the `selahcue-stt` whisper/cpal precedent), so
//! `make ci` stays native-free. Even with the feature on, nothing is linked at build time:
//! grafton-ndi 3 loads the NDI runtime library when the first sender starts. The NDI *setup*
//! (name/enable, persisted + surfaced) works in every build; only the actual transmission
//! needs `--features ndi` plus an NDI runtime the loader can find (see [`bundled_runtime`]).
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

/// Where a packaged app keeps its own NDI runtime, relative to the running executable's
/// directory, on `os` (`std::env::consts::OS`). `None` where nothing is bundled (Linux ships
/// without NDI, and dev builds in `target/` have no bundle).
///
/// The packaged output host loads THIS file by absolute path rather than letting grafton-ndi
/// search: its default search order puts `NDI_RUNTIME_DIR_V6` ahead of the bundle on macOS and
/// falls through to `PATH`/`DYLD_LIBRARY_PATH` if the bundled copy fails to load, and the
/// crate's own guidance is to pin an application-owned absolute path (17tnw2bm4bf review).
#[cfg_attr(not(feature = "ndi"), allow(dead_code))]
fn bundled_runtime(exe_dir: &std::path::Path, os: &str) -> Option<std::path::PathBuf> {
    match os {
        // NSIS installs the resource beside selahcue-output.exe (tauri.conf.json `resources`).
        "windows" => Some(exe_dir.join("Processing.NDI.Lib.x64.dll")),
        // The .app carries it in Contents/Frameworks (tauri.macos.conf.json `frameworks`);
        // the sidecar runs from Contents/MacOS.
        "macos" => Some(exe_dir.join("../Frameworks/libndi.dylib")),
        _ => None,
    }
}

/// The real NDI backend (grafton-ndi 3.x → NDI SDK 6). Compiled ONLY under `--features ndi`,
/// so the default build never references the native runtime. The runtime library is loaded
/// when the first sender starts — the packaged app's bundled copy by absolute path, otherwise
/// grafton-ndi's default search — so a missing runtime is a logged `None` here (NDI stays
/// off) rather than a launch failure.
#[cfg(feature = "ndi")]
mod ndi_backend {
    use super::VideoSink;
    use grafton_ndi::{
        FrameRate, Ndi, PixelFormat, Runtime, RuntimeOptions, Sender, SenderOptions, VideoFrame,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Set once a runtime load failure has been logged, so the host's 5 s retry backoff does
    /// not repeat the (long) list of tried paths forever.
    static LOAD_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);

    /// Start the NDI runtime: the packaged app's bundled copy by absolute path when it exists
    /// (no search, no fallback), otherwise grafton-ndi's default search — which is how dev runs
    /// find the vendored SDK through the Makefile's `NDI_RUNTIME_DIR_V6`.
    fn start_runtime() -> grafton_ndi::Result<Ndi> {
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                let dir = exe.parent()?;
                super::bundled_runtime(dir, std::env::consts::OS)
            })
            // macOS needs the `..` resolved; on Windows the path is already absolute, and
            // `canonicalize` would add a `\\?\` verbatim prefix the loader need not handle.
            .and_then(|path| {
                if cfg!(windows) {
                    Some(path)
                } else {
                    path.canonicalize().ok()
                }
            })
            .filter(|path| path.is_file());
        match bundled {
            Some(path) => Runtime::select(&RuntimeOptions::new().library_path(path))?.initialize(),
            None => Ndi::new(),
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
                    LOAD_FAILURE_LOGGED.store(false, Ordering::Relaxed);
                    let path = ndi.info().library_path();
                    eprintln!(
                        "[ndi] runtime loaded from {}",
                        path.map_or_else(|| "(unknown)".into(), |p| p.display().to_string())
                    );
                    ndi
                }
                Err(e) => {
                    // grafton-ndi 2 linked the runtime, so a missing one stopped the process;
                    // now it is a quiet `None` unless we say why (17tnw2bm4bf review).
                    if !LOAD_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
                        eprintln!("[ndi] NDI output unavailable, runtime did not load: {e}");
                    }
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
mod bundled_runtime_tests {
    use super::bundled_runtime;
    use std::path::Path;

    #[test]
    fn packaged_runtime_paths_match_the_installer_layouts() {
        let dir = Path::new("/install/dir");
        assert_eq!(
            bundled_runtime(dir, "windows").as_deref(),
            Some(Path::new("/install/dir/Processing.NDI.Lib.x64.dll"))
        );
        assert_eq!(
            bundled_runtime(dir, "macos").as_deref(),
            Some(Path::new("/install/dir/../Frameworks/libndi.dylib"))
        );
        assert_eq!(bundled_runtime(dir, "linux"), None);
    }
}
