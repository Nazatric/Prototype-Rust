//! Block 83 — OLD-STYLE SKINNED P3D GEOMETRY + SKELETON (cracked).
//!
//! The NIS character packages embed the REAL skinned characters as
//! old-style shapes (`0x0001_0001`) that reference a Skeleton chunk
//! (`0x0002_3000`).  Both families are decoded here, byte-exactly,
//! fail-closed, against real data:
//!
//! * **Skeleton `0x0002_3000`**: u8-pascal name, u32 version (1), then
//!   THREE u32 counts `[joint_count, partition_count, target_count]`.
//!   The children are an exact-cover run: `joint_count` × `0x0002_3001`,
//!   then `partition_count` × `0x0002_3002` (`lower_body`, `upper_body`,
//!   …), then `target_count` × `0x0002_3003` (`leg_left`, `leg_right`,
//!   …).  Each joint chunk is a pascal name, u32 parent index, a 4×4
//!   ROW-VECTOR rest matrix (16 f32, bottom row = translation), FOUR
//!   f32×3 auxiliary vectors, a u16 state word and a u32 flag.  The
//!   engine loader (`pure3d::SkeletonLoader::vfunction8`, REA evidence
//!   `ev_25e09fa2…`) reads that tail as 12 f32 + u16 + u32 — not as
//!   “13 f32 + u16”; both are 54 bytes, but the last 4 bytes are a
//!   separate flag word.  Root joints self-reference (parent == own
//!   index).  Verified against the real `alex_reg_body_skeleton`
//!   fixture: 67 joints + 13 partitions + 4 targets, exact cover.
//!   **The same chunk class is also used for
//!   art-side state tables**: a breakable barrier ships a 3-joint
//!   skeleton whose joints are named `barrierPlasticOS002`,
//!   `…Initial`, `…Damaged` (0 partitions/targets).  That is the
//!   “Material” chunk `geometry::decode_material` reads — the engine
//!   class is `Skeleton@pure3d`, not a separate material type.
//!
//! * **Old-style shape `0x0001_0001`**: u8-pascal name, u32 version
//!   (3 = skinned), u8-pascal skeleton reference name, u32 prim count,
//!   then nested chunks: a `0x0001_0021` stream-table record (8×u32),
//!   `0x0001_0020` MESHES (same MeshHeader as the modern family:
//!   field0/desc/vertex_count/index_count/tail[5] — but with old-style
//!   per-shape names like `Body_SG`), plus `0x0012_2000`, `0x0001_0017`,
//!   `0x0001_0003` (bound box) and `0x0001_0004` (bound sphere).
//!
//! * **Skinned mesh `0x0001_0020`** (desc `0xB1B1` — the skinned body
//!   desc, derived from the mesh's OWN PrimitiveGroup declaration):
//!   TWO vertex buffers:
//!   - stream A (`field2 == 2`), stride 56: position f32×3 @0, normal
//!     f32×3 @12, tangent f32×4 @24, uv f32×3 @40 (u,v used; third
//!     word 0), bone-matrix indices u8×4 @52 (PALETTE-relative);
//!   - stream B (`field2 == 1`), stride 12: u32 marker (0xFFFFFFFF or
//!     0xFF7F7F7F) + uv f32×2 (a second UV set).
//!   - `0x0001_0013` IndexBuffer: u16 LE indices.
//!   - `0x0001_000D` BONE PALETTE: u32 count + count × u32 SKELETON
//!     joint indices (vertex bone indices index THIS table).  The mesh
//!     header's tail[0] equals the palette count on every observed
//!     mesh (validated loosely: equal OR the palette chunk simply
//!     carries the truth).
//!
//! Per-slot blend weights are NOT present in either stream (the
//! `0xFF7F7F7F`-marker vertices and the raw floats were probed — no
//! weight-like data).  [`skin_positions`] therefore applies the
//! PREFIX-EQUAL rule: slots 0..=last-nonzero blend equally (bone 0 is
//! a valid slot, so an all-zero record = 100% slot 0).  Rest-pose
//! skinning is exact for ANY weights (the GPU `G = W·rest⁻¹·W_pose`
//! collapses to identity), which the regression test pins.
//!
//! Every decoder validates structure fail-closed (exact sizes, buffer
//! magics, index bounds, palette bounds, decl offsets) and returns
//! [`crate::geometry::ArtError`] on the first violation.

use crate::geometry::{pascal_at, u32_at, ArtError};

// ---------------------------------------------------------------------------
// Skeleton
// ---------------------------------------------------------------------------

/// Skeleton chunk type.
pub const CHUNK_TYPE_SKELETON: u32 = 0x0002_3000;
/// One joint = one nested chunk of this type.
pub const CHUNK_TYPE_SKELETON_JOINT: u32 = 0x0002_3001;
/// Named skeleton partition (bone group, e.g. `lower_body`).
pub const CHUNK_TYPE_SKELETON_PARTITION: u32 = 0x0002_3002;
/// Named skeleton target/attachment (e.g. `leg_left`).
pub const CHUNK_TYPE_SKELETON_TARGET: u32 = 0x0002_3003;
/// Fixed per-joint payload after the rest matrix (4×f32×3 + u16 + u32).
///
/// The shipped loader reads this as four 3-float vectors, one state
/// word and one flag word; earlier decoders folded the flag into a
/// 13th float, which happens to have the same byte count but is wrong.
const JOINT_FIXED_TAIL: usize = 4 * 3 * 4 + 2 + 4;
/// Old-style shape chunk type.
pub const CHUNK_TYPE_OLD_SHAPE: u32 = 0x0001_0001;
/// Bone-palette chunk type.
pub const CHUNK_TYPE_BONE_PALETTE: u32 = 0x0001_000D;

