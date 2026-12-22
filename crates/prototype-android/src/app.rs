//! The shared winit [`ApplicationHandler`] — ONE app loop for BOTH
//! platforms (M26).
//!
//! # Why a shared handler
//!
//! The loader-style port runs the same discovery → boot → render loop on
//! every host: on Android behind NativeActivity ([`crate::activity`]), on
//! desktop behind a plain winit event loop (the `prototype-demo` crate's
//! `demo-render` bin).  Duplicating the handler would let the two drift,
//! and every desktop run is a free end-to-end test of the Android path.
//! The only Android-specific piece left in `activity` is the entry point
//! itself: `android_main`, the logcat sink, and winit's
//! `with_android_app` event-loop builder.
//!
//! # Lifecycle (identical on both platforms)
//!
//! 1. [`scan_or_setup`] (or [`App::new`]) scans the asset folder.
//!    Nothing usable yet → [`AppState::Setup`]: the app created the
//!    folder and is waiting for the user to copy their own game files in.
//! 2. winit's `resumed` (fires on start AND after every Android pause)
//!    re-scans.  Once ≥1 `.rcf` is found the state is [`AppState::Ready`]
//!    and the boot sequence runs: [`crate::boot::prepare_programs`]
//!    collects, pairs, decodes, translates and cross-checks every shader
//!    pair DEVICE-FREE, then `Renderer::new` creates the wgpu
//!    surface/device on the window and `create_render_pipeline` builds
//!    one real pipeline per pair — THIS is where a real GPU driver first
//!    compiles our translated WGSL.
//! 3. `about_to_wait` → `request_redraw`; `RedrawRequested` → clear frame
//!    (the draw-call path lands with M21b's real mesh data; today's frame
//!    proves the swapchain + the shipped pipelines live).
//! 4. `suspended` (Android pause) drops the renderer and the window —
//!    their surfaces are invalid across a pause.  The next `resumed`
//!    rebuilds everything (re-scan included: the user may have copied
//!    new files while we were backgrounded).  On desktop `suspended`
//!    never fires; `CloseRequested`/`exiting` tear down instead.
//!
//! # Input
//!
//! * Touch (Android, block 89): the left ~42% of the surface is a
//!   VIRTUAL MOVE STICK (analog strafe/forward, camera-relative) and a
//!   right-side drag feeds [`prototype_engine::LookControl`].  The old
//!   single-pointer-as-mouse mapper (`crate::touch`) remains for the
//!   desktop-shaped tests, but gameplay no longer depends on mouse
//!   events (a phone has no keyboard).
//! * Mouse (desktop): `CursorMoved`/`MouseInput` straight into
//!   [`prototype_input::InputEvent`] — Prototype shipped PC-only, so
//!   desktop mouse IS the native input model.
//! * Keyboard (both): `KeyboardInput` → [`map_key`] → the engine's
//!   typed [`prototype_input::KeyCode`] subset.  The winit→KeyCode
//!   table is DESIGN (the engine consumed Win32 VK_* codes; see
//!   `prototype_input`'s module docs — the *destination* enum and its
//!   VK mapping are the recoverable part, not winit's side).
//!
//! # Compile gating
//!
//! This module is gated by `feature = "winit-app"` ONLY — no
//! `target_os` gate.  It compiles and is unit-tested on desktop hosts
//! (winit's desktop backends are pure-Rust to *compile*; no display
//! server is needed for `cargo check`/`test`).  It is entirely safe
//! code: the single workspace `unsafe` surface remains `activity.rs`'s
//! native-glue FFI.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{
    ElementState, MouseButton as WinitMouseButton, TouchPhase as WinitTouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

// TEMP DIAGNOSTIC (remove before handback): first-event probes for the
// Android redraw stall.
static PROBE_ABOUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_REDRAW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_MOVIE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_ADV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_RENDER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_RENDER_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_UPLOAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_UPLOAD_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
use prototype_engine::audio_out::AudioOut;
use prototype_engine::gameplay_sounds::{
    GameplayAudioEvent, GameplaySounds, MenuSound, MenuSoundFamily, SESSION_RATE_HZ,
};
use prototype_engine::look::LookControl;
use prototype_engine::player::{CameraFollow, Player};
use prototype_engine::world_objects::{SpawnReport, WorldObjectSystem};
use prototype_input::{InputEvent, InputState, KeyCode, MouseButton};
use prototype_math::{Mat4, Vec3};
use prototype_render::scene::Camera;
use prototype_render::wgpu_backend::{
    create_render_pipeline, mesh_vertex_bytes, wgpu,
    DebugDrawBatch, GpuPipeline, MeshBatchSource, Renderer, VideoQuad,
};

use crate::asset_folder;
use crate::boot::{boot_summary, prepare_programs, BootReport};
use crate::game_files::{self, GameFileSet, ScanError};
use crate::boot_sequence::{BootMovieKind, BootStage};
use crate::movie::{find_boot_movie, MoviePlayerState};
// Block 55 (NEXT-UP (a)): the boot movie's audio DEVICE edge — the
// live CPAL stream draining the player's shared ring.  Compiles (and
// is exercised) only with `--features audio-cpal`; without it the app
// field below is absent and the boot path is audio-silent as before.
#[cfg(feature = "audio-cpal")]
use crate::movie::MovieAudioEdge;

// Block 57: the GAMEPLAY audio DEVICE edge — the persistent-lifetime
// counterpart of the movie edge, opened over the AudioOut ring.
#[cfg(feature = "audio-cpal")]
use crate::gameplay_audio::GameplayAudioEdge;

/// Which phase the FILE discovery is in (render state is tracked by the
/// [`App`] fields — `renderer.is_some()` — because a device can be Ready
/// without a live surface, and vice versa).
#[derive(Debug, Clone)]
pub enum AppState {
    /// Folder created / waiting for the user to copy game files.
    Setup {
        /// Where the user must copy their files.
        folder: PathBuf,
        /// The failure that stopped the last scan, if any.
        last_error: Option<String>,
    },
    /// At least one `.rcf` found — the engine can boot.
    Ready(GameFileSet),
}

/// Scan-or-setup: the single source of truth for which phase we are in.
///
/// A `Missing` scan result triggers [`asset_folder::bootstrap`] (create
/// the folder on first launch — the loader contract) and reports Setup
/// either way; every other scan outcome maps 1:1.
pub fn scan_or_setup(folder: &std::path::Path) -> AppState {
    match game_files::scan_folder(folder) {
        Ok(set) if game_files::is_bootable(&set) => {
            log::info!(
                "bootable: {} archive(s), {} loose p3d",
                set.rcf_archives.len(),
                set.p3d_files.len()
            );
            AppState::Ready(set)
        }
        Ok(set) => AppState::Setup {
            folder: folder.to_path_buf(),
            last_error: Some(game_files::missing_summary(&set)),
        },
        Err(ScanError::Missing(_)) => match asset_folder::bootstrap(folder) {
            Ok(_ready) => AppState::Setup {
                folder: folder.to_path_buf(),
                last_error: None,
            },
            Err(e) => AppState::Setup {
                folder: folder.to_path_buf(),
                last_error: Some(format!("{e}")),
            },
        },
        Err(e) => AppState::Setup {
            folder: folder.to_path_buf(),
            last_error: Some(format!("{e}")),
        },
    }
}

/// Map a winit key onto the engine's typed [`KeyCode`] subset.
///
/// DESIGN (ours): Prototype consumed Win32 virtual-key codes through its
/// `EngineKeyboardService` (PROVEN strings); the *typed* destination enum
/// is the portable reconstruction.  Which winit key equals which engine
/// key is the obvious physical-keyboard identity (W is W on every
/// platform winit supports), so the table below is LIKELY, not
/// invented-format guesswork.  Keys outside the gameplay subset map to
/// `None` and are dropped.
///
/// Both spellings of Space are accepted: winit reports
/// `NamedKey::Space` on every known backend, but some IME paths deliver
/// `Key::Character(" ")` — accepting both costs nothing and removes a
/// platform-behaviour unknown.
pub fn map_key(key: &Key) -> Option<KeyCode> {
    match key {
        Key::Character(c) => {
            // SmolStr derefs to str; lowercase into a plain String for
            // the match (handles W vs w without an ASCII-only API).
            let lower: String = c.to_lowercase();
            match lower.as_str() {
                "w" => Some(KeyCode::W),
                "a" => Some(KeyCode::A),
                "s" => Some(KeyCode::S),
                "d" => Some(KeyCode::D),
                "e" => Some(KeyCode::E),
                "q" => Some(KeyCode::Q),
                "f" => Some(KeyCode::F),
                "r" => Some(KeyCode::R),
                "1" => Some(KeyCode::One),
                "2" => Some(KeyCode::Two),
                "3" => Some(KeyCode::Three),
                "4" => Some(KeyCode::Four),
                "5" => Some(KeyCode::Five),
                "6" => Some(KeyCode::Six),
                "7" => Some(KeyCode::Seven),
                "8" => Some(KeyCode::Eight),
                "9" => Some(KeyCode::Nine),
                "0" => Some(KeyCode::Zero),
                " " => Some(KeyCode::Space),
                _ => None,
            }
        }
        Key::Named(named) => match named {
            NamedKey::Space => Some(KeyCode::Space),
            NamedKey::ArrowUp => Some(KeyCode::Up),
            NamedKey::ArrowDown => Some(KeyCode::Down),
            NamedKey::ArrowLeft => Some(KeyCode::Left),
            NamedKey::ArrowRight => Some(KeyCode::Right),
            NamedKey::Shift => Some(KeyCode::Shift),
            NamedKey::Control => Some(KeyCode::Control),
            NamedKey::Escape => Some(KeyCode::Escape),
            NamedKey::Enter => Some(KeyCode::Enter),
            NamedKey::Tab => Some(KeyCode::Tab),
            NamedKey::Backspace => Some(KeyCode::Backspace),
            _ => None,
        },
        // IME dead keys / other exotic keys: outside the gameplay subset.
        _ => None,
    }
}

/// The clear colour until meshes draw: the dark blue-grey of the PC
/// frontend's loading screen (eyeballed — DESIGN, not evidence).
const CLEAR: [f64; 4] = [0.08, 0.09, 0.11, 1.0];

/// Block 38: the gameplay audio stage's output rate (Hz) — the ring the
/// CPAL device edge would open at (`cpal_out`'s default stream rate;
/// DESIGN — the stage is device-free, the rate only sizes the per-frame
/// mix).  Block 59: the constant itself now lives in the engine
/// ([`prototype_engine::gameplay_sounds::SESSION_RATE_HZ`]) — the ONE
/// rate the mix runs at and every clip is converted to on spawn.
const AUDIO_SAMPLE_RATE_HZ: f32 = SESSION_RATE_HZ as f32;

/// Block 38: the per-frame audio mix length in frames — the frame's
/// delta-time at [`AUDIO_SAMPLE_RATE_HZ`], clamped to [128, 2048]: the
/// first frame (dt = 0) still feeds a small quantum so the ring never
/// starves, and the frame loop's dt clamp (0.1 s) cannot turn one stall
/// tick into a multi-second mix.  Device-free and unit-tested.
fn audio_frame_count(dt_seconds: f32) -> usize {
    ((dt_seconds.max(0.0) * AUDIO_SAMPLE_RATE_HZ).round() as usize).clamp(128, 2048)
}

// --- Player-camera parameters (block 21) --------------------------------
//
// All LIKELY/DESIGN: the original camera controller lives in
// `proto::CameraBehaviour` (RTTI class) with parameters in .p3d config
// we have not recovered.  These are walkable-feel placeholders, honest
// about being ours.
/// Ground speed, m/s (a run — Prototype's Alex moves fast).
const PLAYER_SPEED: f32 = 12.0;
/// Keyboard turn rate, rad/s (← / → rotate the player around +Y).
const PLAYER_TURN_SPEED: f32 = 2.6;
/// Vertical FOV (rad) — ~80°, close to a console third-person FOV.
const CAMERA_FOV_Y: f32 = 1.4;
/// Near plane, m.
const CAMERA_NEAR: f32 = 0.1;
/// Far plane, m.  Prototype's Manhattan is ~3.4 km × 4.4 km; the
/// streamed batches sit within a few hundred m of the player, so 2500
/// covers the visible set without z-fighting pressure.
const CAMERA_FAR: f32 = 2500.0;
/// Placed-object cube pool size (the nearest N spawners draw).
const BOX_POOL: usize = 32;

/// Block 22: one paired-drawable drawable — the loaded LOCAL-shape
/// batch plus the REAL world placement from its binary record.
struct PairedBatch {
    batch: DebugDrawBatch,
    pos: Vec3,
    quat_xyzw: [f32; 4],
    /// Uniform scale (the record's `scale[0]`; the corpus is
    /// (1,1,1) almost everywhere — non-uniform record scale would
    /// need a scale-matrix helper the math crate does not expose yet).
    scale: f32,
    /// Block 45: the GEOMETRY member's directory hash this paired
    /// mesh came from — the streaming unload key (when the member
    /// stream evicts the member, its paired batches drop with it).
    member_hash: u32,
}

/// Cap on paired records evaluated at boot (the pairing itself is a
/// cheap pass over the retained records).
const PAIR_CAP: usize = 4096;
/// Cap on loaded paired meshes (each is a real vertex/index upload).
/// Block 27 (NEXT-UP item 5): 24 → 96 now that the per-frame distance
/// cull (`select_paired_near`, radius 400 m + draw cap 64) exists —
/// boot density grows 4× while the frame cost stays capped.  Boot
/// decompresses one geometry member per NEW pair-member, so the boot
/// log's `members_decompressed`/`meshes` counters are the CI-visible
/// boot-time signal.
const PAIRED_MESH_CAP: usize = 96;
/// Block 26: per-frame draw radius for the paired pool, m.  DESIGN
/// tuning (LIKELY — the original engine's draw distance is UNKNOWN);
/// `select_paired_near` culls the pool to this radius every frame so a
/// future boot-cap raise cannot turn into a per-frame draw flood.
const PAIRED_DRAW_RADIUS_M: f32 = 400.0;
/// Block 26: max paired draw calls per frame (nearest-first; see
/// `select_paired_near`).  Now the ONLY frame-side limiter: the boot
/// pool is 96 meshes and the cull selects at most this many per frame.
const PAIRED_DRAW_CAP: usize = 64;
/// Cube marker edge length, m.
const BOX_SIZE: f32 = 2.0;
/// Spawn cap for the placed-object database at boot (of 81,370 corpus
/// records — the full set is ~10 MB; phones get the nearest-queried
/// subset from the same real records).
const SPAWN_CAP: usize = 8192;
/// Boot origin: the centre of the densest real cell in `cells.rcf`
/// (Cell_105, 2,127 placed objects; see `catalogs/cell-layout.tsv`).
/// The old origin was an empty patch of Manhattan, so the boot view
/// showed only a handful of props.  Every boot-time proximity query
/// (mesh ordering, paired-drawable ordering) and the player spawn use
/// this point.
const BOOT_ORIGIN: [f32; 3] = [-482.88, 15.03, 956.96];
/// Finger travel from a gamepad stick's centre for full deflection.
const STICK_RADIUS_PX: f32 = 170.0;

/// Block 89: convert a finger position relative to the stick origin into
/// the clamped `(strafe, forward)` axis.  `forward` is positive when the
/// finger moves UP (screen y grows downward); the magnitude is clamped to
/// 1.0 so a diagonal cannot exceed the walk speed.  Device-free and
/// unit-tested.
fn stick_axis(origin: (f32, f32), point: (f32, f32)) -> (f32, f32) {
    let dx = (point.0 - origin.0) / STICK_RADIUS_PX;
    let dy = (point.1 - origin.1) / STICK_RADIUS_PX;
    let mag = (dx * dx + dy * dy).sqrt();
    if mag > 1.0 {
        (dx / mag, -dy / mag)
    } else {
        (dx, -dy)
    }
}
/// Boot mesh cap: 16 was enough to prove the decode path, but it only
/// covered the immediate props.  128 real meshes give the dense cell
/// an actual block to draw; the per-frame member stream still bounds
/// what is uploaded later.
const BOOT_MESH_CAP: usize = 128;
/// Block 83: cap on the player character's skinned meshes (Alex has
/// body + head + both arms; the duplicate left-arm power mesh is
/// skipped).  A small cap keeps a malformed member from flooding the
/// pool.
const ALEX_MESH_CAP: usize = 8;

/// Block 88: one drawn player mesh — the decoded entry it was skinned
/// from and the batch slot its vertex buffer occupies.  The mapping is
/// what lets the per-frame sampler rewrite the right buffer without
/// rebuilding any GPU object.
#[derive(Debug, Clone, Copy)]
struct PlayerPart {
    /// Index into `App::player_entries`.
    entry: usize,
    /// Index into `App::player_batches`.
    batch: usize,
}

/// Block 89: the finger currently driving the left virtual move stick.
#[derive(Debug, Clone, Copy)]
struct TouchStick {
    /// winit touch id owning the stick.
    id: u64,
    /// Touch-down position in surface pixels (stick centre).
    origin: (f32, f32),
    /// Clamped axis: x = strafe, y = forward (up is positive).
    axis: (f32, f32),
    /// Block 95: move samples seen since the finger went down.  The first
    /// one is discarded: MIUI replays the package installer's "Open" tap
    /// into the new window as a DOWN plus a single teleported Moved
    /// (landscape relayout), which used to engage the stick and never
    /// release it.  A real finger produces dozens of samples; one replay
    /// sample must not move the player.
    samples: u8,
}

/// Block 94: the authored menu shell's session state.  Nothing here is
/// persisted: the shell is a customization layer over the shipped game,
/// so a fresh launch always starts in gameplay with the debug line on.
struct UiState {
    /// The modal shell is showing (world input is frozen).
    open: bool,
    /// Which page of the shell.
    page: prototype_render::ui::UiPage,
    /// Fps/position line in the corner.
    show_debug: bool,
    /// Multiplier on the touch overlay's alpha (1.0, 0.7, 0.4).
    hud_alpha: f32,
    /// Camera look-speed step: 0 slow, 1 normal, 2 fast.
    look_sensitivity: u8,
    /// Dev page: the HUD preset applied (`false` = retail idle set).
    hud_all: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            open: false,
            page: prototype_render::ui::UiPage::Root,
            show_debug: true,
            hud_alpha: 1.0,
            look_sensitivity: 1,
            hud_all: false,
        }
    }
}

impl UiState {
    /// Apply a menu action; returns true when the world must not see the
    /// tap.  Kept here (not in the renderer) so the UI stays device-free.
    fn apply(&mut self, action: prototype_render::ui::UiAction) -> bool {
        use prototype_render::ui::UiAction as A;
        match action {
            A::OpenMenu => {
                self.open = true;
                self.page = prototype_render::ui::UiPage::Root;
            }
            A::CloseMenu => self.open = false,
            A::PageTouch => self.page = prototype_render::ui::UiPage::Touch,
            A::PageGraphics => self.page = prototype_render::ui::UiPage::Graphics,
            A::PageAbout => self.page = prototype_render::ui::UiPage::About,
            A::PageDev => self.page = prototype_render::ui::UiPage::Dev,
            A::PageRoot => self.page = prototype_render::ui::UiPage::Root,
            A::ToggleDebug => self.show_debug = !self.show_debug,
            A::CycleHudAlpha => {
                self.hud_alpha = if self.hud_alpha > 0.85 {
                    0.7
                } else if self.hud_alpha > 0.55 {
                    0.4
                } else {
                    1.0
                };
            }
            A::CycleLookSensitivity => {
                self.look_sensitivity = (self.look_sensitivity + 1) % 3;
            }
            // The three dev tools need the app (world, HUD, front-end), so
            // the App handles them; this state machine only owns the page.
            A::DevOpenWorld | A::DevCycleHud | A::DevCutscene | A::DevLogGfx => {}
        }
        true
    }

    /// Drag pixels per radian for the current look-speed step.  Normal
    /// is the engine default (900); slow needs more travel, fast less.
    fn pixels_per_radian(&self) -> f32 {
        match self.look_sensitivity {
            0 => 1800.0,
            2 => 600.0,
            _ => prototype_engine::look::PIXELS_PER_RADIAN,
        }
    }
}

/// Block 44: member-stream budget — how many world members the
/// block-43 state machine keeps desired around the player.  The boot
/// scan's `16` was a MESH cap over a one-shot load; this is the
/// streaming MEMBER budget that replaces the ad-hoc near-first scan
/// per frame.  DESIGN (the engine's real member-load budget is not
/// recovered from the binary); the block-43 policy semantics
/// (budget/hysteresis/settlement) are the tested part.
const MEMBER_STREAM_BUDGET: usize = 16;
/// Block 44: member-stream hysteresis (the keep-radius slack over the
/// worst desired distance) — the block-43 default, carried here.
const MEMBER_STREAM_HYSTERESIS: f32 = 1.5;
/// Block 44: world-mesh pool cap across the streamed lifetime — the
/// GPU-memory bound the per-frame loads fill toward (the boot's
/// one-shot 16-mesh cap was a boot bound, not a lifetime one).  When
/// the pool is full the pass stops (`pool_capped`), un-attempted
/// members stay desired, and unloads free room.  DESIGN tuning.
const MEMBER_MESH_POOL_CAP: usize = 256;

/// Block 44: ONE real mesh → GPU batches through the mesh pipeline
/// (the DLL world pair when the plan exists), with the static
/// DAYLIGHT rows written once — the exact per-mesh block the boot
/// loop has run inline since block 35, now shared with the per-frame
/// member-streaming loads so both paths build batches identically.
fn build_mesh_batches(
    renderer: &mut Renderer,
    mesh_pipeline: &GpuPipeline,
    world_ref: Option<&prototype_render::shader::world::WorldPairPlan>,
    mesh: &prototype_render::scene::SceneMesh,
) -> Vec<DebugDrawBatch> {
    let src = MeshBatchSource::from_mesh(&mesh_pipeline.vertex_layout, mesh);
    let batch = match world_ref {
        Some(plan) => renderer.create_world_mesh_batches(
            std::slice::from_ref(mesh_pipeline),
            std::slice::from_ref(&src),
            plan,
        ),
        None => renderer.create_mesh_batches(
            std::slice::from_ref(mesh_pipeline),
            std::slice::from_ref(&src),
        ),
    };
    if batch.is_empty() {
        return batch;
    }
    // Block 35: static DAYLIGHT rows — written ONCE per batch
    // (constant per draw; the frame loop only touches the matrices).
    // Without them the lit pass outputs black (the c6.w gate) and the
    // to-light vector degenerates.
    if let Some(plan) = world_ref {
        if let Ok(day) = prototype_render::shader::world::daylight_state(plan) {
            let mut day_misses = 0usize;
            for b in &batch {
                for (reg, row) in day.floats() {
                    if !renderer.write_uniform_row(b, true, reg, row) {
                        day_misses += 1;
                    }
                }
                if let Ok(Some((reg, row))) =
                    prototype_render::shader::world::daylight_light_position(plan)
                {
                    if !renderer.write_uniform_row(b, false, reg, row) {
                        day_misses += 1;
                    }
                }
            }
            {
                static LOGGED: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    let rows: Vec<u16> = day.floats().map(|(r, _)| r).collect();
                    log::info!(
                        "daylight rows {:?}, {} miss(es) across {} batch(es)",
                        rows,
                        day_misses,
                        batch.len()
                    );
                }
            }
        }
    }
    batch
}

/// Per-frame player update from the input snapshot, device-free: ← / →
/// yaw the player around +Y (world-space yaw: `q_yaw · q`), WASD then
/// translates via [`Player::move_camera_relative`] in the CAMERA's frame
/// (block 38: the camera yaw is the player's heading plus the look
/// orbit's yaw offset — with a zero orbit this is the legacy
/// player-relative walk, pinned by a test) — which also updates the
/// Idle/Move state and snaps the player to face the movement direction
/// (DESIGN instant snap; the original's smoothed turn is not
/// recovered).  Returns the applied displacement.
fn update_player(player: &mut Player, input: &InputState, follow: &CameraFollow, dt: f32) -> Vec3 {
    update_player_with_axis(player, input, follow, dt, None)
}

/// [`update_player`] plus the block-89 analog stick (strafe, forward),
/// camera-relative like the WASD path.  `None`/zero keeps the legacy
/// keyboard-only behaviour.
fn update_player_with_axis(
    player: &mut Player,
    input: &InputState,
    follow: &CameraFollow,
    dt: f32,
    axis: Option<(f32, f32)>,
) -> Vec3 {
    let mut turn = 0.0f32;
    if input.is_key_down(KeyCode::Left) {
        turn += PLAYER_TURN_SPEED * dt;
    }
    if input.is_key_down(KeyCode::Right) {
        turn -= PLAYER_TURN_SPEED * dt;
    }
    if turn != 0.0 {
        let yaw = prototype_math::Quat::from_axis_angle(Vec3::UP, turn);
        player.transform.rotation = yaw.mul_quat(&player.transform.rotation);
    }
    let camera_yaw = player.yaw() + follow.yaw_offset;
    let mut displacement = player.move_camera_relative(input, dt, PLAYER_SPEED, camera_yaw);
    if let Some((x, y)) = axis {
        let mag = (x * x + y * y).sqrt();
        if mag > 0.12 {
            // Dead zone, then rescale so the usable range is full.
            let scaled = ((mag - 0.12) / 0.88).min(1.0) / mag;
            displacement = displacement
                + player.move_axis_relative((x * scaled, y * scaled), dt, PLAYER_SPEED, camera_yaw);
        }
    }
    displacement
}

/// The frame's camera from the camera-follow parameters: look-at from
/// [`CameraFollow::eye_target`] plus the shared FOV/planes and the
/// surface aspect.  Device-free and unit-tested.
fn frame_camera(follow: &CameraFollow, player: &Player, aspect: f32) -> Camera {
    let (eye, target) = follow.eye_target(player);
    Camera {
        eye,
        target,
        up: Vec3::UP,
        fov_y: CAMERA_FOV_Y,
        aspect,
        near: CAMERA_NEAR,
        far: CAMERA_FAR,
    }
}

/// Block 54: the boot movie's GPU state — the quad pipeline (per boot),
/// the video texture + view + bind group (per movie; the texture's
/// CONTENTS are re-written per frame via `upload_video_frame`).  All of
/// it is device state: dropped on suspend with everything else, rebuilt
/// by the next boot (which re-finds and re-opens the movie — the boot
/// movie replays after a resume, like every other boot-time scan).
struct MovieGpu {
    quad: VideoQuad,
    texture: wgpu::Texture,
    #[allow(dead_code)]
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

/// Block 103: the front-end ambient movie's GPU half — the quad
/// (`video_quad::VIDEO_QUAD_RECT_WGSL`), its video texture, and the group-1
/// rect uniform.  Block 107 changes that rect from "stage-fitted" to
/// "stage-covered": the background fills a wider-than-16:9 phone panel
/// (cropping the movie) while the GFx buttons keep their faithful fit.
struct AmbientGpu {
    quad: VideoQuad,
    texture: wgpu::Texture,
    #[allow(dead_code)]
    view: wgpu::TextureView,
    tex_group: wgpu::BindGroup,
    rect_buffer: wgpu::Buffer,
    rect_group: wgpu::BindGroup,
}

/// NDC rect of the stage scaled to COVER `w`×`h` (crop, never distort).
///
/// The ambient movie is a background: on a phone panel that is wider than
/// 16:9, fitting it by height leaves two black pillars either side of the
/// GFx stage.  Covering fills the panel and crops the movie's own edges
/// instead.  The interactive GFx stage keeps its faithful [`fit_stage`]
/// geometry — only the video behind it is extended.
fn covering_stage_rect(stage: (f32, f32), w: f32, h: f32) -> [f32; 4] {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let scale = (w / stage.0.max(1.0)).max(h / stage.1.max(1.0));
    let (vw, vh) = (stage.0 * scale, stage.1 * scale);
    let ox = (w - vw) * 0.5;
    let oy = (h - vh) * 0.5;
    let l = ox / w * 2.0 - 1.0;
    let r = (ox + vw) / w * 2.0 - 1.0;
    let t = 1.0 - oy / h * 2.0;
    let b = 1.0 - (oy + vh) / h * 2.0;
    [l, t, r, b]
}

/// Block 71: the NIS movie's per-frame step (the device-free half of
/// the picture leg — [`App::step_nis_movie`] computes it, the render
/// loop maps it to upload/draw/fall-through).  `Present`/`Holding`
/// present the quad (the frame is owned by the picture); every other
/// step falls through to the world draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NisMovieStep {
    /// No picture — the world draws.
    Idle,
    /// Playing, nothing due this frame — present the LAST frame.
    Holding,
    /// A fresh frame decoded — upload `rgba()`, then present.
    Present,
    /// The movie ended — the picture dropped, the cutscene stop is
    /// deferred via `pending_nis_stop`; the world draws this frame.
    Finished,
    /// The decode died — the picture dropped, the cutscene plays on
    /// audio-only; the world draws this frame.
    DecodeFailed,
}

/// Block 74: the result of ONE
/// [`App::apply_audio_seam`] batch — the driver's audit, in the
/// fire-and-forget shape the engine's C++ callers used (a failed
/// request never aborts the batch; it lands in `failures` instead).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioSeamApply {
    /// Requests that drove a real serve path (including TRACKED
    /// SILENCE serves — `Ok(0)` is a served state, not a failure).
    pub applied: usize,
    /// Summed frames the successful serves spawned.
    pub frames: usize,
    /// `(native name, diagnostic)` per failed request, in order.
    pub failures: Vec<(&'static str, String)>,
}

/// The whole app state winit drives — shared by the Android activity
/// and the desktop `demo-render` bin.
pub struct App {
    /// The user's asset folder (fixed for the process lifetime).
    folder: PathBuf,
    /// File-discovery phase (re-scanned on every resume).
    state: AppState,
    /// The device-free boot report (shader pairs ready for pipelines).
    boot: Option<BootReport>,
    /// Attributes for the window created on first resume (title/size —
    /// the desktop demo customises them; Android keeps defaults).
    window_attrs: WindowAttributes,
    /// The winit window (None while suspended / not yet created).
    window: Option<Arc<Window>>,
    /// The wgpu renderer (None while suspended / before first boot).
    renderer: Option<Renderer>,
    /// Pipelines created from the boot report (per pair).
    pipelines: Vec<GpuPipeline>,
    /// Block 34: the DLL `default` WORLD pipeline — what world geometry
    /// draws through when the user's engine DLL was found (`None` keeps
    /// the frontend pipeline[0] fallback, logged honestly).
    world_pipeline: Option<GpuPipeline>,
    /// The world pair's WVP register base (CTAB-proven c0; kept from
    /// the plan for the per-frame register-based uniform writes).
    world_wvp_register: u16,
    /// The world pair's model-matrix register base (CTAB-proven c4).
    world_matrix_register: u16,
    /// One drawable debug triangle per pipeline (the vertex-pull proof;
    /// replaced by real meshes when M21b lands).
    batches: Vec<DebugDrawBatch>,
    /// The real world index from the boot scan (M25/block 20) — drives
    /// the per-frame draw selection.
    world_index: Option<prototype_p3d::world::WorldIndex>,
    /// Batch→member provenance + selection (block 20).  `None` while
    /// only debug batches exist (nothing to select among).
    draw_selector: Option<crate::meshes::DrawSelector>,
    /// Block 44: the member-level PHYSICAL stream (the block-43 state
    /// machine + the disk span table) — its per-frame [`MemberLoadSet`]
    /// drives real member fetches and batch unloads.  `None` until the
    /// boot attached it over the scanned world index.
    member_stream: Option<crate::member_stream::MemberMeshStream>,
    /// Block 44: the world pair's DEVICE-FREE plan (kept from boot —
    /// the per-frame streaming loads build batches with the same
    /// daylight rows the boot wrote; the plan is the daylight source).
    world_plan: Option<prototype_render::shader::world::WorldPairPlan>,
    /// Block 44: world-space meshes currently in the GPU pool — the
    /// number the `MEMBER_MESH_POOL_CAP` room math runs against.
    member_meshes: usize,
    /// Block 44: world meshes contributed PER global member index —
    /// the exact subtraction when a member's batches unload (the
    /// pool count would drift if unloads only dropped batches).
    meshes_of_member: std::collections::BTreeMap<usize, usize>,
    /// Block 21: the player entity (M11f) — WASD + ←/→ drive it, the
    /// camera-follow frames it, and its position drives the per-frame
    /// draw selection and the placed-object queries.
    player: Player,
    /// Camera-follow parameters (LIKELY defaults — module docs).
    follow: CameraFollow,
    /// Block 21: the REAL placed-object database spawned from the
    /// world index (engine-side, prototype-engine is now a full dep).
    world_objects: WorldObjectSystem,
    /// The boot's spawn report (logged once, kept for tests).
    spawn_report: Option<SpawnReport>,
    /// Unit-cube markers for the nearest placed objects (pool of
    /// [`BOX_POOL`], pipeline[0]'s layout).
    boxes: Vec<DebugDrawBatch>,
    /// Block 22: the paired-drawable batches — REAL local-shape
    /// geometry (barriers, signs, dumpsters…) whose WORLD placement
    /// comes from the paired binary GameObject record
    /// (translate · rotate · uniform-scale model rows per frame).
    /// Empty until the pairing lands at boot.
    paired: Vec<PairedBatch>,
    /// Block 83: the REAL skinned player character (Alex) decoded from
    /// the user's `alex.p3d` member — bind-pose batches drawn at the
    /// player transform every frame.  Empty when the member is absent
    /// or undecodable (the world still draws).
    player_batches: Vec<DebugDrawBatch>,
    /// Block 88: the decoded skinned entries retained for per-frame
    /// re-skinning (bind-pose `mesh` + source palette/bones + skeleton).
    player_entries: Vec<crate::meshes::SkinnedMeshEntry>,
    /// Block 88: rest-pose world matrices per entry (computed once;
    /// `skin_matrices` needs them on every sample).
    player_rest: Vec<Vec<[[f32; 4]; 4]>>,
    /// Block 88: batch → entry mapping, parallel to the parts actually
    /// drawn (the skipped left-arm duplicate has no mapping).
    player_parts: Vec<PlayerPart>,
    /// Block 88: the vertex layout the player batches were built with.
    player_layout: Option<prototype_render::wgpu_backend::MeshVertexLayout>,
    /// Block 88: the selected pose track (`alex_loco_run_n` preferred).
    player_anim: Option<prototype_p3d::anim::AnimTrack>,
    /// Block 88: looped playback clock (seconds).
    player_anim_time: f32,
    /// Block 93: the idle pose track (`alex_amb_stand`) for the
    /// locomotion state machine (None = no idle data in this build).
    player_anim_idle: Option<prototype_p3d::anim::AnimTrack>,
    /// Block 93: idle-loop clock (seconds).
    player_anim_idle_time: f32,
    /// Block 93: 0 = run, 1 = idle, smoothly crossfaded per vertex.
    player_idle_blend: f32,
    /// Last frame's instant (delta-time source; None until the first
    /// frame — the first update applies dt = 0).
    last_frame: Option<Instant>,
    /// Block 93: rolling frame counter for the periodic fps log.
    perf_frames: u32,
    /// Block 93: accumulated dt over those frames (seconds).
    perf_accum: f32,
    /// Surface aspect ratio (updated on resize + boot).
    aspect: f32,
    /// Block 93: the authored touch overlay (move stick + look hint).
    hud: Option<prototype_render::wgpu_backend::HudOverlay>,
    /// Logged-once flag: a re-skinned vertex payload did not match its
    /// batch's buffer size (block 88; should never happen — reported
    /// honestly instead of corrupting the draw).
    warned_player_reskin: bool,
    /// Logged-once flag: the pipeline lacks the WVP uniform (rows 0 —
    /// meshes/cubes cannot be moved by the camera).
    warned_no_wvp: bool,
    /// Logged-once flag: the frame's selection/camera state.
    logged_first_frame: bool,
    /// Block 100: the game-frame evidence PNG is written once, on the
    /// first frame of an actual game screen (the boot now presents the
    /// menu first, so the old `logged_first_frame` gate saved the menu).
    captured_world_frame: bool,
    /// P1-34b: staged progress of the first `Screen::Game` frame (0 = not
    /// started, 1 = entered, 2 = stream step done, 3 = draws ready,
    /// 4 = presented).  Logged once per stage so a stall in the first game
    /// frame is pinpointed in the device log.
    game_frame_probe: u8,
    /// Live input snapshot (touch + mouse + keyboard feed it).
    input: InputState,
    /// Block 104: the on-screen gamepad's left stick.  A touch only
    /// engages it when it lands on the drawn control — there are no
    /// invisible screen regions any more.
    touch_stick: Option<TouchStick>,
    /// Block 104: the on-screen gamepad's right (look) stick.
    look_stick: Option<TouchStick>,
    /// Block 104: what the gamepad draws (visibility, live deflection).
    pad: prototype_render::hud::GamepadState,
    /// Block 94: the authored menu shell's session state.
    ui: UiState,
    /// Block 94: smoothed fps for the on-screen debug line.
    ui_fps: f32,
    /// Block 105: which shipped `NIS_Player` patch the dev cutscene test
    /// starts next (it cycles, like a dev menu's test list).
    dev_nis_cursor: usize,
    /// Block 105: rectangles of the authored shell as last drawn.  The
    /// shell is only hit-tested while open, and only against this layout,
    /// so a tap can never fire a button that is not on screen.
    ui_layout: prototype_render::ui::UiLayout,
    /// Block 96: the REAL GFx front-end (menu + HUD) read from the user's
    /// own `art.rcf`.  `None` when the archive is absent or unreadable —
    /// the world then boots without any front-end, as before.
    frontend: Option<crate::frontend::FrontEnd>,
    /// Block 96: which real screen is showing.
    screen: crate::frontend::Screen,
    /// Block 103: the retail ambient Bink movie behind the GFx screens
    /// (`movies\fe_ambientMovie_*`), decoded on its own worker.
    ambient: Option<crate::ambient::AmbientWorker>,
    /// Block 103: the ambient movie's GPU half (fitted quad + texture).
    ambient_gpu: Option<AmbientGpu>,
    /// Block 103: generation of the ambient frame last uploaded.
    ambient_generation: u64,
    /// Block 96: menu animation clock (restarts when the menu opens).
    menu_clock: Option<Instant>,
    /// Block 96: cached converted menu frame — the movie plays at 60 fps
    /// and the tessellation must not run more than once per frame index.
    menu_cache: Option<(usize, prototype_render::gfx_ui::GfxFrame)>,
    /// Block 106: cached converted dev-menu frame.  The dev screen is
    /// static; the cache key is the whole [`DevState`], so a selection or
    /// scroll rebuild happens exactly once.
    dev_cache: Option<(
        crate::frontend::DevState,
        prototype_render::gfx_ui::GfxFrame,
    )>,
    /// Reveal clock for the on-demand shipped page (the row container's
    /// 32-frame `INTRO`).
    page_clock: Option<Instant>,
    /// Cached converted page frame, keyed by page, reveal frame, overlay
    /// frame, selected row and surface size.
    page_cache: Option<(
        (crate::frontend::PageId, u16, u16, usize, u64, u32, u32),
        prototype_render::gfx_ui::GfxFrame,
    )>,
    /// Block 97: `protohud.gfx` packed for the GPU, cached for this
    /// surface size (~108k triangles' worth of vertices — re-tessellating
    /// and re-packing every frame cost ~35 fps on device).
    hud_bytes: Option<((u32, u32), Vec<u8>)>,
    /// Block 95 (M2): kinetic collision from the boot world triangles.
    /// Built once from the world meshes actually decoded; the streaming
    /// path is not folded in yet (see the module docs).
    collision: Option<prototype_engine::collide::CollisionWorld>,
    /// Block 95: vertical speed for falling off ledges (m/s, negative
    /// down).  Zero while grounded.
    fall_velocity: f32,
    /// Block 94: touches before this instant are launcher-handover
    /// ghosts.  The tap that opens the app from the package installer is
    /// delivered as a DOWN to the new window and its UP goes to the
    /// installer, so the stick would engage and never release.  A short
    /// post-resume grace window drops those entirely.
    touch_grace: Option<Instant>,
    /// Block 89: physical surface size in pixels (stick region/look).
    touch_extent: (f32, f32),
    /// Block 38: the touch look orbit (second-finger drags feed it;
    /// applied to the camera follow once per frame).
    look: LookControl,
    /// Block 38: the gameplay AUDIO OUTPUT stage (`Mixer` → ring),
    /// ticked once per frame by the gameplay loop.  Block 57: the ring
    /// is SHARED and the CPAL edge drains it in real time (feature
    /// `audio-cpal`).  Block 58: the CONTENT half is live —
    /// `sounds` holds real clips from the user's own audio P3D and
    /// gameplay events spawn real voices into this mixer (the clip ↔
    /// event mapping is a documented DESIGN over the PROVEN
    /// clip-name vocabulary; see `gameplay_sounds`).
    audio: AudioOut,
    /// Block 38: logged-once flag for the first audio tick.
    audio_logged: bool,
    /// Block 58: the gameplay clip registry (the audio CONTENT half)
    /// — real clips RADP-decoded from the user's own P3D audio
    /// archive at boot.  None until a candidate decodes (device-free;
    /// the events degrade to silence without it).
    sounds: Option<GameplaySounds>,
    /// Block 58: a gameplay audio event detected INSIDE the renderer
    /// borrow (the movie→world transition) rides here and fires
    /// AFTER the borrow, still in the same frame (block 55's E0499
    /// lesson: `&mut self` helpers cannot run under `renderer
    /// .as_mut()`).
    pending_gameplay_event: Option<GameplayAudioEvent>,
    /// Block 63: the shard clip server — the embedded block-63 index
    /// over the user's own audio archives; serves ANY of the 14 572
    /// mined semantic clip names lazily (lookup → span read →
    /// decode → play) when the eager registry misses.  Device-free
    /// at construction (the index is compile-time data); every
    /// load failure is logged and degrades to silence.
    shard_server: crate::audio_registry::ShardClipServer,
    /// Block 66: the mission MUSIC GRAPH, decoded at boot from the
    /// user's own audio banks (`00audio.rcf`'s 12 music/ambience
    /// members + `audio\boot_strap.p3d`) — the PROVEN chain
    /// mission-id cue → transition → stem patch → clip names.
    /// Device-free; empty until a music archive serves (the game
    /// boots silent, exactly as before block 66).
    /// [`App::play_mission_music`] turns a mission/transition pair
    /// into rate-clean voices through the shard server.
    music_graph: crate::music_graph::MusicGraph,
    /// Block 67: the mixer TAG of the NIS mix currently playing
    /// (see [`App::play_nis_mix`]) — `None` when no NIS mix runs.
    /// One NIS mix at a time (starting a new one stops the old one —
    /// the engine's cutscenes are modal; DESIGN, documented).
    nis_voice_tag: Option<u64>,
    /// Block 67: monotonically increasing voice-tag source (never
    /// reused within a session, so a stale stop can never hit a
    /// newer unit).
    voice_tag_seq: u64,
    /// Block 67: a NIS-mix unit must be cut at the end of THIS
    /// frame's movie advance (the movie-end arm sits inside the
    /// renderer borrow — the cut itself is a `&mut self` method, so
    /// it DEFERS to the post-borrow tail exactly like
    /// `pending_gameplay_event`).
    pending_nis_mix_stop: bool,
    /// P1-11: the credit roll reached its end inside the renderer borrow;
    /// pop back to Extras in the post-borrow tail (same defer pattern).
    pending_credits_exit: bool,
    /// Block 68: the MISSION SYSTEM — the gameplay state that owns
    /// the current mission id + music transition and turns state
    /// changes into [`crate::mission::MusicRequest`]s served through
    /// the shard clip server (the ladder's top item).  Device-free;
    /// the initial phase is [`crate::mission::MissionPhase::Silent`]
    /// — boot itself starts no music, the frontend entry does.
    mission: crate::mission::MissionSystem,
    /// Block 69: the NIS TRIGGER SYSTEM — the gameplay state that owns
    /// the active cutscene (`NIS_Player` patch object) + the externally
    /// fed movie name (`nis_SetFMVFileName`'s counterpart) and turns
    /// state changes into [`crate::nis::NisRequest`]s served through
    /// the tagged voice lifecycle (the mix) and the PROVEN
    /// `find_movie_by_name` resolver (the movie leg).  Device-free;
    /// idle at boot — nothing starts a cutscene by itself.
    nis: crate::nis::NisSystem,
    /// Block 71: the MID-GAMEPLAY NIS movie player — the cutscene's
    /// PICTURE leg (the render-loop integration).  Present exactly
    /// while the active cutscene's movie plays: the picture is MODAL
    /// (it owns the frame like the boot movie does), it ends the whole
    /// cutscene when the movie ends (the picture is the timeline), and
    /// any [`App::stop_nis`] path drops it.  The player streams out of
    /// the user's own movie archive through the PROVEN span reader —
    /// the movie is never in RAM.
    nis_movie: Option<MoviePlayerState>,
    /// Block 71: the NIS movie's GPU side (quad + video texture + bind
    /// group).  Built LAZILY on the first presented frame (the trigger
    /// may fire before a boot or after a surface rebuild — this method
    /// [`App::play_nis_with_movie`] stays device-free) and dropped with
    /// the picture.
    nis_movie_gpu: Option<MovieGpu>,
    /// Block 71: logged-once flag for the NIS movie's first decoded
    /// frame.
    nis_movie_logged: bool,
    /// Block 71: the NIS movie's audio DEVICE edge (feature
    /// `audio-cpal`) — the same shape as the boot movie's edge, over
    /// THE ring the NIS player writes; opened at picture open, held
    /// through the tail drain after the picture ends, cut immediately
    /// on skip/stop.
    #[cfg(feature = "audio-cpal")]
    nis_movie_audio: Option<MovieAudioEdge>,
    /// Block 71: the active cutscene must STOP at the end of THIS
    /// frame — its picture ended inside the renderer borrow (the
    /// picture-end arm of the frame loop) and the stop is a `&mut
    /// self` method, so it DEFERS to the post-borrow tail exactly
    /// like `pending_nis_mix_stop`.
    pending_nis_stop: bool,
    /// Block 68: the mixer TAG of the current MUSIC unit — the
    /// frontend bed OR the mission stem (one music channel: the
    /// engine's music graph is a single voice bank; the units are
    /// mutually exclusive and every serve cuts the previous one).
    /// `None` when no music unit runs.
    music_unit_tag: Option<u64>,
    /// Block 70: the mixer TAG of the WORLD-BED unit — the free-roam
    /// ambience (the `ambience` patch's 18-stream world master,
    /// folded).  INDEPENDENT of `music_unit_tag`: the ambience patch
    /// lists its own busses (`mixbus = [master, amb, sfx]`, block-70
    /// census) — the world bed is a different channel from the music
    /// graph, so it never rides the music unit's cut-first serve.
    /// `None` when no world bed runs.
    ambience_unit_tag: Option<u64>,
    /// Block 68: the boot movie's end/skip DEFERS the frontend music
    /// start to the post-borrow tail (the arm holds the renderer
    /// borrow — the same defer pattern as `pending_nis_mix_stop`).
    pending_frontend_music_start: bool,
    /// P1-33: last boot-sequence tick instant (the boot screen's dt
    /// clock; the world dt clock below does not run while the Bink
    /// stage movie returns early from the redraw).
    boot_last_tick: Option<Instant>,
    /// P1-33: which boot Bink movie occupies `movie` (Logos / Attract).
    boot_movie_kind: Option<BootMovieKind>,
    /// P1-33: `GotoNextScreen` reached; the tail swaps to Screen::Menu.
    pending_boot_done: bool,
    /// P1-33: deferred boot UI sound (played in the post-borrow tail).
    pending_boot_sound: Option<MenuSound>,
    /// Block 100: [`App::try_boot`] stops after the renderer, the
    /// shipped front-end and its pipelines, and marks this so the
    /// world half runs on the frame AFTER the first menu frame is
    /// presented.  Set false once it has run (also on teardown, so a
    /// pause during boot does not skip the world).
    boot_world_pending: bool,
    /// Block 102: the world half of the boot as a running WORKER job
    /// (scan, pairing, character decode, world shader parse).  Polled
    /// once per frame; the menu is interactive while it runs.
    world_boot: Option<crate::world_boot::WorldBootJob>,
    /// P1-34: clock of the shipped loading screen (`Screen::Loading`).
    loading_clock: Option<Instant>,
    /// P1-34: when the world boot first reported ready while `Loading`
    /// was up (starts the `fe_loadingFadeToBlack` / `customFadeFromBlack`
    /// swap window).
    loading_ready_at: Option<Instant>,
    /// P1-34: cached loading frame keyed by [`FrontEnd::loading_advance`].
    loading_cache: Option<(u64, prototype_render::gfx_ui::GfxFrame)>,
    /// Block 54: the boot-path movie player (None when no movie archive
    /// was found, it failed to open, or playback is over/skipped).
    movie: Option<MoviePlayerState>,
    /// Block 54: the movie's GPU side (quad + video texture + bind
    /// group).  Present exactly while `movie` is.
    movie_gpu: Option<MovieGpu>,
    /// Block 54: logged-once flag for the movie's first decoded frame.
    movie_logged: bool,
    /// Block 55 (NEXT-UP (a)): the boot movie's audio DEVICE edge
    /// (feature `audio-cpal`) — opened over THE ring the player writes
    /// at movie open, held through the tail drain after the movie ends,
    /// closed when the ring empties, cut immediately on skip/teardown.
    #[cfg(feature = "audio-cpal")]
    movie_audio: Option<MovieAudioEdge>,
    /// Block 57: the GAMEPLAY audio DEVICE edge (feature `audio-cpal`)
    /// — opened ONCE per boot over the [`AudioOut`] ring, held for the
    /// app's lifetime (the mixer produces every frame; silence is real
    /// audio state — there is no tail-drain close), cut only at
    /// teardown with the rest of the device state.
    #[cfg(feature = "audio-cpal")]
    gameplay_audio: Option<GameplayAudioEdge>,
    /// P1-15: the ANDROID audio device edge — a framework
    /// `AudioTrack` draining the SAME [`AudioOut`] ring the CPAL edge
    /// would (the Oboe/CMake build is unavailable in this toolchain).
    /// Opened once per boot from `android_main`, paused/resumed with
    /// the activity, released at teardown.
    #[cfg(all(target_os = "android", feature = "android-activity"))]
    android_audio: Option<crate::audio_track::AudioTrackEdge>,
}

impl App {
    /// Build the app and run the initial scan-or-setup (folder is
    /// created on first launch — the loader contract).  The desktop
    /// demo uses this; the Android activity scans earlier for logging
    /// and uses [`App::with_state`] instead.
    pub fn new(folder: PathBuf) -> Self {
        let state = scan_or_setup(&folder);
        Self::with_state(folder, state)
    }

    /// Build the app from an already-computed [`AppState`] (avoids a
    /// double scan in `android_main`, which logs before the loop).
    pub fn with_state(folder: PathBuf, state: AppState) -> Self {
        Self {
            state,
            folder,
            boot: None,
            window_attrs: Window::default_attributes(),
            window: None,
            renderer: None,
            pipelines: Vec::new(),
            world_pipeline: None,
            world_wvp_register: 0,
            world_matrix_register: 4,
            batches: Vec::new(),
            world_index: None,
            draw_selector: None,
            member_stream: None,
            world_plan: None,
            member_meshes: 0,
            meshes_of_member: std::collections::BTreeMap::new(),
            player: Player::at(Vec3::new(
                BOOT_ORIGIN[0],
                BOOT_ORIGIN[1],
                BOOT_ORIGIN[2],
            )),
            follow: CameraFollow::default(),
            world_objects: WorldObjectSystem::new(),
            spawn_report: None,
            boxes: Vec::new(),
            paired: Vec::new(),
            player_batches: Vec::new(),
            player_entries: Vec::new(),
            player_rest: Vec::new(),
            player_parts: Vec::new(),
            player_layout: None,
            player_anim: None,
            player_anim_time: 0.0,
            player_anim_idle: None,
            player_anim_idle_time: 0.0,
            player_idle_blend: 1.0,
            warned_player_reskin: false,
            last_frame: None,
            perf_frames: 0,
            perf_accum: 0.0,
            aspect: 1.0,
            hud: None,
            warned_no_wvp: false,
            logged_first_frame: false,
            input: InputState::new(),
            touch_stick: None,
            look_stick: None,
            pad: prototype_render::hud::GamepadState::default(),
            ui: UiState::default(),
            ui_fps: 0.0,
            ui_layout: prototype_render::ui::UiLayout::default(),
            dev_nis_cursor: 0,
            frontend: None,
            screen: crate::frontend::Screen::Game,
            ambient: None,
            ambient_gpu: None,
            ambient_generation: 0,
            menu_clock: None,
            menu_cache: None,
            dev_cache: None,
            page_clock: None,
            page_cache: None,
            hud_bytes: None,
            touch_grace: None,
            collision: None,
            fall_velocity: 0.0,
            touch_extent: (1.0, 1.0),
            look: LookControl::new(),
            audio: AudioOut::new(1 << 16, 2),
            audio_logged: false,
            sounds: None,
            shard_server: crate::audio_registry::ShardClipServer::embedded(),
            music_graph: crate::music_graph::MusicGraph::empty(),
            nis_voice_tag: None,
            voice_tag_seq: 0,
            pending_nis_mix_stop: false,
            pending_credits_exit: false,
            mission: crate::mission::MissionSystem::new(),
            nis: crate::nis::NisSystem::new(),
            nis_movie: None,
            nis_movie_gpu: None,
            nis_movie_logged: false,
            #[cfg(feature = "audio-cpal")]
            nis_movie_audio: None,
            pending_nis_stop: false,
            music_unit_tag: None,
            ambience_unit_tag: None,
            pending_frontend_music_start: false,
            boot_last_tick: None,
            boot_movie_kind: None,
            pending_boot_done: false,
            pending_boot_sound: None,
            boot_world_pending: false,
            world_boot: None,
            loading_clock: None,
            loading_ready_at: None,
            loading_cache: None,
            captured_world_frame: false,
            game_frame_probe: 0,
            pending_gameplay_event: None,
            movie: None,
            movie_gpu: None,
            movie_logged: false,
            #[cfg(feature = "audio-cpal")]
            movie_audio: None,
            #[cfg(feature = "audio-cpal")]
            gameplay_audio: None,
            #[cfg(all(target_os = "android", feature = "android-activity"))]
            android_audio: None,
        }
    }

    /// Override the attributes of the window created on first resume
    /// (desktop demo: title + initial size).  Android keeps the
    /// fullscreen defaults from the manifest theme.
    pub fn with_window_attributes(mut self, attrs: WindowAttributes) -> Self {
        self.window_attrs = attrs;
        self
    }

    /// P1-33: close the boot stage's Bink movie (ends the player, drops
    /// its GPU-side handle, cuts the audio edge).
    fn close_boot_movie(&mut self) {
        if self.movie.is_some() || self.movie_gpu.is_some() {
            self.movie = None;
            self.movie_gpu = None;
            self.stop_movie_audio();
            self.movie_logged = false;
        }
        self.boot_movie_kind = None;
    }

    /// P1-33: open the Bink movie requested by the current boot stage
    /// (`movies\activisionRadicalLogos.bik` / `movies\attract.bik`) from
    /// the user's movie archive.
    ///
    /// [EVIDENCE: `prototypeenginef.dll` `FrontEndState::Update` @
    /// `0x104dd530` plays `activisionRadicalLogos.bik` (string @
    /// `0xe18b93`) first, then the attract table `attract.bik` (string @
    /// `0xe18b7b`)]
    fn open_boot_movie(&mut self, kind: BootMovieKind) -> Result<(), String> {
        let archives = match &self.state {
            AppState::Ready(set) => set.rcf_archives.clone(),
            _ => return Err("game file set not ready".to_string()),
        };
        let movie = crate::movie::find_movie_by_name(&archives, kind.movie_name())
            .ok_or_else(|| format!("{} not found in the movie archives", kind.movie_name()))?;
        let state = MoviePlayerState::open(&movie)
            .map_err(|e| format!("{}: open failed: {e}", kind.movie_name()))?;
        log::info!(
            "front-end boot: movie {:?} — member {:#010x} of {} ({} B), {}x{}, {} frame(s) at {}/{} fps",
            kind,
            movie.member_hash,
            movie.archive.display(),
            movie.entry.file_size,
            state.width(),
            state.height(),
            state.frame_count(),
            state.fps().0,
            state.fps().1,
        );
        #[cfg(feature = "audio-cpal")]
        self.open_movie_audio(&state);
        self.movie = Some(state);
        self.movie_gpu = None;
        self.movie_logged = false;
        self.boot_movie_kind = Some(kind);
        Ok(())
    }

    /// P1-33: react to a boot stage transition (log + sound + close any
    /// movie the new stage no longer wants).
    fn on_boot_stage_change(
        &mut self,
        old: Option<BootStage>,
        new: Option<BootStage>,
        play_sounds: bool,
    ) {
        if old == new {
            return;
        }
        if let (Some(old), Some(new)) = (old, new) {
            log::info!("front-end boot: {old:?} -> {new:?}");
        }
        if let Some(new) = new {
            if !matches!(new, BootStage::Logos | BootStage::Attract)
                && self.boot_movie_kind.is_some()
            {
                self.close_boot_movie();
            }
            if play_sounds {
                let sound = match new {
                    BootStage::StartIntro | BootStage::AutosaveWait => {
                        Some(MenuSound::Select)
                    }
                    BootStage::Outro => Some(MenuSound::Back),
                    _ => None,
                };
                if let Some(sound) = sound {
                    self.play_menu_sound(MenuSoundFamily::Main, sound);
                }
            }
        }
    }

    /// P1-33: player accept/skip on the boot screen.  Delegates to
    /// [`crate::frontend::FrontEnd::boot_confirm`], closing the stage
    /// movie when a confirm leaves a movie stage.
    fn handle_boot_confirm(&mut self) {
        if self.screen != crate::frontend::Screen::Boot {
            return;
        }
        let old = self.frontend.as_ref().and_then(|fe| fe.boot_stage());
        let changed = self
            .frontend
            .as_mut()
            .map(|fe| fe.boot_confirm())
            .unwrap_or(false);
        if !changed {
            return;
        }
        let new = self.frontend.as_ref().and_then(|fe| fe.boot_stage());
        if new != old {
            if let Some(new) = new {
                if !matches!(new, BootStage::Logos | BootStage::Attract) {
                    self.close_boot_movie();
                }
            }
        }
        self.on_boot_stage_change(old, new, true);
    }

    /// P1-33: device-free boot step, called before the renderer borrow.
    /// Advances the legal/start/autosave timelines and keeps the Bink
    /// movie player in step with the stage's request.
    fn step_boot(&mut self, now: Instant) {
        if self.screen != crate::frontend::Screen::Boot {
            self.boot_last_tick = None;
            return;
        }
        if self.ambient.is_some() {
            // P1-33: boot ambient mode (Idle on legal/logos/attract,
            // Start on protostart) — see `boot_ambient_mode`.
            // Kept here so a stage transition flips the worker promptly.
        }
        let has_boot = self
            .frontend
            .as_ref()
            .is_some_and(|fe| fe.boot.is_some());
        if !has_boot {
            self.pending_boot_done = true;
            return;
        }
        let dt = self
            .boot_last_tick
            .replace(now)
            .map(|t| (now - t).as_secs_f32().clamp(0.0, 0.1))
            .unwrap_or(0.0);
        let old = self.frontend.as_ref().and_then(|fe| fe.boot_stage());
        let new = self
            .frontend
            .as_mut()
            .and_then(|fe| fe.boot_update(dt))
            .map(|(_, n)| n);
        self.on_boot_stage_change(old, new, true);
        let desired = self.frontend.as_ref().and_then(|fe| fe.boot_movie());
        if desired != self.boot_movie_kind || (desired.is_some() && self.movie.is_none()) {
            if desired != self.boot_movie_kind {
                self.close_boot_movie();
            }
            if let Some(kind) = desired {
                if self.movie.is_none() {
                    if let Err(e) = self.open_boot_movie(kind) {
                        log::warn!(
                            "front-end boot: movie {} unavailable ({e}) — skipping the stage",
                            kind.movie_name()
                        );
                        self.boot_movie_kind = None;
                        let before = self.frontend.as_ref().and_then(|fe| fe.boot_stage());
                        let after = self
                            .frontend
                            .as_mut()
                            .and_then(|fe| fe.boot_movie_finished())
                            .map(|(_, n)| n);
                        self.on_boot_stage_change(before, after, true);
                    }
                }
            }
        }
        if !self.pending_boot_done
            && self.frontend.as_ref().and_then(|fe| fe.boot_stage()) == Some(BootStage::Done)
        {
            self.pending_boot_done = true;
        }
    }

    /// P1-33: `GotoNextScreen` — leave the boot sequence for the shipped
    /// main menu (`PushScreen(PROTO_MAINMENU)`) after all boot movie GPU
    /// state has been released.
    fn finish_boot(&mut self) {
        if !self.pending_boot_done {
            return;
        }
        self.pending_boot_done = false;
        if self.screen != crate::frontend::Screen::Boot {
            return;
        }
        self.close_boot_movie();
        self.boot_last_tick = None;
        self.screen = crate::frontend::Screen::Menu;
        self.menu_clock = None;
        self.menu_cache = None;
        self.dev_cache = None;
        self.page_cache = None;
        self.page_clock = None;
        if let Some(a) = self.ambient.as_ref() {
            a.set_active(true);
        }
        self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Select);
        log::info!("front-end boot: GotoNextScreen -> protomainmenu (ambient loop)");
    }

    /// Block 54: the user pressed something while the boot movie plays
    /// — skip it (the binding is DESIGN — module docs).  The next
    /// redraw reports `ended` and the world scene takes over.
    ///
    /// Block 71: the SAME input skips a MID-GAMEPLAY NIS movie first —
    /// the modal cutscene (picture + mix unit + trigger state) ends
    /// with the input through [`App::stop_nis`], the one cleanup path,
    /// and the next frame draws the world.  With no movie anywhere the
    /// method is a no-op (gameplay input is unaffected).
    fn skip_boot_movie(&mut self) {
        if self.screen == crate::frontend::Screen::Boot {
            self.handle_boot_confirm();
            return;
        }
        if self.nis_movie.is_some() {
            log::info!("nis movie: skipped by user input — the cutscene ends");
            self.stop_nis();
            return;
        }
        // No boot movie is playing: an ordinary tap in the world is
        // NOT a skip.  Without this early return every touch re-fires
        // the front-end back-click and re-arms the attract music,
        // which spams the mix ring (observed on device as
        // "BootMovieSkipped → 1728 frame(s)" every tap).
        let Some(state) = self.movie.as_mut() else {
            return;
        };
        log::info!("boot movie: skipped by user input");
        state.skip();
        // Block 67: a skipped movie's NIS-mix unit (when one runs)
        // is cut with the picture — the modal cutscene ends here.
        self.stop_nis_mix();
        // Block 68: a skip is also the frontend appearing — its
        // attract music starts on the next tail flush (the serve is
        // a &mut self call; the flag keeps this method's contract).
        self.pending_frontend_music_start = true;
        // Block 55: a skip is an explicit cut — the device stream stops
        // NOW (the tail does not drain; the user asked for silence).
        self.stop_movie_audio();
        // Block 58: the skip is a UI interaction — the DESIGN mapping
        // plays the frontend back-click through the GAMEPLAY ring
        // (the movie stream is cut; the click rides the app's own
        // device edge).
        self.play_gameplay_event(GameplayAudioEvent::BootMovieSkipped);
    }

    /// Block 55: open the boot movie's audio device edge (audio-cpal).
    /// Non-fatal by contract: any refusal logs once and the movie
    /// plays silent — a device-less host boots exactly as before.
    #[cfg(feature = "audio-cpal")]
    fn open_movie_audio(&mut self, state: &MoviePlayerState) {
        match MovieAudioEdge::open(prototype_audio::cpal_out::SharedRing::from_arc(
            state.ring_handle(),
        )) {
            Ok(edge) => {
                let (rate, ch) = edge.config();
                log::info!(
                    "boot movie: audio device edge open — {rate} Hz × {ch} ch (the ring drains in real time; no resampling — see movie.rs honest unknowns)"
                );
                self.movie_audio = Some(edge);
            }
            Err(e) => {
                log::warn!("boot movie: audio device edge refused ({e}) — playing silent")
            }
        }
    }

    /// Block 55: cut the boot movie's device stream immediately (skip
    /// / teardown / explicit stops — bypasses the tail drain).  No-op
    /// without the audio-cpal feature (the field does not exist).
    fn stop_movie_audio(&mut self) {
        #[cfg(feature = "audio-cpal")]
        if self.movie_audio.take().is_some() {
            log::info!("boot movie: audio device stream cut");
        }
    }

    /// Block 57: open the GAMEPLAY audio device edge over the
    /// [`AudioOut`] ring — ONCE per boot (guarded so a re-run
    /// `try_boot` never double-opens over the same ring), non-fatal
    /// by contract: any refusal logs once and the game keeps ticking
    /// silent.  The device callback drains the very buffer the
    /// per-frame tick fills (one buffer, one writer, one reader).
    #[cfg(feature = "audio-cpal")]
    fn open_gameplay_audio(&mut self) {
        if self.gameplay_audio.is_some() {
            return; // already open this session — never double-open
        }
        match GameplayAudioEdge::open(prototype_audio::cpal_out::SharedRing::from_arc(
            self.audio.ring_handle(),
        )) {
            Ok(edge) => {
                let (rate, ch) = edge.config();
                log::info!(
                    "gameplay audio: device edge open — {rate} Hz × {ch} ch (the per-frame tick's ring now drains in real time; no resampling — see gameplay_audio.rs honest unknowns)"
                );
                self.gameplay_audio = Some(edge);
            }
            Err(e) => {
                log::warn!("gameplay audio: device edge refused ({e}) — ticking silent")
            }
        }
    }

    /// Block 57: cut the gameplay device stream (teardown only — the
    /// stream has NO tail-drain close; the mixer produces every frame
    /// and silence is real audio state).  No-op without audio-cpal.
    fn stop_gameplay_audio(&mut self) {
        #[cfg(feature = "audio-cpal")]
        if self.gameplay_audio.take().is_some() {
            log::info!("gameplay audio: device stream cut (teardown)");
        }
        #[cfg(all(target_os = "android", feature = "android-activity"))]
        if self.android_audio.take().is_some() {
            log::info!("ui audio: Android device stream cut (teardown)");
        }
    }

    /// P1-15: open the ANDROID audio device edge over the [`AudioOut`]
    /// ring (the framework `AudioTrack` route — the CPAL/Oboe build is
    /// not available in this toolchain).  Called once from
    /// `android_main` after the app is constructed; non-fatal by
    /// contract (any refusal logs and the game stays silent).
    #[cfg(all(target_os = "android", feature = "android-activity"))]
    pub fn open_android_audio(&mut self, app: &android_activity::AndroidApp) {
        if self.android_audio.is_some() {
            return;
        }
        match crate::audio_track::AudioTrackEdge::open(app, self.audio.ring_handle()) {
            Ok(edge) => {
                let (rate, ch) = edge.config();
                log::info!(
                    "ui audio: Android device edge open — {rate} Hz × {ch} ch (menu music + UI SFX + gameplay one-shots drain through AudioTrack)"
                );
                self.android_audio = Some(edge);
            }
            Err(e) => log::warn!("ui audio: Android device edge refused ({e}) — playing silent"),
        }
    }

    /// Block 55: close the device edge once its tail has drained —
    /// called EVERY frame after the movie block; the close decision is
    /// [`crate::movie::movie_audio_edge_should_close`], which never
    /// fires while the player is alive (a transient mid-movie underrun
    /// must not close the stream) and fires exactly when the player is
    /// gone and the ring is empty.
    fn stop_movie_audio_when_drained(&mut self) {
        #[cfg(feature = "audio-cpal")]
        {
            let close = self
                .movie_audio
                .as_ref()
                .map(|e| {
                    crate::movie::movie_audio_edge_should_close(self.movie.is_some(), e.tail_drained())
                })
                .unwrap_or(false);
            if close {
                log::info!(
                    "boot movie: audio tail drained — device stream closed ({} callback(s), {} underrun(s))",
                    self.movie_audio.as_ref().map(|e| e.device_callbacks()).unwrap_or(0),
                    self.movie_audio.as_ref().map(|e| e.device_underruns()).unwrap_or(0),
                );
                self.movie_audio = None;
            }
        }
    }

    /// Block 58: fire a gameplay audio event through the DESIGN
    /// mapping (`gameplay_sounds::clip_for_event` — REAL clip names
    /// from the user's own boot_strap.p3d; the assignment is ours,
    /// documented).  Block 63: an event whose clip misses the eager
    /// registry falls back to the SHARD clip server (the embedded
    /// block-63 index over the user's own audio archives serves any
    /// of the 14 572 mined semantic clip names lazily).  Non-fatal:
    /// every miss logs and the game continues (the mapping degrades
    /// to silence, never a panic).
    fn play_gameplay_event(&mut self, event: GameplayAudioEvent) {
        let clip = prototype_engine::gameplay_sounds::clip_for_event(event);
        if let Some(sounds) = self.sounds.as_ref() {
            match sounds.play_event(&mut self.audio, event) {
                Ok(frames) => {
                    log::info!(
                        "gameplay audio: {event:?} → {} frame(s) spawned into the mix ring",
                        frames
                    );
                    return;
                }
                Err(e) => {
                    log::debug!("gameplay audio: {event:?} not in the eager registry ({e})");
                }
            }
        }
        // Block 63: the shard fallback for registry misses.
        match self.play_shard_clip(clip, 1.0) {
            Ok(frames) => log::info!(
                "gameplay audio: {event:?} → {clip:?} served from the SHARD index, \
                 {frames} frame(s) spawned"
            ),
            Err(e) => log::warn!("gameplay audio: {event:?} → {clip:?} not played ({e})"),
        }
    }

    /// P1-15: the profile's MUSIC slider as a 0..=1 gain (1.0 when the
    /// front-end is absent — the desktop demo and the tests).
    fn music_gain(&self) -> f32 {
        self.frontend
            .as_ref()
            .map(|fe| fe.profile.music_gain())
            .unwrap_or(1.0)
    }

    /// P1-15: the profile's SOUND FX slider as a 0..=1 gain.
    fn sfx_gain(&self) -> f32 {
        self.frontend
            .as_ref()
            .map(|fe| fe.profile.sfx_gain())
            .unwrap_or(1.0)
    }

    /// P1-15: play one front-end UI sound (cursor move, confirm, back,
    /// slider step) through the shipped clip vocabulary
    /// ([`MenuSoundFamily::clip`]).  The eager `boot_strap.p3d`
    /// registry serves every family entry; the block-63 shard index is
    /// the fallback for a partial install.  A missing clip logs and the
    /// menu keeps working (silence never breaks input).
    fn play_menu_sound(&mut self, family: MenuSoundFamily, sound: MenuSound) {
        let clip = match family.clip(sound) {
            Some(clip) => clip,
            None => {
                log::debug!("ui audio: {family:?} ships no {sound:?} clip");
                return;
            }
        };
        let gain = self.sfx_gain();
        if let Some(sounds) = self.sounds.as_ref() {
            match sounds.play_menu_event(&mut self.audio, family, sound, gain) {
                Ok(frames) => {
                    log::info!(
                        "ui audio: {family:?} {sound:?} → {clip:?} ({frames} frame(s), gain {gain:.2})"
                    );
                    return;
                }
                Err(e) => {
                    log::debug!("ui audio: {clip:?} not in the eager registry ({e})");
                }
            }
        }
        match self.play_shard_clip(clip, gain) {
            Ok(frames) => log::info!(
                "ui audio: {family:?} {sound:?} → {clip:?} from the SHARD index \
                 ({frames} frame(s), gain {gain:.2})"
            ),
            Err(e) => log::warn!("ui audio: {family:?} {sound:?} → {clip:?} not played ({e})"),
        }
    }

    /// Block 72 — the `mixbuss` routing: the MIX BUS names for the
    /// real patch families.  The committed real banks carry a bus
    /// list on every patch under five prop names
    /// (`mixbuss`/`mixbus`/`bus`/`bus_name`/`busnames` — PROVEN;
    /// see [`crate::music_graph::bus_list`]); the same family uses
    /// the same SET in different orders (PROVEN rotation), and
    /// every list contains `master` (PROVEN).  The engine's own
    /// attachment rule and per-bus volumes are UNKNOWN (runtime
    /// state we do not have) — our DESIGN maps each family to ONE
    /// bus and carries the full label list in the descriptors:
    /// the music_player family (mission stems + frontend bed) →
    /// `music`; the Ambience_all world bed → `amb`; the NIS_Player
    /// mixes → `nis`.  The mixer's master gain is the `master`
    /// label's model.
    const MUSIC_BUS: &str = "music";
    const AMBIENCE_BUS: &str = "amb";
    const NIS_BUS: &str = "nis";

    /// Block 63: serve ONE clip by semantic name from the user's own
    /// audio archives through the embedded shard index (lazy: lookup
    /// → archive open → member span read → one-clip P3D decode →
    /// rate-clean spawn).  `Ok(None)` degrades to a clean Err so the
    /// caller's log reads uniformly; every hard failure carries the
    /// archive diagnostics.  Never panics.
    fn play_shard_clip(&mut self, clip: &str, gain: f32) -> Result<usize, String> {
        self.play_shard_clip_tagged(clip, gain, None, false, None)
    }

    /// [`Self::play_shard_clip`] with a mixer LIFECYCLE TAG (block
    /// 67), an explicit LOOP flag (block 68), and a MIX BUS (block
    /// 72): the spawned voice carries `tag` so the caller can stop
    /// the whole unit later by tag (`Mixer::stop_tagged`) —
    /// index-free, because mixer indices shift on every removal —
    /// repeats (`loop_voice`) until stopped, the music beds' PROVEN
    /// behavior, and rides `bus` through the mixbus layer (`None` =
    /// the DEFAULT bus, the historical single-bus shape).
    fn play_shard_clip_tagged(
        &mut self,
        clip: &str,
        gain: f32,
        tag: Option<u64>,
        loop_voice: bool,
        bus: Option<u16>,
    ) -> Result<usize, String> {
        let set = match &self.state {
            AppState::Ready(set) => set.clone(),
            _ => return Err(format!("no game folder ready for the shard clip {clip:?}")),
        };
        let clip_data = match self.shard_server.load_clip(&set, clip) {
            Ok(Some(c)) => c,
            Ok(None) => return Err(format!("shard index has no clip named {clip:?}")),
            Err(d) => return Err(format!("shard clip {clip:?} failed: {d}")),
        };
        GameplaySounds::play_clip_tagged_loop_bus(
            &mut self.audio,
            &clip_data,
            gain,
            tag,
            loop_voice,
            bus,
        )
    }

    /// Block 67: play ONE NIS cutscene's AUDIO — the mix clip its
    /// `NIS_Player` patch references — through the full graph-served
    /// chain: `nis_object` (e.g. `mnis5_2_2`, `mb_3_1_1`, `nis0-3a`)
    /// → [`MusicGraph::nis_mix`] (the PROVEN descriptor: filename
    /// clip, volume, mixbuss labels) → the shard clip server (the
    /// user's own audio archives) → rate-clean TAGGED voices in the
    /// mix ring.
    ///
    /// The tag is the LIFECYCLE half of the wiring: the NIS-mix unit
    /// stops when the cutscene ends or is skipped (the movie-path
    /// hooks call [`App::stop_nis_mix`]), and starting a new NIS mix
    /// stops the previous one (cutscenes are modal — DESIGN, this
    /// crate's docs).  Effective gain = caller `gain` × the patch's
    /// own `volume`; the `mixbuss` labels are carried in the
    /// descriptor, and the mix rides the `nis` bus (block 72) —
    /// the family's real set is `[nis, master, dialog]`.
    ///
    /// Public seam: nothing calls it automatically yet — the NIS
    /// trigger system does not exist, and the block-67 dictionary
    /// attack found NO NIS movie member in any archive (the VISUAL
    /// half stays open; see PROGRESS.md).  Every clip that fails
    /// logs and degrades to silence; `Err` only when the object is
    /// unknown or EVERY clip failed.  Never panics.
    pub fn play_nis_mix(&mut self, nis_object: &str, gain: f32) -> Result<usize, String> {
        let mix = self
            .music_graph
            .nis_mix(nis_object)
            .ok_or_else(|| format!("nis mix: no NIS patch named {nis_object:?} in the graph"))?;
        if mix.clips.is_empty() {
            return Err(format!(
                "nis mix: {nis_object:?} carries no mix clip reference"
            ));
        }
        self.voice_tag_seq = self.voice_tag_seq.wrapping_add(1);
        let tag = self.voice_tag_seq;
        let effective = gain * mix.volume;
        let nis_bus = self.audio.mixer().bus_id_or_add(Self::NIS_BUS);
        let mut frames = 0usize;
        let mut played = 0usize;
        let mut diags: Vec<String> = Vec::new();
        for clip in &mix.clips {
            match self.play_shard_clip_tagged(clip, effective, Some(tag), false, Some(nis_bus)) {
                Ok(n) => {
                    frames += n;
                    played += 1;
                    log::info!("nis mix: {nis_object} → {clip:?} ({n} frames, tag {tag})");
                }
                Err(e) => {
                    log::warn!("nis mix: {nis_object} → {clip:?} not played ({e})");
                    diags.push(e);
                }
            }
        }
        if played == 0 {
            return Err(format!(
                "nis mix {nis_object}: every clip failed ({})",
                diags.join("; ")
            ));
        }
        // SUCCESS only: the modal cut.  A failed start leaves the
        // previous unit playing and tracked; the new tag was never
        // used before, so this stop cannot touch the voices we just
        // spawned.
        self.stop_nis_mix();
        self.nis_voice_tag = Some(tag);
        Ok(frames)
    }

    /// Block 67: stop the NIS mix unit (end/skip hook + the modal
    /// pre-stop of [`App::play_nis_mix`]).  Returns how many voices
    /// were cut; a no-op (and `nis_voice_tag` cleared) when none
    /// runs.
    pub fn stop_nis_mix(&mut self) -> usize {
        let Some(tag) = self.nis_voice_tag.take() else {
            return 0;
        };
        let cut = self.audio.mixer().stop_tagged(tag);
        if cut > 0 {
            log::info!("nis mix: unit {tag} stopped ({cut} voice(s) cut)");
        }
        cut
    }

    /// Block 67: is a NIS mix unit playing right now?
    pub fn nis_mix_active(&self) -> bool {
        self.nis_voice_tag.is_some()
    }

    // ------------------------------------------------------------------
    // Block 69: the NIS trigger system drives the live seams
    // ------------------------------------------------------------------

    /// Block 69: the NIS TRIGGER — start ONE cutscene by its
    /// `NIS_Player` patch object and serve it NOW.  The state machine
    /// validates first (fail-closed: an unknown object or a
    /// non-`NIS_Player` patch is a clean `Err` and leaves BOTH the
    /// state and the audio untouched), then the mix descriptor's
    /// clips spawn as TAGGED voices through the block-67 chain
    /// (effective gain = caller `gain` × the patch's own `volume`);
    /// an event-driven patch (the corpus's 9 mix-less objects) is a
    /// TRACKED SILENT cutscene — `Ok(0)`, the state moves, the audio
    /// stays silent.
    ///
    /// Contract details carried over from [`App::play_nis_mix`]: the
    /// modal cut fires on SUCCESS only (a total spawn failure leaves
    /// the previous unit playing AND tracked, while the TRIGGER state
    /// moves to the new cutscene — served, by silence, the same
    /// consistency contract as the mission serve path); tags never
    /// reuse.  The request is marked consumed either way.
    pub fn play_nis(&mut self, nis_object: &str, gain: f32) -> Result<usize, String> {
        self.nis.start(&self.music_graph, nis_object)?;
        let req = self
            .nis
            .request(&self.music_graph)
            .expect("the cutscene was just started");
        if req.clips.is_empty() {
            log::info!(
                "nis: {nis_object} is event-driven (no mix clip) — tracked silence"
            );
            self.nis.mark_served();
            return Ok(0);
        }
        self.voice_tag_seq = self.voice_tag_seq.wrapping_add(1);
        let tag = self.voice_tag_seq;
        let effective = gain * req.volume;
        let nis_bus = self.audio.mixer().bus_id_or_add(Self::NIS_BUS);
        let mut frames = 0usize;
        let mut played = 0usize;
        let mut diags: Vec<String> = Vec::new();
        for clip in &req.clips {
            match self.play_shard_clip_tagged(clip, effective, Some(tag), false, Some(nis_bus)) {
                Ok(n) => {
                    frames += n;
                    played += 1;
                    log::info!("nis: {nis_object} → {clip:?} ({n} frames, tag {tag})");
                }
                Err(e) => {
                    log::warn!("nis: {nis_object} → {clip:?} not played ({e})");
                    diags.push(e);
                }
            }
        }
        if played == 0 {
            self.nis.mark_served();
            return Err(format!(
                "nis {nis_object}: every clip failed ({})",
                diags.join("; ")
            ));
        }
        self.stop_nis_mix();
        self.nis_voice_tag = Some(tag);
        self.nis.mark_served();
        Ok(frames)
    }

    /// Block 69: the cutscene's MOVIE leg — the external
    /// `nis_SetFMVFileName` feed.  The movie name arrives from the
    /// CALLER (mission data we do not have; the block-69 structural
    /// attack PROVED it cannot be derived from the patch — 7 497 696
    /// candidates, zero hits), so this seam takes it explicitly,
    /// records it in the trigger state, resolves it against the
    /// USER'S OWN `*movie*`/`*woi*` archives through the PROVEN
    /// [`crate::movie::find_movie_by_name`] (Bink-head verified),
    /// logs the verdict, and serves the cutscene exactly like
    /// [`App::play_nis`].  A resolution miss degrades to audio-only —
    /// audio and video are independent systems; it is never an `Err`.
    ///
    /// Block 71 — THE PICTURE LEG IS LIVE: when the trigger state
    /// moved (every `Ok`, including the served-by-silence contract)
    /// and the movie RESOLVED, its streaming player opens HERE and the
    /// picture takes the screen (modal — [`App::step_nis_movie`] owns
    /// the frame loop's head; the GPU side is built lazily on the
    /// first presented frame, so this method stays device-free).  The
    /// cutscene ENDS when its picture ends (the picture is the
    /// timeline — the block-67 mix contract), and any
    /// [`App::stop_nis`] path drops the picture with the cutscene.
    /// Every picture failure (a head that refuses to open, a decode
    /// that dies mid-play) degrades to audio-only, never an `Err`.
    ///
    /// Honest scope: the feed is recorded BEFORE the trigger validates
    /// (the engine's feed is external state — a failed trigger leaves
    /// the name on the still-active previous cutscene; the next
    /// successful serve consumes it).  Nothing calls this seam
    /// automatically yet (the mission-script interpreter does not
    /// exist).
    pub fn play_nis_with_movie(
        &mut self,
        nis_object: &str,
        movie: &str,
        gain: f32,
    ) -> Result<usize, String> {
        let resolved = match &self.state {
            AppState::Ready(set) => crate::movie::find_movie_by_name(&set.rcf_archives, movie),
            _ => {
                log::warn!("nis: no game folder ready — movie {movie:?} left unresolved");
                None
            }
        };
        match &resolved {
            Some(m) => log::info!(
                "nis: movie {movie:?} resolved in {} ({} B, member {:#010x})",
                m.archive.display(),
                m.entry.file_size,
                m.member_hash
            ),
            None => log::warn!(
                "nis: movie {movie:?} is not in the user's movie/woi archives — audio only"
            ),
        }
        // The feed is recorded regardless (the honest state); a CHANGED
        // name bumps the request counter, and the serve below consumes it.
        self.nis.set_movie(Some(movie));
        // The AUDIO leg first (the proven block-69 chain): a clean Err
        // (unknown object / non-NIS patch) left the trigger state — and
        // therefore the picture — untouched below.
        let served = self.play_nis(nis_object, gain);
        // THE PICTURE LEG — only when the trigger state moved.  The
        // previous cutscene's picture dies with it (modal), then a
        // resolved movie opens its streaming player.  Every failure is
        // a logged audio-only degrade (never an Err — the mix already
        // played, the state already moved).
        if served.is_ok() {
            if self.nis_movie.take().is_some() {
                self.nis_movie_gpu = None;
                self.nis_movie_logged = false;
                #[cfg(feature = "audio-cpal")]
                self.stop_nis_movie_audio();
                log::info!("nis: the previous cutscene's picture dropped (modal)");
            }
            match resolved {
                Some(m) => match MoviePlayerState::open(&m) {
                    Ok(player) => {
                        log::info!(
                            "nis: movie {movie:?} open — {}x{}, {} frame(s) at {}/{} fps, {} audio track(s) (streaming through the RCF span, never in RAM; the GPU side builds on first present)",
                            player.width(),
                            player.height(),
                            player.frame_count(),
                            player.fps().0,
                            player.fps().1,
                            player.audio_channels(),
                        );
                        self.nis_movie_logged = false;
                        #[cfg(feature = "audio-cpal")]
                        self.open_nis_movie_audio(&player);
                        self.nis_movie = Some(player);
                    }
                    Err(e) => {
                        log::warn!("nis: movie {movie:?} open failed ({e}) — audio only")
                    }
                },
                None => {} // the miss is already logged
            }
        }
        served
    }

    /// Block 69: stop the cutscene — the trigger state AND the mix
    /// unit together (the end/skip hook).  Returns how many voices
    /// were cut; idempotent on both halves.
    ///
    /// Block 71: the cutscene's PICTURE dies with it on every stop
    /// path (the deferred picture-end stop, the input skip, a direct
    /// stop) — player, GPU side and the device edge together.  A
    /// stopped cutscene can never leave a picture behind.
    pub fn stop_nis(&mut self) -> usize {
        let stopped = self.nis.stop();
        let cut = self.stop_nis_mix();
        if self.nis_movie.take().is_some() {
            self.nis_movie_gpu = None;
            self.nis_movie_logged = false;
            #[cfg(feature = "audio-cpal")]
            self.stop_nis_movie_audio();
            log::info!("nis: cutscene picture dropped with the cutscene");
        }
        if stopped || cut > 0 {
            log::info!("nis: cutscene stopped (state {stopped}, voices cut {cut})");
        }
        cut
    }

    /// Block 69: is a cutscene ACTIVE in the trigger state?  (The
    /// state and the audio unit are separate concerns — an
    /// event-driven cutscene is active with no voices; a total spawn
    /// failure leaves the OLD audio unit tracked under the NEW
    /// cutscene.)
    pub fn nis_active(&self) -> bool {
        self.nis.active().is_some()
    }

    /// Block 69: the trigger system's diagnostics seam (phase,
    /// request/served counters, the fed movie name).
    pub fn nis_system(&self) -> &crate::nis::NisSystem {
        &self.nis
    }

    // ------------------------------------------------------------------
    // Block 71: the MID-GAMEPLAY NIS MOVIE — the picture leg
    // ------------------------------------------------------------------

    /// Block 71: is a cutscene's movie PICTURE playing right now?
    /// (Independent of [`App::nis_active`]: the picture exists exactly
    /// between a resolved [`App::play_nis_with_movie`] and the
    /// cutscene's end/skip/stop — an audio-only cutscene never opens
    /// one.)
    pub fn nis_movie_active(&self) -> bool {
        self.nis_movie.is_some()
    }

    /// Block 71: one device-free step of the NIS movie's playback
    /// state machine — what the render loop consumes every frame
    /// BEFORE the boot-movie block (the cutscene's picture is MODAL:
    /// a presenting picture owns the frame exactly like the boot
    /// movie, and the world draw falls through only when the step
    /// says so).
    ///
    /// * [`NisMovieStep::Present`] — a fresh frame decoded; the loop
    ///   uploads `rgba()` and presents the quad.
    /// * [`NisMovieStep::Holding`] — playing but not due (wall-clock
    ///   pacing); the loop still presents the LAST uploaded frame (the
    ///   boot-movie block's proven shape — the quad keeps the texture).
    /// * [`NisMovieStep::Finished`] — the movie ended.  THE PICTURE IS
    ///   THE CUTSCENE'S TIMELINE: the slots drop here (device-free)
    ///   and the cutscene stop DEFERS to the post-borrow tail via
    ///   `pending_nis_stop` (state + mix + picture through
    ///   [`App::stop_nis`], the one cleanup path).
    /// * [`NisMovieStep::DecodeFailed`] — the decode died: the
    ///   picture drops, the cutscene PLAYS ON audio-only (audio and
    ///   video are independent systems — the block-69 degrade
    ///   contract, now on the running picture too).
    /// * [`NisMovieStep::Idle`] — no picture; the loop draws the world.
    fn step_nis_movie(&mut self, now: Instant) -> NisMovieStep {
        let Some(state) = self.nis_movie.as_mut() else {
            return NisMovieStep::Idle;
        };
        match state.advance(now) {
            Ok(adv) => {
                if adv.ended {
                    log::info!(
                        "nis movie: finished after {} frame(s), {} audio sample(s) fed ({} dropped) — the cutscene ends, the world scene takes over",
                        state.frames_done(),
                        state.audio_samples_written(),
                        state.audio_dropped(),
                    );
                    // The slots drop NOW (this frame falls through to
                    // the world draw — no black gap); the cutscene
                    // stop itself is a `&mut self` method and the
                    // caller may hold the renderer borrow — DEFER it.
                    self.pending_nis_stop = true;
                    self.nis_movie = None;
                    self.nis_movie_gpu = None;
                    NisMovieStep::Finished
                } else {
                    if !self.nis_movie_logged && adv.frames_decoded > 0 {
                        log::info!(
                            "nis movie: playing — {} frame(s) decoded, ring {} buffered / {} dropped (s16, track 0); any input skips",
                            state.frames_done(),
                            state
                                .ring_handle()
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .buffered(),
                            state.audio_dropped(),
                        );
                        self.nis_movie_logged = true;
                    }
                    if adv.frames_decoded > 0 {
                        NisMovieStep::Present
                    } else {
                        NisMovieStep::Holding
                    }
                }
            }
            Err(e) => {
                log::warn!(
                    "nis movie: decode failed ({e}) — dropping the picture, the cutscene plays audio-only"
                );
                self.nis_movie = None;
                self.nis_movie_gpu = None;
                NisMovieStep::DecodeFailed
            }
        }
    }

    /// Block 71: the NIS movie's audio DEVICE edge (feature
    /// `audio-cpal`) — the boot-movie edge's exact shape over THE ring
    /// this player writes.  Non-fatal by contract: any refusal logs
    /// once and the movie plays silent.
    #[cfg(feature = "audio-cpal")]
    fn open_nis_movie_audio(&mut self, state: &MoviePlayerState) {
        match MovieAudioEdge::open(prototype_audio::cpal_out::SharedRing::from_arc(
            state.ring_handle(),
        )) {
            Ok(edge) => {
                let (rate, ch) = edge.config();
                log::info!(
                    "nis movie: audio device edge open — {rate} Hz × {ch} ch (the ring drains in real time; no resampling — see movie.rs honest unknowns)"
                );
                self.nis_movie_audio = Some(edge);
            }
            Err(e) => log::warn!("nis movie: audio device edge refused ({e}) — playing silent"),
        }
    }

    /// Block 71: cut the NIS movie's device stream immediately (skip /
    /// stop / teardown — the tail drain never runs for a dead
    /// cutscene).
    #[cfg(feature = "audio-cpal")]
    fn stop_nis_movie_audio(&mut self) {
        if self.nis_movie_audio.take().is_some() {
            log::info!("nis movie: audio device stream cut");
        }
    }

    /// Block 71: called EVERY frame before the NIS picture block; the
    /// close decision is [`crate::movie::movie_audio_edge_should_close`]
    /// with the NIS picture's liveness (never fires while the player
    /// is alive — underrun-safe, the boot edge's proven policy).
    #[cfg(feature = "audio-cpal")]
    fn stop_nis_movie_audio_when_drained(&mut self) {
        if let Some(edge) = self.nis_movie_audio.as_ref() {
            let drained = edge.tail_drained();
            if crate::movie::movie_audio_edge_should_close(self.nis_movie.is_some(), drained) {
                log::info!(
                    "nis movie: audio tail drained — device stream closed ({} callback(s), {} underrun(s))",
                    edge.device_callbacks(),
                    edge.device_underruns(),
                );
                self.nis_movie_audio = None;
            }
        }
    }

    /// Block 58: load the gameplay clip registry from the user's own
    /// P3D files (the loader contract already collects `*.p3d`).
    /// The first candidate that yields decodable clips wins
    /// (boot_strap.p3d is the game's audio archive — 70 clips);
    /// a non-P3D candidate is skipped, a registry with zero clips
    /// is not kept, and every failure is non-fatal (the game boots
    /// silent exactly as before).
    ///
    /// Block 96: leave the shipped main menu and play.
    ///
    /// The world is already booted underneath (the boot scan runs before
    /// the first frame), so this only swaps which real GFx movie is drawn
    /// and releases any menu-pressed fondle state.
    /// Block 105: run one authored-shell action.
    ///
    /// Page navigation is device-free and lives on [`UiState`]; the three dev
    /// tools need the app, so they run here against the real world / HUD /
    /// front-end state instead of a mock.  Every one of them logs what it
    /// measured, because a tool that silently "succeeds" is worse than none.
    fn handle_ui(&mut self, action: prototype_render::ui::UiAction) {
        use prototype_render::ui::UiAction as A;
        match action {
            A::DevOpenWorld => {
                if self.world_boot.is_some() {
                    log::info!("dev: open world test — the world is still loading");
                } else {
                    self.enter_game();
                    log::info!(
                        "dev: open world test — screen=Game, streaming from the player position"
                    );
                }
            }
            A::DevCycleHud => {
                self.ui.hud_all = !self.ui.hud_all;
                let preset = if self.ui.hud_all {
                    crate::frontend::HudPreset::All
                } else {
                    crate::frontend::HudPreset::Idle
                };
                if let Some(fe) = self.frontend.as_mut() {
                    fe.hud_preset(preset);
                }
                // The packed HUD is keyed by surface size only; force the
                // repack so the change is visible on the very next frame.
                self.hud_bytes = None;
                log::info!("dev: HUD preset {preset:?} (repack queued)");
            }
            A::DevCutscene => {
                let names: Vec<String> = self
                    .music_graph
                    .patches()
                    .filter(|(_, p)| p.class == "NIS_Player")
                    .map(|(n, _)| n.to_string())
                    .collect();
                if names.is_empty() {
                    log::warn!(
                        "dev: cutscene test — no NIS_Player patch in the music graph ({} patches loaded)",
                        self.music_graph.patch_count()
                    );
                } else {
                    let i = self.dev_nis_cursor % names.len();
                    self.dev_nis_cursor = self.dev_nis_cursor.wrapping_add(1);
                    let name = names[i].clone();
                    match self.play_nis(&name, 1.0) {
                        Ok(frames) => log::info!(
                            "dev: cutscene test {}/{} — {name}: {frames} mix frames served",
                            i + 1,
                            names.len()
                        ),
                        Err(e) => log::warn!("dev: cutscene test — {name}: {e}"),
                    }
                }
            }
            A::DevLogGfx => {
                let (tw, th) = self.touch_extent;
                match self.frontend.as_ref() {
                    Some(fe) => {
                        let secs = self
                            .menu_clock
                            .map(|c| c.elapsed().as_secs_f32())
                            .unwrap_or(0.0);
                        let idx = fe.menu_index(secs);
                        let f = fe.menu.frame(idx, tw, th);
                        log::info!(
                            "dev: gfx menu frame {idx} on {tw}x{th}: {} triangles, {} texts, {} hit rects; atlas {}x{} ({} images)",
                            f.triangles,
                            f.texts,
                            f.rects.len(),
                            fe.atlas.width,
                            fe.atlas.height,
                            fe.atlas.len()
                        );
                        log::info!(
                            "dev: front-end: {} menu rows, HUD preset {:?}, HUD frame {} vertices, packed now: {}",
                            fe.menu_rows.len(),
                            fe.hud_preset,
                            fe.hud_frame(tw, th).verts.len(),
                            self.hud_bytes.is_some()
                        );
                    }
                    None => log::warn!("dev: no front-end loaded (art.rcf missing or unreadable)"),
                }
            }
            other => {
                self.ui.apply(other);
            }
        }
    }

    fn enter_game(&mut self) {
        log::info!("front-end: New -> game (screen=Game, real HUD)");
        self.screen = crate::frontend::Screen::Game;
        self.menu_cache = None;
        self.dev_cache = None;
        self.page_cache = None;
        self.page_clock = None;
        self.loading_cache = None;
        self.loading_clock = None;
        self.loading_ready_at = None;
        self.ui.open = false;
        self.touch_stick = None;
        self.look_stick = None;
        self.game_frame_probe = 0;
    }

    /// P1-34: `fe_PrepareGame` + `fe_StartGame` pushes the shipped loading
    /// screen (`protoloading.gfx`).  `Initialize01` hides the hints and
    /// starts `ShowNext`; the world boot worker keeps running underneath.
    fn enter_loading(&mut self) {
        let Some(fe) = self.frontend.as_mut() else {
            log::warn!("front-end: loading screen requested with no front-end loaded");
            self.enter_game();
            return;
        };
        match fe.open_loading() {
            Ok(()) => {
                self.screen = crate::frontend::Screen::Loading;
                self.loading_clock = Some(Instant::now());
                self.loading_ready_at = None;
                self.loading_cache = None;
                self.menu_cache = None;
                self.dev_cache = None;
                self.page_cache = None;
                self.page_clock = None;
                self.ui.open = false;
                self.touch_stick = None;
                self.look_stick = None;
                log::info!(
                    "front-end: loading screen opened (screen=Loading, protoloading.gfx) — world boot {}",
                    if self.world_boot.is_some() {
                        "still running on its worker"
                    } else {
                        "already ready"
                    }
                );
            }
            Err(e) => {
                log::warn!("front-end: loading screen failed to load: {e}; entering game");
                self.enter_game();
            }
        }
    }

    /// P1-10/P1-34: confirm the focused difficulty on
    /// `protoselectdifficulty.gfx` (`GotoBtn` -> `NewGame` ->
    /// `fe_PrepareGame("Normal", diff, "e01m01")` -> `fe_StartGame`).  The
    /// selected value is persisted to the sidecar beside `art.rcf`; the
    /// retail path always pushes the loading screen while the world
    /// finishes booting (`Screen::Loading` -> `Screen::Game` when the
    /// worker lands).
    fn confirm_difficulty(&mut self) {
        let result = self
            .frontend
            .as_mut()
            .and_then(|fe| fe.page_confirm_difficulty());
        let Some((value, written)) = result else {
            log::warn!("front-end: difficulty confirm with no enabled row selected");
            return;
        };
        log::info!(
            "front-end: fe_PrepareGame(Normal, {value} [{}], e01m01) + fe_StartGame -> loading screen (difficulty sidecar {})",
            crate::frontend::difficulty_name(value),
            if written { "written" } else { "write FAILED" }
        );
        self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Select);
        self.enter_loading();
    }

    /// P1-12b: OK / double-tap / Enter on the open `storage.gfx` picker.
    /// A valid slot runs the retail `sgm_LoadGame` path and pushes the
    /// shipped loading screen (`protoloading.gfx`); world-state restore from
    /// the slot container is still the P1-13 gap and is logged as such.
    fn activate_saveload_selection(&mut self) {
        let info = self.frontend.as_ref().and_then(|fe| {
            let picker = fe.page_picker()?;
            let sel = fe.page_selection();
            let row = picker.rows.get(sel)?;
            Some((
                sel,
                row.slot_index,
                row.state,
                row.episode.clone(),
                row.save_number,
                row.time.clone(),
                row.date.clone(),
                row.difficulty.clone(),
            ))
        });
        let Some((sel, slot_index, state, episode, save_number, time, date, difficulty)) = info
        else {
            log::warn!("front-end: saveload OK with no picker row selected");
            return;
        };
        match state {
            prototype_save::slots::PickerRowState::Valid => {
                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Select);
                log::info!(
                    "front-end: saveload OK row {sel} -> sgm_LoadGame slot-{} '{episode}' #{save_number} {time} {date} [{difficulty}] — world state restore not wired yet (P1-13 gap); entering protoloading.gfx",
                    (b'A' + slot_index) as char,
                );
                self.enter_loading();
            }
            prototype_save::slots::PickerRowState::Corrupt => {
                log::info!(
                    "front-end: saveload OK row {sel} is a corrupted slot (slot-{}) — cannot load",
                    (b'A' + slot_index) as char,
                );
            }
            prototype_save::slots::PickerRowState::New => {
                log::info!(
                    "front-end: saveload OK row {sel} is 'Create new slot' — nothing to load on the load picker"
                );
            }
        }
    }

    /// Move the `storage.gfx` picker cursor by `delta` rows (arrow keys).
    fn move_saveload_selection(&mut self, delta: isize) {
        let (len, current) = match self.frontend.as_ref() {
            Some(fe) => {
                let len = fe
                    .page_picker()
                    .map(|p| p.rows.len())
                    .unwrap_or(0);
                (len, fe.page_selection())
            }
            None => return,
        };
        if len == 0 {
            return;
        }
        let next = (current as isize + delta).clamp(0, len as isize - 1) as usize;
        if next == current {
            return;
        }
        if let Some(fe) = self.frontend.as_mut() {
            fe.page_select(next);
        }
        self.page_cache = None;
        self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Nav);
        log::info!("front-end: saveload cursor -> row {next}");
    }

    /// P1-34: once the world boot has landed, the loading screen fades
    /// (`fe_loadingFadeToBlack` + `fe_customFadeFromBlack`) and the game
    /// screen takes over.  Called once per frame from the render tail.
    fn poll_loading_exit(&mut self, now: Instant) {
        if self.screen != crate::frontend::Screen::Loading || self.world_boot.is_some() {
            return;
        }
        if let Some(fe) = self.frontend.as_mut() {
            fe.loading_world_ready();
        }
        let ready_at = *self.loading_ready_at.get_or_insert(now);
        let up = self
            .loading_clock
            .map(|c| now.saturating_duration_since(c).as_secs_f32())
            .unwrap_or(crate::frontend::LOADING_MIN_SECONDS);
        let ready = now.saturating_duration_since(ready_at).as_secs_f32();
        if up >= crate::frontend::LOADING_MIN_SECONDS
            && ready >= crate::frontend::LOADING_EXIT_FADE
        {
            self.enter_game();
        }
    }

    /// Open one of the shipped sub-pages (`protooptions.gfx`, …) on demand.
    /// The movie and its `ImportAssets2` siblings are decoded the first time
    /// the page opens, then reused.
    fn enter_page(&mut self, page: crate::frontend::PageId) {
        let Some(fe) = self.frontend.as_mut() else {
            log::warn!(
                "front-end: '{}' requested with no front-end loaded",
                page.name()
            );
            return;
        };
        match fe.open_page(page) {
            Ok(()) => {
                // P1-23: hold the nav container on its settled frame; the
                // authored INTRO blinks the rows out/in (reads as a flash).
                fe.page_skip_intro();
                fe.page_reset();
                if page == crate::frontend::PageId::Credits {
                    // P1-11: the roll is the shipped `credits_english.txt`
                    // read out of `scripts.rcf`; restart it each open.
                    fe.page_credits_start();
                }
                self.screen = crate::frontend::Screen::Page(page);
                self.page_clock = Some(Instant::now());
                self.page_cache = None;
                self.menu_cache = None;
                self.dev_cache = None;
                self.ui.open = false;
                self.touch_stick = None;
                self.look_stick = None;
                log::info!("front-end: page '{}' -> screen=Page", page.name());
            }
            Err(e) => log::warn!("front-end: page '{}' failed to load: {e}", page.name()),
        }
    }

    /// Block 106: open the shipped developer menu (`protodevmenu.gfx`) with
    /// its two buttons, exactly as the retail `DEV MENU` row does.
    fn enter_dev(&mut self) {
        log::info!("front-end: DEV MENU -> shipped protodevmenu.gfx");
        self.screen = crate::frontend::Screen::Dev;
        self.menu_cache = None;
        self.dev_cache = None;
        self.page_cache = None;
        self.page_clock = None;
        if let Some(fe) = self.frontend.as_mut() {
            fe.dev_reset();
        }
        self.ui.open = false;
        self.touch_stick = None;
        self.look_stick = None;
    }

    /// Block 96: reopen the shipped main menu over the world.
    fn open_menu(&mut self) {
        log::info!("front-end: menu opened (screen=Menu)");
        self.screen = crate::frontend::Screen::Menu;
        self.menu_clock = Some(Instant::now());
        self.menu_cache = None;
        self.dev_cache = None;
        self.page_cache = None;
        self.page_clock = None;
        self.touch_stick = None;
        self.look_stick = None;
    }

    /// Block 62: when no LOOSE P3D yields clips, the registry is
    /// served BY NAME from the user's own audio archives
    /// (`audio\boot_strap.p3d` read out of `00audio.rcf` through the
    /// PROVEN name-table roster — `audio_registry`).  Same failure
    /// contract: logged, silent boot, never fatal.
    fn load_gameplay_sounds(&mut self, set: &GameFileSet) {
        if self.sounds.is_some() {
            return; // already loaded this session
        }
        for p3d in &set.p3d_files {
            let bytes = match std::fs::read(p3d) {
                Ok(b) => b,
                Err(e) => {
                    log::debug!("gameplay audio: skipping {} ({e})", p3d.display());
                    continue;
                }
            };
            let name = p3d
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p3d.display().to_string());
            match GameplaySounds::from_p3d_bytes(&bytes, &name) {
                Ok(sounds) if !sounds.is_empty() => {
                    log::info!(
                        "gameplay audio: {} clip(s) decoded from {} ({} undecodable chunk(s)) — the event mapping plays REAL clips",
                        sounds.len(),
                        name,
                        sounds.decode_failures(),
                    );
                    self.sounds = Some(sounds);
                    return;
                }
                Ok(_) => log::debug!("gameplay audio: {name} has no decodable clips"),
                Err(e) => log::debug!("gameplay audio: {e}"),
            }
        }
        // Block 62: the archive path — no loose audio P3D, so serve
        // the PROVEN member by name from the user's own archives.
        match crate::audio_registry::load_registry_from_archives(set) {
            Ok(Some(sounds)) => {
                self.sounds = Some(sounds);
                return;
            }
            Ok(None) => {}
            Err(d) => log::debug!("gameplay audio: archive serving: {d}"),
        }
        log::info!(
            "gameplay audio: no clip registry found in {} P3D file(s) or the audio archives — events play silent",
            set.p3d_files.len()
        );
    }

    /// Block 66: load the mission music graph from the user's own
    /// audio archives (device-free).  Once per session (an Android
    /// re-boot re-uses it — the archives do not change mid-session);
    /// every failure is logged, never fatal: a graph-less boot is
    /// exactly the pre-66 silent one.
    fn load_music_graph(&mut self, set: &GameFileSet) {
        if !self.music_graph.is_empty() {
            return; // already loaded this session
        }
        match crate::music_graph::MusicGraph::from_game_set(set) {
            Ok(g) if g.is_empty() => {
                log::info!(
                    "music graph: {} carried no music banks — mission music stays silent",
                    crate::music_graph::MUSIC_ARCHIVE_NAME
                );
                self.music_graph = g;
            }
            Ok(g) => {
                log::info!("music graph: {}", g.summary());
                self.music_graph = g;
            }
            Err(d) => log::debug!("music graph: {d}"),
        }
    }

    /// Block 66: fire ONE mission music transition through the full
    /// PROVEN chain — mission-id cue → transition → stem patch →
    /// ordered clip names → the shard clip server (the user's own
    /// audio archives) → rate-clean voices in the mix ring.
    ///
    /// Public STATELESS primitive (block 68 note): the MISSION
    /// SYSTEM ([`App::enter_mission`] / [`App::set_music_transition`])
    /// is the stateful path above it — it owns the current mission
    /// id, serves the PROVEN `loop`/`volume` patch props, and cuts
    /// the previous music unit by tag.  This primitive stays for
    /// direct one-shot use; it spawns untagged, non-looping voices.
    /// Every clip that fails logs and degrades to silence; `Err`
    /// only when NO clip of the transition played.  Never panics.
    pub fn play_mission_music(
        &mut self,
        mission: &str,
        transition: &str,
        gain: f32,
    ) -> Result<usize, String> {
        let clips = self.music_graph.clips_for(mission, transition);
        if clips.is_empty() {
            return Err(format!(
                "mission music: no music for {mission:?}/{transition:?} in the graph"
            ));
        }
        let mut frames = 0usize;
        let mut played = 0usize;
        let mut diags: Vec<String> = Vec::new();
        for clip in &clips {
            match self.play_shard_clip(clip, gain) {
                Ok(n) => {
                    frames += n;
                    played += 1;
                    log::info!(
                        "mission music: {mission}/{transition} → {clip:?} ({n} frames)"
                    );
                }
                Err(e) => {
                    log::warn!(
                        "mission music: {mission}/{transition} → {clip:?} not played ({e})"
                    );
                    diags.push(e);
                }
            }
        }
        if played == 0 {
            return Err(format!(
                "mission music {mission}/{transition}: every clip failed ({})",
                diags.join("; ")
            ));
        }
        Ok(frames)
    }

    /// Block 66: read access to the loaded music graph (counts, cue
    /// inspection, clip resolution) — the diagnostics/UI seam.
    pub fn music_graph(&self) -> &crate::music_graph::MusicGraph {
        &self.music_graph
    }

    // -----------------------------------------------------------------
    // Block 68: the MISSION SYSTEM — the gameplay state that owns the
    // current mission id and drives the live music seam.
    // -----------------------------------------------------------------

    /// Enter a mission: the state machine validates the id against
    /// the decoded graph (unknown → clean `Err`, state untouched),
    /// adopts the cue's `ambient` default (DESIGN — see
    /// [`crate::mission::MissionSystem::enter_mission`]), and serves
    /// the resulting [`crate::mission::MusicRequest`] through the
    /// shard clip server as a TAGGED, loop-aware music unit —
    /// cutting the previous unit (frontend bed or other mission
    /// stem) first.  Effective gain = caller `gain` × the patch's
    /// PROVEN `volume` prop.
    ///
    /// `Ok(frames)` = the unit plays (0 = a TRACKED SILENCE — an
    /// `EmptyCell` transition or a clip-less stem is honest state,
    /// not an error); `Err` = unknown mission or EVERY clip of the
    /// new unit failed (the old unit is already cut and the state
    /// stays consistent — the DESIGN cut-first serve order; the NIS
    /// path's keep-old-on-failure modal logic is intentionally NOT
    /// used here, a music transition has no second chance to stack).
    /// Never panics.
    pub fn enter_mission(&mut self, mission: &str, gain: f32) -> Result<usize, String> {
        self.mission.enter_mission(&self.music_graph, mission)?;
        self.serve_music_state(gain)
    }

    /// Drive one music transition of the CURRENT mission (e.g.
    /// `ambient` → `combat` → `complete`): validates against the
    /// active mission's cue (unknown → clean `Err`, state untouched),
    /// then serves the new stem as a TAGGED unit, cutting the
    /// previous one.  Same contract as [`App::enter_mission`].
    pub fn set_music_transition(
        &mut self,
        transition: &str,
        gain: f32,
    ) -> Result<usize, String> {
        self.mission.set_transition(&self.music_graph, transition)?;
        self.serve_music_state(gain)
    }

    /// Leave the mission — the state goes to the free-roam world
    /// ([`crate::mission::MissionPhase::FreeRoam`], block 70: the
    /// ambience bank's PROVEN world bed takes over) and ONE serve
    /// cuts the mission unit and spawns the world bed (effective
    /// gain = caller `gain` × the bed patch's PROVEN `volume = 2`).
    /// `Ok(frames)` = the bed plays (`Ok(0)` = tracked silence — a
    /// graph without the ambience bank); `Err` = the bed's clip
    /// failed to serve (the mission unit is already cut, the state
    /// stays consistent — served, by silence).  A no-op (`Ok(0)`)
    /// when not in a mission.
    pub fn leave_mission(&mut self, gain: f32) -> Result<usize, String> {
        if !self.mission.leave_mission() {
            return Ok(0);
        }
        self.serve_music_state(gain)
    }

    /// Enter the free-roam world (block 70): the ambience bank's
    /// PROVEN world bed (`ambience` → `ambience_baked_18ch`, the
    /// 18-stream IMA master folded to stereo, looping, the patch's
    /// `volume = 2`) plays as the WORLD-BED unit — its OWN mixer tag,
    /// independent of the music channel (the patch's busses are the
    /// ambience bank's own).  Any previous world bed AND music unit
    /// are cut first (one serve, consistent state).  Idempotent
    /// (re-entry restarts nothing → `Ok(0)`); `Ok(0)` also when the
    /// graph carries no ambience bank (tracked silence).  `Err` only
    /// when the bed's clip fails to serve (served, by silence).
    /// Never panics.
    pub fn enter_free_roam(&mut self, gain: f32) -> Result<usize, String> {
        if !self.mission.enter_free_roam() {
            return Ok(0);
        }
        self.serve_music_state(gain)
    }

    /// Cut the WORLD-BED unit by its tag (block 70).  Returns the
    /// voices cut; a clean no-op when none runs.  The music unit and
    /// untagged voices are never touched.
    pub fn stop_world_ambience(&mut self) -> usize {
        let Some(tag) = self.ambience_unit_tag.take() else {
            return 0;
        };
        let cut = self.audio.mixer().stop_tagged(tag);
        if cut > 0 {
            log::info!("world bed: unit {tag} stopped ({cut} voice(s) cut)");
        }
        cut
    }

    /// True while the WORLD-BED unit runs (diagnostics).
    pub fn world_bed_active(&self) -> bool {
        self.ambience_unit_tag.is_some()
    }

    /// Block 72: set one mix bus's gain (`0.0..=1.0+` linear) — the
    /// `mixbuss` routing's runtime seam (the options screen the
    /// original had; the real per-bus volumes are runtime state we
    /// do not have, so every bus starts at 1.0).  The bus is created
    /// if it does not exist yet, so a gain set BEFORE the first serve
    /// still applies when that serve creates its voices.  `false`
    /// only for the empty name (the default bus is gain-tracked via
    /// [`prototype_audio::mixer::Mixer::set_bus_gain`] directly).
    /// Recognised names today: `"music"`, `"amb"`, `"nis"`.
    pub fn set_audio_bus_gain(&mut self, bus_name: &str, gain: f32) -> bool {
        if bus_name.is_empty() {
            return false;
        }
        let id = self.audio.mixer().bus_id_or_add(bus_name);
        self.audio.mixer().set_bus_gain(id, gain)
    }

    /// Block 72: read one mix bus's current gain (`None` when the
    /// bus has never been created).
    pub fn audio_bus_gain(&self, bus_name: &str) -> Option<f32> {
        self.audio
            .mixer_ref()
            .bus_id(bus_name)
            .and_then(|id| self.audio.mixer_ref().bus_gain(id))
    }

    /// Enter the frontend attract state: the PROVEN `fe_music` bed
    /// (`e02m02_ambient`, looping — the real boot_strap patch) plays
    /// as a TAGGED unit, cutting any mission unit AND the world bed
    /// first (the frontend is the menu — block 70).  Idempotent
    /// (re-entry restarts nothing); `Ok(0)` when the graph carries
    /// no bed patch (tracked silence).  The boot path calls this
    /// when the frontend becomes visible: no boot movie, movie end,
    /// or movie skip.
    pub fn enter_frontend(&mut self, gain: f32) -> Result<usize, String> {
        if !self.mission.enter_frontend() {
            return Ok(0);
        }
        self.serve_music_state(gain)
    }

    /// Cut the current MUSIC unit (frontend bed or mission stem) by
    /// its tag.  Returns the voices cut; a clean no-op when none
    /// runs.  Untagged voices (gameplay SFX, NIS mixes) are never
    /// touched.
    pub fn stop_mission_music(&mut self) -> usize {
        let Some(tag) = self.music_unit_tag.take() else {
            return 0;
        };
        let cut = self.audio.mixer().stop_tagged(tag);
        if cut > 0 {
            log::info!("mission music: unit {tag} stopped ({cut} voice(s) cut)");
        }
        cut
    }

    /// Read access to the mission state machine (phase, mission id,
    /// transition, request/served counters) — the diagnostics/UI
    /// seam.
    pub fn mission(&self) -> &crate::mission::MissionSystem {
        &self.mission
    }

    /// Serve ONE pending mission-system request (block 68, extended
    /// in block 70 to BOTH channels): the MUSIC request (frontend
    /// bed / mission stem) and the WORLD-BED request (free-roam
    /// ambience).  Cut BOTH units first, mark the request consumed,
    /// spawn each channel's clips as TAGGED voices carrying the
    /// request's PROVEN loop flag, gain = caller × patch `volume`.
    /// Block 72: the music leg rides the `music` bus, the world-bed
    /// leg the `amb` bus (the real families' label sets, carried in
    /// the descriptors — see [`crate::music_graph::bus_list`]).
    /// Total failure across every requested clip is `Err` with the
    /// state already consistent (the request WAS served — by
    /// silence); a partial serve (one channel up, one failed) is
    /// `Ok` with the failure logged.  No pending request → `Ok(0)`.
    fn serve_music_state(&mut self, gain: f32) -> Result<usize, String> {
        if !self.mission.pending() {
            return Ok(0);
        }
        let req = self.mission.request(&self.music_graph);
        let amb = self.mission.ambience_request(&self.music_graph);
        self.stop_mission_music();
        self.stop_world_ambience();
        self.mission.mark_served();
        let mut frames = 0usize;
        let mut requested = 0usize;
        let mut music_played = 0usize;
        let mut amb_played = 0usize;
        let mut diags: Vec<String> = Vec::new();
        if let Some(req) = req {
            self.voice_tag_seq = self.voice_tag_seq.wrapping_add(1);
            let tag = self.voice_tag_seq;
            let effective = gain * req.volume;
            let music_bus = self.audio.mixer().bus_id_or_add(Self::MUSIC_BUS);
            for clip in &req.clips {
                requested += 1;
                match self.play_shard_clip_tagged(clip, effective, Some(tag), req.loop_voice, Some(music_bus)) {
                    Ok(n) => {
                        frames += n;
                        music_played += 1;
                        log::info!(
                            "mission music: {} → {clip:?} ({n} frames, tag {tag}, loop {}, vol {:.2})",
                            req.label,
                            req.loop_voice,
                            effective
                        );
                    }
                    Err(e) => {
                        log::warn!("mission music: {} → {clip:?} not played ({e})", req.label);
                        diags.push(e);
                    }
                }
            }
            if music_played > 0 {
                self.music_unit_tag = Some(tag);
            }
        }
        if let Some(amb) = amb {
            self.voice_tag_seq = self.voice_tag_seq.wrapping_add(1);
            let tag = self.voice_tag_seq;
            let effective = gain * amb.volume;
            let amb_bus = self.audio.mixer().bus_id_or_add(Self::AMBIENCE_BUS);
            for clip in &amb.clips {
                requested += 1;
                match self.play_shard_clip_tagged(clip, effective, Some(tag), amb.loop_voice, Some(amb_bus)) {
                    Ok(n) => {
                        frames += n;
                        amb_played += 1;
                        log::info!(
                            "world bed: {} → {clip:?} ({n} frames, tag {tag}, loop {}, vol {:.2})",
                            amb.label,
                            amb.loop_voice,
                            effective
                        );
                    }
                    Err(e) => {
                        log::warn!("world bed: {} → {clip:?} not played ({e})", amb.label);
                        diags.push(e);
                    }
                }
            }
            if amb_played > 0 {
                self.ambience_unit_tag = Some(tag);
            }
        }
        if requested > 0 && music_played + amb_played == 0 {
            return Err(format!(
                "music state {:?}: every clip failed ({})",
                self.mission.phase(),
                diags.join("; ")
            ));
        }
        Ok(frames)
    }

    // -----------------------------------------------------------------
    // Block 74: the AUDIO-SEAM DRIVER — the engine's snd natives
    // (`snd_SetMission` / `snd_SetFreeRoamMission`, the M7 registry
    // names, registered on the real script host) become REAL serve
    // legs here.  This is the ONE call-through from the engine's
    // native surface to the mixer: `snd_SetMission(m)` drives the
    // mission MUSIC leg (`enter_mission`), `snd_SetFreeRoamMission`
    // drives the WORLD-BED leg (`enter_free_roam`).  The block-72
    // bus routing applies unchanged because the driver goes through
    // the SAME serve paths (music → `music`, bed → `amb`), not
    // around them.
    // -----------------------------------------------------------------

    /// Apply the engine's typed audio-seam requests IN ORDER, each
    /// through the real serve path at `gain`.  Requests apply
    /// last-write-wins on the audible channel (each serve cuts the
    /// previous unit — the same contract the direct seams have); a
    /// failed request is CAPTURED in [`AudioSeamApply::failures`]
    /// and never aborts the batch (the engine's C++ drivers were
    /// fire-and-forget; we keep the audit).  An empty slice is a
    /// no-op.  Never panics.
    ///
    /// Honest scope (block 74): the SHIPPED corpus never produces
    /// these requests (PROVEN, block 73 — re-pinned at the typed
    /// level); the historical drivers were the engine's own C++
    /// subsystems, and the native signatures are UNKNOWN — the
    /// argument rules live in `prototype_engine::audio_seam`
    /// (fail-closed DESIGN).  The `SetFreeRoamMission` mission id,
    /// when carried, is diagnostic only (the world bed resolves
    /// from the ambience bank, not a mission cue).
    pub fn apply_audio_seam(
        &mut self,
        requests: &[prototype_engine::AudioSeamRequest],
        gain: f32,
    ) -> AudioSeamApply {
        let mut out = AudioSeamApply::default();
        for req in requests {
            let native = req.native_name();
            let res = match req {
                prototype_engine::AudioSeamRequest::SetMission { mission } => {
                    self.enter_mission(mission, gain)
                }
                prototype_engine::AudioSeamRequest::SetFreeRoamMission { .. } => {
                    self.enter_free_roam(gain)
                }
            };
            match res {
                Ok(frames) => {
                    out.applied += 1;
                    out.frames += frames;
                }
                Err(e) => out.failures.push((native, e)),
            }
        }
        if out.applied > 0 {
            log::info!(
                "audio seam: {} request(s) applied ({out:?})",
                requests.len()
            );
        }
        out
    }

    /// Boot (or re-boot) the renderer against the current window, when
    /// the file set allows it.  All device-touching; errors are logged,
    /// never panicked.
    fn try_boot(&mut self) {
        let set = match &self.state {
            AppState::Ready(set) => set.clone(),
            AppState::Setup { last_error, .. } => {
                log::info!(
                    "setup: waiting for game files{}",
                    last_error
                        .as_deref()
                        .map(|e| format!(" ({e})"))
                        .unwrap_or_default()
                );
                return;
            }
        };
        let Some(window) = self.window.clone() else {
            return; // no surface yet; resumed will come back with one
        };

        // 0. Block 58: the gameplay clip registry (the audio CONTENT
        //    half) — device-free, so it loads before the GPU edge.
        //    Non-fatal: a folder without an audio P3D boots exactly
        //    as before (the event mapping degrades to silence).
        self.load_gameplay_sounds(&set);

        // 0b. Block 66: the mission MUSIC GRAPH (device-free) — the
        //     PROVEN cue → transition → stem → clip chain over the
        //     user's own audio banks.  Non-fatal: a graph-less boot
        //     is exactly the pre-66 silent one; the (future) mission
        //     system calls [`App::play_mission_music`].
        self.load_music_graph(&set);

        // 0c. Block 96: the REAL front-end.  The shipped `art\hud\*.gfx`
        //     movies are read by name hash straight out of the user's
        //     `art.rcf` (≈0.5 MB, streamed) and decoded by
        //     `prototype-gfx`; a missing/unreadable archive leaves the
        //     app in the world exactly as before.
        match crate::frontend::FrontEnd::load(&set.rcf_archives) {
            Ok(mut fe) => {
                // P1-33: the retail boot/startup sequence runs before the
                // main menu when the shipped boot screens decode.
                match fe.open_boot() {
                    Ok(()) => {
                        self.screen = crate::frontend::Screen::Boot;
                        log::info!(
                            "front-end boot: starting at Screen::Boot ({:?})",
                            fe.boot_stage()
                        );
                    }
                    Err(e) => {
                        log::warn!(
                            "front-end boot unavailable ({e}); starting at the main menu"
                        );
                        self.screen = crate::frontend::Screen::Menu;
                    }
                }
                self.frontend = Some(fe);
                // The clock starts on the first menu frame, not here: the
                // world boot below takes ~60 s and the movie's intro would
                // otherwise be over before the first frame is presented.
                self.menu_clock = None;
                self.menu_cache = None;
                self.boot_last_tick = None;
                self.boot_movie_kind = None;
                self.pending_boot_done = false;
                self.pending_boot_sound = None;
            }
            Err(e) => log::warn!("front-end unavailable ({e}); staying in the world"),
        }

        // 1. Device-free boot (collect + pair + decode + translate +
        //    cross-check).  Re-done every boot: cheap relative to device
        //    bring-up and always reflects the CURRENT files on disk.
        let report = prepare_programs(&set);
        log::info!("{}", boot_summary(&report));
        for p in &report.problems {
            log::warn!("boot problem: {p}");
        }
        self.boot = Some(report);

        // 2. The GPU edge: surface + device on the window.
        let size = window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let renderer = match pollster::block_on(Renderer::new(window.clone(), w, h)) {
            Ok(r) => r,
            Err(e) => {
                log::error!("renderer creation failed: {e} — staying in setup-like state");
                return;
            }
        };
        let format = renderer.surface_format();
        // Block 93: the authored touch HUD (customization layer — the
        // shipped build has no touch UI).  One pipeline, no bindings.
        let mut hud = renderer.create_hud_overlay(format);
        // Block 101: upload the shipped UI atlas once.  Every menu/HUD
        // vertex samples it; untextured geometry samples its white texel.
        if let Some(fe) = &self.frontend {
            renderer.set_hud_atlas(&mut hud, &fe.atlas);
        }
        self.hud = Some(hud);

        // Block 103: the front-end's AMBIENT BINK MOVIE.  The decompiled
        // `proto::FrontEndState::PlayAmbientMovie` plays
        // `movies/fe_ambientMovie_start.bik` once and then
        // `movies/fe_ambientMovie_1.bik` on loop BEHIND the Scaleform
        // screens — the red glitch field, code columns and gauges in the
        // shipped menu are that movie, not `.gfx` art.  A 1280x720 Bink
        // frame costs ~14.6 ms to decode here (measured by
        // `examples/ambient_probe.rs`), so it runs on a worker; the UI
        // thread only uploads the newest RGBA when its generation moved.
        match crate::ambient::AmbientWorker::spawn(set.rcf_archives.clone()) {
            Ok(worker) => {
                let (aw, ah) = worker.size();
                let texture = renderer.create_video_texture(aw, ah, "front-end ambient");
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let quad = renderer.create_video_quad(format);
                let tex_group = renderer.create_video_bind_group(&quad, &view);
                let stage = self
                    .frontend
                    .as_ref()
                    .map(|fe| fe.menu.movie.stage)
                    .unwrap_or((1280.0, 720.0));
                let rect = covering_stage_rect(stage, w as f32, h as f32);
                let (rect_buffer, rect_group) =
                    renderer.create_video_rect_bind_group(&quad, rect);
                self.ambient_gpu = Some(AmbientGpu {
                    quad,
                    texture,
                    view,
                    tex_group,
                    rect_buffer,
                    rect_group,
                });
                self.ambient_generation = 0;
                log::info!(
                    "front-end: ambient movie ready — {aw}x{ah}, fitted to {}x{} stage",
                    stage.0,
                    stage.1
                );
                if self.screen == crate::frontend::Screen::Boot {
                    let mode = self
                        .frontend
                        .as_ref()
                        .map(|fe| fe.boot_ambient_mode())
                        .unwrap_or(crate::ambient::AmbientMode::Idle);
                    worker.set_mode(mode);
                }
                self.ambient = Some(worker);
            }
            Err(e) => {
                log::warn!("front-end: ambient movie unavailable ({e}) — flat background")
            }
        }

        // 3. One real pipeline per shader pair.  A driver rejecting one
        //    WGSL translation must not kill the app — the failure is the
        //    signal we need (logcat / stderr) and the rest still renders.
        let mut built = 0usize;
        let mut failed = Vec::new();
        if let Some(report) = &self.boot {
            for pair in &report.pairs {
                match create_render_pipeline(
                    renderer.device(),
                    &pair.name,
                    &pair.vs,
                    &pair.fs,
                    &pair.vs_wgsl,
                    &pair.fs_wgsl,
                    format,
                ) {
                    Ok(p) => {
                        built += 1;
                        self.pipelines.push(p);
                    }
                    Err(e) => failed.push(format!("{}: {e}", pair.name)),
                }
            }
        }
        for f in &failed {
            log::warn!("pipeline failed: {f}");
        }
        log::info!("pipelines: {built} built, {} failed", failed.len());

        // Block 100: the menu is on screen from the next redraw.  The
        // world half (world pipeline + archive scan + character) takes
        // seconds on the phone; running it here meant a BLACK window
        // until it finished — the user-visible "long black screen".  It
        // now runs on the frame AFTER this one, on a worker thread
        // ([`Self::start_world_boot`], block 102),
        // so the shipped menu is presented first.
        self.renderer = Some(renderer);
        self.boot_world_pending = true;
        window.request_redraw();
    }

    /// Block 102: start the world half of the boot on a WORKER THREAD.
    ///
    /// Block 100 ran it on the frame thread one frame after the menu was
    /// presented, which fixed the black window but froze the shipped menu
    /// for ~30 s (and Android raised *"isn't responding"* for any touch).
    /// The scan, the pairing, the character decode and the world pair's
    /// WGSL parse are all device-free or device-only — see
    /// [`crate::world_boot`] — so they run on their own thread and
    /// [`Self::poll_world_boot`] picks the result up when it lands.
    fn start_world_boot(&mut self) {
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        let set = match &self.state {
            AppState::Ready(set) => set.clone(),
            _ => return,
        };
        let world_archives = crate::game_files::world_archives(&set.rcf_archives);
        let request = crate::world_boot::WorldBootRequest {
            world_archives,
            all_archives: set.rcf_archives.clone(),
            origin: BOOT_ORIGIN,
            mesh_cap: BOOT_MESH_CAP,
            pair_cap: PAIR_CAP,
            paired_mesh_cap: PAIRED_MESH_CAP,
            alex_hash: crate::meshes::ALEX_MEMBER_HASH,
            alex_cap: ALEX_MESH_CAP,
            plan: self.boot.as_ref().and_then(|r| r.world.clone()),
            format: Some(renderer.surface_format()),
            device: Some(renderer.device_handle()),
        };
        self.world_boot = Some(crate::world_boot::spawn(request));
        log::info!(
            "world boot: scan + pairing + character + world shader parse started on a worker (menu stays live)"
        );
    }

    /// Block 102: poll the running worker once per frame; apply when it
    /// lands.  A failed job boots without world geometry (the honest
    /// pre-existing fallback), never hangs and never freezes.
    fn poll_world_boot(&mut self) {
        let Some(job) = self.world_boot.as_mut() else {
            return;
        };
        let poll = job.poll();
        match poll {
            crate::world_boot::WorldBootPoll::Pending => {
                let waited = job.started.elapsed().as_secs_f32();
                if !job.logged_waiting && waited > 5.0 {
                    job.logged_waiting = true;
                    log::info!(
                        "world boot: still working after {waited:.1} s — the shipped menu stays interactive"
                    );
                }
            }
            crate::world_boot::WorldBootPoll::Done(result) => {
                let waited = job.started.elapsed().as_secs_f32();
                self.world_boot = None;
                match result {
                    Ok(data) => {
                        log::info!(
                            "world boot: worker finished in {:.2} s (shader parse {:.2}, scan {:.2}, pairing {:.2}, character {:.2})",
                            waited,
                            data.shader_seconds,
                            data.scan_seconds,
                            data.paired_seconds,
                            data.character_seconds
                        );
                        self.apply_world_boot(data);
                    }
                    Err(e) => {
                        log::warn!("world boot: {e} — booting without world geometry");
                        self.apply_world_boot(crate::world_boot::WorldBootData {
                            scan: Default::default(),
                            world: Default::default(),
                            pairs: Default::default(),
                            paired: Default::default(),
                            alex: Default::default(),
                            modules: None,
                            shader_seconds: 0.0,
                            scan_seconds: 0.0,
                            paired_seconds: 0.0,
                            character_seconds: 0.0,
                        });
                    }
                }
            }
        }
    }

    /// Block 102: apply the worker's result on the frame thread — the
    /// world pipeline from the already-parsed modules, then every GPU
    /// resource (buffers, textures, bind groups, the collision world, the
    /// streams).  This is the only part that needs the `Renderer`, and it
    /// is measured in hundreds of milliseconds, not tens of seconds.
    fn apply_world_boot(&mut self, data: crate::world_boot::WorldBootData) {
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        let Some(window) = self.window.clone() else {
            self.renderer = Some(renderer);
            return;
        };
        let set = match &self.state {
            AppState::Ready(set) => set.clone(),
            _ => {
                self.renderer = Some(renderer);
                return;
            }
        };
        let format = renderer.surface_format();
        let world_plan = self.boot.as_ref().and_then(|r| r.world.clone());

        // 3b. Block 34 (NEXT-UP 7(e)): the REAL WORLD pipeline — the
        //     DLL `default` pair from the user's engine DLL (block 33:
        //     the default class's lit pass IS the world path; the
        //     frontend pairs keep their own passes).  Plans come from
        //     the WGSL emitter's capture (the bytecode mirror cannot
        //     see the blobs' u_c/b# rows).  Failure is non-fatal: the
        //     frontend fallback stays, with the reason logged.
        if let Some(plan) = world_plan.as_ref() {
            // Block 92d: world geometry shades through the project's own
            // tail (diffuse texture + one sun + ambient + alpha test)
            // instead of the translated DLL lit tail, which output 0
            // for every world batch on-device despite all input rows
            // being verified.  See `simple_shaded_fs`.
            // Block 102: the modules were parsed on the worker; this
            // call only builds the layouts + the pipeline object.
            let modules = match data.modules {
                Some(Ok(modules)) => Some(modules),
                Some(Err(e)) => {
                    log::warn!("world pipeline: shader modules rejected: {e}");
                    None
                }
                None => {
                    log::warn!("world pipeline: the worker produced no modules");
                    None
                }
            };
            match modules {
                Some(modules) => {
                    match prototype_render::wgpu_backend::create_render_pipeline_from_modules(
                        renderer.device(),
                        "default (world)",
                        &plan.vs,
                        plan.vertex_resources.clone(),
                        plan.fragment_resources.clone(),
                        modules,
                        format,
                    ) {
                        Ok(p) => {
                            self.world_wvp_register = plan.wvp_register().unwrap_or(0);
                            self.world_matrix_register = plan.world_matrix_register().unwrap_or(4);
                            self.world_pipeline = Some(p);
                            log::info!(
                                "world pipeline: 'default' pair from the engine DLL — world geometry draws the lit pass (IsLitPass=true, shadows off)"
                            );
                        }
                        Err(e) => {
                            log::warn!("world pipeline failed: {e} — falling back to the frontend pair");
                            self.world_pipeline = None;
                        }
                    }
                }
                None => {
                    self.world_pipeline = None;
                }
            }
        } else {
            self.world_pipeline = None;
        }

        // 4. REAL geometry first (M21b, block 16): scan the user's own
        //    archives for Shape chunks and draw those meshes through the
        //    first built pipeline.  Block 34: the mesh→shader binding's
        //    WORLD half is now REAL — world geometry draws through the
        //    DLL `default` pair (the engine's lit pass) when the user's
        //    engine DLL was found; the frontend pipeline[0] stays the
        //    honest fallback.  Block 21: only WORLD-space meshes become
        //    batches (PROVEN split, `WORLD_LOCAL_SPLIT_M`); local
        //    drawable shapes need the GameObject placement pairing and
        //    would otherwise draw at the map origin.
        let mut drew_real_meshes = false;
        // `world_plan` was cloned at boot-report time (CTAB names drive
        // the world material slots and the pipeline build above).
        // Block 44: the App KEEPS the plan — the per-frame streaming
        // loads build batches with the same daylight rows.
        self.world_plan = world_plan.clone();
        if let Some(p0) = self.pipelines.first() {
            // Block 34: which pipeline world geometry draws through.
            let (mesh_pipeline, world_ref): (&GpuPipeline, Option<&_>) =
                match (self.world_pipeline.as_ref(), world_plan.as_ref()) {
                    (Some(wp), Some(plan)) => (wp, Some(plan)),
                    _ => (p0, None),
                };
            // M25 (block 18): the world index orders the load — members
            // whose placement bbox is nearest the boot origin decode
            // first.  The origin is the densest real cell (Cell_105),
            // not the empty point the first proof used.
            // Block 20: the same single decompress pass also RETAINS the
            // full decoded GameObject records, so the boot log can
            // report the real spawner census and the per-frame draw
            // selection gets its batch→member provenance.
            // Block 100: only the archives that can carry world data.
            // The scan decompresses every member it is given; the audio,
            // movie, shader and script archives (5.2 GB of the 8.3 GB
            // install) held no world member and cost ~37 s of boot.
            // `world_archives` keeps mount order and falls back to the
            // full set when it recognises neither name.
            // Block 102: the worker already scanned the archives, paired
            // the drawables and decoded the character — `data` IS that
            // result.  Nothing below touches an archive again.
            let (scan, world) = (data.scan, data.world);
            // Block 90: the recorded boot point is the BOTTOM of the
            // merged street slab in this cell, so the camera used to
            // start INSIDE the road geometry and the frame was a flat
            // clear-colour wash.  Stand the player on the highest
            // walkable slab top that straddles the recorded point.
            if let Some(top) = crate::meshes::ground_height_near(
                &scan,
                BOOT_ORIGIN[0],
                BOOT_ORIGIN[2],
                BOOT_ORIGIN[1],
            ) {
                let y = top + 0.05;
                self.player.transform.position = prototype_math::Vec3::new(
                    BOOT_ORIGIN[0],
                    y,
                    BOOT_ORIGIN[2],
                );
                log::info!(
                    "player spawn: walkable slab top {top:.2} → y {y:.2} (recorded boot point y {:.2})",
                    BOOT_ORIGIN[1]
                );
            } else {
                log::warn!(
                    "player spawn: no walkable slab under the recorded boot point; keeping y {:.2}",
                    BOOT_ORIGIN[1]
                );
            }
            let (w_objs, w_shapes) = world.index.totals();
            let (w_retained, w_spawnable) = world.index.retained_totals();
            // Block 21: spawn the REAL placed-object database (engine).
            let spawn_report = self.world_objects.spawn_from_index(&world.index, SPAWN_CAP);
            self.spawn_report = Some(spawn_report);
            let classes = self.world_objects.class_counts();
            let class_line: Vec<String> = classes
                .iter()
                .take(6)
                .map(|(c, n)| format!("{c}×{n}"))
                .collect();
            log::info!(
                "world spawn: {} entities ({} duplicates{}, cap {}) of {} world-space spawner(s); classes: {}",
                spawn_report.spawned,
                spawn_report.duplicates,
                if spawn_report.capped { ", CAPPED" } else { "" },
                SPAWN_CAP,
                w_spawnable,
                class_line.join(", ")
            );
            let mut spawner_classes: std::collections::BTreeMap<String, usize> =
                Default::default();
            for p in world.index.spawn_placements() {
                *spawner_classes.entry(p.object.class).or_default() += 1;
            }
            let kinds = world.index.entries.iter().fold([0u32; 4], |mut k, e| {
                k[match e.kind {
                    prototype_p3d::world::MemberKind::Empty => 0,
                    prototype_p3d::world::MemberKind::Objects => 1,
                    prototype_p3d::world::MemberKind::Geometry => 2,
                    prototype_p3d::world::MemberKind::Other => 3,
                }] += 1;
                k
            });
            log::info!(
                "mesh scan (world-ordered): {} archive(s) opened, {} member(s), {} shape(s), {} mesh(es){}",
                scan.archives_opened,
                scan.members_scanned,
                scan.shapes_decoded,
                scan.meshes.len(),
                if scan.capped { " (capped)" } else { "" }
            );
            log::info!(
                "world index: {} cell(s), {} placed object(s), {} shape(s); members: {} empty, {} object, {} geometry, {} other",
                world.index.cells().len(),
                w_objs,
                w_shapes,
                kinds[0],
                kinds[1],
                kinds[2],
                kinds[3]
            );
            log::info!(
                "world spawn set: {} retained object record(s), {} world-space spawner(s): {:?}",
                w_retained,
                w_spawnable,
                spawner_classes
            );
            // Block 22: pair the retained drawables with their same-cell
            // shapes and load the LOCAL meshes of the placeable (binary)
            // pairs — the per-building props appear at their REAL world
            // positions.  Prop-table pairs are skipped (their node-
            // transform composition is UNKNOWN — fail-closed).
            let (pair_rep, pm_rep) = (data.pairs, data.paired);
            log::info!(
                "paired drawables: {} pair(s) of {} drawable record(s) ({} prop-table skipped), {} mesh(es) from {} member(s), {} shape(s) missing",
                pair_rep.pairs.len(),
                pair_rep.records_with_drawable,
                pm_rep.skipped_prop_table,
                pm_rep.meshes.len(),
                pm_rep.members_decompressed,
                pm_rep.shapes_missing
            );
            for e in &pm_rep.first_errors {
                log::warn!("paired drawables: {e}");
            }
            if let Some(p0) = self.pipelines.first() {
                let _ = p0; // the mesh path uses `mesh_pipeline` (block 34)
                for pm in &pm_rep.meshes {
                    // Block 44: the shared per-mesh batch builder (the
                    // create + static-daylight block, see its doc).
                    let batch =
                        build_mesh_batches(&mut renderer, mesh_pipeline, world_ref, &pm.mesh);
                    if batch.is_empty() {
                        break;
                    }
                    let pl = &pm.pair.placement;
                    // Block 45: the paired batch's streaming provenance
                    // — the geometry member the shape came from.
                    let member_hash = world
                        .index
                        .entries
                        .get(pm.pair.geometry_member)
                        .map(|e| e.hash)
                        .unwrap_or(0);
                    for b in batch {
                        self.paired.push(PairedBatch {
                            batch: b,
                            pos: Vec3::new(pl.pos[0], pl.pos[1], pl.pos[2]),
                            quat_xyzw: pl.quat_xyzw,
                            scale: pm.pair.scale.unwrap_or([1.0, 1.0, 1.0])[0],
                            member_hash,
                        });
                    }
                }
                if !self.paired.is_empty() {
                    log::info!(
                        "paired batches: {} local drawable(s) placed by REAL record(s) on pipeline '{}'{}",
                        self.paired.len(),
                        mesh_pipeline.name,
                        if world_ref.is_some() { " (WORLD lit pass)" } else { "" }
                    );
                }
            }
            for e in &scan.first_errors {
                log::warn!("mesh scan: {e}");
            }
            if !scan.meshes.is_empty() {
                let mut built = 0usize;
                let mut skipped_local = 0usize;
                // Block 95 (M2): collision is built from the SAME world
                // meshes that become draw batches, so the player can never
                // collide with geometry that is not there (or miss
                // geometry that is).  The grid is an XZ hash, 4 m cells.
                let mut collision = prototype_engine::collide::CollisionWorld::new(4.0);
                let mut collision_tris = 0usize;
                // Block 20: batch→member provenance, aligned with
                // self.batches as batches are pushed below.
                let mut member_of_batch: Vec<Option<usize>> = Vec::new();
                for (mesh_i, mesh) in scan.meshes.iter().enumerate() {
                    // Block 21: local drawable shapes (bakery/billboard/…
                    // — centers < WORLD_LOCAL_SPLIT_M of the origin) need
                    // the GameObject placement pairing; skip them.
                    if !scan.mesh_world.get(mesh_i).copied().unwrap_or(false) {
                        skipped_local += 1;
                        continue;
                    }
                    // Block 44: the shared per-mesh batch builder (the
                    // create + static-daylight block — now identical to
                    // what the per-frame streaming loads run).
                    let batch =
                        build_mesh_batches(&mut renderer, mesh_pipeline, world_ref, mesh);
                    if batch.is_empty() {
                        break;
                    }
                    // Block 95: the same mesh feeds the collision world.
                    if !mesh.indices.is_empty() {
                        let idx: Vec<u32> =
                            mesh.indices.iter().map(|&i| i as u32).collect();
                        collision_tris += collision.push_mesh(&mesh.positions, &idx);
                    }
                    // Block 21: NO per-mesh gallery camera — the meshes
                    // are WORLD-space (PROVEN, mesh_world); the player
                    // camera's plain view-projection rows are written per
                    // frame in RedrawRequested.  Warn once when the
                    // pipeline cannot receive them (frontend pairs name
                    // the rows; the world pair's rows are u_c0..3).
                    if !self.warned_no_wvp
                        && !batch[0].vertex_uniforms.iter().any(|u| {
                            u.wgsl_name == "p3dWorldViewProjectionMatrix_r0" || u.wgsl_name == "u_c0"
                        })
                    {
                        let names: Vec<&str> = batch[0]
                            .vertex_uniforms
                            .iter()
                            .map(|u| u.wgsl_name.as_str())
                            .collect();
                        log::warn!(
                            "pipeline '{}' vertex stage has no p3dWorldViewProjectionMatrix; uniforms: {names:?}",
                            mesh_pipeline.name
                        );
                        self.warned_no_wvp = true;
                    }
                    for _ in 0..batch.len() {
                        member_of_batch.push(scan.member_of_mesh.get(mesh_i).copied());
                    }
                    self.batches.extend(batch);
                    // Block 44: the pool accounting — which member
                    // contributed this world mesh (the exact unload
                    // subtraction later).
                    if let Some(&gi) = scan.member_of_mesh.get(mesh_i) {
                        *self.meshes_of_member.entry(gi).or_default() += 1;
                    }
                    built += 1;
                }
                if collision_tris > 0 {
                    collision.finish();
                    log::info!(
                        "collision: {} triangle(s) in {} cell(s) from the boot world scan",
                        collision.tri_count(),
                        collision.cell_count()
                    );
                    self.collision = Some(collision);
                }
                if built > 0 {
                    log::info!(
                        "mesh batches: {} world-space mesh(es) through pipeline '{}'{} (debug materials; {} local skipped), per-frame player-camera WVP",
                        built,
                        mesh_pipeline.name,
                        if world_ref.is_some() { " — the DLL default pair (lit pass)" } else { "" },
                        skipped_local
                    );
                    drew_real_meshes = true;
                    // Block 44: the GPU pool starts with the boot's
                    // world meshes; the streaming room math runs on it.
                    self.member_meshes = built;
                    // Block 20: the real world index + batch provenance
                    // drive the per-frame draw selection (members_near
                    // camera ordering).
                    // Block 44: the member stream attaches over the
                    // SAME scanned index (built before the move below)
                    // and is SEEDED with the members whose meshes the
                    // boot actually loaded — the first frame's diff
                    // starts from the boot's real state, not from zero.
                    match prototype_stream::members::MemberStreamConfig::new(
                        MEMBER_STREAM_BUDGET,
                        MEMBER_STREAM_HYSTERESIS,
                    )
                    .and_then(|config| {
                        crate::member_stream::MemberMeshStream::from_index(
                            &set.rcf_archives,
                            &world.index,
                            config,
                        )
                    }) {
                        Ok(mut ms) => {
                            let seeded: std::collections::BTreeSet<u32> = scan
                                .member_of_mesh
                                .iter()
                                .map(|&gi| world.index.entries[gi].hash)
                                .collect();
                            let seeded_n = seeded.len();
                            ms.seed_loaded(seeded);
                            // Block 45: the paired half attaches over the
                            // same pair report and is SEEDED with the
                            // geometry members whose paired meshes the
                            // boot pool already holds — the paired diffs
                            // start from the boot's real state.
                            let paired_attached = ms.attach_paired(&pair_rep.pairs);
                            let paired_seeded: std::collections::BTreeSet<u32> = pm_rep
                                .meshes
                                .iter()
                                .filter_map(|pm| {
                                    world.index.entries.get(pm.pair.geometry_member)
                                })
                                .map(|e| e.hash)
                                .collect();
                            let paired_seeded_n = paired_seeded.len();
                            ms.seed_paired(paired_seeded);
                            log::info!(
                                "member stream: attached over {} member(s) ({} spanned, {} duplicate dir hashes), {} seeded from the boot scan (budget {}, hysteresis {:.1}); paired: {} pair(s) over {} member(s), {} seeded",
                                ms.member_count(),
                                ms.spanned_members(),
                                ms.duplicate_hashes(),
                                seeded_n,
                                MEMBER_STREAM_BUDGET,
                                MEMBER_STREAM_HYSTERESIS,
                                paired_attached,
                                ms.paired_member_count(),
                                paired_seeded_n,
                            );
                            self.member_stream = Some(ms);
                        }
                        Err(e) => {
                            log::warn!("member stream: attach failed ({e}) — streaming stays off")
                        }
                    }
                    self.world_index = Some(world.index);
                    self.draw_selector = Some(crate::meshes::DrawSelector::new(member_of_batch));
                }
            }

            // Block 83: the REAL player character.  `alex.p3d` is an
            // old-style skinned member (67-joint skeletons + four
            // `0x00010001` shapes); decode it once, bind-pose skin it,
            // and keep the batches for the per-frame player transform.
            // The duplicate `left_arm` power mesh is skipped — the
            // `arms` shape already covers both arms.
            let alex = data.alex;
            for e in &alex.errors {
                log::warn!("player character: {e}");
            }
            let mut alex_batches = 0usize;
            let mut alex_skipped = 0usize;
            for (entry_index, entry) in alex.meshes.iter().enumerate() {
                if entry.shape_name.contains("left_arm") {
                    alex_skipped += 1;
                    continue;
                }
                let batch =
                    build_mesh_batches(&mut renderer, mesh_pipeline, world_ref, &entry.mesh);
                if batch.is_empty() {
                    log::warn!(
                        "player character: mesh '{}' produced no batch on pipeline '{}'",
                        entry.mesh.name,
                        mesh_pipeline.name
                    );
                    continue;
                }
                let first = self.player_batches.len();
                let built = batch.len();
                alex_batches += built;
                self.player_batches.extend(batch);
                for k in 0..built {
                    self.player_parts.push(PlayerPart {
                        entry: entry_index,
                        batch: first + k,
                    });
                }
            }
            if !self.player_batches.is_empty() {
                let textured = alex
                    .meshes
                    .iter()
                    .filter(|e| e.mesh.texture_dds.is_some())
                    .count();
                log::info!(
                    "player character: {} skinned mesh(es) from member {:#010x} ({} skeleton(s), {} shape(s), {} textured, {} left-arm duplicate(s) skipped), {} batch(es) on pipeline '{}'{}",
                    alex.meshes.len(),
                    alex.member_hash.unwrap_or(0),
                    alex.skeletons,
                    alex.shapes,
                    textured,
                    alex_skipped,
                    alex_batches,
                    mesh_pipeline.name,
                    if world_ref.is_some() { " (WORLD lit pass)" } else { "" }
                );
                if let Some(anim) = &alex.animation {
                    log::info!(
                        "player animation: '{}' ({}, {:.0} frame(s) @ {:.0} fps, {} group(s); {} track(s) found)",
                        anim.name,
                        anim.kind.tag(),
                        anim.frame_count,
                        anim.fps,
                        anim.groups.len(),
                        alex.animations_found
                    );
                } else {
                    log::warn!(
                        "player animation: no PTRN track decoded in the member ({} track chunk(s) seen) — bind pose stays",
                        alex.animations_found
                    );
                }
            } else {
                log::warn!(
                    "player character: no skinned batches (member hash {:#010x}, {} mesh(es) decoded) — world draws without the player model",
                    crate::meshes::ALEX_MEMBER_HASH,
                    alex.meshes.len()
                );
            }
            // Block 88: retain what the per-frame sampler needs.  The
            // rest pose is sampled once; the entries stay bind-space.
            self.player_layout = Some(mesh_pipeline.vertex_layout.clone());
            self.player_rest = alex
                .meshes
                .iter()
                .map(|e| prototype_p3d::skin::rest_world_matrices(&e.skeleton))
                .collect();
            self.player_anim = alex.animation.clone();
            self.player_anim_time = 0.0;
            self.player_anim_idle = alex.animation_idle.clone();
            self.player_anim_idle_time = 0.0;
            self.player_idle_blend = 1.0;
            if let Some(idle) = &self.player_anim_idle {
                log::info!(
                    "player idle animation: '{}' ({:.0} frame(s) @ {:.0} fps) — crossfaded when standing",
                    idle.name, idle.frame_count, idle.fps
                );
            }
            self.player_entries = alex.meshes.clone();
            // Block 21: the placed-object cube pool (the nearest
            // spawners draw as 2 m cubes at their REAL positions).
            if !self.world_objects.is_empty() {
                self.boxes = renderer.create_box_batches(p0, BOX_POOL);
                log::info!(
                    "placed-object cubes: {} ready on pipeline '{}' (nearest per frame)",
                    self.boxes.len(),
                    p0.name
                );
            }
        }
        if !drew_real_meshes {
            // One drawable debug triangle per pipeline: buffers + bind
            // groups from the validated plans.  The first vertex-pull +
            // uniform path proof on a real GPU.
            self.batches = renderer.create_debug_batches(&self.pipelines);
            log::info!("debug batches: {} ready", self.batches.len());
            // No real meshes → nothing to select among; per-frame
            // selection stays off (all debug batches draw).
            self.world_index = None;
            self.draw_selector = None;
        }

        // 5. Block 54 (NEXT-UP (a)): the BOOT-PATH MOVIE — find a real
        //    Bink member in the user's movie archive(s) and open the
        //    streaming player over its RCF span (no extraction; the
        //    movie is never in RAM).  From the first RedrawRequested
        //    until it ends (or the user skips it) the screen shows the
        //    movie quad and track 0's PCM lands in the audio ring.
        //    Every failure here is non-fatal: the world scene draws
        //    exactly as before, with the reason logged.
        self.movie = None;
        self.movie_gpu = None;
        self.movie_logged = false;
        // Block 100: with the shipped front-end loaded, the MENU is the
        // first screen (M1).  The boot movie (the retail logo sting)
        // would then play OVER a menu the user can already see — the
        // "someone appears for a few seconds" surprise.  Keep it only
        // for installs without a front-end movie.
        let boot_movie = if self.frontend.is_some() {
            log::info!("boot movie: skipped — the shipped front-end is the first screen");
            None
        } else {
            find_boot_movie(&set.rcf_archives)
        };
        match boot_movie {
            Some(m) => match MoviePlayerState::open(&m) {
                Ok(state) => {
                    let (mw, mh) = (state.width(), state.height());
                    let texture = renderer.create_video_texture(mw, mh, "boot movie");
                    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                    let quad = renderer.create_video_quad(format);
                    let bind_group = renderer.create_video_bind_group(&quad, &view);
                    log::info!(
                        "boot movie: member {:#010x} of {} ({} B) — {}x{}, {} frame(s) at {}/{} fps, {} audio track(s); streaming through the RCF span (never in RAM)",
                        m.member_hash,
                        m.archive.display(),
                        m.entry.file_size,
                        mw,
                        mh,
                        state.frame_count(),
                        state.fps().0,
                        state.fps().1,
                        state.audio_channels(),
                    );
                    self.movie_gpu = Some(MovieGpu { quad, texture, view, bind_group });
                    // Block 55 (NEXT-UP (a)): the audio DEVICE edge over
                    // THE ring this player writes (SharedRing::from_arc
                    // wraps the player's own handle — one buffer, one
                    // writer, one reader).  Non-fatal: device-less
                    // hosts play silent, exactly as before.
                    #[cfg(feature = "audio-cpal")]
                    self.open_movie_audio(&state);
                    self.movie = Some(state);
                }
                Err(e) => log::warn!("boot movie: open failed ({e}) — playing without it"),
            },
            None => log::info!(
                "boot movie: none playing (front-end present, or no *movie*.rcf with a bik member)"
            ),
        }

        // 6. Block 57: the GAMEPLAY audio device edge — opened once
        //    per boot over the AudioOut ring (guarded, non-fatal),
        //    held for the session, cut at teardown.  From here on the
        //    per-frame tick at §2b drains through the REAL device.
        #[cfg(feature = "audio-cpal")]
        self.open_gameplay_audio();

        // 7. Block 68: when NO boot movie plays, the FRONTEND is what
        //    the user sees right now — its attract music (the PROVEN
        //    fe_music bed) starts here.  When a movie DID open, the
        //    movie-end/skip arms defer the same entry to their tail
        //    (the frontend appears when the picture ends).
        //    Idempotent: a re-boot re-runs this, but the mission
        //    system's no-bump contract restarts nothing.
        if self.movie.is_none() {
            let bed_gain = self.music_gain();
            if let Err(e) = self.enter_frontend(bed_gain) {
                log::debug!("frontend music: {e}");
            }
        }

        self.aspect = {
            let size = window.inner_size();
            if size.height > 0 {
                size.width as f32 / size.height as f32
            } else {
                1.0
            }
        };
        // Block 102: NO touch guard here any more.  Block 100 needed one
        // because touches queued behind the blocking boot arrived in a
        // burst afterwards; with the boot on a worker nothing queues, so
        // a grace window would only swallow a real tap at the moment the
        // world appears.
        self.renderer = Some(renderer);
        window.request_redraw();
    }

    /// Drop everything GPU-side (Android pause invalidates the surface;
    /// desktop close/exiting reuses the same path).
    fn teardown(&mut self) {
        if self.renderer.is_some() || !self.pipelines.is_empty() {
            log::info!("tearing down GPU state (surface is invalid across pause)");
        }
        self.renderer = None;
        self.hud = None;
        // Block 103: the ambient decoder is joined by its Drop; the next
        // resume re-spawns it from the archives on disk.
        self.ambient = None;
        self.ambient_gpu = None;
        self.ambient_generation = 0;
        // Block 100: a teardown before the world half ran means the next
        // resume re-boots from scratch; never leave the flag set.
        self.boot_world_pending = false;
        // Block 102: drop any in-flight world job with the surface — its
        // result is for the OLD boot (the next resume re-scans).  The
        // worker notices the closed channel and exits.
        self.world_boot = None;
        // Block 93: no finger survives a surface teardown.
        self.touch_stick = None;
        self.look_stick = None;
        self.pipelines.clear();
        self.world_pipeline = None;
        self.batches.clear();
        self.boxes.clear();
        self.paired.clear();
        self.player_batches.clear();
        self.player_parts.clear();
        // Block 54: the movie's GPU side dies with the device, and the
        // player state goes with it (the next boot re-finds and re-opens
        // the movie — the boot movie replays after a resume, like every
        // other boot-time scan).
        self.movie = None;
        self.movie_gpu = None;
        self.movie_logged = false;
        self.boot_last_tick = None;
        self.boot_movie_kind = None;
        // Block 55: the movie's device stream goes with the GPU state
        // (the surface is invalid; a re-boot re-opens everything).
        self.stop_movie_audio();
        // Block 71: the cutscene's PICTURE is device state too — it
        // dies with the surface (the trigger STATE survives suspend
        // like every gameplay state; a resumed session does NOT
        // re-open a mid-cutscene picture — cutscenes do not resume,
        // the next trigger starts fresh).
        self.nis_movie = None;
        self.nis_movie_gpu = None;
        #[cfg(feature = "audio-cpal")]
        self.stop_nis_movie_audio();
        // Block 57: the gameplay device stream goes with them too —
        // the ONLY cut it ever takes (no tail-drain close: the mixer
        // produces every frame); the next boot re-opens it.
        self.stop_gameplay_audio();
        // The world index + provenance describe the BOOT's batches; they
        // go with them (re-scanned on the next boot).  The player and
        // the placed-object database are DATA, not GPU state — they
        // survive suspend (spawn_from_index re-spawns on re-boot).
        self.world_index = None;
        self.draw_selector = None;
        // Block 44: the member stream describes the BOOT's span table
        // + loaded set — it re-attaches (and re-seeds) on re-boot.
        // The kept world plan is boot state too.
        self.member_stream = None;
        self.world_plan = None;
        self.member_meshes = 0;
        self.meshes_of_member.clear();
        self.last_frame = None;
        self.window = None;
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        log::info!("lifecycle: resume — re-scanning asset folder");
        // Block 100: the system bars reappear after a pause/edge swipe, so
        // re-apply the immersive flags on EVERY resume (the manifest theme
        // only hides the title/status bar; the gesture handle is a
        // window-level system UI flag).  Android-only; a no-op elsewhere.
        #[cfg(all(target_os = "android", feature = "android-activity"))]
        {
            use winit::platform::android::ActiveEventLoopExtAndroid;
            crate::activity::apply_immersive(event_loop.android_app());
            // P1-15: the device stream was released by the suspend
            // teardown — re-open it over the same (persistent) ring.
            self.open_android_audio(event_loop.android_app());
        }
        self.state = scan_or_setup(&self.folder);
        if matches!(self.state, AppState::Setup { .. }) {
            // Files not (yet) usable — no render loop without them.
            self.teardown();
            return;
        }
        if self.window.is_none() {
            match event_loop.create_window(self.window_attrs.clone()) {
                Ok(w) => {
                    log::info!("window created (surface target ready)");
                    let size = w.inner_size();
                    self.touch_extent = (size.width.max(1) as f32, size.height.max(1) as f32);
                    self.window = Some(Arc::new(w));
                }
                Err(e) => {
                    log::error!("window creation failed: {e}");
                    return;
                }
            }
        }
        // Block 94: ignore the launcher handover tap (see `touch_grace`).
        self.touch_grace = Some(Instant::now() + std::time::Duration::from_millis(900));
        if self.renderer.is_none() {
            self.try_boot();
        }
        // Android's event loop sleeps in `ControlFlow::Wait` after the
        // resume batch, so `about_to_wait`'s continuous-redraw request
        // would never fire again (the boot movie/first world frame
        // stalled with the window shown).  Poll while a renderer is
        // live — the Fifo swapchain still paces us to vsync.
        if self.renderer.is_some() {
            event_loop.set_control_flow(ControlFlow::Poll);
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        log::info!("lifecycle: suspend");
        self.teardown();
        event_loop.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                log::info!("close requested");
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
                if size.height > 0 {
                    self.aspect = size.width as f32 / size.height as f32;
                }
                self.touch_extent = (size.width.max(1) as f32, size.height.max(1) as f32);
                // Block 103: keep the ambient movie fitted to the stage.
                if let (Some(gpu), Some(r)) = (self.ambient_gpu.as_ref(), self.renderer.as_ref()) {
                    let stage = self
                        .frontend
                        .as_ref()
                        .map(|fe| fe.menu.movie.stage)
                        .unwrap_or((1280.0, 720.0));
                    let rect = covering_stage_rect(
                        stage,
                        size.width.max(1) as f32,
                        size.height.max(1) as f32,
                    );
                    r.write_video_rect(&gpu.rect_buffer, rect);
                }
            }
            // Block 93: a focus loss/suspend swallows the touch-up.  The
            // stick must not stay engaged (the player would walk away on
            // its own, as the launcher-tap handover proved).
            WindowEvent::Focused(false) | WindowEvent::Occluded(true) => {
                if self.touch_stick.is_some() || self.look_stick.is_some() {
                    log::info!("window lost focus: clearing gamepad state");
                }
                self.touch_stick = None;
                self.look_stick = None;
            }
            WindowEvent::RedrawRequested => {
                if !PROBE_REDRAW.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    log::info!(
                        "probe: RedrawRequested entered (renderer={}, movie={})",
                        self.renderer.is_some(),
                        self.movie.is_some()
                    );
                }
                // --- block 55: the audio edge's tail drain -------------
                //     BEFORE the renderer borrow (the check touches no
                //     GPU state).  After the movie is gone (ended, or a
                //     decode failure — both leave VALID samples in the
                //     ring) the device stream keeps draining the tail
                //     while the world scene draws underneath; this
                //     closes it exactly once the ring is empty.  While
                //     a player is alive the close policy never fires
                //     (underrun-safe).
                self.stop_movie_audio_when_drained();
                // Block 71: the NIS movie's edge, same policy over ITS
                // ring (the cutscene's track-0 tail drains after the
                // picture ends, under the world draw).
                #[cfg(feature = "audio-cpal")]
                self.stop_nis_movie_audio_when_drained();
                // Block 71: the NIS movie's device-free step runs BEFORE
                // the renderer borrow (a &mut self method cannot run
                // under it — the block-55 E0499 lesson again).  The GPU
                // half below maps the step to upload/draw/fall-through.
                // P1-33: the boot/startup sequence ticks device-free
                // before the renderer borrow (same shape as the NIS
                // step below): legal timeline, start/autosave timeline,
                // and opening/closing the Bink logo/attract movies.
                self.step_boot(Instant::now());
                let step = self.step_nis_movie(Instant::now());
                match self.renderer.as_mut() {
                Some(r) => {
                    // --- block 71: the MID-GAMEPLAY NIS movie owns the
                    //     frame while its cutscene plays (MODAL — the
                    //     cutscene is the screen) ---------------------
                    //     Present / Holding upload + present the quad
                    //     and the frame RETURNS (the world never draws
                    //     under a live picture); Finished / DecodeFailed
                    //     / Idle fall through to the world draw.  Any
                    //     failure degrades — the boot path's shape.
                    if matches!(step, NisMovieStep::Present | NisMovieStep::Holding) {
                        // The GPU side builds LAZILY on the first
                        // presented frame: the trigger may fire before
                        // a boot or after a surface rebuild (the open
                        // path is device-free by design).
                        if self.nis_movie_gpu.is_none() {
                            if let Some(state) = self.nis_movie.as_ref() {
                                let texture = r.create_video_texture(
                                    state.width(),
                                    state.height(),
                                    "nis movie",
                                );
                                let view =
                                    texture.create_view(&wgpu::TextureViewDescriptor::default());
                                let quad = r.create_video_quad(r.surface_format());
                                let bind_group = r.create_video_bind_group(&quad, &view);
                                log::info!("nis movie: picture leg live (GPU side built)");
                                self.nis_movie_gpu =
                                    Some(MovieGpu { quad, texture, view, bind_group });
                            }
                        }
                        if step == NisMovieStep::Present {
                            if let (Some(gpu), Some(state)) =
                                (&self.nis_movie_gpu, self.nis_movie.as_ref())
                            {
                                if let Err(e) =
                                    r.upload_video_frame(&gpu.texture, state.rgba())
                                {
                                    log::warn!("nis movie: frame upload failed: {e}");
                                }
                            }
                        }
                        if let Some(gpu) = &self.nis_movie_gpu {
                            match r.render_video_frame(&gpu.quad, &gpu.bind_group) {
                                Ok(()) => return,
                                Err(e) => {
                                    log::warn!("nis movie frame error: {e:?}");
                                    if matches!(
                                        e,
                                        wgpu::SurfaceError::Lost
                                            | wgpu::SurfaceError::Outdated
                                    ) {
                                        self.teardown();
                                    }
                                    return;
                                }
                            }
                        }
                        // No GPU side (a create failure cannot leave us
                        // here — the types force the fall-through): the
                        // world draw below runs this frame.
                    }

                    // --- block 54: the boot movie owns the frame while
                    //     it plays -------------------------------------
                    //     Wall-clock-paced decode → RGBA upload → the
                    //     fullscreen quad; track 0's PCM lands in the
                    //     ring.  Any failure drops the movie and falls
                    //     through to the world draw THIS frame — the
                    //     boot path degrades, never dies.
                    if self.movie.is_some() && self.movie_gpu.is_none() {
                        if let Some(state) = self.movie.as_ref() {
                            let (mw, mh) = (state.width(), state.height());
                            let texture =
                                r.create_video_texture(mw, mh, "boot stage movie");
                            let view =
                                texture.create_view(&wgpu::TextureViewDescriptor::default());
                            let quad = r.create_video_quad(r.surface_format());
                            let bind_group = r.create_video_bind_group(&quad, &view);
                            self.movie_gpu = Some(MovieGpu {
                                quad,
                                texture,
                                view,
                                bind_group,
                            });
                            log::info!("boot stage movie: GPU side built {mw}x{mh}");
                        }
                    }
                    if let Some(state) = self.movie.as_mut() {
                        if !PROBE_MOVIE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                            log::info!("probe: boot movie advance enter");
                        }
                        match state.advance(Instant::now()) {
                            Ok(adv) => {
                                if adv.frames_decoded > 0 {
                                    if let Some(gpu) = &self.movie_gpu {
                                        if !PROBE_UPLOAD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                            log::info!(
                                                "probe: upload enter rgba={} B",
                                                state.rgba().len()
                                            );
                                        }
                                        if let Err(e) =
                                            r.upload_video_frame(&gpu.texture, state.rgba())
                                        {
                                            log::warn!("boot movie: frame upload failed: {e}");
                                        }
                                        if !PROBE_UPLOAD_OK.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                            log::info!("probe: upload ok");
                                        }
                                    }
                                }
                                if !PROBE_ADV.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                    log::info!(
                                        "probe: advance returned frames={} ended={}",
                                        adv.frames_decoded,
                                        adv.ended
                                    );
                                }
                                if !self.movie_logged && adv.frames_decoded > 0 {
                                    // Compute these under SEPARATE statements.
                                    // Holding the ring guard across the
                                    // `audio_dropped()` call (which locks the
                                    // SAME mutex) self-deadlocks the main
                                    // thread before the first present.
                                    let buffered = state
                                        .ring_handle()
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .buffered();
                                    let dropped = state.audio_dropped();
                                    log::info!(
                                        "boot movie: playing — {} frame(s) decoded, ring {} buffered / {} dropped (s16, track 0); any input skips",
                                        state.frames_done(),
                                        buffered,
                                        dropped,
                                    );
                                    self.movie_logged = true;
                                }
                                if adv.ended {
                                    if self.screen == crate::frontend::Screen::Boot
                                        && self.boot_movie_kind.is_some()
                                    {
                                        let kind = self.boot_movie_kind;
                                        log::info!(
                                            "front-end boot: movie {:?} finished after {} frame(s)",
                                            kind,
                                            state.frames_done(),
                                        );
                                        self.movie = None;
                                        self.movie_gpu = None;
                                        self.movie_logged = false;
                                        self.boot_movie_kind = None;
                                        #[cfg(feature = "audio-cpal")]
                                        {
                                            self.movie_audio = None;
                                        }
                                        let old_stage = self
                                            .frontend
                                            .as_ref()
                                            .and_then(|fe| fe.boot_stage());
                                        let new_stage = self
                                            .frontend
                                            .as_mut()
                                            .and_then(|fe| fe.boot_movie_finished())
                                            .map(|(_, n)| n);
                                        if old_stage != new_stage {
                                            log::info!(
                                                "front-end boot: movie end {old_stage:?} -> {new_stage:?}"
                                            );
                                            self.pending_boot_sound =
                                                Some(MenuSound::Select);
                                        }
                                    } else {
                                    log::info!(
                                        "boot movie: finished after {} frame(s), {} audio sample(s) fed ({} dropped) — the world scene takes over",
                                        state.frames_done(),
                                        state.audio_samples_written(),
                                        state.audio_dropped(),
                                    );
                                    // Block 58: the movie→world transition
                                    // fires the DESIGN wipe mapping (the
                                    // frontend transition sound) through
                                    // the gameplay ring.  The fire needs
                                    // `&mut self` and this arm holds the
                                    // renderer borrow — DEFER it to the
                                    // post-borrow tail of this frame.
                                    self.pending_gameplay_event =
                                        Some(GameplayAudioEvent::BootMovieEnded);
                                    // Block 67: when a NIS-mix unit rides
                                    // this movie slot (the future NIS
                                    // movie path), the mix ends with the
                                    // picture.  The cut itself is a
                                    // &mut self method and this arm holds
                                    // the renderer borrow — DEFER it to
                                    // the post-borrow tail.  A boot
                                    // movie's own container audio needs
                                    // no stop — the tail drain owns it.
                                    self.pending_nis_mix_stop = true;
                                    // Block 68: the picture ending IS the
                                    // frontend appearing — its attract
                                    // music starts in the same deferred
                                    // tail (a &mut self serve, same
                                    // borrow).
                                    self.pending_frontend_music_start = true;
                                    self.movie = None;
                                    self.movie_gpu = None;
                                    // fall through: the world draw below
                                    // paints THIS frame (no black gap).
                                    }
                                } else {
                                    if let Some(gpu) = &self.movie_gpu {
                                        if !PROBE_RENDER.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                            log::info!("probe: render_video_frame enter");
                                        }
                                        match r.render_video_frame(&gpu.quad, &gpu.bind_group) {
                                            Ok(()) => {
                                                if !PROBE_RENDER_OK.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                                    log::info!("probe: render_video_frame ok");
                                                }
                                                return;
                                            }
                                            Err(e) => {
                                                log::warn!("boot movie frame error: {e:?}");
                                                if matches!(
                                                    e,
                                                    wgpu::SurfaceError::Lost
                                                        | wgpu::SurfaceError::Outdated
                                                ) {
                                                    self.teardown();
                                                }
                                                return;
                                            }
                                        }
                                    }
                                    // No GPU side (cannot happen — the
                                    // two fields move together, but the
                                    // types force the fall-through): the
                                    // world draw below runs.
                                }
                            }
                            Err(e) => {
                                if self.screen == crate::frontend::Screen::Boot
                                    && self.boot_movie_kind.is_some()
                                {
                                    log::warn!(
                                        "front-end boot: stage movie decode failed ({e}) — skipping the stage"
                                    );
                                    self.movie = None;
                                    self.movie_gpu = None;
                                    self.movie_logged = false;
                                    self.boot_movie_kind = None;
                                    #[cfg(feature = "audio-cpal")]
                                    {
                                        self.movie_audio = None;
                                    }
                                    let old_stage = self
                                        .frontend
                                        .as_ref()
                                        .and_then(|fe| fe.boot_stage());
                                    let new_stage = self
                                        .frontend
                                        .as_mut()
                                        .and_then(|fe| fe.boot_movie_finished())
                                        .map(|(_, n)| n);
                                    if old_stage != new_stage {
                                        log::info!(
                                            "front-end boot: stage movie skip {old_stage:?} -> {new_stage:?}"
                                        );
                                        self.pending_boot_sound = Some(MenuSound::Select);
                                    }
                                } else {
                                    log::warn!(
                                        "boot movie: decode failed ({e}) — dropping it, the world scene takes over"
                                    );
                                    self.movie = None;
                                    self.movie_gpu = None;
                                    // fall through to the world draw below
                                }
                            }
                        }
                    }

                    // --- block 21: the player-camera frame loop -------
                    // 1. dt (clamped — a pause must not teleport the
                    //    player).
                    let now = Instant::now();
                    let dt = self
                        .last_frame
                        .replace(now)
                        .map(|t| (now - t).as_secs_f32().min(0.1))
                        .unwrap_or(0.0);
                    // Block 93: honest on-device frame-rate evidence (one
                    // line every 300 frames; dt is clamped, so a stall
                    // shows up as a lower number, never a fake spike).
                    self.perf_frames += 1;
                    self.perf_accum += dt;
                    // Block 94: the on-screen fps line reads a smoothed
                    // instantaneous rate, not the 300-frame log average.
                    if dt > 1e-4 {
                        let inst = 1.0 / dt;
                        self.ui_fps = if self.ui_fps <= 0.0 {
                            inst
                        } else {
                            self.ui_fps * 0.9 + inst * 0.1
                        };
                    }
                    if self.perf_frames >= 300 {
                        let fps = self.perf_frames as f32 / self.perf_accum.max(1e-6);
                        log::info!(
                            "perf: {:.1} fps avg over {} frame(s)",
                            fps,
                            self.perf_frames
                        );
                        self.perf_frames = 0;
                        self.perf_accum = 0.0;
                    }
                    // P1-34b: first-Game-frame stage probe.  The p135
                    // device report had one ANR when NEW -> NORMAL ->
                    // Loading ran after the world boot had already landed;
                    // these one-shot lines tell which stage a stall hits.
                    if self.screen == crate::frontend::Screen::Game && self.game_frame_probe == 0 {
                        self.game_frame_probe = 1;
                        log::info!(
                            "game frame: begin (dt {dt:.3}s, batches {}, paired {}, player batches {})",
                            self.batches.len(),
                            self.paired.len(),
                            self.player_batches.len()
                        );
                    }
                    // 2. Player update from the input snapshot (WASD +
                    //    ←/→ yaw); block 38: the look orbit rides into
                    //    the follow first, and the walk is CAMERA-
                    //    relative (the touch look's movement half).
                    let prev_player_pos = self.player.position();
                    // Block 94: the menu shell freezes locomotion and look;
                    // the world keeps animating behind the panel.
                    let frozen = self.ui.open || self.screen.is_front_end();
                    let world_axis = if frozen {
                        None
                    } else {
                        self.touch_stick.map(|s| s.axis)
                    };
                    if !frozen {
                        // Block 104: the right stick is a rate control —
                        // full deflection ≈ one screen height per second
                        // of orbit travel, the same sensitivity as a drag.
                        if let Some(s) = self.look_stick {
                            self.look.drag(
                                s.axis.0 * prototype_engine::look::PIXELS_PER_RADIAN * dt,
                                -s.axis.1 * prototype_engine::look::PIXELS_PER_RADIAN * dt,
                            );
                        }
                        self.look.apply_to(&mut self.follow);
                    }
                    update_player_with_axis(
                        &mut self.player,
                        &self.input,
                        &self.follow,
                        dt,
                        world_axis,
                    );
                    // Block 95 (M2): kinetic collision.  Horizontal motion
                    // comes from the input above; this pass pushes the
                    // capsule out of walls and resolves the vertical axis
                    // (step up <= 0.6 m, fall with gravity otherwise).
                    if let Some(col) = &self.collision {
                        let p = self.player.position();
                        let (mut x, mut y, mut z) = (p.x, p.y, p.z);
                        let g = col.ground_height(x, z, y + 0.6);
                        match g {
                            Some(top) if top >= y - 0.05 => {
                                // On it, or a step up.
                                y = top;
                                self.fall_velocity = 0.0;
                            }
                            Some(top) if y - top <= 0.6 && self.fall_velocity <= 0.0 => {
                                // Small step down: snap, do not float.
                                y = top;
                                self.fall_velocity = 0.0;
                            }
                            Some(top) => {
                                // Real fall; clamp at the floor.
                                self.fall_velocity -= 9.81 * dt;
                                y = (y + self.fall_velocity * dt).max(top);
                                if y <= top + 1e-4 {
                                    self.fall_velocity = 0.0;
                                }
                            }
                            None => {
                                // Outside the loaded neighbourhood there is
                                // no floor data at all.  Freezing is honest
                                // (you cannot fall into unloaded world);
                                // inventing gravity here would drop the
                                // player through the streamed edge.
                                self.fall_velocity = 0.0;
                            }
                        }
                        let out = col.push_out([x, y, z], 0.38, 1.8);
                        x = out[0];
                        y = out[1];
                        z = out[2];
                        // Horizontal push can move us into another cell with
                        // a different floor; settle once more (cheap).
                        if let Some(top) = col.ground_height(x, z, y + 0.6) {
                            if (top - y).abs() <= 0.6 {
                                y = top;
                            }
                        }
                        self.player.transform.position = Vec3::new(x, y, z);
                    }
                    // Block 93: the locomotion state machine.  The world
                    // only moves when the stick/keyboard says so, so the
                    // actual displacement is the honest speed source; a
                    // sub-quarter-second vertex crossfade hides the switch.
                    let now_pos = self.player.position();
                    let moved = {
                        let dx = now_pos.x - prev_player_pos.x;
                        let dy = now_pos.y - prev_player_pos.y;
                        let dz = now_pos.z - prev_player_pos.z;
                        (dx * dx + dy * dy + dz * dz).sqrt()
                    };
                    let stick_mag = world_axis
                        .map(|a| (a.0 * a.0 + a.1 * a.1).sqrt())
                        .unwrap_or(0.0);
                    let moving = moved / dt.max(1e-3) > 0.35 || stick_mag > 0.15;
                    if self.player_anim_idle.is_some() {
                        let target = if moving { 0.0 } else { 1.0 };
                        let step = (dt / 0.22).min(1.0);
                        let diff = (target - self.player_idle_blend).clamp(-step, step);
                        self.player_idle_blend += diff;
                    } else {
                        self.player_idle_blend = 0.0;
                    }
                    // Block 88: advance the player's looped pose clock.
                    // The track's own duration is the wrap point, so
                    // long sessions do not drift through f32 precision.
                    if let Some(track) = &self.player_anim {
                        let cycle = track.duration_seconds().max(1.0 / 1000.0);
                        self.player_anim_time = (self.player_anim_time + dt) % cycle;
                    }
                    if let Some(track) = &self.player_anim_idle {
                        let cycle = track.duration_seconds().max(1.0 / 1000.0);
                        self.player_anim_idle_time = (self.player_anim_idle_time + dt) % cycle;
                    }
                    let cam = frame_camera(&self.follow, &self.player, self.aspect);
                    let player_pos = self.player.position();
                    let cam3 = [player_pos.x, player_pos.y, player_pos.z];

                    // 2b. Block 38: the AUDIO OUTPUT stage ticks once
                    //     per frame (the same once-per-frame policy as
                    //     the draw encoding): mix dt-sized quanta at the
                    //     48 kHz output rate into the ring.  Voices are
                    //     spawned by gameplay events as they land (the
                    //     clip ↔ event mapping is documented UNKNOWN —
                    //     the stage mixes silence until then); the tick
                    //     and counters are the CI-visible proof.
                    let audio_stats = self.audio.tick(audio_frame_count(dt));
                    if !self.audio_logged {
                        log::info!(
                            "audio stage: tick {} frame(s), {} sample(s) routed, {} voice(s), {} clipped (ring {})",
                            audio_frame_count(dt),
                            audio_stats.samples_routed,
                            audio_stats.voices_played,
                            audio_stats.clipped,
                            self.audio.buffered(),
                        );
                        self.audio_logged = true;
                    }

                    // 2c. Block 44: member-level PHYSICAL streaming —
                    //     the block-43 state machine's `MemberLoadSet`
                    //     now drives REAL member fetches (disk span
                    //     reads + mesh decode) and batch unloads per
                    //     frame, replacing the loader's ad-hoc
                    //     near-first scan.  No-op until the boot
                    //     attached the stream; unloads run FIRST so
                    //     the loads get the freed pool room; newly
                    //     loaded batches draw THIS frame (the step
                    //     runs before the draw selection below).
                    if let (Some(stream), Some(world), Some(sel)) = (
                        self.member_stream.as_mut(),
                        self.world_index.as_ref(),
                        self.draw_selector.as_mut(),
                    ) {
                        let set = stream.plan(cam3);
                        if !set.is_empty() {
                            // --- unload: drop the evicted members'
                            //     batches, compact provenance in sync.
                            if !set.unload.is_empty() {
                                let evict: std::collections::BTreeSet<u32> =
                                    set.unload.iter().copied().collect();
                                let keep: std::collections::BTreeSet<usize> = sel
                                    .member_of_batch()
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, m)| match m {
                                        // memberless batches never evict
                                        None => true,
                                        Some(gi) => !world
                                            .entries
                                            .get(*gi)
                                            .map(|e| evict.contains(&e.hash))
                                            .unwrap_or(false),
                                    })
                                    .map(|(i, _)| i)
                                    .collect();
                                if keep.len() != sel.member_of_batch().len() {
                                    let dropped = sel.member_of_batch().len() - keep.len();
                                    // Block 44: the exact pool subtraction —
                                    // the evicted members' contributed
                                    // meshes leave the pool with them.
                                    let mut dropped_meshes = 0usize;
                                    for &h in &set.unload {
                                        if let Some(gi) =
                                            world.entries.iter().position(|e| e.hash == h)
                                        {
                                            if let Some(n) = self.meshes_of_member.remove(&gi) {
                                                dropped_meshes += n;
                                            }
                                        }
                                    }
                                    self.member_meshes = self
                                        .member_meshes
                                        .saturating_sub(dropped_meshes);
                                    self.batches = std::mem::take(&mut self.batches)
                                        .into_iter()
                                        .enumerate()
                                        .filter(|(i, _)| keep.contains(i))
                                        .map(|(_, b)| b)
                                        .collect();
                                    sel.retain(&keep);
                                    stream.apply_unload(&set.unload);
                                    // Block 45: the paired half unloads with
                                    // the member — the evicted members'
                                    // paired batches drop with it.
                                    stream.unload_paired(&set.unload);
                                    let evict: std::collections::BTreeSet<u32> =
                                        set.unload.iter().copied().collect();
                                    let paired_before = self.paired.len();
                                    self.paired
                                        .retain(|pb| !evict.contains(&pb.member_hash));
                                    let paired_dropped = paired_before - self.paired.len();
                                    log::info!(
                                        "member stream: unloaded {} member(s), {} batch(es) + {} world mesh(es) + {} paired batch(es) dropped (pool {}, {} batch(es) left)",
                                        set.unload.len(),
                                        dropped,
                                        dropped_meshes,
                                        paired_dropped,
                                        self.member_meshes,
                                        sel.member_of_batch().len(),
                                    );
                                } else {
                                    // nothing member-tied to drop (the
                                    // evicted members had no batches);
                                    // bookkeeping still applies.
                                    stream.apply_unload(&set.unload);
                                    stream.unload_paired(&set.unload);
                                    log::info!(
                                        "member stream: unloaded {} member(s), 0 batch(es) dropped",
                                        set.unload.len(),
                                    );
                                }
                            }
                            // --- load: the newly desired members
                            //     (near first) into the pool room
                            //     that is left; batches through the
                            //     SAME builder the boot used.
                            let room = MEMBER_MESH_POOL_CAP.saturating_sub(self.member_meshes);
                            let loads = stream.load_meshes(&set.load, room);
                            if loads.errors > 0 {
                                for e in &loads.first_errors {
                                    log::warn!("member stream: {e}");
                                }
                            }
                            if !loads.loads.is_empty() {
                                // the pipeline choice mirrors the boot
                                // (the DLL world pair when present).
                                // Fail-closed: no pipeline → the meshes
                                // stay decoded-and-counted but unbuilt
                                // (they reload after the next unload);
                                // never a panic on a degenerate state.
                                let load_ctx = match self.world_pipeline.as_ref() {
                                    Some(wp) => Some((wp, self.world_plan.as_ref())),
                                    None => self
                                        .pipelines
                                        .first()
                                        .map(|p0| (p0, None as Option<&_>)),
                                };
                                if let Some((mesh_pipeline, world_ref)) = load_ctx {
                                    let mut added = 0usize;
                                    for load in &loads.loads {
                                        for (mi, mesh) in load.meshes.iter().enumerate() {
                                            if !load.mesh_world.get(mi).copied().unwrap_or(false) {
                                                continue; // local: pairing's job (boot policy)
                                            }
                                            let batch = build_mesh_batches(
                                                r,
                                                mesh_pipeline,
                                                world_ref,
                                                mesh,
                                            );
                                            if batch.is_empty() {
                                                continue;
                                            }
                                            for _ in 0..batch.len() {
                                                sel.push_provenance(Some(load.global_index));
                                            }
                                            self.batches.extend(batch);
                                            *self
                                                .meshes_of_member
                                                .entry(load.global_index)
                                                .or_default() += 1;
                                            added += 1;
                                        }
                                    }
                                    self.member_meshes += added;
                                    if added > 0 {
                                        log::info!(
                                            "member stream: loaded {} member(s), {} world mesh(es) (pool {}, budget {}, loaded {})",
                                            loads.loads.len(),
                                            added,
                                            self.member_meshes,
                                            MEMBER_STREAM_BUDGET,
                                            stream.loaded_count(),
                                        );
                                    } else if loads.pool_capped {
                                        log::info!(
                                            "member stream: {} member(s) fetched, pool FULL ({} world mesh(es)) — meshes stay desired for a reload",
                                            loads.loads.len(),
                                            self.member_meshes,
                                        );
                                    }
                                    // Block 45: the paired half loads with
                                    // the member — the newly loaded
                                    // members' paired drawables join the
                                    // pool (room permitting), placed by
                                    // their REAL binary records.
                                    let paired_room =
                                        PAIRED_MESH_CAP.saturating_sub(self.paired.len());
                                    let ploads =
                                        stream.load_paired_meshes(&set.load, cam3, paired_room);
                                    if ploads.errors > 0 {
                                        for e in &ploads.first_errors {
                                            log::warn!("member stream paired: {e}");
                                        }
                                    }
                                    let mut paired_added = 0usize;
                                    for load in &ploads.loads {
                                        for pm in &load.meshes {
                                            let batch = build_mesh_batches(
                                                r,
                                                mesh_pipeline,
                                                world_ref,
                                                &pm.mesh,
                                            );
                                            if batch.is_empty() {
                                                continue;
                                            }
                                            let pl = &pm.pair.placement;
                                            for b in batch {
                                                self.paired.push(PairedBatch {
                                                    batch: b,
                                                    pos: Vec3::new(
                                                        pl.pos[0],
                                                        pl.pos[1],
                                                        pl.pos[2],
                                                    ),
                                                    quat_xyzw: pl.quat_xyzw,
                                                    scale: pm
                                                        .pair
                                                        .scale
                                                        .unwrap_or([1.0, 1.0, 1.0])[0],
                                                    member_hash: load.hash,
                                                });
                                                paired_added += 1;
                                            }
                                        }
                                    }
                                    if paired_added > 0 || ploads.pool_capped {
                                        log::info!(
                                            "member stream paired: {} placed batch(es) over {} member(s) ({} prop-table skipped; pool {}, cap {}{}",
                                            paired_added,
                                            ploads.loads.len(),
                                            ploads.skipped_prop_table,
                                            self.paired.len(),
                                            PAIRED_MESH_CAP,
                                            if ploads.pool_capped { ", CAPPED)" } else { ")" },
                                        );
                                    }
                                } else {
                                    log::warn!(
                                        "member stream: {} member(s) fetched but no pipeline is live — {} world mesh(es) not built",
                                        loads.loads.len(),
                                        loads
                                            .loads
                                            .iter()
                                            .map(|l| l.mesh_world.iter().filter(|w| **w).count())
                                            .sum::<usize>(),
                                    );
                                }
                            } else if loads.pool_capped {
                                log::info!(
                                    "member stream: pool FULL ({} world mesh(es)) — loads deferred",
                                    self.member_meshes,
                                );
                            }
                        }
                    }

                    if self.game_frame_probe == 1 {
                        self.game_frame_probe = 2;
                        log::info!(
                            "game frame: stream/physics done (batches {}, paired {}, player batches {})",
                            self.batches.len(),
                            self.paired.len(),
                            self.player_batches.len()
                        );
                    }
                    // 3. Per-frame draw selection over the real world
                    //    index — the members nearest the PLAYER (the
                    //    streaming input is the player position, not the
                    //    camera eye — M11e semantics); memberless batches
                    //    always draw.
                    let mut picked: Vec<&DebugDrawBatch> = Vec::new();
                    if let (Some(sel), Some(world)) = (&self.draw_selector, &self.world_index) {
                        for &i in &sel.select(world, cam3, usize::MAX) {
                            picked.push(&self.batches[i]);
                        }
                    } else {
                        // No selection state (debug-triangle fallback):
                        // every batch draws, as before block 20.
                        picked.extend(self.batches.iter());
                    }

                    // 4. World-space meshes get the player camera's
                    //    view-projection rows every frame (block-17's
                    //    per-mesh gallery camera is GONE — block 21's
                    //    PROVEN world-space split replaced it).  Block
                    //    34: frontend batches take the named rows, the
                    //    DLL world pair's batches the register-based
                    //    rows (u_c0..3, CTAB-proven WVP) — `_any` tries
                    //    the name path first, then the register path.
                    let mut wvp_missing = false;
                    for b in &picked {
                        if r.write_view_projection_any(b, &cam, self.world_wvp_register) == 0 {
                            wvp_missing = true;
                        }
                    }
                    if wvp_missing && !self.warned_no_wvp {
                        log::warn!(
                            "player camera: pipeline has no p3dWorldViewProjectionMatrix rows — meshes cannot be placed"
                        );
                        self.warned_no_wvp = true;
                    }

                    // 5. The nearest placed objects draw as cubes at
                    //    their REAL positions (WVP · translate·scale).
                    let mut drawn_boxes = 0usize;
                    for (i, id) in self
                        .world_objects
                        .nearest(player_pos, self.boxes.len())
                        .iter()
                        .enumerate()
                    {
                        let Some(o) = self.world_objects.get(*id) else { continue };
                        if i >= self.boxes.len() {
                            break;
                        }
                        let model = Mat4::from_translation(o.pos)
                            .mul_mat4(&Mat4::from_scale(BOX_SIZE));
                        r.write_view_projection_model(&self.boxes[i], &cam, &model);
                        picked.push(&self.boxes[i]);
                        drawn_boxes += 1;
                    }
                    // 6. Block 22/26: the paired LOCAL drawables at
                    //    their REAL world placements (WVP ·
                    //    translate·rotate·scale) — distance-culled per
                    //    frame to the placements near the player
                    //    (nearest-first, capped; `select_paired_near`).
                    let mut drawn_paired = 0usize;
                    let paired_positions: Vec<[f32; 3]> = self
                        .paired
                        .iter()
                        .map(|pb| [pb.pos.x, pb.pos.y, pb.pos.z])
                        .collect();
                    for &i in &crate::meshes::select_paired_near(
                        &paired_positions,
                        cam3,
                        PAIRED_DRAW_RADIUS_M,
                        PAIRED_DRAW_CAP,
                    ) {
                        let pb = &self.paired[i];
                        let [qx, qy, qz, qw] = pb.quat_xyzw;
                        let quat = prototype_math::Quat { x: qx, y: qy, z: qz, w: qw };
                        let model = Mat4::from_translation(pb.pos)
                            .mul_mat4(&quat.to_mat4())
                            .mul_mat4(&Mat4::from_scale(pb.scale));
                        // Block 34: on the world pair this writes the
                        // DECOMPOSED matrices (camera → u_c0..3 WVP,
                        // placement → u_c4..7 p3dWorldMatrix) instead of
                        // composing WVP·model into one — the CTAB-proven
                        // engine convention.
                        r.write_view_projection_model_any(
                            &pb.batch,
                            &cam,
                            &model,
                            self.world_wvp_register,
                            self.world_matrix_register,
                        );
                        picked.push(&pb.batch);
                        drawn_paired += 1;
                    }
                    // 7. Block 83: the REAL skinned player character at
                    //    the player transform (bind pose for now; the
                    //    skeleton + source mesh are retained for the
                    //    animation sampler).  Same model-row path as the
                    //    paired drawables, so the world lit pass gets
                    //    the decomposed matrices.
                    let mut drawn_player = 0usize;
                    // Block 88: sample the pose track and rewrite the
                    // player batches' vertex payloads IN PLACE (the
                    // buffers are VERTEX | COPY_DST).  In-place sampling
                    // keeps the controller as the only world-motion
                    // source; rotations + ordinary joint translations
                    // still animate.  No track / no parts = bind pose.
                    if let (Some(track), Some(layout)) =
                        (&self.player_anim, &self.player_layout)
                    {
                        let frame = track.frame_at_time(self.player_anim_time, true);
                        let idle_frame = self
                            .player_anim_idle
                            .as_ref()
                            .map(|t| t.frame_at_time(self.player_anim_idle_time, true));
                        let idle_blend = if idle_frame.is_some() {
                            self.player_idle_blend.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        for part in &self.player_parts {
                            let entry = &self.player_entries[part.entry];
                            let rest = &self.player_rest[part.entry];
                            let mut scene = entry.mesh.clone();
                            // Block 93: don't skin twice at rest.  Only a
                            // transition (0 < blend < 1) pays for both
                            // poses; the steady states cost one pass.
                            let idle_only = idle_blend >= 0.999;
                            if idle_only {
                                let idle = self.player_anim_idle.as_ref().unwrap();
                                let posed =
                                    prototype_p3d::anim::pose_world_matrices_in_place(
                                        &entry.skeleton,
                                        idle,
                                        idle_frame.unwrap(),
                                    );
                                let mats = prototype_p3d::skin::skin_matrices(
                                    &entry.source.palette,
                                    rest,
                                    &posed,
                                );
                                scene.positions =
                                    prototype_p3d::skin::skin_positions(&entry.source, &mats);
                                scene.normals =
                                    prototype_p3d::skin::skin_normals(&entry.source, &mats);
                            } else {
                                let posed =
                                    prototype_p3d::anim::pose_world_matrices_in_place(
                                        &entry.skeleton,
                                        track,
                                        frame,
                                    );
                                let mats = prototype_p3d::skin::skin_matrices(
                                    &entry.source.palette,
                                    rest,
                                    &posed,
                                );
                                scene.positions =
                                    prototype_p3d::skin::skin_positions(&entry.source, &mats);
                                scene.normals =
                                    prototype_p3d::skin::skin_normals(&entry.source, &mats);
                                // Block 93: blend the idle pose on top of
                                // the run pose, per vertex.  This is a
                                // transition crossfade, not per-bone
                                // quaternion blending.
                                if idle_blend > 0.0 {
                                    let idle = self.player_anim_idle.as_ref().unwrap();
                                    let idle_posed =
                                        prototype_p3d::anim::pose_world_matrices_in_place(
                                            &entry.skeleton,
                                            idle,
                                            idle_frame.unwrap(),
                                        );
                                    let idle_mats = prototype_p3d::skin::skin_matrices(
                                        &entry.source.palette,
                                        rest,
                                        &idle_posed,
                                    );
                                    let idle_pos = prototype_p3d::skin::skin_positions(
                                        &entry.source,
                                        &idle_mats,
                                    );
                                    let idle_nrm = prototype_p3d::skin::skin_normals(
                                        &entry.source,
                                        &idle_mats,
                                    );
                                    for (a, b) in scene.positions.iter_mut().zip(&idle_pos) {
                                        for k in 0..3 {
                                            a[k] = a[k] * (1.0 - idle_blend) + b[k] * idle_blend;
                                        }
                                    }
                                    for (a, b) in scene.normals.iter_mut().zip(&idle_nrm) {
                                        for k in 0..3 {
                                            a[k] = a[k] * (1.0 - idle_blend) + b[k] * idle_blend;
                                        }
                                    }
                                }
                            }
                            let bytes = mesh_vertex_bytes(layout, &scene);
                            if !r.update_mesh_vertex_buffer(
                                &self.player_batches[part.batch],
                                &bytes,
                            ) && !self.warned_player_reskin
                            {
                                self.warned_player_reskin = true;
                                log::warn!(
                                    "player animation: vertex size drift for '{}' ({} bytes) — re-skin skipped for this batch",
                                    scene.name,
                                    bytes.len()
                                );
                            }
                        }
                    }
                    if !self.player_batches.is_empty() {
                        let model = Mat4::from_translation(player_pos)
                            .mul_mat4(&self.player.transform.rotation.to_mat4())
                            .mul_mat4(&Mat4::from_scale(self.player.transform.scale));
                        for b in &self.player_batches {
                            r.write_view_projection_model_any(
                                b,
                                &cam,
                                &model,
                                self.world_wvp_register,
                                self.world_matrix_register,
                            );
                            picked.push(b);
                            drawn_player += 1;
                        }
                    }
                    if !self.logged_first_frame {
                        log::info!(
                            "player frame: eye ({:.1},{:.1},{:.1}) target ({:.1},{:.1},{:.1}), {} batch(es) selected, {} cube(s) placed, {} paired drawable(s), {} player mesh batch(es)",
                            cam.eye.x,
                            cam.eye.y,
                            cam.eye.z,
                            cam.target.x,
                            cam.target.y,
                            cam.target.z,
                            picked.len() - drawn_boxes - drawn_paired - drawn_player,
                            drawn_boxes,
                            drawn_paired,
                            drawn_player
                        );
                        self.logged_first_frame = true;
                    }
                    if self.game_frame_probe == 2 {
                        self.game_frame_probe = 3;
                        log::info!(
                            "game frame: draws ready (picked {}, cubes {}, paired {}, player {})",
                            picked.len(),
                            drawn_boxes,
                            drawn_paired,
                            drawn_player
                        );
                    }
                    // Block 100: the PNG is GAME-frame evidence — the
                    // boot's first frame is the shipped menu now, which
                    // is a different proof (kept in `hud_bytes`/testing).
                    // P1-34b: the synchronous offscreen readback
                    // (`queue.submit` + `device.poll(PollType::Wait)` on the
                    // main thread) is a DEVELOPMENT evidence path, not
                    // retail behaviour.  It is opt-in now: the p135 device
                    // attempt that hung right after `New -> game` (world
                    // boot already applied) is consistent with a blocking
                    // GPU poll stalling the UI thread before any present.
                    if self.screen == crate::frontend::Screen::Game
                        && !self.captured_world_frame
                    {
                        if std::env::var_os("PROTOTYPE_CAPTURE_WORLD_FRAME").is_some() {
                            // On-device visual evidence: the swapchain cannot
                            // be read back, so re-render the SAME batch list
                            // into an offscreen texture once and save a PNG.
                            let (dw, dh) = (960u32, 432u32);
                            match r.read_frame_rgba(CLEAR, &picked, dw, dh) {
                                Ok(rgba) => match prototype_video::png::png_encode_rgba(dw, dh, &rgba) {
                                    Ok(png) => {
                                        let path = "/storage/emulated/0/Antigem/catalogs/device/gpu-world-frame.png";
                                        match std::fs::write(path, png) {
                                            Ok(()) => log::info!(
                                                "gpu world frame: wrote {dw}x{dh} offscreen RGBA to {path}"
                                            ),
                                            Err(e) => log::warn!("gpu world frame: write failed: {e}"),
                                        }
                                    }
                                    Err(e) => log::warn!("gpu world frame: png encode failed: {e}"),
                                },
                                Err(e) => log::warn!("gpu world frame: offscreen render failed: {e}"),
                            }
                        } else {
                            log::info!(
                                "gpu world frame: offscreen readback skipped (opt-in via PROTOTYPE_CAPTURE_WORLD_FRAME=1)"
                            );
                        }
                        self.captured_world_frame = true;
                    }

                    // Block 96: the REAL GFx front-end.  The menu screen is
                    // the shipped `protomainmenu.gfx`; the game screen is
                    // the shipped `protohud.gfx` plus the authored touch
                    // overlay (a customization layer: the retail build has
                    // no touch UI, so the move stick / look hint stays).
                    let (tw, th) = self.touch_extent;
                    // Block 103: the ambient belongs to the front-end; pause
                    // its decoder while the game screen owns the frame.
                    if let Some(a) = self.ambient.as_ref() {
                        if self.screen == crate::frontend::Screen::Boot {
                            let mode = self
                                .frontend
                                .as_ref()
                                .map(|fe| fe.boot_ambient_mode())
                                .unwrap_or(crate::ambient::AmbientMode::Idle);
                            a.set_mode(mode);
                        } else if self.screen == crate::frontend::Screen::Loading {
                            // P1-34: the loading movie owns the whole
                            // frame (opaque vignette backdrop); the
                            // ambient Bink must not show through it.
                            a.set_mode(crate::ambient::AmbientMode::Idle);
                        } else {
                            a.set_active(self.screen.is_front_end());
                        }
                    }
                    let mut verts: Vec<prototype_render::hud::HudVertex> = Vec::new();
                    // P1-11: the credit roll advances on the page clock and
                    // leaves back to Extras when its last line clears the
                    // window (`OUTRO` after `SCROLLING`).
                    let mut credits_finished = false;
                    // Packed bytes of the shipped HUD, uploaded as-is (the
                    // authored touch overlay is packed per frame and drawn
                    // after it).
                    let mut hud_packed: Option<&[u8]> = None;
                    if self.screen == crate::frontend::Screen::Loading {
                        // P1-34: the shipped loading movie
                        // (`protoloading.gfx`), on its own 30 fps clock.
                        let key = if let (Some(fe), Some(clock)) =
                            (self.frontend.as_mut(), self.loading_clock)
                        {
                            fe.loading_advance(clock.elapsed().as_secs_f32())
                        } else {
                            0
                        };
                        if self.loading_cache.as_ref().map(|(k, _)| *k) != Some(key) {
                            if let Some(fe) = self.frontend.as_ref() {
                                if let Some(f) = fe.loading_frame(tw, th) {
                                    self.loading_cache = Some((key, f));
                                }
                            }
                        }
                        if let Some((_, f)) = self.loading_cache.as_ref() {
                            verts.extend_from_slice(&f.verts);
                        }
                    } else if self.screen == crate::frontend::Screen::Boot {
                        // P1-33: the shipped boot/startup GFx screen
                        // (`protolegalscreen.gfx` / `protostart.gfx`) or
                        // the stage movie drawn by the early movie block.
                        let f = if let Some(fe) = self.frontend.as_mut() {
                            fe.boot_frame(tw, th)
                        } else {
                            None
                        };
                        if let Some(f) = f {
                            verts.extend_from_slice(&f.verts);
                        }
                    } else if self.screen == crate::frontend::Screen::Menu {
                        if self.menu_clock.is_none() {
                            self.menu_clock = Some(Instant::now());
                        }
                        let f = if let (Some(fe), Some(clock)) =
                            (self.frontend.as_ref(), self.menu_clock)
                        {
                            let idx = fe.menu_index(clock.elapsed().as_secs_f32());
                            if self.menu_cache.as_ref().map(|(i, _)| *i) != Some(idx) {
                                let converted = fe.menu.frame(idx, tw, th);
                                self.menu_cache = Some((idx, converted));
                            }
                            self.menu_cache.as_ref().map(|(_, f)| f.verts.as_slice())
                        } else {
                            None
                        };
                        if let Some(v) = f {
                            verts.extend_from_slice(v);
                        }
                    } else if self.screen == crate::frontend::Screen::Dev {
                        // The shipped dev menu is one static frame; its rows
                        // and arrows are synthetic placements owned by
                        // `FrontEnd::dev_refresh`, keyed by `dev_state`.
                        let f = if let Some(fe) = self.frontend.as_ref() {
                            let key = fe.dev_state;
                            if self.dev_cache.as_ref().map(|(k, _)| *k) != Some(key) {
                                let converted = fe.dev_frame(tw, th);
                                self.dev_cache = Some((key, converted));
                            }
                            self.dev_cache.as_ref().map(|(_, f)| f.verts.as_slice())
                        } else {
                            None
                        };
                        if let Some(v) = f {
                            verts.extend_from_slice(v);
                        }
                    } else if let crate::frontend::Screen::Page(page_id) = self.screen {
                        // P1-09: the shipped page, decoded on demand.  The
                        // row container plays its 32-frame `INTRO` once,
                        // then holds its last frame; the imported
                        // `StdOverlay` is held at `STATIC_INTRO_END` so the
                        // frame border is part of the settled page.
                        let f = if let Some(fe) = self.frontend.as_mut() {
                            let elapsed = self
                                .page_clock
                                .map(|c| c.elapsed().as_secs_f32())
                                .unwrap_or(1.0);
                            // Both the row-container `INTRO` (frame 0..31) and
                            // the imported `StdOverlay` timeline (`STATIC_INTRO`
                            // 61 -> `STATIC_INTRO_END` 87) advance at the page
                            // movie's own frame rate.
                            let fps = fe.page_frame_rate().max(1.0);
                            let frames = (elapsed * fps).floor();
                            let last = fe.page_reveal_frames();
                            let reveal = (frames as u16).min(last);
                            let overlay = ((crate::frontend::PAGE_OVERLAY_START as f32
                                + frames)
                                .min(crate::frontend::PAGE_OVERLAY_SETTLED as f32))
                                as usize;
                            let key = (
                                page_id,
                                reveal,
                                overlay as u16,
                                fe.page_selection(),
                                fe.page_revision(),
                                tw as u32,
                                th as u32,
                            );
                            // The roll moves every frame, so the Credits
                            // page is never served from the page cache.
                            let animated = page_id == crate::frontend::PageId::Credits;
                            if animated {
                                credits_finished = fe.page_credits_advance(elapsed);
                            }
                            if animated || self.page_cache.as_ref().map(|(k, _)| *k) != Some(key) {
                                let converted = fe.page_frame(reveal, overlay, tw, th);
                                self.page_cache = converted.map(|c| (key, c));
                            }
                            self.page_cache.as_ref().map(|(_, f)| f.verts.as_slice())
                        } else {
                            None
                        };
                        if let Some(v) = f {
                            verts.extend_from_slice(v);
                        }
                        if credits_finished {
                            // The renderer is borrowed here; the pop happens
                            // in the post-borrow tail.
                            self.pending_credits_exit = true;
                        }
                    } else {
                        // The HUD is one frame; pack it once per surface
                        // size (≈108k glyph/geometry triangles) and upload
                        // the bytes straight from the cache.
                        let key = (tw as u32, th as u32);
                        if self.hud_bytes.as_ref().map(|(k, _)| *k) != Some(key) {
                            if let Some(fe) = self.frontend.as_ref() {
                                let f = fe.hud_frame(tw, th);
                                let packed = prototype_render::hud::hud_bytes(&f.verts);
                                log::info!(
                                    "front-end: hud packed {} vertices for {tw}x{th}",
                                    f.verts.len()
                                );
                                self.hud_bytes = Some((key, packed));
                            }
                        }
                        hud_packed = self.hud_bytes.as_ref().map(|(_, b)| b.as_slice());
                        // Block 104: the on-screen gamepad replaces the
                        // invisible touch zones.  State is read from the
                        // sticks that survived this frame's touch events.
                        self.pad.move_axis = self.touch_stick.map(|s| s.axis).unwrap_or((0.0, 0.0));
                        self.pad.move_active = self.touch_stick.is_some();
                        self.pad.look_axis = self.look_stick.map(|s| s.axis).unwrap_or((0.0, 0.0));
                        self.pad.look_active = self.look_stick.is_some();
                        if !self.ui.open {
                            verts.extend(prototype_render::hud::build_gamepad(tw, th, &self.pad));
                        }
                    }
                    // Block 105: the authored shell — the port-tool panel
                    // (`prototype_render::ui`) that the DEV MENU row opens.
                    // It draws into the same vertex buffer as the touch
                    // overlay and the gamepad, so it needs no pipeline of
                    // its own; the layout it returns is the layout that is
                    // hit-tested while it is open.
                    if self.ui.open {
                        let p = self.player.position();
                        let model = prototype_render::ui::UiModel {
                            open: true,
                            page: self.ui.page,
                            fps: self.ui_fps,
                            pos: [p.x, p.y, p.z],
                            show_debug: self.ui.show_debug,
                            hud_alpha: self.ui.hud_alpha,
                            version: format!("{} (block 105)", env!("CARGO_PKG_VERSION")),
                            look_sensitivity: self.ui.look_sensitivity,
                            dev_hud_all: self.ui.hud_all,
                        };
                        let (shell, layout) =
                            prototype_render::ui::build_ui(tw, th, None, false, &model);
                        verts.extend(shell);
                        self.ui_layout = layout;
                    }
                    if let Some(hud) = self.hud.as_mut() {
                        match hud_packed {
                            Some(packed) => {
                                let touch = prototype_render::hud::hud_bytes(&verts);
                                r.update_hud_raw(hud, &[packed, touch.as_slice()]);
                            }
                            None => r.update_hud(hud, &verts),
                        }
                    }
                    if self.game_frame_probe == 3 {
                        self.game_frame_probe = 4;
                        log::info!(
                            "game frame: presenting (hud {})",
                            if hud_packed.is_some() { "packed" } else { "live" }
                        );
                    }
                    let frame = if self.screen == crate::frontend::Screen::Loading {
                        // P1-34: opaque black outside the 16:9 stage; the
                        // loading movie's vignette paints the stage itself.
                        r.render_frame_selected_hud([0.0, 0.0, 0.0, 1.0], &picked, self.hud.as_ref())
                    } else if self.screen.is_front_end() {
                        // Block 103: the ambient movie behind the GFx
                        // stage.  Upload only when the worker published a
                        // new frame; a slow upload never blocks decode.
                        if let Some(gpu) = self.ambient_gpu.as_mut() {
                            let gen = self
                                .ambient
                                .as_ref()
                                .map(|a| a.generation())
                                .unwrap_or(0);
                            if gen != self.ambient_generation {
                                if let Some(amb) = self.ambient.as_ref().and_then(|a| a.latest())
                                {
                                    match r.upload_video_frame(&gpu.texture, &amb.rgba) {
                                        Ok(()) => self.ambient_generation = amb.generation,
                                        Err(e) => log::warn!("ambient upload: {e}"),
                                    }
                                }
                            }
                            r.render_video_with_hud(
                                &gpu.quad,
                                &gpu.tex_group,
                                &gpu.rect_group,
                                self.hud.as_ref(),
                            )
                        } else {
                            r.render_frame_selected_hud(CLEAR, &picked, self.hud.as_ref())
                        }
                    } else {
                        r.render_frame_selected_hud(CLEAR, &picked, self.hud.as_ref())
                    };
                    if let Err(e) = frame {
                        // Timeout is routine under load; Lost/Outdated mean
                        // the surface died — rebuild on the next resume.
                        log::warn!("frame error: {e:?}");
                        if matches!(
                            e,
                            wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated
                        ) {
                            self.teardown();
                        }
                    }
                }
                None => {} // not booted; nothing to draw
                }

                // Block 58: the deferred gameplay audio event fires
                // AFTER the renderer borrow ends, still in the same
                // frame (the world draw below already happened or the
                // movie kept the frame — either way the click lands
                // within one vsync of the transition).
                if let Some(event) = self.pending_gameplay_event.take() {
                    self.play_gameplay_event(event);
                }
                // Block 67: the deferred NIS-mix cut (movie end) —
                // fires after the renderer borrow ends, same frame.
                if self.pending_nis_mix_stop {
                    self.pending_nis_mix_stop = false;
                    self.stop_nis_mix();
                }
                // P1-11: the roll's `OUTRO` — back to the Extras page.
                if self.pending_credits_exit {
                    self.pending_credits_exit = false;
                    log::info!("front-end: credits roll finished -> back to extras");
                    self.enter_page(crate::frontend::PageId::Extras);
                }
                // Block 71: the deferred NIS cutscene stop (the
                // picture ended under the renderer borrow) — state +
                // mix + picture through the ONE cleanup path.
                if self.pending_nis_stop {
                    self.pending_nis_stop = false;
                    self.stop_nis();
                }
                // Block 68: the deferred FRONTEND music start (movie
                // end / skip) — the attract bed is a TAGGED looping
                // unit; a serve failure logs and degrades to silence.
                if self.pending_frontend_music_start {
                    self.pending_frontend_music_start = false;
                    let bed_gain = self.music_gain();
                    if let Err(e) = self.enter_frontend(bed_gain) {
                        log::debug!("frontend music: {e}");
                    }
                }
                // P1-33: deferred boot UI sounds (movie natural end) and
                // the `GotoNextScreen` swap to the shipped main menu.
                if let Some(sound) = self.pending_boot_sound.take() {
                    self.play_menu_sound(MenuSoundFamily::Main, sound);
                }
                if self.pending_boot_done {
                    self.finish_boot();
                }
                // Block 100: the world half of the boot starts AFTER the
                // menu frame above has been presented (the reason the
                // window is no longer black while the scan works).
                // Block 102: it runs on a WORKER — starting it is cheap,
                // and the poll at the end of every frame picks the result
                // up, so the menu never freezes.
                if std::mem::take(&mut self.boot_world_pending) {
                    self.start_world_boot();
                }
                self.poll_world_boot();
                // P1-34: the loading screen fades into the world once the
                // worker has landed.
                self.poll_loading_exit(Instant::now());
            },
            WindowEvent::Touch(t) => {
                // Block 54: a touch while the boot movie plays skips it
                // (finger-down is the natural mobile skip gesture).
                if t.phase == WinitTouchPhase::Started
                    && self.touch_grace.map(|g| Instant::now() < g).unwrap_or(false)
                {
                    log::info!(
                        "touch: ignoring post-resume handover tap at ({:.0},{:.0})",
                        t.location.x,
                        t.location.y
                    );
                    return;
                }
                if t.phase == WinitTouchPhase::Started {
                    self.skip_boot_movie();
                }
                // Block 89: true touchscreen controls — left side is an
                // analog move stick, right side drags the camera look.
                // This replaces single-pointer-as-mouse for gameplay:
                // a phone has no keyboard, and the mapper could only
                // produce mouse events that nothing in the world path
                // consumes.
                let (x, y) = (t.location.x as f32, t.location.y as f32);
                // Block 96: the REAL menu gets the first look at every
                // touch-down.  The button rectangles come from the frame
                // that was actually drawn (`menu_cache`), so a tap can
                // never hit a rectangle that is not on screen.
                if t.phase == WinitTouchPhase::Started && self.logged_first_frame {
                    let (tw, th) = self.touch_extent;
                    // Block 105: the authored shell is drawn over whatever
                    // screen is behind it and owns every tap while open.
                    if self.ui.open {
                        let hit = prototype_render::ui::hit_test(&self.ui_layout, true, x, y);
                        if let Some(action) = hit.action {
                            self.handle_ui(action);
                        }
                        self.touch_stick = None;
                        self.look_stick = None;
                        return;
                    }
                    match self.screen {
                        crate::frontend::Screen::Boot => {
                            // P1-33: the confirm was handled by
                            // `skip_boot_movie` above; no sticks.
                            self.touch_stick = None;
                            self.look_stick = None;
                            return;
                        }
                        crate::frontend::Screen::Loading => {
                            // P1-34: `OnInput('A')` -> `fe_loadingFadeToBlack`,
                            // `mExitingScreen = true`.  If the world already
                            // landed, finish the swap now.
                            if let Some(fe) = self.frontend.as_mut() {
                                fe.loading_request_exit();
                            }
                            if self.world_boot.is_none() {
                                log::info!(
                                    "front-end: loading tap ({x:.0},{y:.0}) skip -> Game"
                                );
                                self.enter_game();
                            }
                            self.touch_stick = None;
                            self.look_stick = None;
                            return;
                        }
                        crate::frontend::Screen::Dev => {
                            // The shipped dev screen: one hit-test pass over
                            // the rectangles of the frame that was drawn.
                            use crate::frontend::DevList;
                            let hit = self.dev_cache.as_ref().and_then(|(_, f)| {
                                crate::frontend::dev_hit(f, x, y).map(|s| s.to_string())
                            });
                            log::info!("front-end: dev tap ({x:.0},{y:.0}) -> {hit:?}");
                            let mut start: Option<(usize, String)> = None;
                            match hit.as_deref() {
                                Some("mcBtnMission") => {
                                    if let Some(fe) = self.frontend.as_mut() {
                                        fe.dev_toggle_list(DevList::Mission);
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Select,
                                    );
                                    log::info!("front-end: dev SELECT MISSION");
                                }
                                Some("mcBtnLocation") => {
                                    if let Some(fe) = self.frontend.as_mut() {
                                        fe.dev_toggle_list(DevList::Location);
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Select,
                                    );
                                    log::info!("front-end: dev SELECT LOCATION");
                                }
                                Some("devUpArrow") => {
                                    if let Some(fe) = self.frontend.as_mut() {
                                        fe.dev_move(-1);
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Nav,
                                    );
                                }
                                Some("devDownArrow") => {
                                    if let Some(fe) = self.frontend.as_mut() {
                                        fe.dev_move(1);
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Nav,
                                    );
                                }
                                Some(name) if name.starts_with("devRow") => {
                                    let window = name["devRow".len()..].parse::<usize>().ok();
                                    if let (Some(row), Some(fe)) =
                                        (window, self.frontend.as_mut())
                                    {
                                        start = fe.dev_tap_row(row);
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Select,
                                    );
                                }
                                _ => {
                                    // Tap outside: close the list first, then
                                    // leave the dev screen (retail's B / the
                                    // `ExitScreen` path).
                                    let closed = self
                                        .frontend
                                        .as_mut()
                                        .map(|fe| fe.dev_close_list())
                                        .unwrap_or(false);
                                    if !closed {
                                        log::info!(
                                            "front-end: dev menu -> back to main menu"
                                        );
                                        self.play_menu_sound(
                                            MenuSoundFamily::HighTech,
                                            MenuSound::Back,
                                        );
                                        self.open_menu();
                                        self.touch_stick = None;
                                        self.look_stick = None;
                                        return;
                                    }
                                }
                            }
                            self.dev_cache = None;
                            if let Some((idx, name)) = start {
                                if self.world_boot.is_some() {
                                    log::info!(
                                        "front-end: dev mission {idx} '{name}' — world still loading; stay"
                                    );
                                } else {
                                    log::info!(
                                        "front-end: dev fe_PrepareGameDevSelect(0.0, {idx}) + fe_StartGame -> '{name}'"
                                    );
                                    self.enter_game();
                                    match self.enter_mission(&name, 1.0) {
                                        Ok(frames) => log::info!(
                                            "front-end: dev mission music '{name}': {frames} frames"
                                        ),
                                        Err(e) => log::debug!(
                                            "front-end: dev mission '{name}' has no music cue: {e}"
                                        ),
                                    }
                                }
                            }
                            self.touch_stick = None;
                            self.look_stick = None;
                            return;
                        }
                        crate::frontend::Screen::Menu => {
                            let hit = self
                                .menu_cache
                                .as_ref()
                                .and_then(|(_, f)| {
                                    prototype_render::gfx_ui::hit_button(f, x, y).cloned()
                                });
                            if let Some(btn) = hit {
                                log::info!(
                                    "front-end: menu button '{}' at ({x:.0},{y:.0})",
                                    btn.name
                                );
                                // Two-stage, like the retail pad: the first
                                // tap moves the cursor (`[NEW]`), the second
                                // one activates it.  A single tap can no
                                // longer drop straight into the world.
                                let row = self.frontend.as_ref().and_then(|fe| {
                                    fe.menu_rows.iter().position(|(name, _)| *name == btn.name)
                                });
                                let already = match (row, self.frontend.as_ref()) {
                                    (Some(i), Some(fe)) => fe.menu_selection == i,
                                    _ => false,
                                };
                                if let Some(i) = row {
                                    if !already {
                                        if let Some(fe) = self.frontend.as_mut() {
                                            fe.set_menu_selection(i);
                                        }
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Nav,
                                        );
                                        self.menu_cache = None;
                                        log::info!("front-end: cursor -> '{}'", btn.name);
                                    } else if btn.name == "New" {
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Select,
                                        );
                                        // P1-34: `GotoNewGame` pushes
                                        // `PROTO_SELECTDIFFICULTY` at once;
                                        // the world boot worker keeps
                                        // running and `confirm_difficulty`
                                        // routes through `protoloading.gfx`
                                        // until it lands.
                                        self.enter_page(
                                            crate::frontend::PageId::Difficulty,
                                        );
                                    } else if btn.name == "Dev" {
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Select,
                                        );
                                        // Block 106: the retail `DEV MENU`
                                        // row opens the SHIPPED dev screen
                                        // (`protodevmenu.gfx`), not a
                                        // port-authored panel.
                                        self.enter_dev();
                                    } else if btn.name == "Continue" {
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Select,
                                        );
                                        // P1-12: retail CONTINUE pushes
                                        // `protosaveload.gfx` while
                                        // `sgm_LoadGame` runs.
                                        self.enter_page(crate::frontend::PageId::SaveLoad);
                                    } else if btn.name == "Extra" {
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Select,
                                        );
                                        // P1-11: retail `GotoExtras` pushes
                                        // `PROTO_EXTRAS` (`protoextras.gfx`).
                                        self.enter_page(crate::frontend::PageId::Extras);
                                    } else if btn.name == "Options" {
                                        self.play_menu_sound(
                                            MenuSoundFamily::Main,
                                            MenuSound::Select,
                                        );
                                        // P1-09: the shipped Options page,
                                        // decoded from `art.rcf` on demand
                                        // with its `ImportAssets2` siblings.
                                        self.enter_page(crate::frontend::PageId::Options);
                                    } else {
                                        log::info!(
                                            "front-end: '{}' — shipped page not wired yet (gap)",
                                            btn.name
                                        );
                                    }
                                }
                            } else {
                                log::debug!("front-end: tap outside a menu row ({x:.0},{y:.0})");
                            }
                            self.touch_stick = None;
                            self.look_stick = None;
                            return;
                        }
                        crate::frontend::Screen::Page(page) => {
                            // P1-20: the Options overview and its three
                            // shipped sub-pages (video/audio/controller).
                            // Rows are the shipped `mcOptionBtn0..2`, the
                            // bottom `mcHint1` bar is `$HINT_BACK`.
                            let subpage = page.is_option_subpage();
                            let (back, defaults, apply, confirm, hit, row_hit) =
                                match self.page_cache.as_ref() {
                                    Some((_, f)) => {
                                        let inside = |r: &[f32; 4]| {
                                            x >= r[0] - 12.0
                                                && x <= r[2] + 12.0
                                                && y >= r[1] - 12.0
                                                && y <= r[3] + 12.0
                                        };
                                        let back =
                                            f.rects.get("mcHint1").is_some_and(|r| inside(r));
                                        // P1-10: Difficulty's second hint is
                                        // CONFIRM (`$BJU_SYMBOL` + `$HINT_CONFIRM`),
                                        // not RESTORE DEFAULTS.
                                        let confirm = page == crate::frontend::PageId::Difficulty
                                            && f.rects.get("mcHint2").is_some_and(|r| inside(r));
                                        let defaults = subpage
                                            && f.rects.get("mcHint2").is_some_and(|r| inside(r));
                                        let apply = subpage
                                            && f.rects.get("mcHint3").is_some_and(|r| inside(r));
                                        // P1-25: the first value row under the
                                        // finger, with the tap's position across
                                        // the slider's meter strip (the shipped
                                        // `protoslider HandleOnPress` equivalent).
                                        let mut row_hit: Option<(usize, Option<f32>)> = None;
                                        if subpage {
                                            let meter = f
                                                .rects
                                                .get("mcMeterContainer")
                                                .copied()
                                                .filter(|m| m[2] > m[0]);
                                            for (i, row) in
                                                crate::frontend::PageId::rows(page)
                                                    .iter()
                                                    .enumerate()
                                            {
                                                let Some(r) = f.rects.get(row.placement) else {
                                                    continue;
                                                };
                                                if inside(r) {
                                                    let frac = meter.map(|m| {
                                                        ((x - m[0]) / (m[2] - m[0]))
                                                            .clamp(0.0, 1.0)
                                                    });
                                                    row_hit = Some((i, frac));
                                                    break;
                                                }
                                            }
                                        }
                                        (
                                            back,
                                            defaults,
                                            apply,
                                            confirm,
                                            prototype_render::gfx_ui::hit_button(f, x, y).cloned(),
                                            row_hit,
                                        )
                                    }
                                    None => (false, false, false, false, None, None),
                                };
                            if back {
                                if page == crate::frontend::PageId::Options {
                                    log::info!("front-end: options BACK hint -> main menu");
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.open_menu();
                                } else if page == crate::frontend::PageId::Difficulty {
                                    // Retail `OnInput` B: PopScreen back to
                                    // the main menu, nothing persisted.
                                    log::info!("front-end: difficulty BACK hint -> main menu");
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.open_menu();
                                } else if page == crate::frontend::PageId::Extras {
                                    // `ExitScreen`: `PopScreen` +
                                    // `SM_MENU_BACK` (`OnExit` stores the
                                    // selection, which page_select already
                                    // persisted).
                                    log::info!("front-end: extras BACK hint -> main menu");
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.open_menu();
                                } else if page == crate::frontend::PageId::Credits {
                                    // `OnInput` B: leave the roll and pop back
                                    // to the Extras page.
                                    log::info!("front-end: credits BACK hint -> extras");
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.enter_page(crate::frontend::PageId::Extras);
                                } else if page == crate::frontend::PageId::SaveLoad {
                                    log::info!("front-end: saveload BACK -> main menu");
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.open_menu();
                                } else {
                                    log::info!(
                                        "front-end: '{}' BACK hint -> options (working values discarded)",
                                        page.name()
                                    );
                                    // P1-25: BACK leaves without committing:
                                    // the working copy and any live audio
                                    // audition go back to the APPLY values.
                                    if let Some(fe) = self.frontend.as_mut() {
                                        fe.page_revert();
                                    }
                                    self.play_menu_sound(
                                        MenuSoundFamily::HighTech,
                                        MenuSound::Back,
                                    );
                                    self.enter_page(crate::frontend::PageId::Options);
                                }
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            if page == crate::frontend::PageId::Extras {
                                // P1-11: the two shipped rows
                                // (`mcBtnCredits` / `mcBtnPromo`).  Two-stage
                                // like the main menu: the first tap focuses,
                                // the second runs `GotoCredits` /
                                // `GotoPromocode`.
                                if let Some(btn) = hit {
                                    let row = match btn.placement.as_str() {
                                        "mcBtnCredits" => Some(0usize),
                                        "mcBtnPromo" => Some(1),
                                        _ => None,
                                    };
                                    if let Some(row) = row {
                                        let current = self
                                            .frontend
                                            .as_ref()
                                            .map(|fe| fe.page_selection())
                                            .unwrap_or(0);
                                        if row != current {
                                            if let Some(fe) = self.frontend.as_mut() {
                                                fe.page_select(row);
                                            }
                                            self.page_cache = None;
                                            self.play_menu_sound(
                                                MenuSoundFamily::Main,
                                                MenuSound::Nav,
                                            );
                                            log::info!(
                                                "front-end: extras cursor -> '{}'",
                                                btn.placement
                                            );
                                        } else {
                                            match row {
                                                0 => {
                                                    self.play_menu_sound(
                                                        MenuSoundFamily::Main,
                                                        MenuSound::Select,
                                                    );
                                                    log::info!(
                                                        "front-end: extras CREDITS -> shipped protocredits.gfx"
                                                    );
                                                    self.enter_page(
                                                        crate::frontend::PageId::Credits,
                                                    );
                                                    return;
                                                }
                                                _ => {
                                                    let confirmed = self
                                                        .frontend
                                                        .as_mut()
                                                        .and_then(|fe| fe.page_confirm_extras());
                                                    self.play_menu_sound(
                                                        MenuSoundFamily::Main,
                                                        MenuSound::Select,
                                                    );
                                                    match confirmed {
                                                        Some((sel, written)) => log::info!(
                                                            "front-end: extras CHEAT CODE confirmed (selection {sel}, sidecar {}) — the promo-code entry page (protopromocode.gfx) is not wired yet (P1-27 gap)",
                                                            if written { "written" } else { "write FAILED" }
                                                        ),
                                                        None => log::info!(
                                                            "front-end: extras CHEAT CODE confirmed (no page open)"
                                                        ),
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    log::debug!(
                                        "front-end: tap outside the extras rows ({x:.0},{y:.0})"
                                    );
                                }
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            if page == crate::frontend::PageId::SaveLoad {
                                // P1-12b: the shipped `storage.gfx` picker
                                // composited over `protosaveload.gfx`: row
                                // tap selects (second tap = OK), OK loads the
                                // selected valid slot (`sgm_LoadGame` ->
                                // `protoloading.gfx`), CANCEL returns to the
                                // main menu.
                                let (rect_ok, rect_cancel, row_hit, top, selected) =
                                    match self.page_cache.as_ref() {
                                        Some((_, f)) => {
                                            let inside = |r: &[f32; 4]| {
                                                x >= r[0] - 12.0
                                                    && x <= r[2] + 12.0
                                                    && y >= r[1] - 12.0
                                                    && y <= r[3] + 12.0
                                            };
                                            let ok = f
                                                .rects
                                                .get("saveloadOK")
                                                .is_some_and(&inside);
                                            let cancel = f
                                                .rects
                                                .get("saveloadCancel")
                                                .is_some_and(&inside);
                                            let mut row_hit = None;
                                            for i in 0..crate::frontend::SAVELOAD_VISIBLE_SLOTS
                                            {
                                                if f.rects
                                                    .get(&format!("slotRow{i}"))
                                                    .is_some_and(&inside)
                                                {
                                                    row_hit = Some(i);
                                                    break;
                                                }
                                            }
                                            let top = self
                                                .frontend
                                                .as_ref()
                                                .and_then(|fe| fe.page_picker())
                                                .map(|p| p.top)
                                                .unwrap_or(0);
                                            let selected = self
                                                .frontend
                                                .as_ref()
                                                .map(|fe| fe.page_selection())
                                                .unwrap_or(0);
                                            (ok, cancel, row_hit, top, selected)
                                        }
                                        None => (false, false, None, 0, 0),
                                    };
                                if rect_cancel {
                                    log::info!(
                                        "front-end: saveload CANCEL -> main menu"
                                    );
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Back,
                                    );
                                    self.open_menu();
                                    self.touch_stick = None;
                                    self.look_stick = None;
                                    return;
                                }
                                if let Some(window) = row_hit {
                                    let idx = top + window;
                                    let exists = self
                                        .frontend
                                        .as_ref()
                                        .and_then(|fe| fe.page_picker())
                                        .is_some_and(|p| idx < p.rows.len());
                                    if exists {
                                        if idx != selected {
                                            if let Some(fe) =
                                                self.frontend.as_mut()
                                            {
                                                fe.page_select(idx);
                                            }
                                            self.page_cache = None;
                                            self.play_menu_sound(
                                                MenuSoundFamily::Main,
                                                MenuSound::Nav,
                                            );
                                            log::info!(
                                                "front-end: saveload cursor -> row {idx}"
                                            );
                                        } else {
                                            // Double-tap on the selected row
                                            // is the pad's OK.
                                            self.activate_saveload_selection();
                                        }
                                    }
                                    self.touch_stick = None;
                                    self.look_stick = None;
                                    return;
                                }
                                if rect_ok {
                                    self.activate_saveload_selection();
                                    self.touch_stick = None;
                                    self.look_stick = None;
                                    return;
                                }
                                log::debug!(
                                    "front-end: tap outside the saveload picker ({x:.0},{y:.0})"
                                );
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            if page == crate::frontend::PageId::Credits {
                                // The sidebar rows are `SetEnabled(false)` on
                                // this screen; only BACK does anything.
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            if page == crate::frontend::PageId::Difficulty {
                                if confirm {
                                    self.confirm_difficulty();
                                    self.touch_stick = None;
                                    self.look_stick = None;
                                    return;
                                }
                                if let Some(btn) = hit {
                                    let row = btn
                                        .placement
                                        .strip_prefix("mcButton")
                                        .and_then(|s| s.parse::<usize>().ok());
                                    if let Some(row) = row {
                                        if let Some(&(_, _, enabled, _, name)) =
                                            crate::frontend::DIFFICULTY_BUTTONS.get(row)
                                        {
                                            if !enabled {
                                                log::info!(
                                                    "front-end: difficulty row '{name}' is disabled on this profile"
                                                );
                                            } else {
                                                let current = self
                                                    .frontend
                                                    .as_ref()
                                                    .map(|fe| fe.page_selection())
                                                    .unwrap_or(1);
                                                if row != current {
                                                    if let Some(fe) = self.frontend.as_mut() {
                                                        fe.page_select(row);
                                                    }
                                                    self.play_menu_sound(
                                                        MenuSoundFamily::Main,
                                                        MenuSound::Nav,
                                                    );
                                                    self.page_cache = None;
                                                    log::info!(
                                                        "front-end: difficulty cursor -> '{name}' ({})",
                                                        btn.placement
                                                    );
                                                } else {
                                                    self.confirm_difficulty();
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    log::debug!(
                                        "front-end: tap outside the difficulty rows ({x:.0},{y:.0})"
                                    );
                                }
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            // P1-25: `mcHint2` RESTORE DEFAULTS / `mcHint3`
                            // APPLY on the shipped sub-pages.
                            if subpage && defaults {
                                if let Some(fe) = self.frontend.as_mut() {
                                    fe.page_restore_defaults();
                                }
                                self.page_cache = None;
                                self.play_menu_sound(
                                    MenuSoundFamily::Main,
                                    MenuSound::Select,
                                );
                                log::info!(
                                    "front-end: '{}' RESTORE DEFAULTS -> shipped defaults (not committed; APPLY writes them)",
                                    page.name()
                                );
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            }
                            if subpage && apply {
                                let edit_hint = self
                                    .frontend
                                    .as_ref()
                                    .is_some_and(|fe| fe.page_hint3_is_edit());
                                let visible = self
                                    .frontend
                                    .as_ref()
                                    .is_some_and(|fe| fe.page_apply_hint_visible());
                                if edit_hint {
                                    // P1-29: `mcHint3` on CONTROLS with
                                    // `btnKeyMap` focused is `$HINT_EDIT`
                                    // (`CustomOnFocusItem`), whose shipped
                                    // `OnEdit` handler calls
                                    // `GoToKeyboardMapping`.  Never commit
                                    // the working copy here; the mapping
                                    // screen itself is still a gap.
                                    log::info!(
                                        "front-end: '{}' EDIT -> keyboard mapping screen not wired yet (gap)",
                                        page.name()
                                    );
                                } else if visible {
                                    let saved = self
                                        .frontend
                                        .as_mut()
                                        .map(|fe| fe.page_apply())
                                        .unwrap_or(false);
                                    self.play_menu_sound(
                                        MenuSoundFamily::Main,
                                        MenuSound::Select,
                                    );
                                    log::info!(
                                        "front-end: '{}' APPLY -> {} (back to options)",
                                        page.name(),
                                        if saved {
                                            "committed + persisted"
                                        } else {
                                            "committed in memory, sidecar write FAILED"
                                        }
                                    );
                                    self.enter_page(crate::frontend::PageId::Options);
                                }
                                return;
                            }
                            if let Some(btn) = hit {
                                let row = btn
                                    .placement
                                    .strip_prefix("mcOptionBtn")
                                    .and_then(|s| s.parse::<usize>().ok());
                                if let Some(row) = row {
                                    if page == crate::frontend::PageId::Options {
                                        let current = self
                                            .frontend
                                            .as_ref()
                                            .map(|fe| fe.page_selection())
                                            .unwrap_or(0);
                                        if row != current {
                                            if let Some(fe) = self.frontend.as_mut() {
                                                fe.page_select(row);
                                            }
                                            self.play_menu_sound(
                                                MenuSoundFamily::Main,
                                                MenuSound::Nav,
                                            );
                                            self.page_cache = None;
                                            log::info!(
                                                "front-end: options cursor -> '{}'",
                                                btn.placement
                                            );
                                        } else if let Some(target) =
                                            crate::frontend::PageId::from_option_row(row)
                                        {
                                            log::info!(
                                                "front-end: options '{}' -> shipped page '{}'",
                                                btn.placement,
                                                target.name()
                                            );
                                            self.play_menu_sound(
                                                MenuSoundFamily::Main,
                                                MenuSound::Select,
                                            );
                                            self.enter_page(target);
                                            return;
                                        }
                                    } else if let Some(target) =
                                        crate::frontend::PageId::from_nav_row(row)
                                    {
                                        log::info!(
                                            "front-end: '{}' nav '{}' -> '{}'",
                                            page.name(),
                                            btn.placement,
                                            target.name()
                                        );
                                        self.play_menu_sound(
                                            MenuSoundFamily::HighTech,
                                            MenuSound::Select,
                                        );
                                        self.enter_page(target);
                                        return;
                                    }
                                }
                            } else if let Some((index, fraction)) = row_hit {
                                // P1-25: a value row (slider/toggle) under
                                // the finger.  The tap edits the working copy
                                // immediately; BACK discards, APPLY commits.
                                let edit = match self.frontend.as_mut() {
                                    Some(fe) => fe.page_edit_row(index, fraction),
                                    None => crate::frontend::PageEdit::None,
                                };
                                match edit {
                                    crate::frontend::PageEdit::Changed { placement, value } => {
                                        self.page_cache = None;
                                        self.play_menu_sound(
                                            MenuSoundFamily::HighTech,
                                            MenuSound::Nav,
                                        );
                                        log::info!(
                                            "front-end: '{}' row '{placement}' -> {value}",
                                            page.name()
                                        );
                                    }
                                    crate::frontend::PageEdit::NotEditable(placement) => {
                                        // The tap still moved focus to this
                                        // row (page_edit_row focuses first),
                                        // so drop the cached frame and its
                                        // hit rects.
                                        self.page_cache = None;
                                        log::info!(
                                            "front-end: '{}' row '{placement}' has no edit path yet (gap)",
                                            page.name()
                                        );
                                    }
                                    crate::frontend::PageEdit::Disabled(placement) => {
                                        // `prototoggle.HandleInput` returns
                                        // immediately when `!mSupported`; the
                                        // tap only moved focus onto the row.
                                        self.page_cache = None;
                                        log::info!(
                                            "front-end: '{}' row '{placement}' is DISABLED (input ignored)",
                                            page.name()
                                        );
                                    }
                                    crate::frontend::PageEdit::None => {}
                                }
                                self.touch_stick = None;
                                self.look_stick = None;
                                return;
                            } else {
                                log::debug!(
                                    "front-end: tap outside the {} rows ({x:.0},{y:.0})",
                                    page.name()
                                );
                            }
                            self.touch_stick = None;
                            self.look_stick = None;
                            return;
                        }
                        crate::frontend::Screen::Game => {
                            // Block 104: the on-screen gamepad.  Touch is
                            // ONLY accepted on the drawn controls — a
                            // corner tap no longer opens the menu or
                            // engages a hidden stick.  The pause chip is
                            // drawn top-centre, right of the pad toggle.
                            let layout = prototype_render::hud::gamepad_layout(tw, th);
                            if let Some(hit) = prototype_render::hud::gamepad_hit(&layout, x, y) {
                                use prototype_render::hud::GamepadHit;
                                match hit {
                                    GamepadHit::Chip => {
                                        self.pad.visible = !self.pad.visible;
                                        log::info!(
                                            "gamepad: {}",
                                            if self.pad.visible { "shown" } else { "hidden" }
                                        );
                                        self.touch_stick = None;
                                        self.look_stick = None;
                                    }
                                    GamepadHit::Menu => {
                                        log::info!("front-end: pause chip -> menu");
                                        self.open_menu();
                                    }
                                    GamepadHit::Move => {
                                        if self.pad.visible {
                                            self.touch_stick = Some(TouchStick {
                                                id: t.id,
                                                origin: layout.move_centre,
                                                axis: (0.0, 0.0),
                                                samples: 0,
                                            });
                                        }
                                    }
                                    GamepadHit::Look => {
                                        if self.pad.visible {
                                            self.look_stick = Some(TouchStick {
                                                id: t.id,
                                                origin: layout.look_centre,
                                                axis: (0.0, 0.0),
                                                samples: 0,
                                            });
                                        }
                                    }
                                }
                            }
                            return;
                        }
                    }
                }
                match t.phase {
                    WinitTouchPhase::Started => {
                        // Outside the gamepad nothing is bound any more.
                    }
                    WinitTouchPhase::Moved => {
                        for stick in [&mut self.touch_stick, &mut self.look_stick]
                            .into_iter()
                            .flatten()
                        {
                            if stick.id != t.id {
                                continue;
                            }
                            // First sample after DOWN is a discriminator,
                            // not motion (see `TouchStick::samples`).
                            if stick.samples == 0 {
                                stick.samples = 1;
                            } else {
                                stick.axis = stick_axis(stick.origin, (x, y));
                            }
                        }
                    }
                    WinitTouchPhase::Ended | WinitTouchPhase::Cancelled => {
                        if self.touch_stick.map(|s| s.id) == Some(t.id) {
                            self.touch_stick = None;
                        }
                        if self.look_stick.map(|s| s.id) == Some(t.id) {
                            self.look_stick = None;
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // Block 54: a key press while the boot movie plays skips.
                if event.state == ElementState::Pressed {
                    self.skip_boot_movie();
                    // P1-34: Enter/Space on the loading screen is the pad's
                    // A (`OnInput('A')` -> `fe_loadingFadeToBlack`).
                    if self.screen == crate::frontend::Screen::Loading
                        && matches!(
                            event.logical_key,
                            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space)
                        )
                    {
                        if let Some(fe) = self.frontend.as_mut() {
                            fe.loading_request_exit();
                        }
                        if self.world_boot.is_none() {
                            log::info!("front-end: loading Enter/Space skip -> Game");
                            self.enter_game();
                        }
                    }
                    // P1-12b: keyboard routing for the `storage.gfx` save
                    // picker — Up/Down moves the red bar, Enter/Space is OK
                    // (valid slot -> sgm_LoadGame / loading screen),
                    // Backspace is the pad's B (CANCEL -> main menu);
                    // Escape is handled below.
                    if matches!(
                        self.screen,
                        crate::frontend::Screen::Page(crate::frontend::PageId::SaveLoad)
                    ) {
                        match event.logical_key {
                            Key::Named(NamedKey::Enter)
                            | Key::Named(NamedKey::Space) => {
                                self.activate_saveload_selection();
                            }
                            Key::Named(NamedKey::ArrowDown) => {
                                self.move_saveload_selection(1);
                            }
                            Key::Named(NamedKey::ArrowUp) => {
                                self.move_saveload_selection(-1);
                            }
                            Key::Named(NamedKey::Backspace) => {
                                log::info!("front-end: saveload B/Backspace -> main menu");
                                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Back);
                                self.open_menu();
                            }
                            _ => {}
                        }
                    }
                    // Block 106: Escape leaves the dev screen (the retail
                    // pad's B / `ExitScreen`).  P1-09: the same Back action
                    // leaves a shipped page.
                    if matches!(event.logical_key, Key::Named(NamedKey::Escape))
                        && matches!(
                            self.screen,
                            crate::frontend::Screen::Dev | crate::frontend::Screen::Page(_)
                        )
                    {
                        match self.screen {
                            // P1-10: Difficulty is pushed from the main
                            // menu (`GotoNewGame`), so B pops straight
                            // back there (`ExitScreen`), not into Options.
                            crate::frontend::Screen::Page(crate::frontend::PageId::Difficulty) => {
                                log::info!("front-end: ESC 'difficulty' -> main menu");
                                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Back);
                                self.open_menu();
                            }
                            // P1-11: Extras was pushed from the main menu
                            // (`GotoExtras`) and pops straight back there;
                            // Credits pops back to Extras.
                            crate::frontend::Screen::Page(crate::frontend::PageId::Extras) => {
                                log::info!("front-end: ESC 'extras' -> main menu");
                                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Back);
                                self.open_menu();
                            }
                            crate::frontend::Screen::Page(crate::frontend::PageId::Credits) => {
                                log::info!("front-end: ESC 'credits' -> extras");
                                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Back);
                                self.enter_page(crate::frontend::PageId::Extras);
                            }
                            crate::frontend::Screen::Page(crate::frontend::PageId::SaveLoad) => {
                                log::info!("front-end: ESC 'saveload' -> main menu");
                                self.play_menu_sound(MenuSoundFamily::Main, MenuSound::Back);
                                self.open_menu();
                            }
                            // A sub-page pops back to the Options overview;
                            // the overview and the dev screen leave to the
                            // main menu.
                            crate::frontend::Screen::Page(page) if page.is_option_subpage() => {
                                log::info!("front-end: ESC '{}' -> options", page.name());
                                self.play_menu_sound(
                                    MenuSoundFamily::HighTech,
                                    MenuSound::Back,
                                );
                                self.enter_page(crate::frontend::PageId::Options);
                            }
                            _ => {
                                log::info!("front-end: ESC -> main menu");
                                let family = match self.screen {
                                    crate::frontend::Screen::Page(_)
                                    | crate::frontend::Screen::Menu => MenuSoundFamily::Main,
                                    _ => MenuSoundFamily::HighTech,
                                };
                                self.play_menu_sound(family, MenuSound::Back);
                                self.open_menu();
                            }
                        }
                    }
                }
                if let Some(k) = map_key(&event.logical_key) {
                    let ev = match event.state {
                        ElementState::Pressed => InputEvent::KeyDown(k),
                        ElementState::Released => InputEvent::KeyUp(k),
                    };
                    self.input.apply(ev);
                }
            }
            // Desktop-native paths (the demo-render bin exercises them;
            // Android never sends mouse events).
            WindowEvent::CursorMoved { position, .. } => {
                let _ = self.input.apply(InputEvent::MouseMove(prototype_input::MousePosition::new(
                    position.x as f32,
                    position.y as f32,
                )));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // Block 54: a click while the boot movie plays skips.
                if state == ElementState::Pressed {
                    self.skip_boot_movie();
                }
                let b = match button {
                    WinitMouseButton::Left => MouseButton::Left,
                    WinitMouseButton::Right => MouseButton::Right,
                    WinitMouseButton::Middle => MouseButton::Middle,
                    _ => return,
                };
                let ev = match state {
                    ElementState::Pressed => InputEvent::MouseDown(b),
                    ElementState::Released => InputEvent::MouseUp(b),
                };
                self.input.apply(ev);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !PROBE_ABOUT.swap(true, std::sync::atomic::Ordering::Relaxed) {
            log::info!(
                "probe: about_to_wait entered (renderer={})",
                self.renderer.is_some()
            );
        }
        // Continuous frame loop: one redraw requested per iteration while
        // a renderer is live (Fifo present mode paces it to vsync).
        if self.renderer.is_some() {
            // Re-assert Poll: a teardown/reboot cycle can have reset it.
            event_loop.set_control_flow(ControlFlow::Poll);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        log::info!("lifecycle: exiting");
        self.teardown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a wider-than-16:9 phone panel, fitting the ambient to the GFx
    /// stage left black pillars.  Covering fills the width and crops the
    /// movie's top/bottom instead; on 16:9 the rect is exactly full-screen.
    #[test]
    fn ambient_rect_covers_the_panel() {
        let rect = covering_stage_rect((1280.0, 720.0), 2712.0, 1220.0);
        assert!((rect[0] + 1.0).abs() < 1e-6, "left edge is the panel left: {rect:?}");
        assert!((rect[2] - 1.0).abs() < 1e-6, "right edge is the panel right: {rect:?}");
        // 2712/1280 scale = 2.11875 -> 1525.5 px tall for a 1220 px panel.
        assert!(rect[1] > 1.0 && rect[3] < -1.0, "cropped top and bottom: {rect:?}");
        let crop = (1525.5 - 1220.0) / 2.0 / 1220.0 * 2.0;
        assert!((rect[1] - (1.0 + crop)).abs() < 1e-3, "{rect:?} crop {crop}");

        // A 16:9 panel leaves no bars at all.
        let full = covering_stage_rect((1280.0, 720.0), 1920.0, 1080.0);
        for (i, v) in full.iter().enumerate() {
            let want = [-1.0, 1.0, 1.0, -1.0][i];
            assert!((v - want).abs() < 1e-6, "full-screen rect {full:?}");
        }
        // A portrait panel crops the sides instead.
        let tall = covering_stage_rect((1280.0, 720.0), 1220.0, 2712.0);
        assert!(tall[0] < -1.0 && tall[2] > 1.0, "side crop: {tall:?}");
        assert!((tall[1] - 1.0).abs() < 1e-6 && (tall[3] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn movement_keys_map_through_characters() {
        for (ch, want) in [
            ("w", KeyCode::W),
            ("W", KeyCode::W),
            ("a", KeyCode::A),
            ("s", KeyCode::S),
            ("d", KeyCode::D),
        ] {
            let key = Key::Character(ch.into());
            assert_eq!(map_key(&key), Some(want), "character {ch}");
        }
    }

    #[test]
    fn action_and_number_keys_map() {
        for (ch, want) in [
            ("e", KeyCode::E),
            ("Q", KeyCode::Q),
            ("f", KeyCode::F),
            ("r", KeyCode::R),
            ("1", KeyCode::One),
            ("0", KeyCode::Zero),
        ] {
            let key = Key::Character(ch.into());
            assert_eq!(map_key(&key), Some(want), "character {ch}");
        }
    }

    #[test]
    fn named_keys_map_to_the_engine_subset() {
        use NamedKey as N;
        for (named, want) in [
            (N::Space, KeyCode::Space),
            (N::ArrowUp, KeyCode::Up),
            (N::ArrowDown, KeyCode::Down),
            (N::ArrowLeft, KeyCode::Left),
            (N::ArrowRight, KeyCode::Right),
            (N::Shift, KeyCode::Shift),
            (N::Control, KeyCode::Control),
            (N::Escape, KeyCode::Escape),
            (N::Enter, KeyCode::Enter),
            (N::Tab, KeyCode::Tab),
            (N::Backspace, KeyCode::Backspace),
        ] {
            let key = Key::Named(named);
            assert_eq!(map_key(&key), Some(want), "named {named:?}");
        }
    }

    #[test]
    fn space_is_accepted_in_both_spellings() {
        assert_eq!(map_key(&Key::Named(NamedKey::Space)), Some(KeyCode::Space));
        assert_eq!(map_key(&Key::Character(" ".into())), Some(KeyCode::Space));
    }

    #[test]
    fn keys_outside_the_subset_are_dropped() {
        assert_eq!(map_key(&Key::Character("z".into())), None);
        assert_eq!(map_key(&Key::Character("ü".into())), None);
        assert_eq!(map_key(&Key::Named(NamedKey::F3)), None);
        assert_eq!(map_key(&Key::Named(NamedKey::MediaPlay)), None);
    }

    #[test]
    fn mapped_events_drive_the_input_snapshot() {
        // The exact integration the App performs in window_event:
        // map_key → InputEvent → InputState.
        let mut input = InputState::new();
        let down = map_key(&Key::Character("W".into())).unwrap();
        assert!(input.apply(InputEvent::KeyDown(down)));
        assert!(input.is_key_down(KeyCode::W));
        let up = map_key(&Key::Character("w".into())).unwrap();
        assert!(input.apply(InputEvent::KeyUp(up)));
        assert!(!input.is_key_down(KeyCode::W));
    }

    #[test]
    fn scan_or_setup_bootstraps_a_missing_folder() {
        // Desktop default folder is relative ("./Prototype Rust"); run
        // the scan against an isolated temp dir instead so the test
        // never touches the developer's checkout.
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-scan-{}",
            std::process::id()
        ));
        let sub = dir.join("empty");
        let state = scan_or_setup(&sub);
        // A fresh empty folder is Setup, and the folder WAS created.
        assert!(matches!(state, AppState::Setup { .. }));
        assert!(sub.is_dir(), "bootstrap must create the folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 21: the player-camera frame update (device-free halves)
    // ------------------------------------------------------------------

    /// W moves the player forward (default forward −Z); the camera
    /// follows behind with the LIKELY default offset.
    #[test]
    fn player_frame_w_walks_forward_and_camera_follows() {
        let mut p = Player::new();
        let mut input = InputState::new();
        let _ = input.apply(InputEvent::KeyDown(KeyCode::W));
        let _disp = update_player(&mut p, &input, &CameraFollow::default(), 1.0);
        // 12 m/s × 1 s forward (−Z).
        assert!((p.position().z + PLAYER_SPEED).abs() < 1e-4, "z = {}", p.position().z);
        let cam = frame_camera(&CameraFollow::default(), &p, 1.0);
        // Eye trails behind the player (+Z of it) and above; target is
        // the player's look point.
        assert!((cam.eye.z - (p.position().z + 5.0)).abs() < 1e-4, "eye.z = {}", cam.eye.z);
        assert!((cam.eye.y - 2.0).abs() < 1e-4);
        assert!((cam.target.z - p.position().z).abs() < 1e-4);
        assert!((cam.target.y - 1.0).abs() < 1e-4);
    }

    /// ← yaws the player (right-handed +Y); a subsequent W walks along
    /// the NEW forward; an equal → restores the original heading.
    #[test]
    fn player_frame_arrows_yaw_and_w_follows_heading() {
        let mut p = Player::new();
        // Left alone: yaw 2.6 rad, no motion.
        let mut input = InputState::new();
        let _ = input.apply(InputEvent::KeyDown(KeyCode::Left));
        update_player(&mut p, &input, &CameraFollow::default(), 1.0);
        assert_eq!(p.position(), prototype_math::Vec3::ZERO, "turn alone does not move");
        // W for 1 s: walks along the rotated forward
        // (−sin θ, 0, −cos θ) · speed, θ = 2.6.
        let mut input2 = InputState::new();
        let _ = input2.apply(InputEvent::KeyDown(KeyCode::W));
        update_player(&mut p, &input2, &CameraFollow::default(), 1.0);
        let (s, c) = (2.6f32.sin(), 2.6f32.cos());
        assert!(
            (p.position().x + PLAYER_SPEED * s).abs() < 1e-3,
            "x = {} (rotated heading)",
            p.position().x
        );
        assert!(
            (p.position().z + PLAYER_SPEED * c).abs() < 1e-3,
            "z = {}",
            p.position().z
        );
        // An equal Right step restores identity heading; the next W
        // walks exactly −Z from wherever we are.
        let mut input3 = InputState::new();
        let _ = input3.apply(InputEvent::KeyDown(KeyCode::Right));
        update_player(&mut p, &input3, &CameraFollow::default(), 1.0);
        let mut input4 = InputState::new();
        let _ = input4.apply(InputEvent::KeyDown(KeyCode::W));
        update_player(&mut p, &input4, &CameraFollow::default(), 1.0);
        assert!(
            (p.position().x + PLAYER_SPEED * s).abs() < 1e-3,
            "x unchanged by the −Z leg: {}",
            p.position().x
        );
        assert!(
            (p.position().z - (-PLAYER_SPEED * c - PLAYER_SPEED)).abs() < 1e-3,
            "z = {} (second leg walked −Z)",
            p.position().z
        );
    }

    /// dt = 0 is a no-op (no motion, no turn) and the follow default
    /// stays the LIKELY (0,2,5) offset.
    #[test]
    fn player_frame_zero_dt_is_noop_and_follow_default_holds() {
        let mut p = Player::new();
        let mut input = InputState::new();
        let _ = input.apply(InputEvent::KeyDown(KeyCode::W));
        let disp = update_player(&mut p, &input, &CameraFollow::default(), 0.0);
        assert_eq!(disp, prototype_math::Vec3::ZERO);
        assert_eq!(p.position(), prototype_math::Vec3::ZERO);
        let f = CameraFollow::default();
        assert_eq!(f.offset, prototype_math::Vec3::new(0.0, 2.0, 5.0));
    }

    // ------------------------------------------------------------------
    // Block 38: the audio stage sizing + the touch look integration
    // ------------------------------------------------------------------

    /// The per-frame audio mix length: dt-sized, first-frame quantum,
    /// stall-clamped, negative-safe.
    #[test]
    fn audio_frame_count_is_dt_sized_and_clamped() {
        assert_eq!(audio_frame_count(0.0), 128, "the first frame still feeds a quantum");
        let sixty = audio_frame_count(1.0 / 60.0);
        assert!((800..=801).contains(&sixty), "1/60 s at 48 kHz = 800: {}", sixty);
        assert_eq!(audio_frame_count(0.1), 2048, "the dt clamp caps the mix");
        assert_eq!(audio_frame_count(10.0), 2048, "a stall never explodes the tick");
        assert_eq!(audio_frame_count(-0.5), 128, "negative dt is the first-frame quantum");
    }

    /// The full touch-look path at the app level: a second-finger drag
    /// orbits the camera (the eye moves, the target stays), while the
    /// mouse finger's events still drive the input snapshot.
    #[test]
    fn touch_look_orbits_the_camera_and_the_mouse_still_works() {
        let p = Player::new();
        let mut follow = CameraFollow::default();
        let baseline = frame_camera(&follow, &p, 1.0);

        let mut look = LookControl::new();
        // Drag right 900 px and up 450 px through the exact app policy.
        look.drag(900.0, -450.0);
        look.apply_to(&mut follow);
        let orbited = frame_camera(&follow, &p, 1.0);
        assert!(look.yaw < 0.0);
        assert!(
            (look.pitch - 0.35).abs() < 1e-4,
            "450 px wants 0.5 rad but clamps at PITCH_MAX: {}",
            look.pitch
        );
        assert!(look.pitch <= 0.35 + 1e-6, "the orbit respects the clamp");
        // The eye really moved (the orbit reached the camera).
        assert!(
            (orbited.eye.x - baseline.eye.x).abs() + (orbited.eye.z - baseline.eye.z).abs() > 1e-3,
            "orbit moved the eye"
        );
        // The target stays on the player's look point.
        assert!((orbited.target.y - 1.0).abs() < 1e-5);
    }

    /// Camera-relative walking: with a yaw orbit the W key walks along
    /// the CAMERA's forward, not the player's stale heading.
    #[test]
    fn walking_follows_the_look_orbit_yaw() {
        let mut p = Player::new();
        let mut input = InputState::new();
        let _ = input.apply(InputEvent::KeyDown(KeyCode::W));
        let mut follow = CameraFollow::default();
        follow.yaw_offset = std::f32::consts::FRAC_PI_2; // look orbit 90° left
        update_player(&mut p, &input, &follow, 1.0);
        // Camera yaw = 0 + π/2 → forward (−sin π/2, −cos π/2) = (−1, 0):
        // the player walks −X and FACES −X (yaw +π/2).
        assert!((p.position().x + PLAYER_SPEED).abs() < 1e-4, "x = {}", p.position().x);
        assert!(p.position().z.abs() < 1e-4, "z = {}", p.position().z);
        assert!((p.yaw() - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    /// The frame camera carries the shared FOV/planes + aspect, eye
    /// behind/above, target on the player.
    #[test]
    fn frame_camera_carries_the_shared_parameters() {
        let p = Player::at(prototype_math::Vec3::new(1687.0, 11.0, -1845.0));
        let cam = frame_camera(&CameraFollow::default(), &p, 1.777);
        assert!((cam.fov_y - CAMERA_FOV_Y).abs() < 1e-6);
        assert!((cam.aspect - 1.777).abs() < 1e-6);
        assert!((cam.near - CAMERA_NEAR).abs() < 1e-6);
        assert!((cam.far - CAMERA_FAR).abs() < 1e-6);
        assert!((cam.eye.y - 13.0).abs() < 1e-4, "eye.y = {}", cam.eye.y);
        assert!((cam.target.y - 12.0).abs() < 1e-4);
    }

    // ------------------------------------------------------------------
    // Block 66: the mission music seam
    // ------------------------------------------------------------------

    fn bank_fixture(name: &str) -> Vec<u8> {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("prototype-bin")
            .join("tests")
            .join("fixtures")
            .join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("missing fixture {p:?}: {e}"))
    }

    /// The full seam, device-free: an App whose graph was loaded from
    /// REAL bank bytes resolves a mission/transition pair to the
    /// PROVEN clip name and hands it to the shard server.  The
    /// placeholder archive cannot serve the payload, so the call
    /// fails WITH THE CLIP NAME in the diagnostics — proof the chain
    /// reached the serving boundary (the serving step itself is
    /// byte-identity-tested in `audio_registry`; the archive → graph
    /// step is tested in `music_graph`).
    #[test]
    fn mission_music_seam_resolves_the_proven_chain_to_the_shard_boundary() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-music-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("00audio.rcf"), b"placeholder archive").unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        assert!(app.music_graph().is_empty(), "nothing loaded yet");

        // Load REAL bank bytes into the graph (the from_game_set
        // archive path is unit-tested in `music_graph`).
        let bytes = bank_fixture("bank_e10_music.p3d");
        app.music_graph
            .merge_bank_bytes(&bytes, "audio\\e10_music.p3d")
            .unwrap();
        assert_eq!(app.music_graph().cue_count(), 1);
        assert_eq!(app.music_graph().patch_count(), 7);

        // Unknown mission/transition → a clean Err, no IO.
        assert!(app.play_mission_music("nomission", "ambient", 1.0).is_err());

        // The PROVEN chain: e10m04/ambient → e10m04_ambient, handed
        // to the shard server (which fails on the placeholder — the
        // clip name in the diagnostic IS the chain's output).
        let err = app
            .play_mission_music("e10m04", "ambient", 1.0)
            .unwrap_err();
        assert!(
            err.contains("e10m04_ambient"),
            "the seam resolved the cue to the PROVEN clip: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 67: the NIS-mix seam
    // ------------------------------------------------------------------

    /// The PROVEN named-archive construction (byte-for-byte the one
    /// `audio_registry`'s and `music_graph`'s tests use): header,
    /// directory, name-table gap, sector-aligned payloads.
    fn synthesize_named_archive(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let sector = 2048u32;
        let dir_offset = 60u32;
        let dir_size = (members.len() * 12) as u32;
        let mut table = Vec::new();
        table.extend_from_slice(&0x800u32.to_le_bytes());
        table.extend_from_slice(&0u32.to_le_bytes());
        for (name, _) in members {
            let nb = name.as_bytes();
            let len = nb.len() + 1;
            table.extend_from_slice(&0x688D_0000u32.to_le_bytes());
            table.extend_from_slice(&0x800u32.to_le_bytes());
            table.extend_from_slice(&0u32.to_le_bytes());
            table.extend_from_slice(&(len as u32).to_le_bytes());
            let mut field = vec![0u8; len];
            field[..nb.len()].copy_from_slice(nb);
            table.extend_from_slice(&field);
            table.extend_from_slice(&[0u8; 3]);
        }
        let payload_start =
            (dir_offset + dir_size + table.len() as u32).div_ceil(sector) * sector;
        let mut out = Vec::new();
        let mut magic = vec![0u8; 32];
        let magic_bytes = prototype_rcf::RCF_MAGIC_ASCII.as_bytes();
        magic[..magic_bytes.len()].copy_from_slice(magic_bytes);
        out.extend_from_slice(&magic);
        out.extend_from_slice(&prototype_rcf::RCF_VERSION_FIELD.to_le_bytes());
        out.extend_from_slice(&dir_offset.to_le_bytes());
        out.extend_from_slice(&dir_size.to_le_bytes());
        out.extend_from_slice(&sector.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(members.len() as u32).to_le_bytes());
        for ((name, _), (off, len)) in members.iter().zip(members.iter().scan(
            payload_start,
            |st, (_, data)| {
                let off = *st;
                *st += data.len() as u32;
                Some((off, data.len() as u32))
            },
        )) {
            out.extend_from_slice(&prototype_rcf::hash_name(name).to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(&table);
        out.resize(payload_start as usize, 0);
        for (_, data) in members {
            out.extend_from_slice(data);
        }
        out
    }

    /// The REAL shard member (block 64): the NIS mix of mission
    /// NIS mnis5_2_1 — RADP v6, 48 kHz, the 5.1 master the fold
    /// was built for.
    fn real_nis_mix_member() -> Vec<u8> {
        bank_fixture("audio_member_mnis_5_2_1_mix.p3d")
    }

    /// The full NIS-mix seam, device-free and END TO END REAL: the
    /// graph comes from the REAL boot_strap.p3d, the mix clip is
    /// served from a synthesized 01audio.rcf carrying the REAL
    /// shard member bytes, the spawn goes through the multi-channel
    /// fold into a TAGGED voice, and the tag cuts it.
    #[test]
    fn nis_mix_seam_plays_the_real_mix_clip_and_stops_it_by_tag() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));

        // Load REAL graph bytes (the archive path is music_graph's
        // own suite; the NIS_Player patches ride boot_strap here).
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // The PROVEN chain end to end: object → descriptor → shard
        // member → folded stereo voice.
        assert!(!app.nis_mix_active());
        let frames = app.play_nis_mix("mnis5_2_1", 1.0).expect("the mix plays");
        assert!(frames > 0, "the REAL v6 mix spawned {frames} frame(s)");
        assert!(app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 1, "exactly one voice");
        let voice = app.audio.mixer_ref().voice(0).unwrap();
        assert_eq!(voice.channels, 2, "the voice is the folded stereo unit");
        assert_eq!(voice.frame_count(), frames);
        assert!(voice.tag.is_some(), "the lifecycle tag rides the voice");

        // The tag cuts the unit; stopping again is a clean no-op.
        let cut = app.stop_nis_mix();
        assert_eq!(cut, 1);
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.stop_nis_mix(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The seam is MODAL (one NIS mix at a time) and never reuses a
    /// tag: starting the second unit stops the first, exactly one
    /// voice remains, and a stale stop cannot hit the newer unit.
    #[test]
    fn nis_mix_seam_is_modal_and_never_reuses_a_tag() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-modal-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        app.play_nis_mix("mnis5_2_1", 1.0).expect("first unit plays");
        let first_tag = app.audio.mixer_ref().voice(0).unwrap().tag;
        app.play_nis_mix("mb_3_1_1", 1.0).expect_err(
            "mb_3_1_1's mix clip is not in the synthesized archive — the unit must fail cleanly",
        );
        // The failed start left the FIRST unit running (stop_nis_mix
        // only fires when a NEW unit is about to start — the modal
        // stop happens before the fresh tag, and the fresh tag only
        // lands on success).
        assert!(app.nis_mix_active(), "the failed start kept unit one");
        app.play_nis_mix("mnis5_2_1", 1.0)
            .expect("the second start of the same mix plays");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the first unit was cut");
        let second_tag = app.audio.mixer_ref().voice(0).unwrap().tag;
        assert_ne!(first_tag, second_tag, "tags never reuse");
        app.stop_nis_mix();
        assert_eq!(app.audio.mixer_ref().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An unknown NIS object (or an empty graph) is a clean Err —
    /// never a panic, never a guess.
    #[test]
    fn nis_mix_seam_errs_for_unknown_nis_or_empty_graph() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-err-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01audio.rcf"), b"placeholder").unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));

        // Empty graph: the object lookup fails first.
        let err = app.play_nis_mix("mnis5_2_2", 1.0).unwrap_err();
        assert!(err.contains("no NIS patch"), "{err}");

        // A graph without the object: same clean miss.
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e10_music.p3d"), "audio\\e10_music.p3d")
            .unwrap();
        let err = app.play_nis_mix("mnis5_2_2", 1.0).unwrap_err();
        assert!(err.contains("no NIS patch"), "{err}");
        assert!(!app.nis_mix_active());
        assert_eq!(app.stop_nis_mix(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 68: the mission system drives the live music seam
    // ------------------------------------------------------------------

    /// The REAL member the frontend bed AND the e02m02 ambient stem
    /// both play (this block's surgical Range fetch, byte-verified
    /// against the committed members' P3D magic).
    fn real_ambient_bed_member() -> Vec<u8> {
        bank_fixture("audio_member_e02m02_ambient.p3d")
    }

    /// The full mission-system lifecycle, device-free and END TO END
    /// REAL: the graph comes from the REAL boot_strap + e02 bank, the
    /// frontend bed and the mission stem are served from a
    /// synthesized 00audio.rcf carrying the REAL `e02m02_ambient`
    /// member, every unit is a TAGGED looping (or one-shot) voice,
    /// and each serve cuts the previous unit.
    #[test]
    fn mission_system_drives_the_live_seam_end_to_end_real() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-mission-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("00audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\e02m02_ambient.p3d",
                real_ambient_bed_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e02_music.p3d"), "audio\\e02_music.p3d")
            .unwrap();

        // Boot state: SILENT — nothing plays until the frontend entry.
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::Silent);
        assert_eq!(app.audio.mixer_ref().len(), 0);

        // The frontend entry serves the PROVEN fe_music bed: REAL
        // 48 kHz stereo frames, LOOPING (the patch's own prop), tagged.
        let frames = app.enter_frontend(1.0).expect("the frontend bed plays");
        assert!(frames > 0, "the REAL bed spawned {frames} frame(s)");
        assert_eq!(app.audio.mixer_ref().len(), 1, "one music unit");
        let (bed_channels, bed_frames_n, bed_loops, bed_tag) = {
            let bed = app.audio.mixer_ref().voice(0).unwrap();
            (bed.channels, bed.frame_count(), bed.loop_voice, bed.tag)
        };
        assert_eq!(bed_channels, 2);
        assert_eq!(bed_frames_n, frames);
        assert!(bed_loops, "the PROVEN loop prop reached the voice");
        assert_eq!(bed_tag, app.music_unit_tag, "the tag is tracked");
        assert!(!app.mission().pending(), "the request was served");

        // Entering the mission cuts the frontend unit and starts the
        // mission's ambient stem — the SAME clip here (the frontend
        // bed IS a mission ambient stem), but a FRESH tag.
        let mission_frames = app.enter_mission("e02m02", 1.0).expect("the stem plays");
        assert!(mission_frames > 0);
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::InMission);
        assert_eq!(app.mission().mission(), Some("e02m02"));
        assert_eq!(app.mission().transition(), "ambient");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the bed was cut");
        let (stem_loops, stem_tag) = {
            let stem = app.audio.mixer_ref().voice(0).unwrap();
            (stem.loop_voice, stem.tag)
        };
        assert_ne!(bed_tag, stem_tag, "tags never reuse");
        assert!(stem_loops, "the ambient bed loops");
        assert_eq!(stem_tag, app.music_unit_tag);

        // A transition whose member the archive cannot serve: the
        // DESIGN cut-first order — the old unit is already cut, the
        // state stays consistent, the failure is a clean Err.
        let err = app.set_music_transition("death", 1.0).unwrap_err();
        assert!(err.contains("e02m02_death"), "{err}");
        assert_eq!(app.audio.mixer_ref().len(), 0, "the old unit was cut");
        assert_eq!(app.mission().transition(), "death", "state is the truth");
        assert_eq!(app.music_unit_tag, None);
        assert!(!app.mission().pending(), "served — by silence");
        // And back to the bed: plays again.
        app.set_music_transition("ambient", 1.0)
            .expect("the ambient stem plays again");
        assert_eq!(app.audio.mixer_ref().len(), 1);

        // Leaving cuts the unit; the state goes to the free-roam
        // world (block 70).  THIS graph carries no ambience bank, so
        // the world bed is tracked silence: Ok(0), everything quiet.
        assert_eq!(app.leave_mission(1.0).unwrap(), 0, "no ambience bank → silence");
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::FreeRoam);
        assert!(!app.world_bed_active());
        assert_eq!(app.leave_mission(1.0).unwrap(), 0, "idempotent");

        // The frontend takes ownership back; the re-entry after a
        // leave is a real change (the bed returns, fresh tag).
        let fe_frames = app.enter_frontend(1.0).expect("the bed returns");
        assert!(fe_frames > 0);
        assert_eq!(app.audio.mixer_ref().len(), 1);
        assert!(app.audio.mixer_ref().voice(0).unwrap().loop_voice);
        // Idempotent re-entry: no restart (same tag, same unit).
        let tag_before = app.music_unit_tag;
        app.enter_frontend(1.0).expect("idempotent entry is Ok(0)");
        assert_eq!(app.music_unit_tag, tag_before);
        assert_eq!(app.audio.mixer_ref().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The stateful seam on an archive that cannot serve: the chain
    /// resolves to the PROVEN clip name, the spawn fails cleanly,
    /// and the STATE stays consistent (tracked, served-by-silence) —
    /// the game continues.
    #[test]
    fn mission_system_degrades_to_tracked_silence_on_a_placeholder_archive() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-mission-placeholder-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("00audio.rcf"), b"placeholder archive").unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e10_music.p3d"), "audio\\e10_music.p3d")
            .unwrap();

        // Unknown mission: the state machine refuses BEFORE any IO.
        assert!(app.enter_mission("nomission", 1.0).is_err());
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::Silent);

        // The real mission on a serving-less archive: the PROVEN
        // chain reaches the shard boundary (the clip name IS the
        // diagnostic), the state is tracked and served.
        let err = app.enter_mission("e10m04", 1.0).unwrap_err();
        assert!(err.contains("e10m04_ambient"), "{err}");
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::InMission);
        assert_eq!(app.mission().mission(), Some("e10m04"));
        assert_eq!(app.mission().transition(), "ambient");
        assert!(!app.mission().pending(), "served — by silence");
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.leave_mission(1.0).unwrap(), 0, "nothing to serve");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 70: the free-roam WORLD BED (the ambience bank)
    // ------------------------------------------------------------------

    /// An 18-stream RADP AudioFile member — the world bed's REAL
    /// verified shape (block 70: the actual `ambience_baked_18ch`
    /// member header says RADP version 18, 32 000 Hz, format_tag 2;
    /// scripts/m70_fetch_ambience_headers.py).  `headers` seeds each
    /// stream's block predictor; the nibble data is all zero, so the
    /// decode is deterministic — the expected PCM is derived with the
    /// crate's own codec, then the documented block-67 fold, then the
    /// 32 k → 48 k resample (exactly the serve's pipeline).
    /// Returns `(member bytes, expected folded+resampled stereo PCM)`.
    fn synth_radp_member(
        clip: &str,
        streams: u32,
        rate: u32,
        blocks: usize,
        headers: &[i16],
    ) -> (Vec<u8>, Vec<i16>) {
        assert_eq!(headers.len(), 3, "ch0, ch1, the bed — ch3.. stay silent");
        let mut payload = Vec::with_capacity(blocks * streams as usize * 20);
        for _b in 0..blocks {
            for s in 0..streams as usize {
                payload.push(0u8); // step_index 0 (table start)
                payload.push(0u8); // reserved
                payload.extend_from_slice(&headers[s.min(2)].to_le_bytes());
                payload.extend_from_slice(&[0u8; 16]); // 32 zero nibbles
            }
        }
        // The crate's codec → the interleaved 18-stream PCM.
        let decoded =
            prototype_audio::radp::decode(streams, &payload).expect("synth payload decodes");
        assert_eq!(decoded.channels, streams);
        // The block-67 fold (DESIGN, documented): L = ch0 + 0.5·ch2,
        // R = ch1 + 0.5·ch2, clamped; channels ≥ 3 dropped.
        let ch = streams as usize;
        let src_frames = decoded.samples.len() / ch;
        let mut folded = Vec::with_capacity(src_frames * 2);
        for f in 0..src_frames {
            let l = decoded.samples[f * ch] as i32;
            let r = decoded.samples[f * ch + 1] as i32;
            let c = decoded.samples[f * ch + 2] as i32;
            let cl = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            folded.push(cl(l + c / 2));
            folded.push(cl(r + c / 2));
        }
        let expected =
            prototype_audio::sample_rate::resample(&folded, 2, rate, prototype_engine::gameplay_sounds::SESSION_RATE_HZ);
        // Wrap into a one-clip P3D AudioFile member (the PROVEN
        // layout the parser walks): the CHUNK name is "AudioFile"
        // (that's what AudioClipCatalog matches); the CLIP name is
        // the payload's name-list entry.
        let chunk_name = b"AudioFile";
        let clip_name = clip.as_bytes();
        let mut body = Vec::new();
        body.push(0u8);
        body.extend_from_slice(&2u32.to_le_bytes());
        for _ in 0..2 {
            body.extend_from_slice(&(clip_name.len() as u32).to_le_bytes());
            body.extend_from_slice(clip_name);
            body.push(0u8);
        }
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&4u32.to_le_bytes());
        body.extend_from_slice(b"radp");
        body.push(0u8);
        body.extend_from_slice(b"RADP");
        body.extend_from_slice(&streams.to_le_bytes());
        body.extend_from_slice(&rate.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes()); // format_tag
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(&payload);
        let mut p = Vec::new();
        // The 12-B file header: magic + version + file_size.
        p.extend_from_slice(b"P3D\xff");
        p.extend_from_slice(&12u32.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // file_size, patched below
        let chunk_size = (12 + 4 + 4 + chunk_name.len() + body.len()) as u32;
        p.extend_from_slice(&0xFE00_0000u32.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // uid
        p.extend_from_slice(&chunk_size.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // classic id
        p.extend_from_slice(&(chunk_name.len() as u32).to_le_bytes());
        p.extend_from_slice(chunk_name);
        p.extend_from_slice(&body);
        let file_size = p.len() as u32;
        p[8..12].copy_from_slice(&file_size.to_le_bytes());
        (p, expected)
    }

    /// The free-roam WORLD BED, device-free and END TO END REAL: the
    /// graph comes from the REAL ambience bank, the bed clip is
    /// served from a synthesized 00audio.rcf carrying an 18-stream
    /// RADP member (the real member's verified shape), the spawn
    /// folds the 18 streams to the documented stereo stand-in,
    /// resamples 32 k → 48 k, tags the voice as the WORLD-BED unit
    /// (independent of the music channel), and every state change
    /// moves the two units exactly as the phase model says.
    #[test]
    fn free_roam_serves_the_world_bed_end_to_end_real() {
        let (member, expected) =
            synth_radp_member("ambience_baked_18ch", 18, 32_000, 3, &[100, 200, 30_000]);
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-freeroam-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("00audio.rcf"),
            synthesize_named_archive(&[
                (
                    "audio\\english\\AudioFile\\ambience_baked_18ch.p3d",
                    member.clone(),
                ),
                (
                    "audio\\english\\AudioFile\\e02m02_ambient.p3d",
                    real_ambient_bed_member(),
                ),
            ]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        // STRUCTURAL PIN: the synthesized multi-member archive must
        // read BOTH members back byte-exact through the PROVEN
        // NamedArchive path (the builder is test-only code; this
        // catches any directory/table misalignment before the app
        // layer sees it).
        {
            use prototype_rcf::named::NamedArchive;
            let f = std::fs::File::open(dir.join("00audio.rcf")).unwrap();
            let mut named = NamedArchive::open(f).expect("the synthesized archive opens");
            for (member, want) in [
                (
                    "audio\\english\\AudioFile\\ambience_baked_18ch.p3d",
                    &member,
                ),
                (
                    "audio\\english\\AudioFile\\e02m02_ambient.p3d",
                    &real_ambient_bed_member(),
                ),
            ] {
                let got = named
                    .read_member(member)
                    .unwrap_or_else(|e| panic!("read {member} failed: {e}"));
                assert_eq!(
                    got.len(),
                    want.len(),
                    "{member}: the span length matches the member"
                );
                assert_eq!(&got[..], &want[..], "{member}: byte-exact read-back");
                // In-binary parse probe: the SAME bytes the serve
                // path will decode must parse HERE too.
                match prototype_engine::GameplaySounds::from_p3d_bytes(&got, "pin-probe") {
                    Ok(s) => eprintln!("pin-probe {member}: parsed, {} clip(s)", s.len()),
                    Err(e) => {
                        eprintln!("pin-probe {member}: PARSE ERR {e}");
                        eprintln!("first 32 B: {:02x?}", &got[..got.len().min(32)]);
                    }
                }
            }
        }
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_ambience.p3d"), "audio\\ambience.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e02_music.p3d"), "audio\\e02_music.p3d")
            .unwrap();

        // Boot: silent, no units, no world bed.
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert!(!app.world_bed_active());

        // The free-roam entry: the WORLD BED plays — stereo (the
        // fold of 18 streams), looping (the PROVEN prop), gain =
        // 1.0 × 2.0 (the PROVEN volume), its OWN tag, the music
        // channel untouched.
        let frames = app.enter_free_roam(1.0).expect("the world bed plays");
        assert_eq!(frames, expected.len() / 2, "the resampled frame count");
        assert!(app.world_bed_active());
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::FreeRoam);
        assert_eq!(app.music_unit_tag, None, "free-roam MUSIC is silent");
        assert_eq!(app.audio.mixer_ref().len(), 1, "exactly the bed");
        let (ch, loop_voice, gain, tag) = {
            let v = app.audio.mixer_ref().voice(0).unwrap();
            (
                v.channels,
                v.loop_voice,
                v.gain,
                v.tag.expect("the bed voice carries a lifecycle tag"),
            )
        };
        assert_eq!(ch, 2, "the 18 streams fold to the stereo unit");
        assert!(loop_voice, "the PROVEN loop prop reached the voice");
        assert_eq!(gain, 2.0, "caller 1.0 × the PROVEN volume 2");
        assert_eq!(app.ambience_unit_tag, Some(tag), "the bed tag is tracked");
        // The voice IS the folded + resampled world bed, byte-exact
        // (the same fold → resample pipeline the helper mirrors).
        assert_eq!(app.audio.mixer_ref().voice(0).unwrap().samples, expected);

        // Idempotent re-entry: no restart, same tag, same voice.
        assert_eq!(app.enter_free_roam(1.0).unwrap(), 0);
        assert_eq!(app.audio.mixer_ref().voice(0).unwrap().tag, Some(tag));

        // Entering a mission: the music stem takes the MUSIC channel
        // (the REAL e02m02_ambient) and the world bed is CUT —
        // in-mission ambience is UNKNOWN, the bed stays silent.
        let stem_frames = app.enter_mission("e02m02", 1.0).expect("the stem plays");
        assert!(stem_frames > 0);
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::InMission);
        assert!(!app.world_bed_active(), "the bed was cut");
        assert_eq!(app.music_unit_tag.is_some(), true);
        assert_eq!(app.audio.mixer_ref().len(), 1, "only the stem");

        // Leaving: the free-roam world takes over — the stem is cut,
        // the bed RESPAWNS with a FRESH tag.
        let old_bed_tag = tag;
        let bed_frames = app.leave_mission(1.0).expect("the bed returns");
        assert_eq!(bed_frames, frames, "the same world bed, resampled");
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::FreeRoam);
        assert_eq!(app.music_unit_tag, None);
        assert!(app.world_bed_active());
        let new_tag = app.ambience_unit_tag.unwrap();
        assert_ne!(old_bed_tag, new_tag, "tags never reuse");
        assert_eq!(app.audio.mixer_ref().len(), 1);

        // The frontend re-enters: the menu owns the MUSIC channel,
        // the world bed is cut (the frontend is not the world).
        let fe_frames = app.enter_frontend(1.0).expect("the frontend bed");
        assert!(fe_frames > 0);
        assert!(!app.world_bed_active());
        assert_eq!(app.audio.mixer_ref().len(), 1);

        // And back to free-roam: the bed again, the music channel
        // silent.  stop_world_ambience cuts the unit; a stale stop
        // is a clean no-op.
        app.enter_free_roam(1.0).expect("the bed again");
        assert!(app.world_bed_active());
        assert_eq!(app.audio.mixer_ref().len(), 1);
        assert_eq!(app.stop_world_ambience(), 1, "one voice cut");
        assert!(!app.world_bed_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.stop_world_ambience(), 0, "idempotent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Block 72 — the `mixbuss` routing, END TO END REAL: the world
    /// bed rides the `amb` bus and the mission-music leg the `music`
    /// bus (the real families' label sets), per-bus gains shape ONLY
    /// their own channel (bit-exact, mirrored independently), the
    /// master gain scales the whole sum, and the lifecycle tags still
    /// cut per unit.  The state machine serves one channel per state
    /// by DESIGN; this test drives BOTH channels through the SAME
    /// serve path directly so the isolation arithmetic is observable
    /// in one mix.
    #[test]
    fn bus_routing_isolates_the_real_channels_end_to_end() {
        let (member, bed_expected) =
            synth_radp_member("ambience_baked_18ch", 18, 32_000, 3, &[100, 200, 30_000]);
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-bus-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("00audio.rcf"),
            synthesize_named_archive(&[
                (
                    "audio\\english\\AudioFile\\ambience_baked_18ch.p3d",
                    member.clone(),
                ),
                (
                    "audio\\english\\AudioFile\\e02m02_ambient.p3d",
                    real_ambient_bed_member(),
                ),
            ]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_ambience.p3d"), "audio\\ambience.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e02_music.p3d"), "audio\\e02_music.p3d")
            .unwrap();

        // The music leg's expected PCM, computed INDEPENDENTLY: the
        // REAL member decoded through the same GameplaySounds path
        // the serve uses (stereo 48 kHz — no fold, no resample).
        let gs = prototype_engine::GameplaySounds::from_p3d_bytes(
            &real_ambient_bed_member(),
            "bus-pin",
        )
        .unwrap();
        let music_clip = gs.get("e02m02_ambient").unwrap();
        assert_eq!(music_clip.channels, 2);
        assert_eq!(music_clip.sample_rate, 48_000);
        let music_expected: Vec<i16> = music_clip.samples.clone();

        // Free-roam: the world bed rides the AMB bus (the real
        // Ambience_all set is [master, amb, sfx] — our family bus).
        app.enter_free_roam(1.0).expect("the bed plays");
        let amb_id = app
            .audio
            .mixer_ref()
            .bus_id("amb")
            .expect("the amb bus exists");
        assert_eq!(
            app.audio.mixer_ref().voice(0).unwrap().bus,
            Some(amb_id),
            "the bed voice rides the amb bus"
        );
        assert_eq!(app.audio_bus_gain("amb"), Some(1.0));

        // The music leg through the SAME serve path (fresh untracked
        // tag, the music bus) — both channels live at once.
        let music_id = app.audio.mixer().bus_id_or_add("music");
        app.play_shard_clip_tagged("e02m02_ambient", 1.0, Some(999_999), true, Some(music_id))
            .expect("the music leg spawns");
        assert_eq!(app.audio.mixer_ref().len(), 2, "bed + music");
        assert_eq!(
            app.audio.mixer_ref().voice(1).unwrap().bus,
            Some(music_id),
            "the music voice rides the music bus"
        );
        assert_eq!(app.audio_bus_gain("music"), Some(1.0));

        // The ACTUAL voice gains: the bed's is the patch's PROVEN
        // volume (caller 1.0 × 2.0), the music leg's is the direct
        // call's 1.0 — the mirror must use them exactly.
        let (bed_gain, mus_gain) = {
            let m = app.audio.mixer_ref();
            (m.voice(0).unwrap().gain, m.voice(1).unwrap().gain)
        };
        assert_eq!(bed_gain, 2.0, "the PROVEN patch volume reached the bed voice");
        assert_eq!(mus_gain, 1.0);

        // Tick 32 stereo frames PER CALL — the voices' cursors
        // advance, so window `w` mixes samples [w·64, w·64+64) of
        // each voice (the one clamp included).
        let mirror = |w: usize, music_bus: f32, master: f32| -> Vec<i16> {
            (0..64)
                .map(|j| {
                    let v = bed_expected[w * 64 + j] as f32 * bed_gain
                        + music_expected[w * 64 + j] as f32 * mus_gain * music_bus;
                    (v * master).clamp(-32768.0, 32767.0) as i16
                })
                .collect()
        };
        let out = app.audio.mixer().tick(32, 2);
        assert_eq!(
            out.samples,
            mirror(0, 1.0, 1.0),
            "both buses at 1.0: the plain sum (bed at its PROVEN volume)"
        );
        // Music bus at 0.5: ONLY the music leg halves — the bed's
        // contribution is bit-identical to the line above.
        app.set_audio_bus_gain("music", 0.5);
        let out = app.audio.mixer().tick(32, 2);
        assert_eq!(
            out.samples,
            mirror(1, 0.5, 1.0),
            "the music bus gain shapes only the music leg"
        );
        // Master at 0.5: the WHOLE sum halves (every real list
        // carries master — the output stage).
        app.audio.mixer().set_master_gain(0.5);
        let out = app.audio.mixer().tick(32, 2);
        assert_eq!(
            out.samples,
            mirror(2, 0.5, 0.5),
            "the master gain scales both buses"
        );
        app.audio.mixer().set_master_gain(1.0);
        // The bed cut BY TAG: only the music voice remains, still on
        // its bus, still at its gain.
        assert_eq!(app.stop_world_ambience(), 1, "the bed unit dies");
        assert_eq!(app.audio.mixer_ref().len(), 1);
        let out = app.audio.mixer().tick(32, 2);
        let music_only: Vec<i16> = (0..64)
            .map(|j| (music_expected[192 + j] as f32 * 0.5).clamp(-32768.0, 32767.0) as i16)
            .collect();
        assert_eq!(out.samples, music_only, "the music leg alone, at 0.5");
        // The empty name is the default bus — the seam refuses it.
        assert!(!app.set_audio_bus_gain("", 0.1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Block 72 — the NIS mixes ride the `nis` bus (the real
    /// NIS_Player set `[nis, master, dialog]`): the folded mix spawns
    /// on it, the bus gain shapes ONLY it (bit-exact against the
    /// voice's own samples), and the seam round-trips.
    #[test]
    fn nis_mixes_ride_the_nis_bus() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nisbus-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        app.play_nis_mix("mnis5_2_1", 1.0).expect("the mix plays");
        let nis_id = app
            .audio
            .mixer_ref()
            .bus_id("nis")
            .expect("the nis bus exists");
        assert_eq!(
            app.audio.mixer_ref().voice(0).unwrap().bus,
            Some(nis_id),
            "the NIS mix rides the nis bus"
        );
        assert_eq!(app.audio_bus_gain("nis"), Some(1.0));
        // The folded mix's own samples, halved by the bus gain —
        // bit-exact (the fold itself is pinned by the block-67 suite).
        let s = app.audio.mixer_ref().voice(0).unwrap().samples.clone();
        app.set_audio_bus_gain("nis", 0.5);
        let out = app.audio.mixer().tick(16, 2);
        let expected: Vec<i16> = (0..32)
            .map(|j| (s[j] as f32 * 0.5).clamp(-32768.0, 32767.0) as i16)
            .collect();
        assert_eq!(out.samples, expected, "the nis bus gain shapes only the mix");
        // The round-trip seam.
        assert_eq!(app.audio_bus_gain("nis"), Some(0.5));
        assert_eq!(app.audio_bus_gain("never-created"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The world bed on a serving-less archive: the chain resolves
    /// to the PROVEN clip name, the spawn fails cleanly, the state
    /// stays consistent (tracked, served-by-silence).
    #[test]
    fn free_roam_degrades_to_tracked_silence_on_a_placeholder_archive() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-freeroam-ph-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("00audio.rcf"), b"placeholder archive").unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_ambience.p3d"), "audio\\ambience.p3d")
            .unwrap();

        let err = app.enter_free_roam(1.0).unwrap_err();
        assert!(err.contains("ambience_baked_18ch"), "{err}");
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::FreeRoam);
        assert!(!app.mission().pending(), "served — by silence");
        assert!(!app.world_bed_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        // The leave path over the same archive: a clean Ok(0) (the
        // bed was already the served-by-silence state).
        assert_eq!(app.leave_mission(1.0).unwrap(), 0, "not in a mission");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 69: the NIS trigger system drives the live seams
    // ------------------------------------------------------------------

    /// The full NIS-trigger lifecycle, device-free and END TO END
    /// REAL: the trigger validates the object against the REAL
    /// boot_strap graph, the mix descriptor's REAL clip (the block-64
    /// mnis_5_2_1 mix member, served from a synthesized 01audio.rcf)
    /// spawns through the multi-channel fold into a TAGGED voice, the
    /// request is consumed, and `stop_nis` cuts unit AND state
    /// together.
    #[test]
    fn nis_trigger_drives_the_live_seam_end_to_end_real() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-trigger-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // Boot state: idle — nothing plays until the trigger fires.
        assert!(!app.nis_active());
        assert!(!app.nis_mix_active());
        assert!(!app.nis_system().pending());

        // The trigger serves the REAL mix: object → descriptor →
        // shard member → folded stereo TAGGED voice.
        let frames = app.play_nis("mnis5_2_1", 1.0).expect("the mix plays");
        assert!(frames > 0, "the REAL mix spawned {frames} frame(s)");
        assert!(app.nis_active(), "the trigger state owns the cutscene");
        assert_eq!(app.nis_system().active(), Some("mnis5_2_1"));
        assert!(!app.nis_system().pending(), "the request was consumed");
        assert!(app.nis_mix_active(), "the audio unit is tracked");
        assert_eq!(app.audio.mixer_ref().len(), 1, "exactly one voice");
        let voice = app.audio.mixer_ref().voice(0).unwrap();
        assert_eq!(voice.channels, 2, "the folded stereo unit");
        assert_eq!(voice.frame_count(), frames);
        assert!(voice.tag.is_some());

        // stop_nis: unit AND state together; idempotent.
        assert_eq!(app.stop_nis(), 1, "one voice cut");
        assert!(!app.nis_active());
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.stop_nis(), 0, "idempotent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// THE SERVABILITY CENSUS through the app seam (PROVEN, this
    /// block's empirical work): all 46 REAL NIS objects pass the
    /// trigger; 43 of their mix clips ship in the block-63 shard
    /// index; exactly 3 do not — the `nis0-3a/4/5_mix.wav` intro
    /// mixes (the block-56 "9 event-driven" note was an imprecise
    /// record) — and those 3 degrade at the shard boundary with a
    /// clean Err that names the missing clip, state served by
    /// silence, the previous unit untouched.
    #[test]
    fn nis_trigger_census_and_the_unshipped_intro_mixes_degrade_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-census-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01audio.rcf"), b"placeholder").unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // The census: 46 NIS_Player patches, each referencing exactly
        // ONE mix clip; every object passes the trigger's validation.
        let nis_objects: Vec<String> = app
            .music_graph
            .patches()
            .filter(|(_, p)| p.class == "NIS_Player")
            .map(|(name, _)| name.to_string())
            .collect();
        assert_eq!(nis_objects.len(), 46, "the block-56/66 census");
        for object in &nis_objects {
            app.nis
                .start(&app.music_graph, object)
                .unwrap_or_else(|e| panic!("{object}: {e}"));
            app.nis.stop();
        }
        assert!(!app.nis_active(), "the census leaves no cutscene active");

        // The unshipped intro mixes: the reference is REAL (the patch
        // exists, the clip name is the diagnostic), the archive does
        // not carry it — clean Err naming the clip, state moved and
        // served, nothing playing.
        let err = app.play_nis("nis0-3a", 1.0).unwrap_err();
        assert!(err.contains("nis0-3a_mix.wav"), "{err}");
        assert!(err.contains("every clip failed"), "{err}");
        assert!(app.nis_active(), "the trigger state is the truth");
        assert_eq!(app.nis_system().active(), Some("nis0-3a"));
        assert!(!app.nis_system().pending(), "served — by silence");
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert_eq!(app.stop_nis(), 0, "nothing to cut");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The trigger is FAIL-CLOSED (unknown object / non-NIS_Player
    /// patch: clean Err, state AND audio untouched) and the modal cut
    /// fires on SUCCESS only: a spawn failure moves the TRIGGER state
    /// (the cutscene is what the game asked for — served, by silence)
    /// while the OLD audio unit keeps playing, tracked, until the
    /// next successful serve or the stop hook.
    #[test]
    fn nis_trigger_is_fail_closed_and_keeps_the_old_unit_on_spawn_failure() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-fail-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // Unknown object: Err BEFORE any state or audio change.
        let err = app.play_nis("mnis9_9_9", 1.0).unwrap_err();
        assert!(err.contains("no patch"), "{err}");
        assert!(!app.nis_active());
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        // A non-NIS patch (the frontend bed): refused — the trigger
        // only fires cutscenes.
        let err = app.play_nis("fe_music", 1.0).unwrap_err();
        assert!(err.contains("not an NIS_Player"), "{err}");
        assert!(!app.nis_active());

        // The REAL mix plays.
        app.play_nis("mnis5_2_1", 1.0).expect("the mix plays");
        let old_tag = app.audio.mixer_ref().voice(0).unwrap().tag;

        // A cutscene whose mix member the archive cannot serve: the
        // spawn fails cleanly (Err), the OLD unit keeps playing AND
        // tracked, the TRIGGER state moved to the new cutscene and
        // was consumed (served, by silence — the consistency
        // contract).
        let err = app.play_nis("mb_3_1_1", 1.0).unwrap_err();
        assert!(err.contains("mb_3_1_1"), "{err}");
        assert!(err.contains("every clip failed"), "{err}");
        assert!(app.nis_active(), "the trigger state is the truth");
        assert_eq!(app.nis_system().active(), Some("mb_3_1_1"));
        assert!(!app.nis_system().pending(), "served — by silence");
        assert!(app.nis_mix_active(), "the old unit still runs");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the old voice, kept");
        assert_eq!(app.audio.mixer_ref().voice(0).unwrap().tag, old_tag);

        // The stop hook cuts the old unit and clears the state.
        assert_eq!(app.stop_nis(), 1);
        assert!(!app.nis_active());
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The MOVIE leg: the externally-fed name resolves against the
    /// USER'S OWN archives through the PROVEN finder (a REAL
    /// movies.rcf synthesized around the real 736-B `NIS_2_4_FMV`
    /// Bink head), the verdict is logged, the state carries the name,
    /// and a miss degrades to audio-only — never an `Err`.
    #[test]
    fn nis_trigger_movie_leg_resolves_the_users_archive_or_degrades() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-movie-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        // The REAL Bink head of the named movie (block-60 fixture),
        // shipped as the named member of a REAL-shaped movies.rcf.
        std::fs::write(
            dir.join("movies.rcf"),
            synthesize_named_archive(&[(
                "movies\\NIS_2_4_FMV.bik",
                bank_fixture("movies_bik_04b837ad_head736.bin"),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        // Pre-check: the PROVEN finder resolves the movie from the
        // user's own (synthesized) archive — the fixture serves it.
        assert!(
            crate::movie::find_movie_by_name(&set.rcf_archives, "NIS_2_4_FMV").is_some(),
            "the real head must resolve by name"
        );
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // The full two-leg serve: the movie resolves (logged), the
        // mix plays REAL frames, the state carries the fed name.
        let frames = app
            .play_nis_with_movie("mnis5_2_1", "NIS_2_4_FMV", 1.0)
            .expect("the cutscene plays");
        assert!(frames > 0);
        assert!(app.nis_active());
        assert_eq!(app.nis_system().movie(), Some("NIS_2_4_FMV"));
        assert!(!app.nis_system().pending(), "served");
        assert_eq!(app.audio.mixer_ref().len(), 1);

        // A name the archives cannot serve: audio-only degrade (the
        // audio and video legs are independent systems) — Ok, the
        // state records what was fed, the new unit cut the old one.
        let frames2 = app
            .play_nis_with_movie("mnis5_2_1", "Not_A_Movie", 1.0)
            .expect("audio-only degrade");
        assert!(frames2 > 0);
        assert_eq!(app.nis_system().movie(), Some("Not_A_Movie"));
        assert_eq!(app.audio.mixer_ref().len(), 1, "one unit (the new one)");

        // The stop hook clears unit, state AND the fed movie.
        assert_eq!(app.stop_nis(), 1);
        assert!(!app.nis_active());
        assert!(app.nis_system().movie().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 71: the MID-GAMEPLAY NIS MOVIE — the picture leg
    // ------------------------------------------------------------------

    /// Craft a bik from a REAL head + REAL frame spans — byte-for-byte
    /// the proven surgery `movie.rs`'s tests use (frame count, largest
    /// frame + copy, stored file size, the 44+12·tracks head truncation,
    /// the frame table with the keyframe bit on span 0, the spans).
    fn craft_bik(head: &[u8], spans: &[&[u8]]) -> Vec<u8> {
        let tracks = u32::from_le_bytes([head[40], head[41], head[42], head[43]]) as usize;
        let head_len = 44 + 12 * tracks;
        let mut out = head[..head_len].to_vec();
        let largest = spans.iter().map(|s| s.len()).max().unwrap() as u32;
        out[8..12].copy_from_slice(&(spans.len() as u32).to_le_bytes());
        out[12..16].copy_from_slice(&largest.to_le_bytes());
        out[16..20].copy_from_slice(&(spans.len() as u32).to_le_bytes());
        let table_len = 4 * (spans.len() + 1);
        let mut total = (head_len + table_len) as u64;
        for s in spans {
            total += s.len() as u64;
        }
        out[4..8].copy_from_slice(&((total - 8) as u32).to_le_bytes());
        let mut off = (head_len + table_len) as u64;
        for (i, s) in spans.iter().enumerate() {
            let entry = if i == 0 { off | 1 } else { off };
            out.extend_from_slice(&(entry as u32).to_le_bytes());
            off += s.len() as u64;
        }
        out.extend_from_slice(&(total as u32).to_le_bytes());
        for s in spans {
            out.extend_from_slice(s);
        }
        assert_eq!(out.len() as u64, total);
        out
    }

    /// The intro's REAL head + its REAL frame-1 span as a one-frame bik
    /// member (1280×544, stereo track 0, 3840 f32 → the s16 ring) — the
    /// exact bytes `movie.rs`'s walk test decodes.
    fn real_one_frame_movie() -> Vec<u8> {
        let head = bank_fixture("movies_bik_1e218528_head22980.bin");
        let s1 = bank_fixture("movies_bik_1e218528_frame1_7644.bin");
        craft_bik(&head, &[&s1])
    }

    /// The picture leg, device-free and END TO END REAL: the cutscene's
    /// movie resolves from a REAL-shaped movies.rcf around the REAL
    /// one-frame intro bik, its streaming player opens with the trigger,
    /// the device-free step machine decodes the REAL frame (RGBA size +
    /// track-0 s16 ring), paces, ENDS — and the picture ending ends the
    /// CUTSCENE through the deferred stop (state + mix through the ONE
    /// cleanup path).
    #[test]
    fn nis_movie_leg_plays_a_real_movie_and_the_picture_ends_the_cutscene() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-mov-e2e-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        std::fs::write(
            dir.join("movies.rcf"),
            synthesize_named_archive(&[(
                "movies\\NIS_2_4_FMV.bik",
                real_one_frame_movie(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // The trigger: the mix plays REAL frames AND the picture opens.
        assert!(!app.nis_movie_active());
        let frames = app
            .play_nis_with_movie("mnis5_2_1", "NIS_2_4_FMV", 1.0)
            .expect("the cutscene plays");
        assert!(frames > 0, "the mix spawned {frames} frame(s)");
        assert!(app.nis_active());
        assert!(app.nis_movie_active(), "the resolved movie opened its player");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the mix voice runs");
        let (w, h) = {
            let p = app.nis_movie.as_ref().unwrap();
            (p.width(), p.height())
        };
        assert_eq!((w, h), (1280, 544), "the REAL intro frame's size");

        // Step 1 — the first advance decodes the REAL frame: Present.
        let t0 = std::time::Instant::now();
        let step = app.step_nis_movie(t0);
        assert_eq!(step, NisMovieStep::Present);
        {
            let p = app.nis_movie.as_ref().unwrap();
            assert_eq!(p.frames_done(), 1);
            assert_eq!(p.rgba().len(), 1280 * 544 * 4, "the decoded RGBA is real");
            assert_eq!(
                p.ring_handle().lock().unwrap().produced(),
                3_840,
                "frame 1's track-0 f32 count → s16 written into the movie ring (produced — the race-free write-side counter; a live device edge may drain `buffered()` before this assert runs)"
            );
        }

        // Step 2 — same instant: not due (PTS ≈ 33 ms) → Holding, the
        // picture stays alive (the loop re-presents the last frame).
        let step = app.step_nis_movie(t0);
        assert_eq!(step, NisMovieStep::Holding);
        assert!(app.nis_movie_active());

        // Step 3 — past the last frame's PTS: the picture ENDS.  The
        // slots drop device-free, the cutscene stop DEFERS.
        let step = app.step_nis_movie(t0 + std::time::Duration::from_millis(40));
        assert_eq!(step, NisMovieStep::Finished);
        assert!(!app.nis_movie_active(), "the picture dropped with the end");
        assert!(app.pending_nis_stop, "the stop is deferred to the tail");
        assert!(app.nis_active(), "the tail has not run yet");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the mix still runs");

        // The tail (what window_event's post-borrow flush does): ONE
        // cleanup path — state + mix (the picture is already gone).
        app.pending_nis_stop = false;
        assert_eq!(app.stop_nis(), 1, "the mix voice cuts with the picture");
        assert!(!app.nis_active());
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0);
        assert!(!app.nis_movie_active());

        // A finished picture steps Idle — the world draw takes over.
        assert_eq!(app.step_nis_movie(t0), NisMovieStep::Idle);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The picture leg FOLLOWS THE TRIGGER STATE: a clean Err (unknown
    /// object — the state did not move) leaves the running picture
    /// untouched; a resolution miss (audio-only) drops the previous
    /// picture modally; a movie whose member refuses to open degrades
    /// to audio-only with the cutscene still up.
    #[test]
    fn nis_movie_leg_degrades_and_follows_the_trigger_state() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-mov-deg-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        std::fs::write(
            dir.join("movies.rcf"),
            synthesize_named_archive(&[(
                "movies\\NIS_2_4_FMV.bik",
                real_one_frame_movie(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // 1. The movie cutscene opens its picture.
        app.play_nis_with_movie("mnis5_2_1", "NIS_2_4_FMV", 1.0)
            .expect("the cutscene plays");
        assert!(app.nis_movie_active());

        // 2. An UNKNOWN object is a clean Err — the trigger state did
        //    NOT move, so the running picture is untouched.
        let err = app
            .play_nis_with_movie("no_such_nis", "NIS_2_4_FMV", 1.0)
            .unwrap_err();
        assert!(err.contains("no_such_nis"), "{err}");
        assert!(app.nis_active(), "the first cutscene still owns the state");
        assert_eq!(app.nis_system().active(), Some("mnis5_2_1"));
        assert!(app.nis_movie_active(), "the picture followed the state (untouched)");
        assert_eq!(app.audio.mixer_ref().len(), 1, "the old mix kept playing");

        // 3. A resolution MISS (audio-only) — Ok, the state moved, the
        //    previous picture dies with its cutscene (modal), no new
        //    picture opens.
        let frames = app
            .play_nis_with_movie("mnis5_2_1", "Not_A_Movie", 1.0)
            .expect("audio-only degrade");
        assert!(frames > 0);
        assert!(app.nis_active());
        assert!(!app.nis_movie_active(), "the miss is audio-only — no picture");
        assert!(!app.pending_nis_stop, "no picture end is pending");
        assert_eq!(app.nis_system().movie(), Some("Not_A_Movie"));

        // 4. A movie member that refuses to OPEN (the 736-B head has no
        //    decodable frame table) — the cutscene still plays, the
        //    degrade is logged, nothing pending.
        std::fs::write(
            dir.join("movies2.rcf"),
            synthesize_named_archive(&[(
                "movies\\HEAD_ONLY.bik",
                bank_fixture("movies_bik_04b837ad_head736.bin"),
            )]),
        )
        .unwrap();
        // Re-scan so the new archive is discovered (the loader re-scans
        // on resume; the test mirrors it).
        let set2 = crate::game_files::scan_folder(&dir).unwrap();
        app.state = AppState::Ready(set2);
        let frames2 = app
            .play_nis_with_movie("mnis5_2_1", "HEAD_ONLY", 1.0)
            .expect("the head resolves; the open degrades");
        assert!(frames2 > 0);
        assert!(app.nis_active());
        assert!(!app.nis_movie_active(), "an unopenable member is audio-only");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Any input skips a playing NIS movie AND its whole cutscene
    /// (picture + mix + state through the ONE stop path) — and the
    /// skip is idempotent, a no-op with no movie anywhere.
    #[test]
    fn nis_movie_skip_ends_the_whole_cutscene_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-mov-skip-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        std::fs::write(
            dir.join("movies.rcf"),
            synthesize_named_archive(&[(
                "movies\\NIS_2_4_FMV.bik",
                real_one_frame_movie(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        // A skip with NOTHING playing is a no-op (gameplay input is
        // unaffected) — and never panics.
        app.skip_boot_movie();
        assert!(!app.nis_active() && !app.nis_movie_active());

        app.play_nis_with_movie("mnis5_2_1", "NIS_2_4_FMV", 1.0)
            .expect("the cutscene plays");
        assert!(app.nis_movie_active());
        assert_eq!(app.audio.mixer_ref().len(), 1);

        // The skip: picture, mix unit and trigger state end together.
        app.skip_boot_movie();
        assert!(!app.nis_movie_active(), "the picture dropped");
        assert!(!app.nis_active(), "the state cleared");
        assert!(!app.nis_mix_active());
        assert_eq!(app.audio.mixer_ref().len(), 0, "the mix voice cut");
        assert!(!app.pending_nis_stop, "nothing left to defer");

        // Idempotent: a second skip is a no-op.
        app.skip_boot_movie();
        assert_eq!(app.audio.mixer_ref().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The picture leg's audio DEVICE edge (feature `audio-cpal`): the
    /// edge opens over the player's ring with the picture and dies with
    /// the cutscene (skip); the tail-drain policy never cuts a LIVE
    /// picture (underrun-safe — the boot edge's proven contract).
    #[cfg(feature = "audio-cpal")]
    #[test]
    fn nis_movie_audio_edge_opens_with_the_picture_and_cuts_with_the_cutscene() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-nis-mov-edge-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01audio.rcf"),
            synthesize_named_archive(&[(
                "audio\\english\\AudioFile\\mnis_5_2_1_mix.p3d",
                real_nis_mix_member(),
            )]),
        )
        .unwrap();
        std::fs::write(
            dir.join("movies.rcf"),
            synthesize_named_archive(&[(
                "movies\\NIS_2_4_FMV.bik",
                real_one_frame_movie(),
            )]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();

        app.play_nis_with_movie("mnis5_2_1", "NIS_2_4_FMV", 1.0)
            .expect("the cutscene plays");
        assert!(app.nis_movie_active());
        let opened = app.nis_movie_audio.is_some();
        if opened {
            // The device-edge close policy never fires while the
            // picture is alive (whatever the ring's fill state).
            app.stop_nis_movie_audio_when_drained();
            assert!(
                app.nis_movie_audio.is_some(),
                "a live picture keeps its device edge (underrun-safe)"
            );
        }

        // The skip cuts whatever the device granted.
        app.skip_boot_movie();
        assert!(app.nis_movie_audio.is_none());
        assert!(!app.nis_movie_active());
        // And the drain check on a dead cutscene is a clean no-op.
        app.stop_nis_movie_audio_when_drained();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // Block 74: the audio-seam DRIVER (snd_SetMission /
    // snd_SetFreeRoamMission → the real serve legs)
    // ------------------------------------------------------------------

    /// The driver's failure contract: an empty batch is a no-op and
    /// a failed request (unknown mission) is CAPTURED, not fatal —
    /// the app state stays consistent and the batch continues.
    #[test]
    fn audio_seam_driver_noops_and_captures_failures() {
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-seamfail-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e02_music.p3d"), "audio\\e02_music.p3d")
            .unwrap();

        // Empty batch: a pure no-op.
        let out = app.apply_audio_seam(&[], 1.0);
        assert_eq!(out, AudioSeamApply::default());
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::Silent);
        assert_eq!(app.audio.mixer_ref().len(), 0);

        // An unknown mission: captured per-request, batch continues,
        // state consistent (the DESIGN cut-first serve already ran —
        // nothing was playing, nothing is playing).
        let reqs = vec![
            prototype_engine::AudioSeamRequest::SetMission {
                mission: "not-a-mission".into(),
            },
            prototype_engine::AudioSeamRequest::SetFreeRoamMission { mission: None },
        ];
        let out = app.apply_audio_seam(&reqs, 1.0);
        assert_eq!(out.applied, 1, "only the free-roam leg applied");
        assert_eq!(out.failures.len(), 1);
        assert_eq!(
            out.failures[0].0,
            prototype_engine::SND_SET_MISSION,
            "the failure names its native"
        );
        assert!(
            out.failures[0].1.contains("not-a-mission"),
            "the diagnostic carries the mission id: {}",
            out.failures[0].1
        );
        // The free-roam leg still served (tracked silence — no
        // ambience bank in this graph).
        assert_eq!(app.mission().phase(), crate::mission::MissionPhase::FreeRoam);
        assert_eq!(app.audio.mixer_ref().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// THE BLOCK-74 E2E, all real: the REAL frevents.lua corpus runs
    /// on the script host that now carries the snd natives (zero
    /// requests from the corpus itself — block 73's pinned-empty
    /// intersection, re-pinned through the app path), the natives are
    /// driven THROUGH the VM exactly the way the engine's own C++
    /// subsystems historically drove them, the typed requests cross
    /// into the app, and each one lands on its REAL serve leg — the
    /// mission stem on the `music` bus, the ambience bank's PROVEN
    /// world bed on the `amb` bus — with last-write-wins semantics.
    #[test]
    fn snd_call_through_drives_the_real_serve_paths_end_to_end() {
        use prototype_engine::{ScriptedFreeRoam, SND_SET_FREE_ROAM_MISSION, SND_SET_MISSION};
        use prototype_lua::vm::Value;

        let lua_str = |s: &str| Value::Str(std::rc::Rc::from(s.as_bytes()));

        // ---- 1. The REAL corpus on the REAL host --------------------
        let frevents = bank_fixture("frevents.lua");
        let f = prototype_lua::Lua51File::parse(&frevents).unwrap();
        let mut fre = ScriptedFreeRoam::new(&f).expect("the corpus runs");
        assert!(
            fre.audio_seam_requests().unwrap().is_empty(),
            "the corpus never drives the audio seam (PROVEN, block 73)"
        );
        assert_eq!(fre.system().events().len(), 60, "the corpus flow intact");

        // ---- 2. The natives, driven THROUGH the VM ------------------
        fre.call_global(SND_SET_MISSION, &[lua_str("e02m02")])
            .expect("snd_SetMission is callable on the corpus host");
        fre.call_global(SND_SET_FREE_ROAM_MISSION, &[lua_str("freKill")])
            .expect("snd_SetFreeRoamMission is callable on the corpus host");
        let reqs = fre.audio_seam_requests().expect("args are valid");
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].native_name(), SND_SET_MISSION);
        assert_eq!(reqs[0].mission(), Some("e02m02"));
        assert_eq!(reqs[1].native_name(), SND_SET_FREE_ROAM_MISSION);

        // ---- 3. The REAL app: real graph, real banks ----------------
        let (member, _expected) =
            synth_radp_member("ambience_baked_18ch", 18, 32_000, 3, &[100, 200, 30_000]);
        let dir = std::env::temp_dir().join(format!(
            "prototype-rs-app-seam-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("00audio.rcf"),
            synthesize_named_archive(&[
                (
                    "audio\\english\\AudioFile\\ambience_baked_18ch.p3d",
                    member,
                ),
                (
                    "audio\\english\\AudioFile\\e02m02_ambient.p3d",
                    real_ambient_bed_member(),
                ),
            ]),
        )
        .unwrap();
        let set = crate::game_files::scan_folder(&dir).unwrap();
        let mut app = App::with_state(dir.clone(), AppState::Ready(set));
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_ambience.p3d"), "audio\\ambience.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("boot_strap.p3d"), "audio\\boot_strap.p3d")
            .unwrap();
        app.music_graph
            .merge_bank_bytes(&bank_fixture("bank_e02_music.p3d"), "audio\\e02_music.p3d")
            .unwrap();

        // ---- 4. The call-through, both legs -------------------------
        let out = app.apply_audio_seam(&reqs, 1.0);
        assert_eq!(out.applied, 2, "both requests drove a serve path");
        assert!(out.failures.is_empty(), "{out:?}");
        assert!(out.frames > 0, "the stem AND the bed spawned frames");
        // LAST-WRITE-WINS: the free-roam request came second, so the
        // WORLD BED owns the audible channel and the mission stem is
        // cut — the same contract the direct seams have.
        assert_eq!(
            app.mission().phase(),
            crate::mission::MissionPhase::FreeRoam
        );
        assert!(app.world_bed_active());
        assert_eq!(app.music_unit_tag, None, "the mission stem was cut");
        assert_eq!(app.audio.mixer_ref().len(), 1, "exactly one unit");
        let (bus, tag, loop_voice, channels) = {
            let v = app.audio.mixer_ref().voice(0).unwrap();
            (v.bus, v.tag, v.loop_voice, v.channels)
        };
        assert_eq!(
            bus.map(|id| app.audio.mixer_ref().bus_name(id).unwrap().to_string()),
            Some("amb".to_string()),
            "the world-bed leg rides the amb bus (block 72 routing, unchanged)"
        );
        assert!(loop_voice, "the PROVEN loop prop reached the voice");
        assert_eq!(channels, 2, "the 18-stream fold is the stereo unit");
        assert_eq!(
            app.ambience_unit_tag, tag,
            "the bed tag is tracked for the lifecycle"
        );

        // ---- 5. A THIRD request through the same host: the mission
        //         leg takes the channel back (the bed is cut) --------
        fre.call_global(SND_SET_MISSION, &[lua_str("e02m02")])
            .expect("the native is callable again");
        let reqs = fre.audio_seam_requests().expect("args are valid");
        assert_eq!(reqs.len(), 3);
        let out = app.apply_audio_seam(&reqs[2..], 1.0);
        assert_eq!(out.applied, 1);
        assert!(out.failures.is_empty(), "{out:?}");
        assert!(out.frames > 0, "the stem plays");
        assert_eq!(
            app.mission().phase(),
            crate::mission::MissionPhase::InMission
        );
        assert_eq!(app.mission().mission(), Some("e02m02"));
        assert!(!app.world_bed_active(), "the bed was cut by the serve");
        assert_eq!(app.audio.mixer_ref().len(), 1);
        let (bus, tag) = {
            let v = app.audio.mixer_ref().voice(0).unwrap();
            (v.bus, v.tag)
        };
        assert_eq!(
            bus.map(|id| app.audio.mixer_ref().bus_name(id).unwrap().to_string()),
            Some("music".to_string()),
            "the mission leg rides the music bus (block 72 routing, unchanged)"
        );
        assert_eq!(app.music_unit_tag, tag, "the music unit is tracked");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stick_axis_maps_up_right_and_clamps_diagonals() {
        let origin = (200.0, 800.0);
        // Straight up by one radius → full forward.
        assert_eq!(stick_axis(origin, (200.0, 630.0)), (0.0, 1.0));
        // Straight right → full strafe.
        assert_eq!(stick_axis(origin, (370.0, 800.0)), (1.0, 0.0));
        // Half travel → half axis (a walk, not a run).
        let (x, y) = stick_axis(origin, (200.0, 715.0));
        assert!(x.abs() < 1e-6 && (y - 0.5).abs() < 1e-6, "{x},{y}");
        // A diagonal beyond the radius is clamped to unit length.
        let (x, y) = stick_axis(origin, (370.0, 630.0));
        assert!((x * x + y * y - 1.0).abs() < 1e-5, "{x},{y}");
        // Tiny movement stays tiny (the dead zone is applied later).
        let (x, y) = stick_axis(origin, (204.0, 796.0));
        assert!(x > 0.0 && x < 0.05 && y > 0.0 && y < 0.05);
    }
    /// Block 94: the menu shell's settings map onto real engine state.
    #[test]
    fn ui_state_cycles_look_speed_and_hud_alpha() {
        let mut s = UiState::default();
        assert!(!s.open);
        assert_eq!(s.pixels_per_radian(), 900.0);
        s.apply(prototype_render::ui::UiAction::CycleLookSensitivity);
        assert_eq!(s.pixels_per_radian(), 600.0);
        s.apply(prototype_render::ui::UiAction::CycleLookSensitivity);
        assert_eq!(s.pixels_per_radian(), 1800.0);
        s.apply(prototype_render::ui::UiAction::CycleLookSensitivity);
        assert_eq!(s.pixels_per_radian(), 900.0);
        // HUD opacity: 1.0 -> 0.7 -> 0.4 -> 1.0.
        assert_eq!(s.hud_alpha, 1.0);
        s.apply(prototype_render::ui::UiAction::CycleHudAlpha);
        assert_eq!(s.hud_alpha, 0.7);
        s.apply(prototype_render::ui::UiAction::CycleHudAlpha);
        assert_eq!(s.hud_alpha, 0.4);
        s.apply(prototype_render::ui::UiAction::CycleHudAlpha);
        assert_eq!(s.hud_alpha, 1.0);
        // Opening resets to the root page; closing hides.
        s.apply(prototype_render::ui::UiAction::PageAbout);
        assert_eq!(s.page, prototype_render::ui::UiPage::About);
        s.apply(prototype_render::ui::UiAction::OpenMenu);
        assert!(s.open);
        assert_eq!(s.page, prototype_render::ui::UiPage::Root);
        s.apply(prototype_render::ui::UiAction::CloseMenu);
        assert!(!s.open);
    }


    /// P1-33: the retail boot/startup sequence drives Screen::Boot from
    /// `protolegalscreen.gfx` through the logos Bink movie and the
    /// autosave warning modal into `protomainmenu` (`Screen::Menu`),
    /// including every skip transition and the deferred cleanup.
    #[test]
    fn boot_sequence_skips_from_legal_to_main_menu() {
        let art = PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
        let movies = PathBuf::from("/storage/emulated/0/Antigem/movies.rcf");
        if !art.is_file() || !movies.is_file() {
            eprintln!("skipping: no retail art.rcf / movies.rcf on this machine");
            return;
        }
        let set = GameFileSet {
            rcf_archives: vec![art, movies],
            ..Default::default()
        };
        let mut app = App::with_state(
            PathBuf::from("/storage/emulated/0/Antigem"),
            AppState::Ready(set),
        );
        let mut fe = crate::frontend::FrontEnd::load(match &app.state {
            AppState::Ready(set) => &set.rcf_archives,
            _ => unreachable!(),
        })
        .expect("front-end loads");
        fe.open_boot().expect("boot screens decode");
        app.frontend = Some(fe);
        app.screen = crate::frontend::Screen::Boot;

        let t0 = Instant::now();
        app.step_boot(t0);
        assert_eq!(app.screen, crate::frontend::Screen::Boot);
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::Legal)
        );
        let legal = app
            .frontend
            .as_mut()
            .unwrap()
            .boot_frame(1280.0, 720.0)
            .expect("legal frame paints");
        assert!(!legal.verts.is_empty());

        // Legal -> Logos (skip).  Next boot step opens the real Bink logos
        // movie out of movies.rcf.
        app.handle_boot_confirm();
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::Logos)
        );
        app.boot_last_tick = Some(t0);
        app.step_boot(t0);
        assert!(app.movie.is_some(), "logos Bink opened");
        assert_eq!(app.boot_movie_kind, Some(BootMovieKind::Logos));

        // Logos skip -> StartIntro; the movie + GPU state are released.
        app.handle_boot_confirm();
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::StartIntro)
        );
        assert!(app.movie.is_none());
        assert!(app.movie_gpu.is_none());
        assert_eq!(app.boot_movie_kind, None);
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_ambient_mode(),
            crate::ambient::AmbientMode::Start
        );
        let start = app
            .frontend
            .as_mut()
            .unwrap()
            .boot_frame(1280.0, 720.0)
            .expect("start frame paints");
        assert!(!start.verts.is_empty());

        // Start confirm -> Darken + mcAutosave INTRO.
        app.handle_boot_confirm();
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::AutosaveIntro)
        );
        let mut t = t0;
        // Three 100 ms steps finish the 16-frame intro -> wait for $NEXT.
        for _ in 0..3 {
            app.boot_last_tick = Some(t);
            t += std::time::Duration::from_millis(100);
            app.step_boot(t);
        }
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::AutosaveWait)
        );
        let paint = app
            .frontend
            .as_ref()
            .unwrap()
            .boot
            .as_ref()
            .unwrap()
            .seq
            .start_paint()
            .unwrap();
        assert!(paint.show_autosave && paint.show_hint);
        let warning = app
            .frontend
            .as_mut()
            .unwrap()
            .boot_frame(1280.0, 720.0)
            .expect("warning frame paints");
        assert!(!warning.verts.is_empty());

        // Confirm the warning -> mcAutosave outro -> root Outro -> Done.
        app.handle_boot_confirm();
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::AutosaveOutro)
        );
        for _ in 0..2 {
            app.boot_last_tick = Some(t);
            t += std::time::Duration::from_millis(100);
            app.step_boot(t);
        }
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::Outro)
        );
        app.boot_last_tick = Some(t);
        t += std::time::Duration::from_millis(100);
        app.step_boot(t);
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::Done)
        );
        assert!(app.pending_boot_done);
        app.finish_boot();
        assert_eq!(app.screen, crate::frontend::Screen::Menu);
        assert!(app.movie.is_none());
        assert!(app.movie_gpu.is_none());
        assert_eq!(app.boot_movie_kind, None);
        assert!(app.menu_clock.is_none());
    }

    /// P1-33: the legal screen's natural 444-frame timeline reaches the
    /// logos stage, whose step opens the real Bink movie; a missing movie
    /// archive skips the stage instead of trapping on black.
    #[test]
    fn boot_legal_timeline_opens_logos_and_missing_movie_skips() {
        let art = PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
        let movies = PathBuf::from("/storage/emulated/0/Antigem/movies.rcf");
        if !art.is_file() {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        }
        let set = GameFileSet {
            rcf_archives: vec![art.clone()],
            ..Default::default()
        };
        let mut app = App::with_state(
            PathBuf::from("/storage/emulated/0/Antigem"),
            AppState::Ready(set),
        );
        let mut fe = crate::frontend::FrontEnd::load(&[art.clone()]).expect("front-end loads");
        fe.open_boot().expect("boot screens decode");
        // 444 frames @ 60 fps = 7.4 s on the legal screen.
        fe.boot_update(7.45);
        assert_eq!(fe.boot_stage(), Some(BootStage::Logos));
        app.frontend = Some(fe);
        app.screen = crate::frontend::Screen::Boot;
        let t0 = Instant::now();
        app.boot_last_tick = Some(t0);
        // Without movies.rcf the logos open fails and the stage is skipped
        // to protostart (never trapped on black).
        app.step_boot(t0);
        assert_eq!(
            app.frontend.as_ref().unwrap().boot_stage(),
            Some(BootStage::StartIntro)
        );
        assert!(app.movie.is_none());
        assert_eq!(app.boot_movie_kind, None);

        if movies.is_file() {
            let set = GameFileSet {
                rcf_archives: vec![art, movies],
                ..Default::default()
            };
            let mut app = App::with_state(
                PathBuf::from("/storage/emulated/0/Antigem"),
                AppState::Ready(set),
            );
            let mut fe = crate::frontend::FrontEnd::load(match &app.state {
                AppState::Ready(set) => &set.rcf_archives,
                _ => unreachable!(),
            })
            .expect("front-end loads");
            fe.open_boot().expect("boot screens decode");
            fe.boot_update(7.45);
            app.frontend = Some(fe);
            app.screen = crate::frontend::Screen::Boot;
            let t0 = Instant::now();
            app.boot_last_tick = Some(t0);
            app.step_boot(t0);
            assert_eq!(app.boot_movie_kind, Some(BootMovieKind::Logos));
            assert!(app.movie.is_some(), "real logos Bink opened");
            // Natural end routes to StartIntro and releases the movie.
            let ended = app
                .frontend
                .as_mut()
                .unwrap()
                .boot_movie_finished()
                .expect("boot loaded");
            assert_eq!(ended, (BootStage::Logos, BootStage::StartIntro));
            app.close_boot_movie();
            assert!(app.movie.is_none());
            assert_eq!(app.boot_movie_kind, None);
        }
    }


    /// P1-34: `NEW` is no longer blocked while the world-boot worker runs:
    /// Menu -> NEW cursor -> difficulty page -> confirm (`fe_PrepareGame` +
    /// `fe_StartGame`) -> shipped `protoloading.gfx` loading screen with a
    /// hint typing -> world ready + fade -> `Screen::Game`.
    #[test]
    fn new_game_flow_runs_through_the_loading_screen_into_the_game() {
        let art = PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
        if !art.is_file() {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        }
        let sidecar = art
            .parent()
            .unwrap()
            .join(".proto_rust_cache")
            .join("ui_difficulty.cfg");
        let before = std::fs::read(&sidecar).ok();

        let set = GameFileSet {
            rcf_archives: vec![art.clone()],
            ..Default::default()
        };
        let mut app = App::with_state(
            PathBuf::from("/storage/emulated/0/Antigem"),
            AppState::Ready(set),
        );
        let fe = crate::frontend::FrontEnd::load(&[art.clone()]).expect("front-end loads");
        app.frontend = Some(fe);
        app.screen = crate::frontend::Screen::Menu;

        // The two-stage NEW tap: first tap selects the row, second tap
        // pushes PROTO_SELECTDIFFICULTY (the world-boot guard is gone).
        let row = app
            .frontend
            .as_ref()
            .unwrap()
            .menu_rows
            .iter()
            .position(|(name, _)| *name == "New")
            .expect("NEW row in the shipped main menu");
        app.frontend.as_mut().unwrap().set_menu_selection(row);
        app.enter_page(crate::frontend::PageId::Difficulty);
        assert_eq!(
            app.screen,
            crate::frontend::Screen::Page(crate::frontend::PageId::Difficulty)
        );
        // The difficulty page opens focused on NORMAL (value 1).
        assert_eq!(app.frontend.as_ref().unwrap().page_selection(), 1);

        // Confirm -> fe_PrepareGame + fe_StartGame pushes protoloading.gfx.
        app.confirm_difficulty();
        assert_eq!(app.screen, crate::frontend::Screen::Loading);
        assert!(app.loading_clock.is_some());
        assert!(app.loading_cache.is_none());
        let lp = app
            .frontend
            .as_ref()
            .unwrap()
            .loading
            .as_ref()
            .expect("loading screen decoded");
        assert_eq!(lp.hints.len(), 64);
        assert!(lp.hints[3].contains("REGENERATION"));

        // The movie animates and starts typing a hint.
        let frame = app
            .frontend
            .as_ref()
            .unwrap()
            .loading_frame(1280.0, 720.0)
            .expect("loading frame paints");
        assert!(!frame.verts.is_empty());
        app.frontend.as_mut().unwrap().loading_advance(0.5);
        let (hint, width, _, _, exiting, ready) = app
            .frontend
            .as_ref()
            .unwrap()
            .loading_state()
            .expect("loading state");
        assert!(hint.is_some(), "ShowNext picked a hint");
        assert!(width > 0.0);
        assert!(!exiting && !ready);

        // World already booted (`world_boot == None`): the fade keeps the
        // loading screen up for the minimum duration before entering Game.
        let t0 = Instant::now();
        app.poll_loading_exit(t0);
        assert_eq!(app.screen, crate::frontend::Screen::Loading);
        let (_, _, _, _, exiting, ready) = app
            .frontend
            .as_ref()
            .unwrap()
            .loading_state()
            .unwrap();
        assert!(exiting && ready, "ReadyToExitLoadingScreen ran");
        app.poll_loading_exit(t0 + std::time::Duration::from_secs(1));
        assert_eq!(app.screen, crate::frontend::Screen::Game);
        assert!(app.loading_cache.is_none());
        assert!(app.loading_clock.is_none());
        assert!(app.loading_ready_at.is_none());

        // Restore the user's difficulty sidecar.
        match before {
            Some(bytes) => {
                let _ = std::fs::write(&sidecar, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&sidecar);
            }
        }
    }
}
