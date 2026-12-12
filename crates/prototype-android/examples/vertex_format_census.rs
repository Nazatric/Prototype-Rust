//! Offline vertex-format census (block 93 diagnostic).
//!
//! Groups every decoded world-space mesh by its vertex-format descriptor
//! and reports UV/texture coverage plus the declared element semantics —
//! the data behind "the street renders without UVs".

use prototype_p3d::geometry::{self, AttrSemantic};
use std::collections::BTreeMap;

fn main() {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/storage/emulated/0/Antigem".to_string());
    let set = prototype_android::game_files::scan_folder(std::path::Path::new(&folder))
        .expect("scan");

    struct Fam {
        n: usize,
        uv: usize,
        stride: usize,
        sem: String,
        sample: String,
    }
    let mut fam: BTreeMap<u32, Fam> = BTreeMap::new();
    let mut shapes = 0usize;
    let mut meshes = 0usize;
    let mut failed = 0usize;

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
                let shape = match geometry::decode_shape(&p3d, chunk.offset, chunk.size) {
                    Ok(s) => s,
                    Err(_) => {
                        failed += 1;
                        continue;
                    }
                };
                shapes += 1;
                for m in &shape.meshes {
                    meshes += 1;
                    // world = bounds centre >= 32 m from the origin
                    let world = m
                        .bound_box
                        .map(|b| {
                            let c = [
                                (b[0] + b[3]) * 0.5,
                                (b[1] + b[4]) * 0.5,
                                (b[2] + b[5]) * 0.5,
                            ];
                            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() >= 32.0
                        })
                        .unwrap_or(false);
                    if !world {
                        continue;
                    }
                    let e = fam.entry(m.header.desc).or_insert_with(|| Fam {
                        n: 0,
                        uv: 0,
                        stride: m.layout.stride as usize,
                        sem: String::new(),
                        sample: String::new(),
                    });
                    e.n += 1;
                    if !m.uvs.is_empty() {
                        e.uv += 1;
                    }
                    if e.sem.is_empty() {
                        e.sample = m.name.trim_end_matches('\u{0}').to_string();
                        e.sem = match &m.primitive_group {
                            Some(pg) => {
                                let mut parts = Vec::new();
                                for el in &pg.elements {
                                    let name = match el.semantic {
                                        AttrSemantic::Position => "pos".to_string(),
                                        AttrSemantic::Uv(i) => format!("uv{i}"),
                                        AttrSemantic::Normal => "nrm".to_string(),
                                        AttrSemantic::Tangent => "tan".to_string(),
                                        AttrSemantic::Extra4 => "x4".to_string(),
                                        AttrSemantic::Extra3 => "x3".to_string(),
                                        AttrSemantic::Unknown(a) => format!("u{a:06x}"),
                                    };
                                    parts.push(format!("{name}@{}", el.offset));
                                }
                                parts.join(" ")
                            }
                            None => "<no primitive group>".to_string(),
                        };
                    }
                }
            }
        }
    }

    println!(
        "shapes {shapes} meshes {meshes} shape-decode failures {failed}"
    );
    let mut rows: Vec<(u32, &Fam)> = fam.iter().map(|(k, v)| (*k, v)).collect();
    rows.sort_by_key(|(_, f)| std::cmp::Reverse(f.n));
    println!(
        "{:>10} {:>7} {:>7} {:>6}  {:<34} decl",
        "desc", "meshes", "withUV", "stride", "sample"
    );
    for (d, f) in rows.iter().take(20) {
        println!(
            "{d:#010x} {:>7} {:>7} {:>6}  {:<34} {}",
            f.n,
            f.uv,
            f.stride,
            f.sample,
            f.sem
        );
    }
}