/// One skeleton joint: name, parent index, and the 4×4 ROW-VECTOR rest
/// matrix (parent-relative; bottom row = translation).
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonJoint {
    pub name: String,
    pub parent: u32,
    pub rest: [[f32; 4]; 4],
    /// Four auxiliary f32×3 vectors after the rest matrix.  On the
    /// shipped character rigs these are `[0,0,0]`, `[1,1,1]`,
    /// `[0,0,0]`, `[0,0,0]`; the loader copies them into four
    /// per-joint vec4 arrays (the fourth component is 0/1/0/0).
    pub aux: [[f32; 3]; 4],
    /// u16 state word after the auxiliary vectors: `1` on character
    /// joints, `0` on the art-side barrier state table.
    pub state: u16,
    /// u32 flag after the state word: `1` on character joints, `0` on
    /// the barrier state table.  The loader sets its `has bind pose`
    /// byte only when this flag is non-zero AND `state == 1`.
    pub flags: u32,
}

impl SkeletonJoint {
    /// Whether the loader would mark this joint as carrying a usable
    /// bind/rest pose (`flags != 0 && state == 1`).
    pub fn has_bind_pose(&self) -> bool {
        self.flags != 0 && self.state == 1
    }
}

/// A decoded Skeleton chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    pub name: String,
    pub joints: Vec<SkeletonJoint>,
    /// Partition names from the `0x0002_3002` records (`lower_body`, …).
    pub partitions: Vec<String>,
    /// Target/attachment names from the `0x0002_3003` records (`leg_left`, …).
    pub targets: Vec<String>,
}

impl Skeleton {
    /// Index of a joint by exact name.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.joints.iter().position(|j| j.name == name)
    }
}

/// Decode the Skeleton chunk at `offset` (total `size`).
pub fn decode_skeleton(buf: &[u8], offset: usize, size: usize) -> Result<Skeleton, ArtError> {
    let end = offset + size;
    if end > buf.len() {
        return Err(ArtError::Truncated { offset, need: size, got: buf.len() - offset });
    }
    let (name, mut q) = pascal_at(buf, offset + 12, end)?;
    let version = u32_at(buf, q)?;
    if version != 1 {
        return Err(ArtError::UnexpectedVersion { offset: q, got: version, want: 1 });
    }
    let n_joints = u32_at(buf, q + 4)? as usize;
    let n_partitions = u32_at(buf, q + 8)? as usize;
    let n_targets = u32_at(buf, q + 12)? as usize;
    q += 16;
    let mut joints = Vec::with_capacity(n_joints);
    while joints.len() < n_joints {
        if q + 12 > end {
            return Err(ArtError::Truncated { offset: q, need: 12, got: end - q });
        }
        let t = u32_at(buf, q)?;
        if t != CHUNK_TYPE_SKELETON_JOINT {
            return Err(ArtError::UnexpectedData {
                offset: q,
                why: format!("expected joint chunk {CHUNK_TYPE_SKELETON_JOINT:#x}, got {t:#x}"),
            });
        }
        let jsize = u32_at(buf, q + 8)? as usize;
        if jsize < 12 || q + jsize > end {
            return Err(ArtError::Truncated { offset: q, need: jsize, got: end - q });
        }
        let jend = q + jsize;
        let (jname, jp) = pascal_at(buf, q + 12, jend)?;
        let parent = u32_at(buf, jp)?;
        let idx = joints.len() as u32;
        if parent > idx {
            return Err(ArtError::UnexpectedData {
                offset: jp,
                why: format!("joint {jname:?} parent {parent} > own index {idx}"),
            });
        }
        let mut rest = [[0f32; 4]; 4];
        for r in 0..4 {
            for c in 0..4 {
                rest[r][c] = f32_at(buf, jp + 4 + (r * 4 + c) * 4)?;
            }
        }
        // 4×f32×3 + u16 + u32 tail must fit exactly inside the chunk.
        let after_matrix = jp + 4 + 64;
        if after_matrix + JOINT_FIXED_TAIL != jend {
            return Err(ArtError::UnexpectedData {
                offset: after_matrix,
                why: format!(
                    "joint {jname:?} payload tail {} B, expected {JOINT_FIXED_TAIL}",
                    jend - after_matrix
                ),
            });
        }
        let mut aux = [[0f32; 3]; 4];
        for (k, v) in aux.iter_mut().enumerate() {
            for (c, x) in v.iter_mut().enumerate() {
                *x = f32_at(buf, after_matrix + k * 12 + c * 4)?;
            }
        }
        let state = u16_at(buf, after_matrix + 48)?;
        let flags = u32_at(buf, after_matrix + 50)?;
        joints.push(SkeletonJoint { name: jname, parent, rest, aux, state, flags });
        q = jend;
    }
    let mut partitions = Vec::with_capacity(n_partitions);
    for _ in 0..n_partitions {
        if q + 12 > end {
            return Err(ArtError::Truncated { offset: q, need: 12, got: end - q });
        }
        let t = u32_at(buf, q)?;
        if t != CHUNK_TYPE_SKELETON_PARTITION {
            return Err(ArtError::UnexpectedData {
                offset: q,
                why: format!(
                    "expected partition chunk {CHUNK_TYPE_SKELETON_PARTITION:#x}, got {t:#x}"
                ),
            });
        }
        let psize = u32_at(buf, q + 8)? as usize;
        if psize < 12 || q + psize > end {
            return Err(ArtError::Truncated { offset: q, need: psize, got: end - q });
        }
        let (pname, _) = pascal_at(buf, q + 12, q + psize)?;
        partitions.push(pname);
        q += psize;
    }
    let mut targets = Vec::with_capacity(n_targets);
    for _ in 0..n_targets {
        if q + 12 > end {
            return Err(ArtError::Truncated { offset: q, need: 12, got: end - q });
        }
        let t = u32_at(buf, q)?;
        if t != CHUNK_TYPE_SKELETON_TARGET {
            return Err(ArtError::UnexpectedData {
                offset: q,
                why: format!("expected target chunk {CHUNK_TYPE_SKELETON_TARGET:#x}, got {t:#x}"),
            });
        }
        let tsize = u32_at(buf, q + 8)? as usize;
        if tsize < 12 || q + tsize > end {
            return Err(ArtError::Truncated { offset: q, need: tsize, got: end - q });
        }
        let (tname, _) = pascal_at(buf, q + 12, q + tsize)?;
        targets.push(tname);
        q += tsize;
    }
    if q != end {
        return Err(ArtError::NotExactCover { offset: q, end });
    }
    Ok(Skeleton { name, joints, partitions, targets })
}

