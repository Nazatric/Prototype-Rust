//! The front-end's ambient movie (block 103).
//!
//! ## Why this exists
//!
//! The retail front-end is not just the Scaleform (`.gfx`) screens.  The
//! decompiled engine (`re/arefaris/src/code/proto/frontendstate.cpp`,
//! `proto::FrontEndState::PlayAmbientMovie`) plays a Bink movie BEHIND them:
//!
//! ```text
//! sAmbientMovieStart = "movies/fe_ambientMovie_start.bik"   (plays once)
//! sAmbientMovieLoop  = "movies/fe_ambientMovie_1.bik"       (loops)
//! ```
//!
//! Both are present in the user's `movies.rcf` (13,275,304 B and
//! 58,061,816 B), and the decoded loop is the red glitch field with the code
//! columns and gauges seen in the shipped main menu.  Without it the menu is
//! a few text rows over black — which is exactly what block 101/102 showed.
//!
//! ## Shape
//!
//! Decoding 1280×720 Bink costs ~14.6 ms a frame on this phone (measured by
//! `examples/ambient_probe.rs`), so it cannot run on the frame thread.  One
//! worker decodes at the movie's own 29.97 fps and publishes the newest RGBA
//! frame under a mutex; the UI thread uploads it to a texture whenever the
//! generation counter moved, and drops frames when it is busy.  The movie is
//! silent (0 audio tracks), so there is no audio path.
//!
//! Playback is paused (`set_active(false)`) outside the front-end: the
//! ambient belongs to the menu, not to the game.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::movie::{find_movie_by_name, BootMovie, MoviePlayerState};

/// One decoded ambient frame, tagged so the UI can tell whether it is new.
pub struct AmbientFrame {
    /// Monotonic counter — the UI uploads when this changes.
    pub generation: u64,
    /// Frame width in pixels (the movie's own, 1280 here).
    pub width: u32,
    /// Frame height in pixels (720).
    pub height: u32,
    /// Tightly packed RGBA8, `4·w·h` bytes.
    pub rgba: Vec<u8>,
}

/// What the ambient decoder should be doing (P1-33).
///
/// The retail front-end state machine (`FrontEndState::PlayAmbientMovie` /
/// `StopAmbientMovie`) stops the ambient while the legal screen, logos and
/// attract movie run, plays `fe_ambientMovie_start` once then loops
/// `fe_ambientMovie_1` behind the start/autosave screens, and loops the
/// ambient behind the main menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AmbientMode {
    /// Paused / blank (legal screen, logos, attract movie, in-game).
    Idle = 0,
    /// Play `fe_ambientMovie_start` once from frame 0, then loop
    /// `fe_ambientMovie_1` from frame 0 behind the startup screens.
    Start = 1,
    /// Loop `fe_ambientMovie_1` from [`MENU_START_FRAME`] behind the menu.
    Loop = 2,
}

impl AmbientMode {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => AmbientMode::Start,
            2 => AmbientMode::Loop,
            _ => AmbientMode::Idle,
        }
    }
}

/// A running ambient-movie decoder.
pub struct AmbientWorker {
    shared: Arc<Mutex<Option<AmbientFrame>>>,
    stop: Arc<AtomicBool>,
    mode: Arc<AtomicU8>,
    thread: Option<std::thread::JoinHandle<()>>,
    size: (u32, u32),
    movies: (Option<BootMovie>, Option<BootMovie>),
}

impl AmbientWorker {
    /// Resolve the two shipped ambient movies and start decoding.
    ///
    /// Fails when neither movie is in the user's archives (a bare install
    /// without `movies.rcf`) — the caller falls back to the plain front-end
    /// exactly as before.
    pub fn spawn(archives: Vec<PathBuf>) -> Result<Self, String> {
        let start = find_movie_by_name(&archives, "fe_ambientMovie_start");
        let loop_movie = find_movie_by_name(&archives, "fe_ambientMovie_1");
        let first = start.as_ref().or(loop_movie.as_ref()).ok_or_else(|| {
            "ambient: neither fe_ambientMovie_start nor fe_ambientMovie_1 is in the archives"
                .to_string()
        })?;
        // Read the real dims once here, so the GPU texture can be created
        // before the first frame arrives.
        let probe = MoviePlayerState::open(first).map_err(|e| format!("ambient: open: {e}"))?;
        let size = (probe.width(), probe.height());
        drop(probe);

        let shared = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let mode = Arc::new(AtomicU8::new(AmbientMode::Loop as u8));
        let (shared_t, stop_t, mode_t) = (shared.clone(), stop.clone(), mode.clone());
        let (start_t, loop_t) = (start.clone(), loop_movie.clone());
        let thread = std::thread::Builder::new()
            .name("front-end-ambient".to_string())
            .stack_size(8 << 20)
            .spawn(move || {
                run(shared_t, stop_t, mode_t, start_t, loop_t);
            })
            .map_err(|e| format!("ambient: spawn: {e}"))?;

        log::info!(
            "front-end: ambient movie on a worker — {}x{}, start {} / loop {}",
            size.0,
            size.1,
            start.is_some(),
            loop_movie.is_some()
        );
        Ok(Self { shared, stop, mode, thread: Some(thread), size, movies: (start, loop_movie) })
    }

