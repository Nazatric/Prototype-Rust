//! Host probe: decode the real `alex.p3d` member of `art.rcf` and list
//! its modern shapes, old skinned shapes and skeletons.
//!
//! Run from the workspace root:
//!   cargo run -p prototype-bin --example alex_probe
//!
//! The archive is the user's own game data; nothing is copied.

use std::fs::File;

use prototype_p3d::geometry;
use prototype_p3d::skin;
use prototype_rcf::{parse_directory, read_member_payload};

const ART_RCF: &str = "/storage/emulated/0/Antigem/art.rcf";
/// `alex.p3d.rz` entry hash from the real archive directory
/// (decompressed size 12,191,912; 746 top-level chunks).
const ALEX_HASH: u32 = 0x0f96_ba20;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut f = File::open(ART_RCF)?;
    let (_header, entries) = parse_directory(&mut f)?;
    let entry = entries
        .iter()
        .find(|e| e.name_hash == ALEX_HASH)
        .ok_or("alex.p3d.rz entry not found")?;
    let p3d = read_member_payload(&mut f, entry)?;
    println!(
        "alex member: hash {:08x}, offset {}, stored {}, decoded {} B",
        entry.name_hash,
        entry.file_offset,
        entry.file_size,
        p3d.len()
    );

    let top = geometry::top_level_chunks(&p3d).ok_or("not a P3D")?;
    println!("top-level chunks: {}", top.len());

    let mut shaders = 0;
    for c in &top {
        if c.chunk_type == geometry::CHUNK_TYPE_SHADER {
            match geometry::decode_shader_chunk(&p3d, c.offset, c.size) {
                Ok(sh) => {
                    shaders += 1;
                    let params: Vec<String> = sh
                        .params
                        .iter()
                        .filter_map(|p| {
                            Some(format!(
                                "{}={}",
                                p.name.as_deref()?,
                                p.value.as_deref().unwrap_or("?")
                            ))
                        })
                        .collect();
                    println!("SHADER {:?} family {:?} params {:?}", sh.name, sh.family, params);
                }
                Err(e) => println!("SHADER at {}: {e}", c.offset),
            }
        }
    }
    let mut textures = 0;
    for c in &top {
        if c.chunk_type == geometry::CHUNK_TYPE_TEXTURE {
            match geometry::decode_texture(&p3d, c.offset, c.size) {
                Ok(t) => {
                    textures += 1;
                    println!("TEXTURE {:?}: {} DDS bytes", t.name, t.dds.len());
                }
                Err(e) => println!("TEXTURE at {}: {e}", c.offset),
            }
        }
    }
    println!("shaders: {shaders}, textures: {textures}");

    let mut modern = 0;
    let mut old = 0;
    let mut skeletons = 0;
    for c in &top {
        match c.chunk_type {
            geometry::CHUNK_TYPE_SHAPE => match geometry::decode_shape(&p3d, c.offset, c.size) {
                Ok(shape) => {
                    modern += 1;
                    let verts: usize = shape.meshes.iter().map(|m| m.positions.len()).sum();
                    let tris: usize = shape.meshes.iter().map(|m| m.indices.len() / 3).sum();
                    println!(
                        "SHAPE {:?}: {} mesh(es), {} vert(s), {} tri(s), bbox {:?}",
                        shape.name, shape.meshes.len(), verts, tris, shape.bound_box
                    );
                    for m in &shape.meshes {
                        let (lo, hi) = bounds(&m.positions);
                        println!(
                            "  mesh {:?} desc {:#x}: {} v, {} i, bounds {:?}..{:?}",
                            m.name,
                            m.header.desc,
                            m.positions.len(),
                            m.indices.len(),
                            lo,
                            hi
                        );
                    }
                }
                Err(e) => println!("SHAPE at {}: decode error {e}", c.offset),
            },
            skin::CHUNK_TYPE_OLD_SHAPE => match skin::decode_old_skinned_shape(&p3d, c.offset, c.size) {
                Ok(shape) => {
                    old += 1;
                    let verts: usize = shape.meshes.iter().map(|m| m.positions.len()).sum();
                    println!(
                        "OLD SHAPE {:?}: v{}, skeleton {:?}, {} mesh(es), {} vert(s), children {:?}",
                        shape.name,
                        shape.version,
                        shape.skeleton,
                        shape.meshes.len(),
                        verts,
                        shape.child_types.iter().map(|t| format!("{t:#x}")).collect::<Vec<_>>()
                    );
                    for m in &shape.meshes {
                        let (lo, hi) = bounds(&m.positions);
                        println!(
                            "  skin mesh {:?} desc {:#x}: {} v, {} i, palette {} -> {:?}, bounds {:?}..{:?}",
                            m.name,
                            m.desc,
                            m.positions.len(),
                            m.indices.len(),
                            m.palette.len(),
                            &m.palette[..m.palette.len().min(8)],
                            lo,
                            hi
                        );
                    }
                }
                Err(e) => println!("OLD SHAPE at {}: decode error {e}", c.offset),
            },
            skin::CHUNK_TYPE_SKELETON => match skin::decode_skeleton(&p3d, c.offset, c.size) {
                Ok(sk) => {
                    skeletons += 1;
                    println!(
                        "SKELETON {:?}: {} joint(s), {} partition(s), {} target(s), first {:?}",
                        sk.name,
                        sk.joints.len(),
                        sk.partitions.len(),
                        sk.targets.len(),
                        sk.joints.first().map(|j| &j.name)
                    );
                }
                Err(e) => println!("SKELETON at {}: decode error {e}", c.offset),
            },
            _ => {}
        }
    }
    println!(
        "totals: {modern} modern shape(s), {old} old skinned shape(s), {skeletons} skeleton(s)"
    );
    Ok(())
}

fn bounds(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}