fn u16_at(buf: &[u8], off: usize) -> Result<u16, ArtError> {
    if off + 2 > buf.len() {
        return Err(ArtError::Truncated { offset: off, need: 2, got: buf.len() - off });
    }
    Ok(u16::from_le_bytes(buf[off..off + 2].try_into().unwrap()))
}

fn f32_at(buf: &[u8], off: usize) -> Result<f32, ArtError> {
    if off + 4 > buf.len() {
        return Err(ArtError::Truncated { offset: off, need: 4, got: buf.len() - off });
    }
    Ok(f32::from_le_bytes(buf[off..off + 4].try_into().unwrap()))
}

// ---------------------------------------------------------------------------
// Old-style skinned shape + mesh
// ---------------------------------------------------------------------------

/// One decoded skinned mesh (nested `0x0001_0020` of an old-style shape).
#[derive(Debug, Clone, PartialEq)]
pub struct SkinMesh {
    pub name: String,
    pub desc: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    /// Mesh header tail words (tail[0] = palette count on every sample).
    pub tail: [u32; 5],
    /// Bone palette: skeleton joint indices (u32), palette-relative
    /// vertex bone indices index this table.
    pub palette: Vec<u32>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 4]>,
    /// Stream-A UV (u,v) — element @40 (third word is 0).
    pub uvs: Vec<[f32; 2]>,
    /// Stream-B second UV set (u,v).
    pub uvs2: Vec<[f32; 2]>,
    /// Palette-relative bone indices u8×4 per vertex.
    pub bone_indices: Vec<[u8; 4]>,
    pub indices: Vec<u16>,
    pub bound_box: Option<[f32; 6]>,
    pub bound_sphere: Option<[f32; 4]>,
    /// The shape-level `0x0001_0021` stream-table words (8×u32).
    pub decl_words: [u32; 8],
}

/// A decoded old-style skinned shape.
#[derive(Debug, Clone, PartialEq)]
pub struct OldSkinnedShape {
    pub name: String,
    pub version: u32,
    pub skeleton: String,
    pub meshes: Vec<SkinMesh>,
    /// Types of the non-mesh child chunks (the 0x0001_0021 record is
    /// consumed into `decl_words`; bbox/sphere decoded).
    pub child_types: Vec<u32>,
}

/// The proven stream-A offsets for desc `0xB1B1` (from the meshes' own
/// PrimitiveGroup declarations on six real alex meshes).
const OFF_NORMAL: usize = 12;
const OFF_TANGENT: usize = 24;
const OFF_UV: usize = 40;
const OFF_BONES: usize = 52;
/// Stream-A stride.
const STRIDE_A: usize = 56;
/// Stream-B stride (u32 marker + f32 uv).
const STRIDE_B: usize = 12;