    /// The newest decoded frame, if any.  The caller compares `generation`
    /// with what it already uploaded.
    pub fn latest(&self) -> Option<AmbientFrame> {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|f| AmbientFrame {
                generation: f.generation,
                width: f.width,
                height: f.height,
                rgba: f.rgba.clone(),
            })
    }

    /// The newest published generation — cheap (no pixel copy), so the
    /// frame loop can poll it every frame and clone only on a change.
    pub fn generation(&self) -> u64 {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|f| f.generation)
            .unwrap_or(0)
    }

    /// Select the ambient playback mode (Idle / Start / Loop).
    pub fn set_mode(&self, mode: AmbientMode) {
        self.mode.store(mode as u8, Ordering::Relaxed);
    }

    /// The currently selected ambient mode.
    pub fn mode(&self) -> AmbientMode {
        AmbientMode::from_u8(self.mode.load(Ordering::Relaxed))
    }

    /// Pause/resume decoding (paused while the game screen owns the frame).
    /// `false` selects [`AmbientMode::Idle`]; `true` selects
    /// [`AmbientMode::Loop`] (the menu loop).
    pub fn set_active(&self, on: bool) {
        self.set_mode(if on { AmbientMode::Loop } else { AmbientMode::Idle });
    }

    /// `(width, height)` of the ambient frames.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The movie identities, for the boot log.
    pub fn movies(&self) -> &(Option<BootMovie>, Option<BootMovie>) {
        &self.movies
    }
}

impl Drop for AmbientWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Frame of `fe_ambientMovie_1` the front-end starts the loop at: 240
/// (8.0 s).  Measured with `examples/ambient_probe.rs` — the movie opens on
/// the `[PROTOTYPE]` logo, which is gone by frame 240, leaving exactly the
/// code-column / smoky-figure artwork the retail main-menu reference shows.
pub const MENU_START_FRAME: usize = 240;

/// The decode loop: paced by the movie's own clock
/// (`MoviePlayerState::advance`).  In [`AmbientMode::Start`] the startup
/// movie `fe_ambientMovie_start` plays once from frame 0 and is followed by
/// `fe_ambientMovie_1` from frame 0; in [`AmbientMode::Loop`] the loop movie
/// opens at [`MENU_START_FRAME`] (8.0 s, past the logo); in
/// [`AmbientMode::Idle`] the decoder sleeps and drops its open player so
/// the next Start/Loop restarts cleanly.
fn run(
    shared: Arc<Mutex<Option<AmbientFrame>>>,
    stop: Arc<AtomicBool>,
    mode: Arc<AtomicU8>,
    start: Option<BootMovie>,
    loop_movie: Option<BootMovie>,
) {
    let mut state: Option<MoviePlayerState> = None;
    let mut current: Option<AmbientMode> = None;
    let mut start_pending = true;
    let mut generation = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let m = AmbientMode::from_u8(mode.load(Ordering::Relaxed));
        if m == AmbientMode::Idle {
            if state.take().is_some() {
                log::info!("front-end: ambient decoder paused (Idle)");
            }
            current = Some(AmbientMode::Idle);
            start_pending = true;
            std::thread::sleep(Duration::from_millis(40));
            continue;
        }
        if current != Some(m) {
            current = Some(m);
            state = None;
            start_pending = m == AmbientMode::Start;
            log::info!("front-end: ambient decoder mode -> {m:?}");
        }
        if state.is_none() {
            let (movie, from_frame, label) = match m {
                AmbientMode::Start => {
                    if start_pending {
                        match (&start, &loop_movie) {
                            (Some(s), _) => (Some(s), 0usize, "fe_ambientMovie_start"),
                            (None, l) => (l.as_ref(), 0usize, "fe_ambientMovie_1"),
                        }
                    } else {
                        (
                            loop_movie.as_ref().or(start.as_ref()),
                            0usize,
                            "fe_ambientMovie_1 (startup loop)",
                        )
                    }
                }
                AmbientMode::Loop => (
                    loop_movie.as_ref().or(start.as_ref()),
                    MENU_START_FRAME,
                    "fe_ambientMovie_1 (menu loop)",
                ),
                AmbientMode::Idle => unreachable!(),
            };
            let Some(movie) = movie else {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            match MoviePlayerState::open(movie) {
                Ok(mut s) => {
                    log::info!(
                        "front-end: ambient movie open ({label}) — {}x{}, {} frame(s) at {}/{} fps",
                        s.width(),
                        s.height(),
                        s.frame_count(),
                        s.fps().0,
                        s.fps().1
                    );
                    if from_frame > 0 {
                        // Start where the menu artwork begins, not on the logo.
                        match s.seek_to(from_frame, Instant::now()) {
                            Ok(at) => log::info!("front-end: ambient starts at frame {at}"),
                            Err(e) => {
                                log::warn!("front-end: ambient seek failed ({e}) — from 0")
                            }
                        }
                    }
                    if m == AmbientMode::Start && start_pending && start.is_some() {
                        // This open is the one-shot startup movie; once it
                        // ends the next open uses the loop movie from 0.
                        start_pending = false;
                    }
                    state = Some(s);
                }
                Err(e) => {
                    log::warn!("front-end: ambient movie open failed ({e})");
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }
        let s = state.as_mut().expect("state was just ensured");
        match s.advance(Instant::now()) {
            Ok(adv) => {
                if adv.frames_decoded > 0 && !s.rgba().is_empty() {
                    generation += 1;
                    let frame = AmbientFrame {
                        generation,
                        width: s.width(),
                        height: s.height(),
                        rgba: s.rgba().to_vec(),
                    };
                    *shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
                }
                if adv.ended {
                    state = None;
                } else if adv.frames_decoded == 0 {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            Err(e) => {
                log::warn!("front-end: ambient movie decode failed ({e}) — restarting the loop");
                state = None;
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
}
