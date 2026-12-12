//! Host-side CPU render of the REAL skinned Alex at animation frames —
//! device-free visual evidence for the block-88/89 animation path.
//!
//! The projection is the exact [`Camera::view_projection`] the GPU path
//! uploads, so the upright character here also pins the Y-up NDC fix
//! (`perspective_rh_zo` must NOT negate Y).
//!
//! Run:
//!   cargo run -p prototype-android --example alex_anim_render

use prototype_math::Vec3;
use prototype_render::render_art_world_cpu::render_meshes_cpu;
use prototype_render::scene::{Camera, SceneMesh};
use prototype_video::png::png_encode_rgba;

const ART: &str = "/storage/emulated/0/Antigem/art.rcf";
const OUT: &str = "/storage/emulated/0/Antigem/catalogs/device";

fn pose_scenes(
    entries: &[prototype_android::meshes::SkinnedMeshEntry],
    track: &prototype_p3d::anim::AnimTrack,
    frame: f32,
) -> Vec<SceneMesh> {
    let mut out = Vec::new();
    for e in entries {
        if e.shape_name.contains("left_arm") {
            continue; // duplicate of the arms shape (see block 88 notes)
        }
        let rest = prototype_p3d::skin::rest_world_matrices(&e.skeleton);
        let posed = prototype_p3d::anim::pose_world_matrices_in_place(&e.skeleton, track, frame);
        let mats = prototype_p3d::skin::skin_matrices(&e.source.palette, &rest, &posed);
        let mut scene = e.mesh.clone();
        scene.positions = prototype_p3d::skin::skin_positions(&e.source, &mats);
        scene.normals = prototype_p3d::skin::skin_normals(&e.source, &mats);
        out.push(scene);
    }
    out
}

fn main() {
    let rep = prototype_android::meshes::load_skinned_character(
        [ART],
        prototype_android::meshes::ALEX_MEMBER_HASH,
        8,
    );
    let track = rep.animation.as_ref().expect("alex_loco_run_n");
    assert_eq!(track.name, "alex_loco_run_n");

    // The app's default follow camera at a 2712x1220 surface.
    let cam = Camera {
        eye: Vec3::new(0.0, 2.0, 5.0),
        target: Vec3::new(0.0, 1.0, 0.0),
        up: Vec3::UP,
        fov_y: 0.75,
        aspect: 2712.0 / 1220.0,
        near: 0.05,
        far: 100.0,
    };

    std::fs::create_dir_all(OUT).unwrap();
    for frame in [0.0f32, 4.5, 9.0] {
        let scenes = pose_scenes(&rep.meshes, track, frame);
        let refs: Vec<&SceneMesh> = scenes.iter().collect();
        let tex: Vec<Option<(&[u8], u32, u32)>> = scenes.iter().map(|_| None).collect();
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for sc in &scenes {
            for p in &sc.positions {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
        }
        println!("frame {frame}: posed bbox min {mn:?} max {mx:?}");
        let img = render_meshes_cpu(&refs, &tex, &cam, 960, 432, [90, 93, 99, 255]).unwrap();
        let path = format!("{OUT}/alex-follow-frame-{frame:.1}.png");
        std::fs::write(&path, png_encode_rgba(960, 432, &img.rgba).unwrap()).unwrap();
        println!(
            "{path}: tris {} clipped {} distinct {}",
            img.stats.triangles_drawn, img.stats.triangles_clipped, img.stats.distinct
        );
    }
}
