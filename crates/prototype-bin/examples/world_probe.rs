//! One-off diagnostic: where is the real geometry near a world point?
//!
//! Usage: cargo run --release -p prototype-bin --example world_probe -- <cells.rcf> [x y z]
//!
//! Streams every member once (retaining objects/shape names), then:
//!   * lists the nearest placed objects to the probe point,
//!   * re-decodes the 3 nearest members' Shape chunks and prints each
//!     mesh's vertex-position AABB (so we can tell whether cell geometry
//!     is baked in world space or stored local to each object).
//! Read-only; the archive is not modified.

fn aabb(positions: &[[f32; 3]]) -> Option<[f32; 3]> {
    let first = positions.first()?;
    let mut mn = *first;
    let mut mx = *first;
    for p in positions {
        for i in 0..3 {
            mn[i] = mn[i].min(p[i]);
            mx[i] = mx[i].max(p[i]);
        }
    }
    Some([(mn[0] + mx[0]) * 0.5, (mn[1] + mx[1]) * 0.5, (mn[2] + mx[2]) * 0.5])
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: world_probe <cells.rcf> [x y z]");
    let probe: [f32; 3] = [
        args.next().and_then(|v| v.parse().ok()).unwrap_or(-482.88),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(15.03),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(956.96),
    ];
    let data = std::fs::read(&path).expect("read archive");
    let archive = prototype_rcf::RcfArchive::parse(&data).expect("parse archive");
    eprintln!("{}: {} members, probe {:?}", path, archive.entries.len(), probe);

    // Pass 1: retain objects + shape names.
    let opts = prototype_p3d::world::ScanOptions {
        retain_objects: true,
        retain_shape_names: true,
        retain_node_transforms: true,
    };
    let mut entries = Vec::new();
    for entry in &archive.entries {
        let Ok(p3d) = archive.payload_decompressed(entry) else { continue };
        entries.push(prototype_p3d::world::scan_world_member_opts(entry.name_hash, &p3d, opts));
    }
    eprintln!("scanned {} member(s)", entries.len());

    // Nearest objects.
    let mut objs: Vec<(f32, String, String, [f32; 3])> = Vec::new();
    for e in &entries {
        for o in &e.retained_objects {
            let Some(p) = o.placement.as_ref().map(|p| p.pos) else { continue };
            let d = ((p[0] - probe[0]).powi(2) + (p[1] - probe[1]).powi(2) + (p[2] - probe[2]).powi(2)).sqrt();
            objs.push((d, o.class.clone(), o.drawable.clone().unwrap_or_default(), p));
        }
    }
    objs.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("--- nearest placed objects ---");
    for (d, class, drawable, p) in objs.iter().take(20) {
        println!("{d:8.2} m  {class:38} {drawable:38} ({:.2},{:.2},{:.2})", p[0], p[1], p[2]);
    }

    // Nearest members by bbox distance.
    let mut order: Vec<(f32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let b = e.bbox?;
            let cx = (b[0] + b[3]) * 0.5;
            let cy = (b[1] + b[4]) * 0.5;
            let cz = (b[2] + b[5]) * 0.5;
            let d = ((cx - probe[0]).powi(2) + (cy - probe[1]).powi(2) + (cz - probe[2]).powi(2)).sqrt();
            Some((d, i))
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));

    println!("--- nearest members / mesh vertex AABBs ---");
    for &(d, gi) in order.iter().take(3) {
        let e = &entries[gi];
        println!("member {:#010x} bbox-dist {d:.1} m bbox {:?} shapes {} objects {}", e.hash, e.bbox, e.shapes, e.objects);
        let Some(entry) = archive.entries.iter().find(|x| x.name_hash == e.hash) else { continue };
        let Ok(p3d) = archive.payload_decompressed(entry) else { continue };
        let Some(top) = prototype_p3d::geometry::top_level_chunks(&p3d) else { continue };
        for chunk in &top {
            if chunk.chunk_type != prototype_p3d::geometry::CHUNK_TYPE_SHAPE {
                continue;
            }
            let Ok(shape) = prototype_p3d::geometry::decode_shape(&p3d, chunk.offset, chunk.size) else { continue };
            for mesh in &shape.meshes {
                let c = aabb(&mesh.positions);
                let bb = mesh.bound_box;
                println!(
                    "  shape {:40} mesh {:44} verts {:5} pos-center {:?} mesh-bbox {:?}",
                    shape.name.trim_end_matches('\u{0}'),
                    mesh.name.trim_end_matches('\u{0}'),
                    mesh.positions.len(),
                    c.map(|v| [v[0].round(), v[1].round(), v[2].round()]),
                    bb.map(|v| [v[0].round(), v[1].round(), v[2].round(), v[3].round(), v[4].round(), v[5].round()]),
                );
            }
        }
    }
}