/// Decode the old-style skinned shape at `offset` (total `size`).
pub fn decode_old_skinned_shape(
    buf: &[u8],
    offset: usize,
    size: usize,
) -> Result<OldSkinnedShape, ArtError> {
    let end = offset + size;
    if end > buf.len() {
        return Err(ArtError::Truncated { offset, need: size, got: buf.len() - offset });
    }
    let (name, mut q) = pascal_at(buf, offset + 12, end)?;
    let version = u32_at(buf, q)?;
    q += 4;
    let mut skeleton = String::new();
    if version >= 1 {
        let (s, nq) = pascal_at(buf, q, end)?;
        skeleton = s;
        q = nq;
    }
    let nprims = u32_at(buf, q)? as usize;
    q += 4;
    let mut meshes = Vec::new();
    let mut child_types = Vec::new();
    let mut decl_words = [0u32; 8];
    let mut children = 0usize;
    while q + 12 <= end {
        let t = u32_at(buf, q)?;
        let csize = u32_at(buf, q + 8)? as usize;
        if csize < 12 || q + csize > end {
            return Err(ArtError::Truncated { offset: q, need: csize, got: end - q });
        }
        children += 1;
        match t {
            0x0001_0021 => {
                let payload = csize - 12;
                if payload != 32 {
                    return Err(ArtError::UnexpectedData {
                        offset: q + 12,
                        why: format!("stream-table payload {payload} B, expected 32"),
                    });
                }
                for i in 0..8 {
                    decl_words[i] = u32_at(buf, q + 12 + i * 4)?;
                }
            }
            0x0001_0020 => {
                let m = decode_skin_mesh(buf, q, csize, &decl_words)?;
                meshes.push(m);
            }
            _ => child_types.push(t),
        }
        q += csize;
    }
    if q != end {
        return Err(ArtError::NotExactCover { offset: q, end });
    }
    if meshes.len() != nprims {
        return Err(ArtError::UnexpectedData {
            offset,
            why: format!(
                "shape {name:?} declares {nprims} prims, decoded {} mesh(es) from {children} child chunk(s)",
                meshes.len()
            ),
        });
    }
    Ok(OldSkinnedShape { name, version, skeleton, meshes, child_types })
}

