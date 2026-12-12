//! Block 93 diagnostic: the complete PrimitiveGroup declaration census.
//!
//! For every mesh chunk in the user's archives, reads the mesh header
//! `desc` and the declared vertex elements (without running the failing
//! decl cross-checks) and aggregates by `desc`.  The output is the real
//! declaration of every vertex format in the corpus — the source of
//! truth for `VERTEX_LAYOUTS`.

use prototype_p3d::geometry as geo;
use std::collections::BTreeMap;

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn pascal_at(b: &[u8], o: usize, end: usize) -> Option<(String, usize)> {
    let n = *b.get(o)? as usize;
    if o + 1 + n > end {
        return None;
    }
    Some((
        String::from_utf8_lossy(&b[o + 1..o + 1 + n]).to_string(),
        o + 1 + n,
    ))
}

fn children(b: &[u8], off: usize, end: usize) -> Option<Vec<(u32, usize, usize)>> {
    let mut out = Vec::new();
    let mut o = off;
    while o + 12 <= end {
        let t = u32_at(b, o)?;
        let size = u32_at(b, o + 8)? as usize;
        if size < 12 || o + size > end {
            return None;
        }
        out.push((t, o, size));
        o += size;
    }
    if o != end {
        return None;
    }
    Some(out)
}

#[derive(Default)]
struct Row {
    count: usize,
    decls: BTreeMap<String, usize>,
    table: Option<String>,
}

fn main() {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/storage/emulated/0/Antigem".to_string());
    let set = prototype_android::game_files::scan_folder(std::path::Path::new(&folder))
        .expect("scan");

    let mut rows: BTreeMap<u32, Row> = BTreeMap::new();
    let mut meshes = 0usize;
    let mut no_pg = 0usize;

    for path in &set.rcf_archives {
        let Ok(data) = std::fs::read(path) else { continue };
        let Ok(archive) = prototype_rcf::RcfArchive::parse(&data) else { continue };
        for entry in &archive.entries {
            let Ok(p3d) = archive.payload_decompressed(entry) else { continue };
            let Some(top) = geo::top_level_chunks(&p3d) else { continue };
            for sc in &top {
                if sc.chunk_type != geo::CHUNK_TYPE_SHAPE {
                    continue;
                }
                let end = sc.offset + sc.size;
                let Some((_name, after)) = pascal_at(&p3d, sc.offset + 12, end) else { continue };
                let Some(kids) = children(&p3d, after + 8, end) else { continue };
                for &(t, o, s) in &kids {
                    if t != geo::CHUNK_TYPE_MESH {
                        continue;
                    }
                    let Some((_mn, mafter)) = pascal_at(&p3d, o + 12 + 4, o + s) else { continue };
                    let Some(desc) = u32_at(&p3d, mafter + 4) else { continue };
                    let Some(mkids) = children(&p3d, mafter + 36, o + s) else { continue };
                    meshes += 1;
                    let row = rows.entry(desc).or_insert_with(|| Row {
                        table: geo::vertex_layout(desc).map(|l| format!("{l:?}")),
                        ..Default::default()
                    });
                    row.count += 1;
                    let mut decl = String::from("<no primitive group>");
                    for &(mt, mo, ms) in &mkids {
                        if mt != geo::CHUNK_TYPE_PRIMITIVE_GROUP {
                            continue;
                        }
                        match geo::decode_primitive_group(&p3d, mo, ms) {
                            Ok(pg) => {
                                decl = format!(
                                    "stride {}: {}",
                                    pg.final_element.stride,
                                    pg.elements
                                        .iter()
                                        .map(|e| {
                                            let n = match e.semantic {
                                                geo::AttrSemantic::Position => "pos".to_string(),
                                                geo::AttrSemantic::Uv(i) => format!("uv{i}"),
                                                geo::AttrSemantic::Normal => "nrm".to_string(),
                                                geo::AttrSemantic::Tangent => "tan".to_string(),
                                                geo::AttrSemantic::Extra4 => "x4".to_string(),
                                                geo::AttrSemantic::Extra3 => "x3".to_string(),
                                                geo::AttrSemantic::Unknown(a) => {
                                                    format!("u{a:06x}")
                                                }
                                            };
                                            format!("{n}@{}", e.offset)
                                        })
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                );
                            }
                            Err(e) => decl = format!("<pg error: {e}>"),
                        }
                        break;
                    }
                    if decl == "<no primitive group>" {
                        no_pg += 1;
                    }
                    *row.decls.entry(decl).or_insert(0) += 1;
                }
            }
        }
    }

    println!("meshes {meshes}, {no_pg} without a primitive group");
    for (desc, row) in &rows {
        println!("\ndesc {desc:#010x} — {} mesh(es)", row.count);
        println!("  table: {}", row.table.as_deref().unwrap_or("<UNKNOWN DESC>"));
        for (decl, n) in &row.decls {
            println!("  {n:>5}x {decl}");
        }
    }
}
