//! Offline world-texture coverage report (block 93 diagnostic).
//!
//! Scans the real asset folder with the SAME collector the app uses and
//! reports how many world meshes resolve a diffuse texture and carry UVs.
//! Answers "is the untextured street a binding bug or missing data?"
//! without an APK cycle.
//!
//! Run: `cargo run -p prototype-android --features winit-app \
//!        --example world_tex_coverage [-- <asset folder>]`

use prototype_android::{game_files, meshes};

fn main() {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/storage/emulated/0/Antigem".to_string());
    let folder = std::path::Path::new(&folder);
    let set = match game_files::scan_folder(folder) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("scan failed: {e}");
            std::process::exit(1);
        }
    };
    println!("{} archive(s):", set.rcf_archives.len());
    for p in &set.rcf_archives {
        println!("  {}", p.file_name().unwrap().to_string_lossy());
    }
    let rep = meshes::collect_meshes(&set.rcf_archives, 200_000);
    println!(
        "opened {} failed {} members {} p3d {} shapes {} meshes {} errors {} capped {}",
        rep.archives_opened,
        rep.archives_failed,
        rep.members_scanned,
        rep.members_with_p3d,
        rep.shapes_decoded,
        rep.meshes_decoded,
        rep.decode_errors,
        rep.capped
    );
    for e in &rep.first_errors {
        println!("  err: {e}");
    }

    let (mut world, mut world_tex, mut world_uv) = (0usize, 0usize, 0usize);
    let (mut local, mut local_tex) = (0usize, 0usize);
    let mut samples: Vec<String> = Vec::new();
    let mut untextured: Vec<String> = Vec::new();
    for (m, w) in rep.meshes.iter().zip(&rep.mesh_world) {
        let has_tex = m.texture_dds.is_some();
        let uv = !m.uvs.is_empty();
        if *w {
            world += 1;
            if has_tex {
                world_tex += 1;
            }
            if uv {
                world_uv += 1;
            }
            if !has_tex && untextured.len() < 20 {
                untextured.push(format!("{} (uv {}, {} verts)", m.name, uv, m.positions.len()));
            }
            if has_tex && samples.len() < 25 {
                let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for t in &m.uvs {
                    u0 = u0.min(t[0]);
                    u1 = u1.max(t[0]);
                    v0 = v0.min(t[1]);
                    v1 = v1.max(t[1]);
                }
                let dds = m.texture_dds.as_ref().unwrap();
                samples.push(format!(
                    "{}: {} verts, uv u {:.2}..{:.2} v {:.2}..{:.2}, dds {} B",
                    m.name,
                    m.positions.len(),
                    u0,
                    u1,
                    v0,
                    v1,
                    dds.len()
                ));
            }
        } else {
            local += 1;
            if has_tex {
                local_tex += 1;
            }
        }
    }
    println!(
        "world meshes {world} (textured {world_tex}, with uv {world_uv}) | local {local} (textured {local_tex})"
    );
    println!("-- textured world samples --");
    for s in &samples {
        println!("  {s}");
    }
    println!("-- untextured world samples --");
    for s in &untextured {
        println!("  {s}");
    }
}