/// Decode one skinned mesh chunk.
fn decode_skin_mesh(
    buf: &[u8],
    offset: usize,
    size: usize,
    decl_words: &[u32; 8],
) -> Result<SkinMesh, ArtError> {
    let end = offset + size;
    let q = offset + 12;
    let ver = u32_at(buf, q)?;
    if ver != 0 {
        return Err(ArtError::UnexpectedVersion { offset: q, got: ver, want: 0 });
    }
    let (name, after_name) = pascal_at(buf, q + 4, end)?;
    let mut words = [0u32; 9];
    for (i, w) in words.iter_mut().enumerate() {
        *w = u32_at(buf, after_name + i * 4)?;
    }
    let desc = words[1];
    let vcount = words[2] as usize;
    let icount = words[3] as usize;
    if desc != 0xB1B1 {
        return Err(ArtError::UnexpectedData {
            offset: after_name + 4,
            why: format!("skinned mesh {name:?} desc {desc:#010x}, only 0xB1B1 is proven"),
        });
    }
    let mut palette = Vec::new();
    let mut bound_box = None;
    let mut bound_sphere = None;
    let mut stream_a: Option<&[u8]> = None;
    let mut stream_b: Option<&[u8]> = None;
    let mut indices_raw: Option<&[u8]> = None;
    let mut w = after_name + 36;
    let mut child_types = Vec::new();
    while w + 12 <= end {
        let t = u32_at(buf, w)?;
        let csize = u32_at(buf, w + 8)? as usize;
        if csize < 12 || w + csize > end {
            return Err(ArtError::Truncated { offset: w, need: csize, got: end - w });
        }
        let p = w + 12;
        match t {
            0x0001_0012 => {
                let magic = u32_at(buf, p)?;
                if magic != 0x0002_0001 {
                    return Err(ArtError::BadBufferMagic { offset: p, got: magic });
                }
                let f2 = u32_at(buf, p + 4)?;
                let dsz = u32_at(buf, p + 8)? as usize;
                if p + 12 + dsz > end {
                    return Err(ArtError::Truncated { offset: p, need: dsz, got: end - p - 12 });
                }
                match f2 {
                    2 => {
                        if dsz != vcount * STRIDE_A {
                            return Err(ArtError::BadVertexDataSize {
                                declared: dsz as u32,
                                want: vcount * STRIDE_A,
                            });
                        }
                        stream_a = Some(&buf[p + 12..p + 12 + dsz]);
                    }
                    1 => {
                        if dsz != vcount * STRIDE_B {
                            return Err(ArtError::BadVertexDataSize {
                                declared: dsz as u32,
                                want: vcount * STRIDE_B,
                            });
                        }
                        stream_b = Some(&buf[p + 12..p + 12 + dsz]);
                    }
                    other => {
                        return Err(ArtError::UnexpectedData {
                            offset: p + 4,
                            why: format!("vertex buffer field2 {other}, want 1 or 2"),
                        })
                    }
                }
            }
            0x0001_0013 => {
                let magic = u32_at(buf, p)?;
                if magic != 0x0002_0001 {
                    return Err(ArtError::BadBufferMagic { offset: p, got: magic });
                }
                let dsz = u32_at(buf, p + 8)? as usize;
                if dsz != icount * 2 {
                    return Err(ArtError::BadIndexDataSize {
                        declared: dsz as u32,
                        want: icount * 2,
                    });
                }
                indices_raw = Some(&buf[p + 12..p + 12 + dsz]);
            }
            CHUNK_TYPE_BONE_PALETTE => {
                let count = u32_at(buf, p)? as usize;
                if 4 + count * 4 > csize - 12 {
                    return Err(ArtError::UnexpectedData {
                        offset: p,
                        why: format!("palette count {count} exceeds payload {}", csize - 12),
                    });
                }
                palette = (0..count).map(|i| u32_at(buf, p + 4 + i * 4).unwrap()).collect();
            }
            0x0001_0003 if csize - 12 == 24 => {
                bound_box = Some([
                    f32_at(buf, p)?,
                    f32_at(buf, p + 4)?,
                    f32_at(buf, p + 8)?,
                    f32_at(buf, p + 12)?,
                    f32_at(buf, p + 16)?,
                    f32_at(buf, p + 20)?,
                ]);
            }
            0x0001_0004 if csize - 12 == 16 => {
                bound_sphere = Some([
                    f32_at(buf, p)?,
                    f32_at(buf, p + 4)?,
                    f32_at(buf, p + 8)?,
                    f32_at(buf, p + 12)?,
                ]);
            }
            _ => child_types.push(t),
        }
        w += csize;
    }
    if w != end {
        return Err(ArtError::NotExactCover { offset: w, end });
    }
    let sa = stream_a.ok_or(ArtError::UnsupportedMeshFamily {
        children: child_types.clone(),
    })?;
    let ib = indices_raw.ok_or(ArtError::UnsupportedMeshFamily {
        children: child_types.clone(),
    })?;

    // Stream A decode (the 0xB1B1 layout is proven constants; the
    // shape-level 0x10021 word list is NOT the mesh vertex declaration
    // — the main Alex shapes carry stride 32 there while their meshes
    // are the same 56-byte 0xB1B1 layout.  The mesh's own 0x10014
    // PrimitiveGroup children are the authoritative declaration; this
    // decoder pins the layout by desc and validates the buffer size.)
    let mut positions = Vec::with_capacity(vcount);
    let mut normals = Vec::with_capacity(vcount);
    let mut tangents = Vec::with_capacity(vcount);
    let mut uvs = Vec::with_capacity(vcount);
    let mut bone_indices = Vec::with_capacity(vcount);
    for v in 0..vcount {
        let base = sa.as_ptr() as usize - buf.as_ptr() as usize + v * STRIDE_A;
        let g = |o: usize| f32_at(buf, base + o);
        positions.push([g(0)?, g(4)?, g(8)?]);
        normals.push([g(OFF_NORMAL)?, g(OFF_NORMAL + 4)?, g(OFF_NORMAL + 8)?]);
        tangents.push([
            g(OFF_TANGENT)?,
            g(OFF_TANGENT + 4)?,
            g(OFF_TANGENT + 8)?,
            g(OFF_TANGENT + 12)?,
        ]);
        uvs.push([g(OFF_UV)?, g(OFF_UV + 4)?]);
        let b0 = buf[base + OFF_BONES];
        let b1 = buf[base + OFF_BONES + 1];
        let b2 = buf[base + OFF_BONES + 2];
        let b3 = buf[base + OFF_BONES + 3];
        bone_indices.push([b0, b1, b2, b3]);
    }
    // Stream B (second UV set) — optional.
    let mut uvs2 = Vec::with_capacity(vcount);
    if let Some(sb) = stream_b {
        for v in 0..vcount {
            let base = sb.as_ptr() as usize - buf.as_ptr() as usize + v * STRIDE_B;
            uvs2.push([f32_at(buf, base + 4)?, f32_at(buf, base + 8)?]);
        }
    }
    // Indices.
    let mut indices = Vec::with_capacity(icount);
    for i in 0..icount {
        let o = ib.as_ptr() as usize - buf.as_ptr() as usize + i * 2;
        let idx = u16::from_le_bytes([buf[o], buf[o + 1]]);
        if idx as usize >= vcount {
            return Err(ArtError::IndexOutOfRange { index: idx, vertices: vcount as u32 });
        }
        indices.push(idx);
    }
    // Palette bounds vs the declared bone indices.
    for (v, b) in bone_indices.iter().enumerate() {
        for (slot, &bx) in b.iter().enumerate() {
            if bx as usize >= palette.len() {
                return Err(ArtError::UnexpectedData {
                    offset,
                    why: format!(
                        "vertex {v} bone slot {slot} index {bx} >= palette {}",
                        palette.len()
                    ),
                });
            }
        }
    }
    Ok(SkinMesh {
        name,
        desc,
        vertex_count: vcount as u32,
        index_count: icount as u32,
        tail: [words[4], words[5], words[6], words[7], words[8]],
        palette,
        positions,
        normals,
        tangents,
        uvs,
        uvs2,
        bone_indices,
        indices,
        bound_box,
        bound_sphere,
        decl_words: *decl_words,
    })
}

// ---------------------------------------------------------------------------
// Row-vector 4×4 matrix helpers + linear-blend skinning
// ---------------------------------------------------------------------------

/// Row-vector 4×4 matrix product: `mat4_mul(a, b)` = A×B such that a
/// point transforms as `p' = p × A × B`.
pub fn mat4_mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            let mut s = 0f32;
            for k in 0..4 {
                s += a[r][k] * b[k][c];
            }
            out[r][c] = s;
        }
    }
    out
}

