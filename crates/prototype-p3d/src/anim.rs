//! Pure3D animation tracks (`0x0012_1000`) + the anim→skeleton pose
//! sampler that drives the skinned-character renderer.
//!
//! # Proven layout
//!
//! A track is a chunk tree, not a flat byte stream:
//!
//! ```text
//! 0x121000 Animation
//!   +12  u32 version (0)
//!   +16  pascal name
//!        fourcc kind (`PTRN`, `CAM\0`, `EXP\0`, …)
//!        f32 frame_count
//!        f32 frames_per_second
//!        u32 cyclic
//!   children:
//!     0x121002 AnimationGroupList
//!       +12 u32 version, +16 u32 group_count
//!       children: group_count × 0x121001 AnimationGroup
//!         0x121001 AnimationGroup
//!           +12 u32 version, pascal name, u32 group_id, u32 channel_count
//!           children: channel chunks
//!     0x121006 AnimationSize  (per-channel-type key counts; not needed)
//!     0x121401 region, 0x121402 tail
//! ```
//!
//! Every animation chunk in the real Prototype data stores its **own
//! payload end** in the second prelude word (`uid`): `offset + uid` is
//! the first child chunk, and `offset + size` is the end of the whole
//! chunk.  The decoder below does not trust that word for offsets — it
//! computes each payload end from the documented field layout and then
//! requires the remaining bytes to be a valid child run.  Both views
//! agree on every real fixture.
//!
//! Channel layouts (Scarface `FORMATS.md`, `p3d.py`, and the real
//! `alex_loco_run_n` fixture):
//!
//! ```text
//! 0x121112 CompressedQuaternion2   u32 ver, 4cc param, u32 keys,
//!                                  u16 frames[keys], 3×i16/32767 per key
//!                                  (w = sqrt(1-x²-y²-z²))
//! 0x121114 ByteQuaternion          same header, 3×i8/127 per key
//! 0x121105 Quaternion              same header, 4×f32 per key
//! 0x121119 CompressedVector3       same header, 3×f16 per key
//! 0x121118 CompressedVector2       u32 ver, 4cc param, u16 mapping,
//!                                  3×f32 constants, u32 keys,
//!                                  u16 frames[keys], 2×f16 per key
//! 0x121102 Vector1DOF              same header with 1×f32 per key
//! 0x121100 Float1 / 0x121101 Float2 / 0x121104 Vector3
//! 0x121110 ChannelInterpolation    u32 ver, u32 interpolate (child)
//! ```
//!
//! Translations are **absolute local translations** in the skeleton's
//! row-vector convention.  For the DOF forms the non-animated
//! components stay at the three stored constants; for the compressed
//! vector forms the stored values are the full translation.  The 2-DOF
//! `mapping` word names the **constant** axis: `0` = x, `1` = y,
//! `2` = z (so `mapping == 2` carries x then y).
//!
//! The pose sampler composes parent-first with the same row-vector
//! convention as [`crate::skin::rest_world_matrices`]:
//! `world_i = local_i × world_parent`.

use crate::geometry::{pascal_at, ArtError};
use crate::skin::{identity4, mat4_mul, Skeleton};

// ---------------------------------------------------------------------------
// Chunk ids
// ---------------------------------------------------------------------------

/// `0x121000` — Animation (track root).
pub const CHUNK_TYPE_ANIM_TRACK: u32 = 0x0012_1000;
/// `0x121001` — Animation Group (one bone/target).
pub const CHUNK_TYPE_ANIM_GROUP: u32 = 0x0012_1001;
/// `0x121002` — Animation Group List.
pub const CHUNK_TYPE_ANIM_GROUP_LIST: u32 = 0x0012_1002;
/// `0x121006` — Animation Size (key-count table; not needed to sample).
pub const CHUNK_TYPE_ANIM_SIZE: u32 = 0x0012_1006;
/// `0x121007` — Animation Size entry.
pub const CHUNK_TYPE_ANIM_SIZE_ENTRY: u32 = 0x0012_1007;
/// `0x02f00000` — opaque animation data block observed on long radio/
/// cutscene `PTRN` tracks (e.g. `alex_act_air_strike_radio_001_P`).  It
/// sits between `0x121006` and `0x121002`; its payload is not needed to
/// sample the skeletal group list that follows, so it is skipped.
pub const CHUNK_TYPE_ANIM_OPAQUE: u32 = 0x02f0_0000;
/// `0x121400` — Animation region header.
pub const CHUNK_TYPE_ANIM_REGION_HEADER: u32 = 0x0012_1400;
/// `0x121401` — Animation region (`left_leg`, … frame ranges).
pub const CHUNK_TYPE_ANIM_REGION: u32 = 0x0012_1401;
/// `0x121402` — Animation tail record.
pub const CHUNK_TYPE_ANIM_TAIL: u32 = 0x0012_1402;

/// `0x121110` — Channel interpolation mode (child of every channel).
pub const CHUNK_TYPE_INTERP: u32 = 0x0012_1110;
/// `0x121100` — Float1 channel.
pub const CHUNK_TYPE_FLOAT1: u32 = 0x0012_1100;
/// `0x121101` — Float2 channel.
pub const CHUNK_TYPE_FLOAT2: u32 = 0x0012_1101;
/// `0x121102` — Vector1DOF channel (one moving axis + constants).
pub const CHUNK_TYPE_VECTOR1DOF: u32 = 0x0012_1102;
/// `0x121103` — Vector2DOF channel.
pub const CHUNK_TYPE_VECTOR2DOF: u32 = 0x0012_1103;
/// `0x121104` — Vector3 channel (three f32 per key).
pub const CHUNK_TYPE_VECTOR3: u32 = 0x0012_1104;
/// `0x121105` — float quaternion channel.
pub const CHUNK_TYPE_QUATERNION: u32 = 0x0012_1105;
/// `0x121112` — Compressed Quaternion 2 (3×i16/32767).
pub const CHUNK_TYPE_QUAT16: u32 = 0x0012_1112;
/// `0x121114` — Byte Quaternion (3×i8/127).
pub const CHUNK_TYPE_QUAT8: u32 = 0x0012_1114;
/// `0x121118` — Compressed Vector2 (2×f16 + constants).
pub const CHUNK_TYPE_TRAN16_2: u32 = 0x0012_1118;
/// `0x121119` — Compressed Vector3 (3×f16).
pub const CHUNK_TYPE_TRAN16_3: u32 = 0x0012_1119;

// ---------------------------------------------------------------------------
// Header types
// ---------------------------------------------------------------------------

/// The animation kind fourcc after the track name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimKind {
    /// Pose animation (`PTRN`).
    Ptrn,
    /// Camera animation (`CAM\0`).
    Cam,
    /// Expression animation (`EXP\0`).
    Exp,
    /// Anything else, preserved byte-exactly.
    Unknown([u8; 4]),
}

impl AnimKind {
    /// Decode the fourcc.
    pub fn from_word(word: [u8; 4]) -> Self {
        match &word {
            b"PTRN" => Self::Ptrn,
            b"CAM\0" => Self::Cam,
            b"EXP\0" => Self::Exp,
            _ => Self::Unknown(word),
        }
    }

