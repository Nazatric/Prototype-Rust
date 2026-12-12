//! Offline "what is under the spawn point" census (block 93 diagnostic).
//!
//! Prints every decoded world-space mesh whose bounding box centre lies
//! within N metres of the boot spawn (-482.9, 19.2, 962.0), with its
//! vertex-format descriptor and UV count — identifies the street mesh.

use prototype_p3d::geometry::{self, AttrSemantic};
use std::collections::BTreeMap;

const SPAWN: [f32; 3] = [-482.9, 19.2, 962.0];

fn main() {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/storage/emulated/0/Antigem".to_string());
    let radius: f32 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60.0);
    let set = prototype_android::game_files::scan_folder(std::path::Path::new(&folder))
        .expect("scan");

    struct Row {
        name: String,
        member: u32,
        desc: u32,
        uv: usize,
        verts: usize,
        d: f32,
        decl: String,
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut by_desc: BTreeMap<u32, usize> = BTreeMap::new();

    for path in &set.rcf_archives {
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let archive = match prototype_rcf::RcfArchive::parse(&data) {
            Ok(a) => a,
            Err(_) => continue,
        };
        for entry in &archive.entries {
            let p3d = match archive.payload_decompressed(entry) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let Some(top) = geometry::top_level_chunks(&p3d) else {
                continue;
            };
            for chunk in &top {
                if chunk.chunk_type != geometry::CHUNK_TYPE_SHAPE {
                    continue;
                }
                let Ok(shape) = geometry::decode_shape(&p3d, chunk.offset, chunk.size) else {
                    continue;
                };
                for m in &shape.meshes {
                    let Some(b) = m.bound_box else { continue };
                    let c = [
                        (b[0] + b[3]) * 0.5,
                        (b[1] + b[4]) * 0.5,
                        (b[2] + b[5]) * 0.5,
                    ];
                    let d = ((c[0] - SPAWN[0]).powi(2)
                        + (c[1] - SPAWN[1]).powi(2)
                        + (c[2] - SPAWN[2]).powi(2))
                    .sqrt();
                    // Block 93: the ground under the spawn can be a huge
                    // plane whose bbox CENTRE is far away, so containment
                    // matters more than centre distance.
                    let contains = b[0] <= SPAWN[0]
                        && SPAWN[0] <= b[3]
                        && b[2] <= SPAWN[2]
                        && SPAWN[2] <= b[5]
                        && b[1] - 2.0 <= SPAWN[1]
                        && SPAWN[1] <= b[4] + 2.0;
                    if d > radius && !contains {
                        continue;
                    }
                    let decl = match &m.primitive_group {
                        Some(pg) => pg
                            .elements
                            .iter()
                            .map(|el| match el.semantic {
                                AttrSemantic::Position => "pos".to_string(),
                                AttrSemantic::Uv(i) => format!("uv{i}"),
                                AttrSemantic::Normal => "nrm".to_string(),
                                AttrSemantic::Tangent => "tan".to_string(),
                                AttrSemantic::Extra4 => "x4".to_string(),
                                AttrSemantic::Extra3 => "x3".to_string(),
                                AttrSemantic::Unknown(a) => format!("u{a:06x}"),
                            })
                            .collect::<Vec<_>>()
                            .join(" "),
                        None => "<none>".to_string(),
                    };
                    *by_desc.entry(m.header.desc).or_insert(0) += 1;
                    rows.push(Row {
                        name: m.name.trim_end_matches('\u{0}').to_string(),
                        member: entry.file_offset,
                        desc: m.header.desc,
                        uv: m.uvs.len(),
                        verts: m.header.vertex_count as usize,
                        d,
                        decl,
                    });
                }
            }
        }
    }
    rows.sort_by(|a, b| a.d.partial_cmp(&b.d).unwrap());
    println!("{} world mesh(es) within {radius} m of spawn", rows.len());
    println!("by desc: {by_desc:?}");
    println!(
        "{:>6} {:>10} {:>6} {:>6}  {:<30} decl",
        "dist", "desc", "uv", "verts", "name"
    );
    for r in rows.iter().take(60) {
        println!(
            "{:>6.1} {:#010x} {:>6} {:>6}  {:<30} {}",
            r.d, r.desc, r.uv, r.verts, r.name, r.decl
        );
    }
}