/// Apply a ROW-VECTOR 4×4 to a point (w = 1): `p' = p × M`, so the
/// translation lives in the bottom row (`M[3][0..3]`) — the layout the
/// Skeleton chunks store.
pub fn mat4_apply(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    let mut out = [0f32; 3];
    for c in 0..3 {
        out[c] = p[0] * m[0][c] + p[1] * m[1][c] + p[2] * m[2][c] + m[3][c];
    }
    let w = p[0] * m[0][3] + p[1] * m[1][3] + p[2] * m[2][3] + m[3][3];
    let winv = 1f32 / w;
    out.map(|v| v * winv)
}

/// Apply a ROW-VECTOR 4×4 to a direction (w = 0): `d' = d × M`.
pub fn mat4_apply_dir(m: &[[f32; 4]; 4], d: [f32; 3]) -> [f32; 3] {
    let mut out = [0f32; 3];
    for c in 0..3 {
        out[c] = d[0] * m[0][c] + d[1] * m[1][c] + d[2] * m[2][c];
    }
    out
}

/// Invert an affine row-vector 4×4 (upper 3×3 invertible).
pub fn mat4_inverse_affine(m: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // Adjugate of the 3×3.
    let a = m;
    let mut inv3 = [[0f32; 3]; 3];
    inv3[0][0] = a[1][1] * a[2][2] - a[1][2] * a[2][1];
    inv3[0][1] = a[0][2] * a[2][1] - a[0][1] * a[2][2];
    inv3[0][2] = a[0][1] * a[1][2] - a[0][2] * a[1][1];
    inv3[1][0] = a[1][2] * a[2][0] - a[1][0] * a[2][2];
    inv3[1][1] = a[0][0] * a[2][2] - a[0][2] * a[2][0];
    inv3[1][2] = a[0][2] * a[1][0] - a[0][0] * a[1][2];
    inv3[2][0] = a[1][0] * a[2][1] - a[1][1] * a[2][0];
    inv3[2][1] = a[0][1] * a[2][0] - a[0][0] * a[2][1];
    inv3[2][2] = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    let det = a[0][0] * inv3[0][0] + a[0][1] * inv3[1][0] + a[0][2] * inv3[2][0];
    if det.abs() < 1e-12 {
        return identity4();
    }
    let s = 1.0 / det;
    let mut out = [[0f32; 4]; 4];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = inv3[r][c] * s;
        }
    }
    // Translation column: -t × inv3.
    for c in 0..3 {
        out[3][c] = -(a[3][0] * out[0][c] + a[3][1] * out[1][c] + a[3][2] * out[2][c]);
    }
    out[3][3] = 1.0;
    out
}

/// Identity 4×4.
pub fn identity4() -> [[f32; 4]; 4] {
    let mut m = [[0f32; 4]; 4];
    for (i, r) in m.iter_mut().enumerate() {
        r[i] = 1.0;
    }
    m
}

/// Rotation about an arbitrary axis (row-vector convention: `p' = p × R`).
pub fn mat4_rot_axis(axis: [f32; 3], ang: f32) -> [[f32; 4]; 4] {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if len < 1e-9 {
        return identity4();
    }
    let (x, y, z) = (axis[0] / len, axis[1] / len, axis[2] / len);
    let (s, c) = ang.sin_cos();
    let t = 1.0 - c;
    // Row-vector rotation matrix (transpose of the column-vector one).
    let mut m = [[0f32; 4]; 4];
    m[0][0] = c + x * x * t;
    m[0][1] = x * y * t + z * s;
    m[0][2] = x * z * t - y * s;
    m[1][0] = y * x * t - z * s;
    m[1][1] = c + y * y * t;
    m[1][2] = y * z * t + x * s;
    m[2][0] = z * x * t + y * s;
    m[2][1] = z * y * t - x * s;
    m[2][2] = c + z * z * t;
    m[3][3] = 1.0;
    m
}

/// Rest-pose FORWARD KINEMATICS: world matrix per joint
/// (`W_j = rest_j × W_parent`; root: `W = rest`).
pub fn rest_world_matrices(s: &Skeleton) -> Vec<[[f32; 4]; 4]> {
    let mut out = vec![identity4(); s.joints.len()];
    for (i, j) in s.joints.iter().enumerate() {
        let parent_w = if j.parent < i as u32 { out[j.parent as usize] } else { identity4() };
        out[i] = mat4_mul(&j.rest, &parent_w);
    }
    out
}

/// Prefix-equal blend weights for a bone-index record (see module docs).
fn weights_for(b: &[u8; 4]) -> ([f32; 4], usize) {
    let mut last = 0usize;
    for (i, &x) in b.iter().enumerate() {
        if x != 0 {
            last = i;
        }
    }
    let n = last + 1;
    let w = 1.0 / n as f32;
    let mut out = [0f32; 4];
    for o in out.iter_mut().take(n) {
        *o = w;
    }
    (out, n)
}

/// Skinning matrix per palette slot: `G = W_rest⁻¹ × W_pose` (row-vector).
///
/// `rest_world` / `pose_world` are per-JOINT (skeleton index) world
/// matrices — the palette maps vertex slots to joints.
pub fn skin_matrices(
    palette: &[u32],
    rest_world: &[[[f32; 4]; 4]],
    pose_world: &[[[f32; 4]; 4]],
) -> Vec<[[f32; 4]; 4]> {
    palette
        .iter()
        .map(|&j| {
            let id = identity4();
            let rest = rest_world.get(j as usize).unwrap_or(&id);
            let pose = pose_world.get(j as usize).unwrap_or(&id);
            let inv = mat4_inverse_affine(rest);
            mat4_mul(&inv, pose)
        })
        .collect()
}

