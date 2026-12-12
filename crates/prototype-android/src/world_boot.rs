//! Block 102: the world half of the boot as a WORKER-THREAD JOB.
//!
//! # Why this module exists
//!
//! Block 100 moved the world boot off the black-screen path: the shipped
//! menu is presented first, and the world half runs on the frame after
//! it.  That fixed the black screen but not the FREEZE: the world half
//! then ran on the event-loop (UI) thread for ~30 s on the phone
//! (measured boot, 2026-12-10: 4.9 s WGSL→naga parse for the world pair,
//! 18.7 s archive scan, 4.7 s skinned-character decode).  The menu was on
//! screen and dead — Android raised *"Prototype Rust isn't responding"*
//! whenever a touch arrived, and the queued tap was then swallowed by the
//! post-boot touch guard.
//!
//! Every second of that work is DEVICE-FREE or DEVICE-ONLY, neither of
//! which needs the frame thread:
//!
//! * the archive scan, the placement pairing and the skinned-character
//!   decode read the user's own files and return plain data;
//! * the world pair's WGSL parse ([`build_pipeline_modules`]) touches the
//!   `wgpu::Device` — which is `Send + Sync` — and nothing else (the
//!   window surface, the one piece that is not shareable, stays on the
//!   frame thread).
//!
//! So the job runs on its own thread and the frame loop POLLS it once per
//! frame.  The menu keeps drawing (and handling touches) the whole time.
//! The GPU resources that need the frame thread's `Renderer` (buffers,
//! textures, bind groups) are built when the job lands — measured at
//! under a second — in [`crate::app::App::apply_world_boot`].
//!
//! # Contract
//!
//! * One job per boot.  Nothing here is stateful across boots.
//! * A panicking or failed job sends `Err(String)`; the caller logs it and
//!   applies the EMPTY result, which is exactly the pre-existing
//!   "no world geometry" path (debug batches, HUD over the clear colour).
//! * The channel is bounded to ONE message: the job sends once and exits.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use prototype_render::shader::world::WorldPairPlan;
use prototype_render::wgpu_backend::wgpu;
use prototype_render::wgpu_backend::{build_pipeline_modules, PipelineModules};

use crate::meshes::{
    collect_meshes_near, collect_paired_meshes, load_skinned_character, MeshLoadReport,
    PairedMeshReport, SkinnedLoadReport, WorldScanReport,
};

/// Everything the worker needs.  All plain data + the shared device.
pub struct WorldBootRequest {
    /// Archives that can carry world data (`cells.rcf`, `art.rcf`).
    pub world_archives: Vec<PathBuf>,
    /// Every archive — the skinned character may live in any of them.
    pub all_archives: Vec<PathBuf>,
    /// The boot origin (the densest real cell).
    pub origin: [f32; 3],
    /// Mesh cap — the same constant the blocking boot used.
    pub mesh_cap: usize,
    /// Drawable-pair cap.
    pub pair_cap: usize,
    /// Local paired-mesh cap.
    pub paired_mesh_cap: usize,
    /// The player-character member hash.
    pub alex_hash: u32,
    /// The player-character mesh cap.
    pub alex_cap: usize,
    /// The DLL world pair plan (its WGSL is parsed on the worker).
    pub plan: Option<WorldPairPlan>,
    /// The surface format the pipeline will target (`None` disables the
    /// pipeline half — no renderer, no device).
    pub format: Option<wgpu::TextureFormat>,
    /// The shared wgpu device (`Renderer::device_handle`).
    pub device: Option<Arc<wgpu::Device>>,
}

/// What the frame thread receives.  Every field is plain data except the
/// parsed shader modules, which are `Send` handles.
pub struct WorldBootData {
    /// Decoded world-space meshes + the scan counters.
    pub scan: MeshLoadReport,
    /// The archive index (cells, kinds, placements, retained records).
    pub world: WorldScanReport,
    /// The drawable↔shape pairing over that index.
    pub pairs: prototype_p3d::world::PairReport,
    /// The LOCAL meshes decoded for the paired drawables.
    pub paired: PairedMeshReport,
    /// The skinned player character (+ its animation tracks).
    pub alex: SkinnedLoadReport,
    /// `Some(Ok(..))` = the world pair parsed; `Some(Err(..))` = the pair
    /// was rejected (the caller falls back to the frontend pipeline);
    /// `None` = no plan / no device.
    pub modules: Option<Result<PipelineModules, String>>,
    /// Measured world-shader parse cost (seconds).
    pub shader_seconds: f32,
    /// Measured archive-scan cost (seconds).
    pub scan_seconds: f32,
    /// Measured pairing + paired-mesh decode cost (seconds).
    pub paired_seconds: f32,
    /// Measured skinned-character decode cost (seconds).
    pub character_seconds: f32,
}

