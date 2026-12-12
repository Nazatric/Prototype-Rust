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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// A running ambient-movie decoder.
pub struct AmbientWorker {
    shared: Arc<Mutex<Option<AmbientFrame>>>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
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
        let active = Arc::new(AtomicBool::new(true));
        let (shared_t, stop_t, active_t) = (shared.clone(), stop.clone(), active.clone());
        let (start_t, loop_t) = (start.clone(), loop_movie.clone());
        let thread = std::thread::Builder::new()
            .name("front-end-ambient".to_string())
            .stack_size(8 << 20)
            .spawn(move || {
                run(shared_t, stop_t, active_t, start_t, loop_t);
            })
            .map_err(|e| format!("ambient: spawn: {e}"))?;

        log::info!(
            "front-end: ambient movie on a worker — {}x{}, start {} / loop {}",
            size.0,
            size.1,
            start.is_some(),
            loop_movie.is_some()
        );
        Ok(Self { shared, stop, active, thread: Some(thread), size, movies: (start, loop_movie) })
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

    /// Pause/resume decoding (paused while the game screen owns the frame).
    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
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

/// The decode loop: the loop movie forever, paced by the movie's own clock
/// (`MoviePlayerState::advance`).  It opens at [`MENU_START_FRAME`] instead
/// of the logo intro.
fn run(
    shared: Arc<Mutex<Option<AmbientFrame>>>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    start: Option<BootMovie>,
    loop_movie: Option<BootMovie>,
) {
    let mut state: Option<MoviePlayerState> = None;
    let mut used_start = false;
    let mut generation = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if !active.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(40));
            continue;
        }
        if state.is_none() {
            // The logo-intro movie (`fe_ambientMovie_start`) is skipped on
            // purpose: the front-end mounts `protomainmenu.gfx`, whose
            // reference frame has no logo behind it.
            let movie = if !used_start {
                used_start = true;
                loop_movie.as_ref().or(start.as_ref())
            } else {
                loop_movie.as_ref().or(start.as_ref())
            };
            let Some(movie) = movie else {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            match MoviePlayerState::open(movie) {
                Ok(mut s) => {
                    log::info!(
                        "front-end: ambient movie open — {}x{}, {} frame(s) at {}/{} fps",
                        s.width(),
                        s.height(),
                        s.frame_count(),
                        s.fps().0,
                        s.fps().1
                    );
                    // Start where the menu artwork begins, not on the logo.
                    match s.seek_to(MENU_START_FRAME, Instant::now()) {
                        Ok(at) => log::info!("front-end: ambient starts at frame {at}"),
                        Err(e) => log::warn!("front-end: ambient seek failed ({e}) — from 0"),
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