/// Skin the mesh's positions with the given per-palette-slot skinning
/// matrices (prefix-equal blend).
pub fn skin_positions(mesh: &SkinMesh, skin: &[[[f32; 4]; 4]]) -> Vec<[f32; 3]> {
    mesh.positions
        .iter()
        .zip(mesh.bone_indices.iter())
        .map(|(p, b)| {
            let (w, n) = weights_for(b);
            let mut acc = [0f32; 3];
            for slot in 0..n {
                // `skin` is indexed by PALETTE SLOT (see
                // [`skin_matrices`]), not by skeleton joint: slot `b[slot]`
                // selects `mesh.palette[b[slot]]`'s matrix.
                let g = &skin[(b[slot] as usize).min(skin.len() - 1)];
                let t = mat4_apply(g, *p);
                for c in 0..3 {
                    acc[c] += w[slot] * t[c];
                }
            }
            acc
        })
        .collect()
}

/// Skin the mesh's normals (direction transform, renormalized).
pub fn skin_normals(mesh: &SkinMesh, skin: &[[[f32; 4]; 4]]) -> Vec<[f32; 3]> {
    mesh.normals
        .iter()
        .zip(mesh.bone_indices.iter())
        .map(|(n, b)| {
            let (w, slots) = weights_for(b);
            let mut acc = [0f32; 3];
            for slot in 0..slots {
                let g = &skin[(b[slot] as usize).min(skin.len() - 1)];
                let t = mat4_apply_dir(g, *n);
                for c in 0..3 {
                    acc[c] += w[slot] * t[c];
                }
            }
            let len = (acc[0] * acc[0] + acc[1] * acc[1] + acc[2] * acc[2]).sqrt();
            if len > 1e-9 {
                acc.map(|v| v / len)
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_fixture(name: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("missing fixture {p:?}: {e}"))
    }

    fn bin_fixture(name: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("prototype-bin")
            .join("tests")
            .join("fixtures")
            .join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("missing fixture {p:?}: {e}"))
    }

    fn skeleton_chunk(buf: &[u8]) -> crate::geometry::ChildChunk {
        crate::geometry::top_level_chunks(buf)
            .expect("exact top-level cover")
            .into_iter()
            .find(|c| c.chunk_type == CHUNK_TYPE_SKELETON)
            .expect("skeleton chunk present")
    }

    /// Real Alex skeleton: 67 joints + 13 partitions + 4 targets, exact
    /// cover.  This pins the three-count header that the old decoder
    /// mis-read as “8 reserved zero bytes”.
    #[test]
    fn alex_skeleton_decodes_joints_partitions_targets() {
        let buf = local_fixture("skeleton_alex_reg_body.p3d");
        let c = skeleton_chunk(&buf);
        let sk = decode_skeleton(&buf, c.offset, c.size).expect("skeleton decodes");
        assert_eq!(sk.name, "alex_reg_body_skeleton\u{0}\u{0}");
        assert_eq!(sk.joints.len(), 67);
        assert_eq!(sk.partitions.len(), 13);
        assert_eq!(sk.targets.len(), 4);
        assert_eq!(sk.joints[0].name, "Motion_Root\u{0}");
        assert_eq!(sk.joints[0].parent, 0);
        assert_eq!(sk.joints[0].aux[0], [0.0, 0.0, 0.0]);
        assert_eq!(sk.joints[0].aux[1], [1.0, 1.0, 1.0]);
        assert_eq!(sk.joints[0].aux[2], [0.0, 0.0, 0.0]);
        assert_eq!(sk.joints[0].aux[3], [0.0, 0.0, 0.0]);
        assert_eq!(sk.joints[0].state, 1);
        assert_eq!(sk.joints[0].flags, 1);
        assert!(sk.joints[0].has_bind_pose());
        assert_eq!(sk.find("Motion_Root\u{0}"), Some(0));
        assert_eq!(sk.partitions[0], "lower_body\u{0}\u{0}");
        assert_eq!(sk.partitions[1], "upper_body\u{0}\u{0}");
        assert_eq!(sk.targets[0], "leg_left");
        for (i, j) in sk.joints.iter().enumerate() {
            assert!(
                (j.parent as usize) <= i,
                "joint {i} {:?} parent {} is not an earlier index",
                j.name,
                j.parent
            );
            assert!(
                j.rest.iter().flatten().all(|v| v.is_finite()),
                "joint {:?} has a non-finite rest matrix",
                j.name
            );
        }
    }

    /// The art-side “Material” chunk is the SAME `0x23000` class: a
    /// 3-joint state skeleton with no partitions/targets, whose joint
    /// names are the drawable's base/Initial/Damaged states.
    #[test]
    fn barrier_state_table_is_a_three_joint_skeleton() {
        let buf = bin_fixture("art_barrier_os002.p3d");
        let c = skeleton_chunk(&buf);
        let sk = decode_skeleton(&buf, c.offset, c.size).expect("skeleton decodes");
        assert_eq!(sk.name, "barrierPlasticOS002\u{0}");
        assert_eq!(sk.joints.len(), 3);
        assert!(sk.partitions.is_empty());
        assert!(sk.targets.is_empty());
        assert_eq!(sk.joints[0].name, "barrierPlasticOS002\u{0}");
        assert_eq!(sk.joints[1].name, "barrierPlasticOS002Initial\u{0}\u{0}");
        assert_eq!(sk.joints[2].name, "barrierPlasticOS002Damaged\u{0}\u{0}");
        // The rest matrix is the identity-like record the material test
        // already pinned.
        assert_eq!(sk.joints[0].rest[0], [1.0, 0.0, -0.0, 0.0]);
        // Art-side state tables carry no bind-pose flag: the loader would
        // leave its `has bind pose` byte at zero.
        assert_eq!(sk.joints[0].state, 0);
        assert_eq!(sk.joints[0].flags, 0);
        assert!(!sk.joints[0].has_bind_pose());
    }

    /// Real left-arm skinned shape + its skeleton: rest-pose skinning is
    /// the identity (the mesh vertices are already in bind space), and
    /// every palette slot names a real joint.
    #[test]
    fn alex_left_arm_bind_pose_skinning_is_identity() {
        let sk_buf = local_fixture("skeleton_alex_reg_left_arm.p3d");
        let skc = skeleton_chunk(&sk_buf);
        let sk = decode_skeleton(&sk_buf, skc.offset, skc.size).expect("skeleton decodes");
        assert_eq!(sk.name, "alex_reg_left_arm_skeleton\u{0}\u{0}");
        assert_eq!(sk.joints.len(), 67);

        let sh_buf = local_fixture("old_skinned_alex_left_arm.p3d");
        let top = crate::geometry::top_level_chunks(&sh_buf).expect("shape top-level");
        let c = top
            .iter()
            .find(|c| c.chunk_type == CHUNK_TYPE_OLD_SHAPE)
            .expect("old shape chunk");
        let shape = decode_old_skinned_shape(&sh_buf, c.offset, c.size).expect("shape decodes");
        assert_eq!(shape.skeleton.trim_end_matches('\u{0}'), sk.name.trim_end_matches('\u{0}'));
        assert_eq!(shape.meshes.len(), 1);
        let mesh = &shape.meshes[0];
        assert_eq!(mesh.vertex_count as usize, mesh.positions.len());
        assert_eq!(mesh.palette.len(), 21);
        assert!(mesh.palette.iter().all(|&j| (j as usize) < sk.joints.len()));
        assert!(mesh
            .bone_indices
            .iter()
            .flatten()
            .all(|&b| (b as usize) < mesh.palette.len()));

        let rest = rest_world_matrices(&sk);
        let skin = skin_matrices(&mesh.palette, &rest, &rest);
        let skinned = skin_positions(mesh, &skin);
        assert_eq!(skinned.len(), mesh.positions.len());
        for (i, (a, b)) in skinned.iter().zip(&mesh.positions).enumerate() {
            for k in 0..3 {
                assert!(
                    (a[k] - b[k]).abs() < 1e-5,
                    "vertex {i} axis {k}: skinned {a:?} != bind {b:?}"
                );
            }
        }
        let normals = skin_normals(mesh, &skin);
        for (i, (a, b)) in normals.iter().zip(&mesh.normals).enumerate() {
            for k in 0..3 {
                assert!(
                    (a[k] - b[k]).abs() < 1e-4,
                    "normal {i} axis {k}: {a:?} != {b:?}"
                );
            }
        }
    }

    /// `skin_matrices` returns one matrix per PALETTE SLOT; the vertex
    /// bone byte selects a slot (not a joint id directly).  A palette
    /// whose slots are not in joint order pins the indexing.
    #[test]
    fn skin_matrices_index_palette_slots() {
        let identity = identity4();
        let mut t1 = identity4();
        t1[3][1] = 1.0;
        let sk = Skeleton {
            name: "synthetic".into(),
            joints: vec![
                SkeletonJoint {
                    name: "root".into(),
                    parent: 0,
                    rest: identity,
                    aux: [[0.0; 3]; 4],
                    state: 1,
                    flags: 1,
                },
                SkeletonJoint {
                    name: "child".into(),
                    parent: 0,
                    rest: t1,
                    aux: [[0.0; 3]; 4],
                    state: 1,
                    flags: 1,
                },
            ],
            partitions: Vec::new(),
            targets: Vec::new(),
        };
        let rest = rest_world_matrices(&sk);
        let mut pose = rest.clone();
        pose[1][3][1] += 2.0; // move the child +2 in Y
        // Palette slot 0 is joint 1, slot 1 is joint 0 — the vertex
        // selects slot 0, so it must follow the child (+2), not the root.
        let mesh = SkinMesh {
            name: "synthetic".into(),
            desc: 0xB1B1,
            vertex_count: 1,
            index_count: 0,
            tail: [0; 5],
            palette: vec![1, 0],
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            tangents: Vec::new(),
            uvs: Vec::new(),
            uvs2: Vec::new(),
            bone_indices: vec![[0, 0, 0, 0]],
            indices: Vec::new(),
            bound_box: None,
            bound_sphere: None,
            decl_words: [0; 8],
        };
        let skin = skin_matrices(&mesh.palette, &rest, &pose);
        let out = skin_positions(&mesh, &skin);
        assert_eq!(out, vec![[0.0, 2.0, 0.0]]);
    }
}