/// A running job: the receive end plus the wall clock the caller uses to
/// log how long the world took to arrive.
pub struct WorldBootJob {
    rx: Receiver<Result<WorldBootData, String>>,
    /// When the worker was spawned (used for the progress + total logs).
    pub started: Instant,
    /// Set once the caller has logged the first poll, so a long boot is
    /// visible in the log without spamming it.
    pub logged_waiting: bool,
}

/// The result of polling a running job.
pub enum WorldBootPoll {
    /// Still working.
    Pending,
    /// Finished — exactly once per job.
    Done(Result<WorldBootData, String>),
}

impl WorldBootJob {
    /// Non-blocking check; `Done` is returned exactly once.
    pub fn poll(&mut self) -> WorldBootPoll {
        match self.rx.try_recv() {
            Ok(r) => WorldBootPoll::Done(r),
            Err(TryRecvError::Empty) => WorldBootPoll::Pending,
            // The sender is gone without a message: the worker thread
            // died (panic before the send).  Fail closed, never hang.
            Err(TryRecvError::Disconnected) => WorldBootPoll::Done(Err(
                "worker exited without a result (panic?)".to_string(),
            )),
        }
    }
}

/// Spawn the world-boot worker.  Returns immediately; the caller polls.
pub fn spawn(req: WorldBootRequest) -> WorldBootJob {
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    let worker_tx = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("world-boot".to_string())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            let result = run(req);
            // A closed receiver means the app was torn down mid-boot;
            // dropping the data is the correct outcome.
            let _ = worker_tx.send(result);
        });
    if let Err(e) = spawned {
        log::warn!("world boot: could not spawn the worker ({e}) — nothing will stream");
        let _ = tx.send(Err(format!("spawn failed: {e}")));
    }
    WorldBootJob { rx, started, logged_waiting: false }
}

fn run(req: WorldBootRequest) -> Result<WorldBootData, String> {
    // 1. The world pair's WGSL parse.  On the phone this is the single
    //    most expensive device call of the boot (~5 s), and the generated
    //    fragment text is validated against the plans exactly as the
    //    blocking path did.
    let t_shader = Instant::now();
    let modules = match (&req.plan, &req.device, req.format) {
        (Some(plan), Some(device), Some(_format)) => {
            let fs_wgsl = prototype_render::shader::world::simple_shaded_fs(&plan.fs_wgsl);
            let vs_wgsl = prototype_render::shader::world::simple_shaded_vs(&plan.vs_wgsl);
            Some(
                build_pipeline_modules(
                    device,
                    "default (world)",
                    &vs_wgsl,
                    &fs_wgsl,
                    &plan.vertex_resources,
                    &plan.fragment_resources,
                )
                .map_err(|e| e.to_string()),
            )
        }
        _ => None,
    };
    let shader_seconds = t_shader.elapsed().as_secs_f32();

    // 2. The archive scan (the bulk of the boot): placement bboxes, the
    //    world index, and the world-space meshes near the boot origin.
    let t_scan = Instant::now();
    let (scan, world) = collect_meshes_near(
        &req.world_archives,
        req.origin,
        req.mesh_cap,
        prototype_p3d::world::ScanOptions {
            retain_objects: true,
            retain_shape_names: true,
            retain_node_transforms: true,
        },
    );
    let scan_seconds = t_scan.elapsed().as_secs_f32();

    // 3. Pair the retained drawables with their same-cell shapes, then
    //    decode the LOCAL meshes of the placeable pairs.
    let t_paired = Instant::now();
    let pairs = world.index.pair_drawables(req.pair_cap);
    let paired = collect_paired_meshes(
        &req.world_archives,
        &pairs.pairs,
        req.origin,
        req.paired_mesh_cap,
    );
    let paired_seconds = t_paired.elapsed().as_secs_f32();

    // 4. The player character (skinned member decode + animation tracks).
    let t_char = Instant::now();
    let alex = load_skinned_character(&req.all_archives, req.alex_hash, req.alex_cap);
    let character_seconds = t_char.elapsed().as_secs_f32();

    Ok(WorldBootData {
        scan,
        world,
        pairs,
        paired,
        alex,
        modules,
        shader_seconds,
        scan_seconds,
        paired_seconds,
        character_seconds,
    })
}