    /// Short report tag.
    pub fn tag(&self) -> &'static str {
        match self {
            Self::Ptrn => "PTRN",
            Self::Cam => "CAM",
            Self::Exp => "EXP",
            Self::Unknown(_) => "UNKN",
        }
    }
}

/// One animation key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    /// Rotation quaternion (x, y, z, w), unit length.
    Rot { x: f32, y: f32, z: f32, w: f32 },
    /// Absolute local translation in metres.
    Tran { x: f32, y: f32, z: f32 },
}

impl Key {
    /// Interpolate two keys.  Rotations use SLERP with double-cover
    /// handling; translations lerp.  `t` outside 0..1 clamps.
    pub fn lerped_to(&self, other: &Key, t: f32) -> Key {
        if t <= 0.0 {
            return *self;
        }
        if t >= 1.0 {
            return *other;
        }
        match (self, other) {
            (
                Key::Rot { x: ax, y: ay, z: az, w: aw },
                Key::Rot { x: bx, y: by, z: bz, w: bw },
            ) => {
                let mut bx = *bx;
                let mut by = *by;
                let mut bz = *bz;
                let mut bw = *bw;
                let mut dot = ax * bx + ay * by + az * bz + aw * bw;
                if dot < 0.0 {
                    bx = -bx;
                    by = -by;
                    bz = -bz;
                    bw = -bw;
                    dot = -dot;
                }
                if dot > 0.9995 {
                    let (x, y, z, w) = (
                        ax + (bx - ax) * t,
                        ay + (by - ay) * t,
                        az + (bz - az) * t,
                        aw + (bw - aw) * t,
                    );
                    let inv = 1.0 / (x * x + y * y + z * z + w * w).max(1e-12).sqrt();
                    return Key::Rot { x: x * inv, y: y * inv, z: z * inv, w: w * inv };
                }
                let theta = dot.clamp(-1.0, 1.0).acos();
                let sin_t = theta.sin();
                if sin_t.abs() < 1e-9 {
                    return *self;
                }
                let wa = ((1.0 - t) * theta).sin() / sin_t;
                let wb = (t * theta).sin() / sin_t;
                Key::Rot {
                    x: ax * wa + bx * wb,
                    y: ay * wa + by * wb,
                    z: az * wa + bz * wb,
                    w: aw * wa + bw * wb,
                }
            }
            (
                Key::Tran { x: ax, y: ay, z: az },
                Key::Tran { x: bx, y: by, z: bz },
            ) => Key::Tran {
                x: ax + (bx - ax) * t,
                y: ay + (by - ay) * t,
                z: az + (bz - az) * t,
            },
            _ => *self,
        }
    }
}

/// A sparse key list: frame positions plus keys.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    /// Number of keys declared by the chunk.
    pub count: u32,
    /// Key frame positions (track frame space).
    pub frames: Vec<u16>,
    /// Keys, aligned with `frames`.
    pub keys: Vec<Key>,
}

impl Channel {
    /// Sample at integer frame `f`, bracketing sparse keys and clamping
    /// outside the key span.  `None` only for an empty channel.
    pub fn key_at_frame(&self, f: usize) -> Option<Key> {
        let n = self.frames.len().min(self.keys.len());
        if n == 0 {
            return None;
        }
        if f <= self.frames[0] as usize {
            return Some(self.keys[0]);
        }
        if f >= self.frames[n - 1] as usize {
            return Some(self.keys[n - 1]);
        }
        for k in 0..n - 1 {
            let a = self.frames[k] as usize;
            let b = self.frames[k + 1] as usize;
            if f >= a && f <= b {
                let t = if b > a { (f - a) as f32 / (b - a) as f32 } else { 0.0 };
                return Some(self.keys[k].lerped_to(&self.keys[k + 1], t));
            }
        }
        Some(self.keys[n - 1])
    }

    /// Sample at fractional frame `frame`, interpolating between the
    /// two bracketing integer frames (smooth playback above the track's
    /// own fps).  Clamps outside the key span like [`Self::key_at_frame`].
    pub fn key_at(&self, frame: f32) -> Option<Key> {
        let f = frame.max(0.0);
        let a = f.floor() as usize;
        let frac = f - a as f32;
        let ka = self.key_at_frame(a)?;
        if frac <= 0.0 {
            return Some(ka);
        }
        match self.key_at_frame(a + 1) {
            Some(kb) => Some(ka.lerped_to(&kb, frac)),
            None => Some(ka),
        }
    }

    /// Number of decoded keys.
    pub fn len(&self) -> usize {
        self.keys.len().min(self.frames.len())
    }

    /// Whether the channel has no keys.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `0x121102` Vector1DOF: one moving axis, the other two stay at the
/// stored constants.
#[derive(Debug, Clone, PartialEq)]
pub struct DofChannel {
    /// Moving axis: 0 = x, 1 = y, 2 = z.
    pub dyn_index: u16,
    /// Base components for all three axes.
    pub constants: [f32; 3],
    /// Key frame positions.
    pub frames: Vec<u16>,
    /// Moving-axis values (absolute local translation component).
    pub values: Vec<f32>,
}

impl DofChannel {
    fn scalar_at_frame(&self, f: usize) -> Option<f32> {
        let n = self.frames.len().min(self.values.len());
        if n == 0 {
            return None;
        }
        if f <= self.frames[0] as usize {
            return Some(self.values[0]);
        }
        if f >= self.frames[n - 1] as usize {
            return Some(self.values[n - 1]);
        }
        for k in 0..n - 1 {
            let a = self.frames[k] as usize;
            let b = self.frames[k + 1] as usize;
            if f >= a && f <= b {
                let t = if b > a { (f - a) as f32 / (b - a) as f32 } else { 0.0 };
                return Some(self.values[k] + (self.values[k + 1] - self.values[k]) * t);
            }
        }
        Some(self.values[n - 1])
    }

    /// Full local translation at integer frame `f`.
    pub fn value_at_frame(&self, f: usize) -> Option<[f32; 3]> {
        let v = self.scalar_at_frame(f)?;
        let mut out = self.constants;
        out[(self.dyn_index as usize).min(2)] = v;
        Some(out)
    }

    /// Full local translation at fractional frame `frame`.
    pub fn value_at(&self, frame: f32) -> Option<[f32; 3]> {
        let f = frame.max(0.0);
        let a = f.floor() as usize;
        let frac = f - a as f32;
        let va = self.scalar_at_frame(a)?;
        let v = if frac <= 0.0 {
            va
        } else {
            match self.scalar_at_frame(a + 1) {
                Some(vb) => va + (vb - va) * frac,
                None => va,
            }
        };
        let mut out = self.constants;
        out[(self.dyn_index as usize).min(2)] = v;
        Some(out)
    }

