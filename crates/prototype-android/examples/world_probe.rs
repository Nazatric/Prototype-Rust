use std::path::PathBuf;

const BOOT_ORIGIN: [f32; 3] = [-482.88, 15.03, 956.96];

fn main() {
    let mut archives: Vec<PathBuf> = std::fs::read_dir("/storage/emulated/0/Antigem")
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "rcf"))
        .collect();
    archives.sort();
    println!("archives: {}", archives.len());
    let (scan, world) = prototype_android::meshes::collect_meshes_near(
        &archives,
        BOOT_ORIGIN,
        128,
        prototype_p3d::world::ScanOptions {
            retain_objects: true,
            retain_shape_names: true,
            retain_node_transforms: true,
        },
    );
    println!(
        "meshes {} shapes {} world-space {} local {} errors {}",
        scan.meshes.len(), scan.shapes_decoded, scan.mesh_world.iter().filter(|w| **w).count(),
        scan.mesh_world.iter().filter(|w| !**w).count(), scan.decode_errors
    );
    let eye = [BOOT_ORIGIN[0], BOOT_ORIGIN[1] + 2.0, BOOT_ORIGIN[2] + 5.0];
    let mut containing = Vec::new();
    let mut boxes = Vec::new();
    for (i, m) in scan.meshes.iter().enumerate() {
        if !scan.mesh_world.get(i).copied().unwrap_or(false) { continue; }
        if let Some(bb) = m.bound_box {
            let inside = eye[0] >= bb[0] && eye[0] <= bb[3]
                && eye[1] >= bb[1] && eye[1] <= bb[4]
                && eye[2] >= bb[2] && eye[2] <= bb[5];
            if inside { containing.push((i, m.name.clone(), bb)); }
            let dx = bb[3]-bb[0]; let dy = bb[4]-bb[1]; let dz = bb[5]-bb[2];
            boxes.push((dx*dy*dz, i, m.name.clone(), bb));
        }
    }
    println!("eye {:?} inside {} world bbox(es)", eye, containing.len());
    for (i, name, bb) in containing.iter().take(10) {
        println!("  INSIDE {i}: {name} bbox {bb:?}");
    }
    boxes.sort_by(|a,b| b.0.partial_cmp(&a.0).unwrap());
    // Candidate ground: thin world slabs whose XZ bbox contains the spawn.
    let mut ground: Option<f32> = None;
    for (i, m) in scan.meshes.iter().enumerate() {
        if !scan.mesh_world.get(i).copied().unwrap_or(false) { continue; }
        let Some(bb) = m.bound_box else { continue };
        if BOOT_ORIGIN[0] < bb[0] || BOOT_ORIGIN[0] > bb[3] || BOOT_ORIGIN[2] < bb[2] || BOOT_ORIGIN[2] > bb[5] { continue; }
        let thick = bb[4] - bb[1];
        if thick <= 0.0 || thick > 8.0 { continue; }
        println!("  thin slab {i}: {} bb {bb:?} thick {thick:.2}", m.name);
        ground = Some(ground.map_or(bb[4], |g: f32| g.max(bb[4])));
    }
    let spawn_y = ground.map(|g| g + 0.05).unwrap_or(BOOT_ORIGIN[1]);
    println!("ground top {ground:?} -> spawn y {spawn_y:.3}");

    // Render the real world from the proposed spawn, corrected projection.
    let eye = [BOOT_ORIGIN[0], spawn_y + 2.0, BOOT_ORIGIN[2] + 5.0];
    let cam = prototype_render::scene::Camera {
        eye: prototype_math::Vec3::new(eye[0], eye[1], eye[2]),
        target: prototype_math::Vec3::new(BOOT_ORIGIN[0], spawn_y + 1.0, BOOT_ORIGIN[2]),
        up: prototype_math::Vec3::UP,
        fov_y: 0.75,
        aspect: 2712.0 / 1220.0,
        near: 0.05,
        far: 3000.0,
    };
    let world_meshes: Vec<&prototype_render::scene::SceneMesh> = scan.meshes.iter().enumerate()
        .filter(|(i, _)| scan.mesh_world.get(*i).copied().unwrap_or(false))
        .map(|(_, m)| m).collect();
    let tex: Vec<Option<(&[u8], u32, u32)>> = world_meshes.iter().map(|_| None).collect();
    let img = prototype_render::render_art_world_cpu::render_meshes_cpu(
        &world_meshes, &tex, &cam, 960, 432, [60, 63, 68, 255]).unwrap();
    std::fs::write("/storage/emulated/0/Antigem/catalogs/device/world-spawn-probe.png",
        prototype_video::png::png_encode_rgba(960, 432, &img.rgba).unwrap()).unwrap();
    println!("rendered {} world meshes, tris {} distinct {}", world_meshes.len(), img.stats.triangles_drawn, img.stats.distinct);

    println!("largest world bboxes:");
    for (vol, i, name, bb) in boxes.iter().take(8) {
        println!("  {i}: {name} vol {vol:.0} bb {bb:?}");
    }
}