    /// Net displacement of the moving axis over the whole key span.
    pub fn cycle_travel(&self) -> f32 {
        match (self.values.first(), self.values.last()) {
            (Some(a), Some(b)) => b - a,
            _ => 0.0,
        }
    }
}

/// `0x121118` Compressed Vector2: two moving axes (f16) and one constant
/// axis named by `mapping`.
#[derive(Debug, Clone, PartialEq)]
pub struct Dof2Channel {
    /// The **constant** axis: 0 = x, 1 = y, 2 = z.
    pub mapping: u16,
    /// Base components for all three axes.
    pub constants: [f32; 3],
    /// Key frame positions.
    pub frames: Vec<u16>,
    /// Two moving-axis values per key, in axis order.
    pub values: Vec<[f32; 2]>,
}

impl Dof2Channel {
    fn pair_at_frame(&self, f: usize) -> Option<[f32; 2]> {
        let n = self.frames.len().min(self.values.len());
        if n == 0 {
            return None;
        }
        if f <= self.frames[0] as usize {
            return Some(self.values[0]);
        }
        if f >= self.frames[n - 1] as usize {
            return Some(self.values[n - 1]);
        }
        for k in 0..n - 1 {
            let a = self.frames[k] as usize;
            let b = self.frames[k + 1] as usize;
            if f >= a && f <= b {
                let t = if b > a { (f - a) as f32 / (b - a) as f32 } else { 0.0 };
                let p = self.values[k];
                let q = self.values[k + 1];
                return Some([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        Some(self.values[n - 1])
    }

    /// Full local translation at integer frame `f`.
    pub fn value_at_frame(&self, f: usize) -> Option<[f32; 3]> {
        let v = self.pair_at_frame(f)?;
        let mut out = self.constants;
        let (a, b) = match self.mapping {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        out[a] = v[0];
        out[b] = v[1];
        Some(out)
    }

    /// Full local translation at fractional frame `frame`.
    pub fn value_at(&self, frame: f32) -> Option<[f32; 3]> {
        let f = frame.max(0.0);
        let a = f.floor() as usize;
        let frac = f - a as f32;
        let va = self.pair_at_frame(a)?;
        let v = if frac <= 0.0 {
            va
        } else {
            match self.pair_at_frame(a + 1) {
                Some(vb) => [va[0] + (vb[0] - va[0]) * frac, va[1] + (vb[1] - va[1]) * frac],
                None => va,
            }
        };
        let mut out = self.constants;
        let (a, b) = match self.mapping {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        out[a] = v[0];
        out[b] = v[1];
        Some(out)
    }
}

/// One per-bone group: the bone name plus whichever channels the group
/// carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimGroup {
    /// Bone/target name (NUL-trimmed).
    pub bone_name: String,
    /// Group id from the chunk (skeleton joint index or target index).
    pub group_id: u32,
    /// Primary rotation channel (`0x121112`).
    pub rot: Option<Channel>,
    /// Translation channel (`0x121119`, `0x121105`, `0x121104`, …).
    pub tran: Option<Channel>,
    /// Compact byte-quaternion rotation (`0x121114`), used only when no
    /// primary `rot` exists.
    pub rot_compact: Option<Channel>,
    /// Root-motion 1-DOF translation (`0x121102`).
    pub dof: Option<DofChannel>,
    /// 2-DOF translation (`0x121118`).
    pub dof2: Option<Dof2Channel>,
    /// Channel ids this decoder does not need to sample (recorded so
    /// callers can report them honestly).
    pub unsupported_channels: Vec<u32>,
}

/// One decoded animation track.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTrack {
    /// Track name (`alex_loco_run_n`).
    pub name: String,
    /// Animation kind.
    pub kind: AnimKind,
    /// Declared frame count.
    pub frame_count: f32,
    /// Frames per second.
    pub fps: f32,
    /// Non-zero when the animation itself loops.
    pub cyclic: u32,
    /// Per-bone groups.
    pub groups: Vec<AnimGroup>,
}

impl AnimTrack {
    /// Duration in seconds (defensive: zero fps falls back to 30).
    pub fn duration_seconds(&self) -> f32 {
        let fps = if self.fps > 0.0 { self.fps } else { 30.0 };
        self.frame_count.max(0.0) / fps
    }

    /// Map a playback time to a track frame.  `looping` wraps at the
    /// declared frame count; otherwise the last frame is held.
    pub fn frame_at_time(&self, seconds: f32, looping: bool) -> f32 {
        let frames = self.frame_count.max(1.0);
        let fps = if self.fps > 0.0 { self.fps } else { 30.0 };
        let mut f = seconds.max(0.0) * fps;
        if looping {
            f %= frames;
        } else {
            f = f.min(frames - 1.0);
        }
        f.max(0.0)
    }
}

// ---------------------------------------------------------------------------
// Low-level readers
// ---------------------------------------------------------------------------

fn u16_at(buf: &[u8], off: usize) -> Result<u16, ArtError> {
    if off + 2 > buf.len() {
        return Err(ArtError::Truncated { offset: off, need: 2, got: buf.len().saturating_sub(off) });
    }
    Ok(u16::from_le_bytes([buf[off], buf[off + 1]]))
}

fn u32_at(buf: &[u8], off: usize) -> Result<u32, ArtError> {
    if off + 4 > buf.len() {
        return Err(ArtError::Truncated { offset: off, need: 4, got: buf.len().saturating_sub(off) });
    }
    Ok(u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]))
}

fn f32_at(buf: &[u8], off: usize) -> Result<f32, ArtError> {
    Ok(f32::from_bits(u32_at(buf, off)?))
}

fn i16_at(buf: &[u8], off: usize) -> Result<i16, ArtError> {
    Ok(i16::from_le_bytes([buf[off], buf[off + 1]]))
}

fn fourcc_at(buf: &[u8], off: usize) -> Result<[u8; 4], ArtError> {
    if off + 4 > buf.len() {
        return Err(ArtError::Truncated { offset: off, need: 4, got: buf.len().saturating_sub(off) });
    }
    Ok([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// IEEE 754 binary16 → f32 (correct subnormal scale).
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let mantissa = (h & 0x03ff) as f32;
    if exp == 0 {
        return sign * mantissa * 2.0f32.powi(-24);
    }
    if exp == 31 {
        return if mantissa == 0.0 { sign * f32::INFINITY } else { f32::NAN };
    }
    sign * (1.0 + mantissa / 1024.0) * 2.0f32.powi(exp - 15)
}

fn f16_at(buf: &[u8], off: usize) -> Result<f32, ArtError> {
    Ok(f16_to_f32(u16_at(buf, off)?))
}

// ---------------------------------------------------------------------------
// Chunk walking
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ChunkSpan {
    tag: u32,
    /// First payload byte (chunk offset + 12).
    payload: usize,
    /// End of the whole chunk (chunk offset + size).
    end: usize,
}

fn chunk_at(buf: &[u8], offset: usize, enclosing_end: usize) -> Result<ChunkSpan, ArtError> {
    if offset + 12 > enclosing_end {
        return Err(ArtError::Truncated {
            offset,
            need: 12,
            got: enclosing_end.saturating_sub(offset),
        });
    }
    let tag = u32_at(buf, offset)?;
    let size = u32_at(buf, offset + 8)? as usize;
    if size < 12 || offset + size > enclosing_end {
        return Err(ArtError::BadChunkSize {
            chunk_type: tag,
            offset,
            size,
            end: enclosing_end,
        });
    }
    Ok(ChunkSpan { tag, payload: offset + 12, end: offset + size })
}

fn child_chunks(buf: &[u8], start: usize, end: usize) -> Result<Vec<ChunkSpan>, ArtError> {
    let mut out = Vec::new();
    let mut q = start;
    while q < end {
        let c = chunk_at(buf, q, end)?;
        if c.end <= q {
            return Err(ArtError::NotExactCover { offset: q, end });
        }
        out.push(c);
        q = c.end;
    }
    if q != end {
        return Err(ArtError::NotExactCover { offset: q, end });
    }
    Ok(out)
}

fn read_frames(
    buf: &[u8],
    off: usize,
    count: usize,
    end: usize,
) -> Result<Vec<u16>, ArtError> {
    let need = count.checked_mul(2).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(u16_at(buf, off + i * 2)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Track header
// ---------------------------------------------------------------------------

pub fn anim_track_header(
    buf: &[u8],
    offset: usize,
    size: usize,
) -> Result<(String, AnimKind), ArtError> {
    let end = offset + size;
    let c = chunk_at(buf, offset, end)?;
    if c.tag != CHUNK_TYPE_ANIM_TRACK {
        return Err(ArtError::UnexpectedData {
            offset,
            why: format!("expected anim track {CHUNK_TYPE_ANIM_TRACK:#x}, got {:#x}", c.tag),
        });
    }
    let version = u32_at(buf, c.payload)?;
    if version > 1 {
        return Err(ArtError::UnexpectedVersion {
            offset: c.payload,
            got: version,
            want: 0,
        });
    }
    let (name, q) = pascal_at(buf, c.payload + 4, c.end)?;
    let kind = AnimKind::from_word(fourcc_at(buf, q)?);
    Ok((name.trim_end_matches('\u{0}').to_string(), kind))
}

/// Track name only (cheap; no channels decoded).
pub fn anim_track_name(buf: &[u8], offset: usize, size: usize) -> Result<String, ArtError> {
    Ok(anim_track_header(buf, offset, size)?.0)
}

/// Every top-level animation track in `buf`: `(offset, size, name)`.
///
/// Accepts either a bare chunk sequence or a `P3D\xff` file.  Real
/// `alex.p3d` carries 634 top-level `0x121000` tracks.
pub fn find_anim_tracks(buf: &[u8]) -> Vec<(usize, usize, String)> {
    let start = if buf.len() >= 12 && &buf[..4] == b"P3D\xff" { 12 } else { 0 };
    let mut out = Vec::new();
    let mut off = start;
    while off + 12 <= buf.len() {
        let Ok(tag) = u32_at(buf, off) else { break };
        let Ok(size) = u32_at(buf, off + 8) else { break };
        let size = size as usize;
        if size < 12 || off + size > buf.len() {
            break;
        }
        if tag == CHUNK_TYPE_ANIM_TRACK {
            if let Ok(name) = anim_track_name(buf, off, size) {
                out.push((off, size, name));
            }
        }
        off += size;
    }
    out
}

// ---------------------------------------------------------------------------
// Channel decoding
// ---------------------------------------------------------------------------

enum DecodedChannel {
    Rot(u32, Channel),
    Tran(Channel),
    Dof(DofChannel),
    Dof2(Dof2Channel),
    Unsupported(u32),
}

fn read_rot16(buf: &[u8], off: usize, count: usize, end: usize) -> Result<Vec<Key>, ArtError> {
    let need = count.checked_mul(6).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let o = off + i * 6;
        let x = i16_at(buf, o)? as f32 / 32767.0;
        let y = i16_at(buf, o + 2)? as f32 / 32767.0;
        let z = i16_at(buf, o + 4)? as f32 / 32767.0;
        keys.push(rot_key(x, y, z));
    }
    Ok(keys)
}

fn read_rot8(buf: &[u8], off: usize, count: usize, end: usize) -> Result<Vec<Key>, ArtError> {
    let need = count.checked_mul(3).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let o = off + i * 3;
        let x = buf[o] as i8 as f32 / 127.0;
        let y = buf[o + 1] as i8 as f32 / 127.0;
        let z = buf[o + 2] as i8 as f32 / 127.0;
        keys.push(rot_key(x, y, z));
    }
    Ok(keys)
}

fn rot_key(x: f32, y: f32, z: f32) -> Key {
    let w2 = 1.0 - x * x - y * y - z * z;
    if w2 >= 0.0 {
        Key::Rot { x, y, z, w: w2.sqrt() }
    } else {
        // Over-range fixed point: project the vector onto the unit
        // sphere and use w = 0 rather than emitting a non-unit quat.
        let len = (x * x + y * y + z * z).sqrt().max(1e-12);
        Key::Rot { x: x / len, y: y / len, z: z / len, w: 0.0 }
    }
}

fn read_quat_f32(buf: &[u8], off: usize, count: usize, end: usize) -> Result<Vec<Key>, ArtError> {
    let need = count.checked_mul(16).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let o = off + i * 16;
        let x = f32_at(buf, o)?;
        let y = f32_at(buf, o + 4)?;
        let z = f32_at(buf, o + 8)?;
        let w = f32_at(buf, o + 12)?;
        let len = (x * x + y * y + z * z + w * w).sqrt().max(1e-12);
        keys.push(Key::Rot { x: x / len, y: y / len, z: z / len, w: w / len });
    }
    Ok(keys)
}

fn read_tran16_3(buf: &[u8], off: usize, count: usize, end: usize) -> Result<Vec<Key>, ArtError> {
    let need = count.checked_mul(6).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let o = off + i * 6;
        keys.push(Key::Tran {
            x: f16_at(buf, o)?,
            y: f16_at(buf, o + 2)?,
            z: f16_at(buf, o + 4)?,
        });
    }
    Ok(keys)
}

fn read_tran_f32_3(buf: &[u8], off: usize, count: usize, end: usize) -> Result<Vec<Key>, ArtError> {
    let need = count.checked_mul(12).ok_or_else(|| ArtError::Truncated {
        offset: off,
        need: usize::MAX,
        got: end.saturating_sub(off),
    })?;
    if off + need > end {
        return Err(ArtError::Truncated { offset: off, need, got: end.saturating_sub(off) });
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let o = off + i * 12;
        keys.push(Key::Tran {
            x: f32_at(buf, o)?,
            y: f32_at(buf, o + 4)?,
            z: f32_at(buf, o + 8)?,
        });
    }
    Ok(keys)
}

fn decode_channel(buf: &[u8], c: &ChunkSpan) -> Result<DecodedChannel, ArtError> {
    if c.payload + 8 > c.end {
        return Err(ArtError::Truncated {
            offset: c.payload,
            need: 8,
            got: c.end.saturating_sub(c.payload),
        });
    }
    let version = u32_at(buf, c.payload)?;
    if version > 1 {
        return Err(ArtError::UnexpectedVersion {
            offset: c.payload,
            got: version,
            want: 0,
        });
    }
    let _param = fourcc_at(buf, c.payload + 4)?;
    match c.tag {
        CHUNK_TYPE_QUAT16 => {
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let keys = read_rot16(buf, keys_off, count, c.end)?;
            Ok(DecodedChannel::Rot(c.tag, Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_QUAT8 => {
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let keys = read_rot8(buf, keys_off, count, c.end)?;
            Ok(DecodedChannel::Rot(c.tag, Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_QUATERNION => {
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let keys = read_quat_f32(buf, keys_off, count, c.end)?;
            Ok(DecodedChannel::Rot(c.tag, Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_TRAN16_3 => {
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let keys = read_tran16_3(buf, keys_off, count, c.end)?;
            Ok(DecodedChannel::Tran(Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_VECTOR3 => {
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let keys = read_tran_f32_3(buf, keys_off, count, c.end)?;
            Ok(DecodedChannel::Tran(Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_FLOAT1 | CHUNK_TYPE_FLOAT2 => {
            // Not used by the character rigs; decoded as a translation
            // with the missing components zero so the track stays
            // structurally complete.
            let count = u32_at(buf, c.payload + 8)? as usize;
            let frames = read_frames(buf, c.payload + 12, count, c.end)?;
            let keys_off = c.payload + 12 + count * 2;
            let per = if c.tag == CHUNK_TYPE_FLOAT1 { 4 } else { 8 };
            let need = count * per;
            if keys_off + need > c.end {
                return Err(ArtError::Truncated {
                    offset: keys_off,
                    need,
                    got: c.end.saturating_sub(keys_off),
                });
            }
            let mut keys = Vec::with_capacity(count);
            for i in 0..count {
                let o = keys_off + i * per;
                keys.push(Key::Tran {
                    x: f32_at(buf, o)?,
                    y: if per == 8 { f32_at(buf, o + 4)? } else { 0.0 },
                    z: 0.0,
                });
            }
            Ok(DecodedChannel::Tran(Channel { count: count as u32, frames, keys }))
        }
        CHUNK_TYPE_VECTOR1DOF => {
            if c.payload + 26 > c.end {
                return Err(ArtError::Truncated {
                    offset: c.payload + 8,
                    need: 18,
                    got: c.end.saturating_sub(c.payload + 8),
                });
            }
            let dyn_index = u16_at(buf, c.payload + 8)?;
            let constants = [
                f32_at(buf, c.payload + 10)?,
                f32_at(buf, c.payload + 14)?,
                f32_at(buf, c.payload + 18)?,
            ];
            let count = u32_at(buf, c.payload + 22)? as usize;
            let frames = read_frames(buf, c.payload + 26, count, c.end)?;
            let vals_off = c.payload + 26 + count * 2;
            let need = count * 4;
            if vals_off + need > c.end {
                return Err(ArtError::Truncated {
                    offset: vals_off,
                    need,
                    got: c.end.saturating_sub(vals_off),
                });
            }
            let mut values = Vec::with_capacity(count);
            for i in 0..count {
                values.push(f32_at(buf, vals_off + i * 4)?);
            }
            Ok(DecodedChannel::Dof(DofChannel { dyn_index, constants, frames, values }))
        }
        CHUNK_TYPE_TRAN16_2 => {
            if c.payload + 26 > c.end {
                return Err(ArtError::Truncated {
                    offset: c.payload + 8,
                    need: 18,
                    got: c.end.saturating_sub(c.payload + 8),
                });
            }
            let mapping = u16_at(buf, c.payload + 8)?;
            let constants = [
                f32_at(buf, c.payload + 10)?,
                f32_at(buf, c.payload + 14)?,
                f32_at(buf, c.payload + 18)?,
            ];
            let count = u32_at(buf, c.payload + 22)? as usize;
            let frames = read_frames(buf, c.payload + 26, count, c.end)?;
            let vals_off = c.payload + 26 + count * 2;
            let need = count * 4;
            if vals_off + need > c.end {
                return Err(ArtError::Truncated {
                    offset: vals_off,
                    need,
                    got: c.end.saturating_sub(vals_off),
                });
            }
            let mut values = Vec::with_capacity(count);
            for i in 0..count {
                let o = vals_off + i * 4;
                values.push([f16_at(buf, o)?, f16_at(buf, o + 2)?]);
            }
            Ok(DecodedChannel::Dof2(Dof2Channel { mapping, constants, frames, values }))
        }
        CHUNK_TYPE_INTERP => Ok(DecodedChannel::Unsupported(c.tag)),
        other => Ok(DecodedChannel::Unsupported(other)),
    }
}

// ---------------------------------------------------------------------------
// Group / track decoding
// ---------------------------------------------------------------------------

fn decode_group(buf: &[u8], c: &ChunkSpan) -> Result<AnimGroup, ArtError> {
    if c.payload + 4 > c.end {
        return Err(ArtError::Truncated {
            offset: c.payload,
            need: 4,
            got: c.end.saturating_sub(c.payload),
        });
    }
    let version = u32_at(buf, c.payload)?;
    if version > 1 {
        return Err(ArtError::UnexpectedVersion {
            offset: c.payload,
            got: version,
            want: 0,
        });
    }
    let (name, mut q) = pascal_at(buf, c.payload + 4, c.end)?;
    if q + 8 > c.end {
        return Err(ArtError::Truncated {
            offset: q,
            need: 8,
            got: c.end.saturating_sub(q),
        });
    }
    let group_id = u32_at(buf, q)?;
    let channel_count = u32_at(buf, q + 4)? as usize;
    q += 8;
    let mut group = AnimGroup {
        bone_name: name.trim_end_matches('\u{0}').to_string(),
        group_id,
        ..Default::default()
    };
    let channels = child_chunks(buf, q, c.end)?;
    for ch in &channels {
        match decode_channel(buf, ch)? {
            DecodedChannel::Rot(tag, chan) => {
                // Keep the documented split: `0x121112`/`0x121105` are
                // the primary rotation channels, `0x121114` is the
                // compact byte quaternion fallback.  No real group
                // carries both, but the rule is pinned.
                if tag == CHUNK_TYPE_QUAT8 {
                    if group.rot_compact.is_none() {
                        group.rot_compact = Some(chan);
                    }
                } else if group.rot.is_none() {
                    group.rot = Some(chan);
                } else if group.rot_compact.is_none() {
                    group.rot_compact = Some(chan);
                }
            }
            DecodedChannel::Tran(chan) => {
                if group.tran.is_none() {
                    group.tran = Some(chan);
                }
            }
            DecodedChannel::Dof(chan) => {
                if group.dof.is_none() {
                    group.dof = Some(chan);
                }
            }
            DecodedChannel::Dof2(chan) => {
                if group.dof2.is_none() {
                    group.dof2 = Some(chan);
                }
            }
            DecodedChannel::Unsupported(tag) => {
                if tag != CHUNK_TYPE_INTERP {
                    group.unsupported_channels.push(tag);
                }
            }
        }
    }
    if channels.len() < channel_count {
        return Err(ArtError::UnexpectedData {
            offset: q,
            why: format!(
                "group {:?} declares {channel_count} channel(s), found {}",
                group.bone_name,
                channels.len()
            ),
        });
    }
    Ok(group)
}

/// Decode the track whose chunk starts at `offset` and spans `size`.
pub fn decode_anim_track(buf: &[u8], offset: usize, size: usize) -> Result<AnimTrack, ArtError> {
    let end = offset.checked_add(size).ok_or_else(|| ArtError::UnexpectedData {
        offset,
        why: "track size overflows usize".into(),
    })?;
    let root = chunk_at(buf, offset, end)?;
    if root.tag != CHUNK_TYPE_ANIM_TRACK {
        return Err(ArtError::UnexpectedData {
            offset,
            why: format!("expected anim track {CHUNK_TYPE_ANIM_TRACK:#x}, got {:#x}", root.tag),
        });
    }
    let version = u32_at(buf, root.payload)?;
    if version > 1 {
        return Err(ArtError::UnexpectedVersion {
            offset: root.payload,
            got: version,
            want: 0,
        });
    }
    let (name, mut q) = pascal_at(buf, root.payload + 4, root.end)?;
    if q + 16 > root.end {
        return Err(ArtError::Truncated {
            offset: q,
            need: 16,
            got: root.end.saturating_sub(q),
        });
    }
    let kind_word = fourcc_at(buf, q)?;
    let kind = AnimKind::from_word(kind_word);
    let frame_count = f32_at(buf, q + 4)?;
    let fps = f32_at(buf, q + 8)?;
    let cyclic = u32_at(buf, q + 12)?;
    q += 16;

    let mut track = AnimTrack {
        name: name.trim_end_matches('\u{0}').to_string(),
        kind,
        frame_count,
        fps,
        cyclic,
        groups: Vec::new(),
    };

    for child in child_chunks(buf, q, root.end)? {
        match child.tag {
            CHUNK_TYPE_ANIM_GROUP_LIST => {
                let gversion = u32_at(buf, child.payload)?;
                if gversion > 1 {
                    return Err(ArtError::UnexpectedVersion {
                        offset: child.payload,
                        got: gversion,
                        want: 0,
                    });
                }
                let declared = u32_at(buf, child.payload + 4)? as usize;
                let groups = child_chunks(buf, child.payload + 8, child.end)?;
                let mut found = 0usize;
                for g in &groups {
                    if g.tag == CHUNK_TYPE_ANIM_GROUP {
                        track.groups.push(decode_group(buf, g)?);
                        found += 1;
                    }
                }
                if found < declared {
                    return Err(ArtError::UnexpectedData {
                        offset: child.payload + 4,
                        why: format!("group list declares {declared} group(s), found {found}"),
                    });
                }
            }
            CHUNK_TYPE_ANIM_GROUP => {
                track.groups.push(decode_group(buf, &child)?);
            }
            CHUNK_TYPE_ANIM_SIZE => { /* key-count table, not needed */ }
            CHUNK_TYPE_ANIM_OPAQUE => { /* opaque pre-group data block */ }
            CHUNK_TYPE_ANIM_REGION_HEADER | CHUNK_TYPE_ANIM_REGION | CHUNK_TYPE_ANIM_TAIL => {}
            other => {
                return Err(ArtError::UnexpectedData {
                    offset: child.payload - 12,
                    why: format!("unexpected animation child {other:#x}"),
                });
            }
        }
    }
    Ok(track)
}

// ---------------------------------------------------------------------------
// Pose sampling
// ---------------------------------------------------------------------------

fn names_equal(a: &str, b: &str) -> bool {
    a.trim_end_matches('\u{0}') == b.trim_end_matches('\u{0}')
}

/// Row-vector quaternion → 3×3 rotation (`p' = p·M`).
pub fn quat_to_mat3_row_vector(x: f32, y: f32, z: f32, w: f32) -> [[f32; 3]; 3] {
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

fn compose_pose(
    skel: &Skeleton,
    track: &AnimTrack,
    frame: f32,
    apply_dof: bool,
) -> Vec<[[f32; 4]; 4]> {
    let f = frame.max(0.0);
    let mut out = vec![identity4(); skel.joints.len()];
    for (i, joint) in skel.joints.iter().enumerate() {
        let group = track.groups.iter().find(|g| names_equal(&g.bone_name, &joint.name));
        let mut local = joint.rest;
        if let Some(g) = group {
            let rot = g
                .rot
                .as_ref()
                .or(g.rot_compact.as_ref())
                .and_then(|c| c.key_at(f));
            if let Some(Key::Rot { x, y, z, w }) = rot {
                let r = quat_to_mat3_row_vector(x, y, z, w);
                for row in 0..3 {
                    for col in 0..3 {
                        local[row][col] = r[row][col];
                    }
                }
            }
            if let Some(Key::Tran { x, y, z }) = g.tran.as_ref().and_then(|c| c.key_at(f)) {
                local[3][0] = x;
                local[3][1] = y;
                local[3][2] = z;
            }
            if apply_dof {
                if let Some(t) = g.dof.as_ref().and_then(|d| d.value_at(f)) {
                    local[3][0] = t[0];
                    local[3][1] = t[1];
                    local[3][2] = t[2];
                }
                if let Some(t) = g.dof2.as_ref().and_then(|d| d.value_at(f)) {
                    local[3][0] = t[0];
                    local[3][1] = t[1];
                    local[3][2] = t[2];
                }
            }
        }
        let parent_world = if (joint.parent as usize) < i {
            out[joint.parent as usize]
        } else {
            identity4()
        };
        out[i] = mat4_mul(&local, &parent_world);
    }
    out
}

/// Per-joint world matrices at `frame`, applying every channel (including
/// the root-motion DOF translation exactly as stored).
pub fn pose_world_matrices(
    skel: &Skeleton,
    track: &AnimTrack,
    frame: f32,
) -> Vec<[[f32; 4]; 4]> {
    compose_pose(skel, track, frame, true)
}

/// Per-joint world matrices for an **in-place** player: rotations and
/// ordinary translations apply, but the 1-DOF/2-DOF root-motion
/// channels are skipped so the player controller owns world movement.
pub fn pose_world_matrices_in_place(
    skel: &Skeleton,
    track: &AnimTrack,
    frame: f32,
) -> Vec<[[f32; 4]; 4]> {
    compose_pose(skel, track, frame, false)
}

/// Root-motion loop parameters from a track's `0x121102` channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DofLoop {
    /// Skeleton joint the DOF group names.
    pub joint: usize,
    /// Moving axis (0 = x, 1 = y, 2 = z).
    pub axis: usize,
    /// Net displacement per cycle.
    pub cycle_travel: f32,
    /// Value at frame 0.
    pub v0: f32,
}

/// Extract [`DofLoop`] when the track has a DOF group naming a joint in
/// `skel`.
pub fn dof_loop_params(skel: &Skeleton, track: &AnimTrack) -> Option<DofLoop> {
    let group = track.groups.iter().find(|g| g.dof.is_some())?;
    let joint = skel
        .joints
        .iter()
        .position(|j| names_equal(&j.name, &group.bone_name))?;
    let dof = group.dof.as_ref()?;
    Some(DofLoop {
        joint,
        axis: (dof.dyn_index as usize).min(2),
        cycle_travel: dof.cycle_travel(),
        v0: dof.values.first().copied().unwrap_or(0.0),
    })
}

/// Pose at global frame with the 1-DOF root motion accumulated across
/// cycles (the standard motion-extraction loop).
pub fn pose_world_matrices_root_motion(
    skel: &Skeleton,
    track: &AnimTrack,
    global_frame: f32,
    cycle_frames: usize,
) -> Vec<[[f32; 4]; 4]> {
    let Some(lp) = dof_loop_params(skel, track) else {
        return pose_world_matrices(skel, track, global_frame);
    };
    let g = global_frame.floor().max(0.0) as usize;
    let (f, k) = if cycle_frames > 0 {
        (g % cycle_frames, g / cycle_frames)
    } else {
        (g, 0)
    };
    let extra = k as f32 * lp.cycle_travel;
    let mut out = compose_pose(skel, track, f as f32, true);
    // Shift the DOF joint's local translation along its axis.  Since the
    // joint's world translation is local + parent, adding to the world
    // row is exact for Motion_Root (root has no animated parent).
    out[lp.joint][3][lp.axis] += extra;
    out
}

// ---------------------------------------------------------------------------
// Tests — real alex_loco_run_n fixture
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{mat4_apply, SkeletonJoint};

    fn fixture() -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("anim_alex_loco_run_n.p3d");
        std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path:?}: {e}"))
    }

    fn track() -> AnimTrack {
        let buf = fixture();
        let found = find_anim_tracks(&buf);
        assert_eq!(found.len(), 1, "fixture holds one track");
        let (off, size, _) = &found[0];
        decode_anim_track(&buf, *off, *size).expect("track decodes")
    }

    #[test]
    fn f16_boundaries() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0x4000), 2.0);
        assert_eq!(f16_to_f32(0xc000), -2.0);
        assert_eq!(f16_to_f32(0x0001), 2.0f32.powi(-24));
        assert_eq!(f16_to_f32(0x7c00), f32::INFINITY);
    }

    #[test]
    fn fixture_header_decodes() {
        let t = track();
        assert_eq!(t.name, "alex_loco_run_n");
        assert_eq!(t.kind, AnimKind::Ptrn);
        assert_eq!(t.frame_count, 19.0);
        assert_eq!(t.fps, 30.0);
        assert_eq!(t.cyclic, 0);
        assert_eq!(t.groups.len(), 60);
    }

    #[test]
    fn fixture_channel_census() {
        let t = track();
        let rots = t.groups.iter().filter(|g| g.rot.is_some()).count();
        let trans = t.groups.iter().filter(|g| g.tran.is_some()).count();
        let compact = t.groups.iter().filter(|g| g.rot_compact.is_some()).count();
        let dofs = t.groups.iter().filter(|g| g.dof.is_some()).count();
        let dof2s = t.groups.iter().filter(|g| g.dof2.is_some()).count();
        assert_eq!(rots, 24, "24 primary 0x121112 rotations");
        assert_eq!(compact, 34, "34 byte-quaternion rotations");
        assert_eq!(trans, 5, "5 compressed Vector3 translations");
        assert_eq!(dofs, 1, "Motion_Root 0x121102");
        assert_eq!(dof2s, 1, "Spine_1 0x121118");
        let both = t
            .groups
            .iter()
            .filter(|g| g.rot.is_some() && g.rot_compact.is_some())
            .count();
        assert_eq!(both, 0, "no group carries both rotation forms");
        let with_any = t
            .groups
            .iter()
            .filter(|g| {
                g.rot.is_some()
                    || g.rot_compact.is_some()
                    || g.tran.is_some()
                    || g.dof.is_some()
                    || g.dof2.is_some()
            })
            .count();
        assert_eq!(with_any, 60, "every group carries at least one channel");
    }

    #[test]
    fn primary_rotations_are_unit_quats() {
        let t = track();
        let pelvis = t.groups.iter().find(|g| g.bone_name == "Pelvis").unwrap();
        let chan = pelvis.rot.as_ref().expect("Pelvis primary rotation");
        assert_eq!(chan.count, 19);
        assert_eq!(chan.len(), 19);
        for key in &chan.keys {
            if let Key::Rot { x, y, z, w } = *key {
                let n = (x * x + y * y + z * z + w * w).sqrt();
                assert!((n - 1.0).abs() < 1e-3, "|q| = {n}");
            } else {
                panic!("expected a rotation key");
            }
        }
        assert_ne!(chan.keys[0], chan.keys[9], "real motion, not a constant");
    }

    #[test]
    fn compact_rotations_are_unit_quats() {
        let t = track();
        let ball = t.groups.iter().find(|g| g.bone_name == "Ball_L").unwrap();
        let chan = ball.rot_compact.as_ref().expect("Ball_L byte quaternion");
        assert_eq!(chan.count, 19);
        for key in &chan.keys {
            if let Key::Rot { x, y, z, w } = *key {
                let n = (x * x + y * y + z * z + w * w).sqrt();
                assert!((n - 1.0).abs() < 0.02, "|q| = {n}");
            }
        }
        let thumb = t.groups.iter().find(|g| g.bone_name == "Thumb_L").unwrap();
        let tc = thumb.rot_compact.as_ref().expect("Thumb_L static rotation");
        assert_eq!(tc.count, 1);
        for f in [0usize, 5, 18, 500] {
            assert!(matches!(tc.key_at_frame(f), Some(Key::Rot { .. })));
        }
    }

    #[test]
    fn compressed_vector3_translation_decodes() {
        let t = track();
        let root = t.groups.iter().find(|g| g.bone_name == "Character_Root").unwrap();
        let chan = root.tran.as_ref().expect("Character_Root 0x121119");
        assert_eq!(chan.count, 19);
        match chan.key_at_frame(0).unwrap() {
            Key::Tran { x, y, z } => {
                assert!((x + 0.0399).abs() < 2e-3, "x = {x}");
                assert!((y + 0.0022).abs() < 2e-3, "y = {y}");
                assert!((z - 0.0426).abs() < 2e-3, "z = {z}");
            }
            _ => panic!("expected a translation"),
        }
    }

    #[test]
    fn dof_root_motion_decodes() {
        let t = track();
        let root = t.groups.iter().find(|g| g.bone_name == "Motion_Root").unwrap();
        let dof = root.dof.as_ref().expect("Motion_Root 0x121102");
        assert_eq!(dof.dyn_index, 2, "z axis");
        assert!((dof.constants[1] - 1.0).abs() < 1e-4);
        assert_eq!(dof.frames, vec![0, 18]);
        assert!((dof.values[0] + 0.2755).abs() < 1e-3);
        assert!((dof.values[1] + 3.870).abs() < 1e-2);
        let mid = dof.scalar_at_frame(9).unwrap();
        let expect = dof.values[0] + (dof.values[1] - dof.values[0]) * 0.5;
        assert!((mid - expect).abs() < 1e-5);
        let t0 = dof.value_at_frame(0).unwrap();
        assert!((t0[2] + 0.2755).abs() < 1e-3);
        assert!((t0[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn dof2_spine_translation_decodes() {
        let t = track();
        let spine = t.groups.iter().find(|g| g.bone_name == "Spine_1").unwrap();
        let dof = spine.dof2.as_ref().expect("Spine_1 0x121118");
        assert_eq!(dof.mapping, 2, "z is the constant axis");
        assert_eq!(dof.frames, vec![3, 10, 18]);
        let v0 = dof.value_at_frame(3).unwrap();
        assert!((v0[0] - 0.001275).abs() < 2e-4, "x = {}", v0[0]);
        assert!((v0[1] - 0.01009).abs() < 2e-4, "y = {}", v0[1]);
        assert!((v0[2] - 0.0000279).abs() < 1e-4, "z = {}", v0[2]);
        // Sparse key at frame 3: frame 0 clamps to it.
        let v_clamped = dof.value_at_frame(0).unwrap();
        assert!((v_clamped[0] - v0[0]).abs() < 1e-6);
    }

    #[test]
    fn sparse_channel_brackets_between_keys() {
        let chan = Channel {
            count: 3,
            frames: vec![0, 16, 18],
            keys: vec![
                Key::Rot { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
                Key::Rot { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
                Key::Rot { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            ],
        };
        assert!(matches!(chan.key_at_frame(17), Some(Key::Rot { .. })));
        let tran = Channel {
            count: 3,
            frames: vec![0, 16, 18],
            keys: vec![
                Key::Tran { x: 0.0, y: 0.0, z: 0.0 },
                Key::Tran { x: 10.0, y: 0.0, z: 0.0 },
                Key::Tran { x: 12.0, y: 0.0, z: 0.0 },
            ],
        };
        match tran.key_at_frame(17).unwrap() {
            Key::Tran { x, .. } => assert!((x - 11.0).abs() < 1e-6, "x = {x}"),
            _ => panic!(),
        }
    }

    #[test]
    fn fractional_sampling_brackets_integer_frames() {
        let chan = Channel {
            count: 2,
            frames: vec![0, 10],
            keys: vec![
                Key::Tran { x: 0.0, y: 2.0, z: 0.0 },
                Key::Tran { x: 10.0, y: 4.0, z: 0.0 },
            ],
        };
        match chan.key_at(2.5).unwrap() {
            Key::Tran { x, y, .. } => {
                assert!((x - 2.5).abs() < 1e-6, "x = {x}");
                assert!((y - 2.5).abs() < 1e-6, "y = {y}");
            }
            _ => panic!("expected translation"),
        }
        // Exactly on a key and past the span both stay exact.
        match chan.key_at(10.0).unwrap() {
            Key::Tran { x, y, .. } => {
                assert_eq!(x, 10.0);
                assert_eq!(y, 4.0);
            }
            _ => panic!(),
        }
        assert!(chan.key_at(500.0).is_some());
        // Rotation interpolation stays unit length.
        let r = Channel {
            count: 2,
            frames: vec![0, 10],
            keys: vec![
                Key::Rot { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
                Key::Rot { x: 0.0, y: 0.0, z: 0.70710677, w: 0.70710677 },
            ],
        };
        if let Key::Rot { x, y, z, w } = r.key_at(4.5).unwrap() {
            assert!((x * x + y * y + z * z + w * w - 1.0).abs() < 1e-5);
        } else {
            panic!("expected rotation");
        }
    }

    fn mini_skel() -> Skeleton {
        let identity = identity4();
        let mut root_rest = identity;
        root_rest[3][1] = 1.0;
        Skeleton {
            name: "mini".into(),
            joints: vec![
                SkeletonJoint {
                    name: "Motion_Root\u{0}".into(),
                    parent: 0,
                    rest: root_rest,
                    aux: [[0.0; 3]; 4],
                    state: 1,
                    flags: 1,
                },
                SkeletonJoint {
                    name: "Character_Root\u{0}".into(),
                    parent: 0,
                    rest: identity,
                    aux: [[0.0; 3]; 4],
                    state: 1,
                    flags: 1,
                },
                SkeletonJoint {
                    name: "Pelvis\u{0}".into(),
                    parent: 1,
                    rest: identity,
                    aux: [[0.0; 3]; 4],
                    state: 1,
                    flags: 1,
                },
            ],
            partitions: Vec::new(),
            targets: Vec::new(),
        }
    }

    #[test]
    fn pose_applies_rotation_and_moves_per_frame() {
        let t = track();
        let skel = mini_skel();
        let w0 = pose_world_matrices(&skel, &t, 0.0);
        let w9 = pose_world_matrices(&skel, &t, 9.0);
        assert_eq!(w0.len(), 3);
        let delta: f32 = (0..3)
            .flat_map(|r| (0..3).map(move |c| (r, c)))
            .map(|(r, c)| (w0[2][r][c] - w9[2][r][c]).abs())
            .sum();
        assert!(delta > 1e-4, "Pelvis must move between frames (delta {delta})");
        // The root DOF is applied in the full pose.
        assert!((w0[0][3][2] + 0.2755).abs() < 1e-3, "root z@0 = {}", w0[0][3][2]);
        // In-place skips it and keeps the rest translation.
        let ip = pose_world_matrices_in_place(&skel, &t, 0.0);
        assert!(ip[0][3][2].abs() < 1e-6, "in-place root z = {}", ip[0][3][2]);
        assert!((ip[0][3][1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn root_motion_accumulates_across_cycles() {
        let t = track();
        let skel = mini_skel();
        let cy = 19usize;
        let z = |g: usize| pose_world_matrices_root_motion(&skel, &t, g as f32, cy)[0][3][2];
        let z18 = z(18);
        let z19 = z(19);
        assert!((z19 - z18).abs() < 1e-4, "no snap: {z18} vs {z19}");
        assert!(z(20) < z19, "forward motion continues");
        let plain = pose_world_matrices(&skel, &t, 9.0)[0][3][2];
        assert!((z(9) - plain).abs() < 1e-6);
    }

    #[test]
    fn pose_points_are_finite() {
        let t = track();
        let skel = mini_skel();
        for f in 0..19 {
            for m in pose_world_matrices(&skel, &t, f as f32) {
                for row in m {
                    for v in row {
                        assert!(v.is_finite(), "non-finite pose at frame {f}");
                    }
                }
            }
        }
        let p = mat4_apply(&pose_world_matrices(&skel, &t, 0.0)[2], [0.0, 0.0, 0.0]);
        assert!(p.iter().all(|v| v.is_finite()));
    }
}
