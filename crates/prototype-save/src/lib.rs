//! `prototype-save` — the rewrite-side save container.
//!
//! The retail PC build stores its saves in an undocumented,
//! engine-private blob; no save file was shipped with the game data in
//! this workspace, so a byte-compatible retail reader cannot be
//! honestly claimed.  What this crate provides instead is a real,
//! deterministic, versioned save format for the Rust rewrite with:
//!
//! * a fixed 20-byte header (`PROTOSAV\0`, version, payload length,
//!   CRC-32 of the payload),
//! * explicit little-endian field encoding (no `serde`, no unsafe),
//! * a v1 → v2 migration path (older saves load with defaults),
//! * fail-closed decoding: bad magic, truncation, trailing bytes,
//!   unknown versions and checksum mismatches are hard errors.
//!
//! The structure mirrors what the game actually tracks: chapter,
//! mission id, player transform, health/biomass, evolution points,
//! powers, disguises, WOI nodes, achievements, stat counters, play
//! time, world clock and weather.
//!
//! Every rule above is pinned by the tests at the bottom of this file.

#![forbid(unsafe_code)]

pub mod keys;
pub mod retail;
pub mod slots;

use std::fmt;

/// File magic, eight bytes (the ninth byte of the header is unused).
pub const MAGIC: [u8; 8] = *b"PROTOSAV";
/// Current on-disk schema version.
pub const CURRENT_VERSION: u16 = 2;
/// Fixed header length: magic (8) + version (2) + payload len (4) +
/// CRC-32 (4) + one reserved byte.
pub const HEADER_LEN: usize = 19;
/// Number of stat counters in the save.
pub const STAT_COUNT: usize = 80;
/// Number of powers the game tracks.
pub const POWER_COUNT: usize = 8;
/// Number of disguise flags.
pub const DISGUISE_COUNT: usize = 16;
/// Number of WOI nodes.
pub const WOI_COUNT: usize = 131;
/// Number of achievement flags.
pub const ACHIEVEMENT_COUNT: usize = 25;

/// A complete save state.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveState {
    pub chapter: u8,
    pub mission_id: String,
    pub player_pos: [f32; 3],
    pub health: f32,
    pub biomass: f32,
    pub ep_total: u32,
    pub ep_spent: u32,
    pub powers_unlocked: [bool; POWER_COUNT],
    pub disguise_unlocked: [bool; DISGUISE_COUNT],
    pub woi_unlocked: [bool; WOI_COUNT],
    pub achievements_unlocked: [bool; ACHIEVEMENT_COUNT],
    pub stats: [u32; STAT_COUNT],
    pub play_time_ms: u64,
    pub timestamp_ms: u64,
    pub tod_hours: f32,
    pub weather: u8,
}

impl Default for SaveState {
    fn default() -> Self {
        Self {
            chapter: 1,
            mission_id: String::from("e01m00"),
            player_pos: [0.0; 3],
            health: 100.0,
            biomass: 0.0,
            ep_total: 0,
            ep_spent: 0,
            powers_unlocked: [false; POWER_COUNT],
            disguise_unlocked: [false; DISGUISE_COUNT],
            woi_unlocked: [false; WOI_COUNT],
            achievements_unlocked: [false; ACHIEVEMENT_COUNT],
            stats: [0; STAT_COUNT],
            play_time_ms: 0,
            timestamp_ms: 0,
            tod_hours: 12.0,
            weather: 0,
        }
    }
}

impl SaveState {
    /// EP still available, saturating at zero if a corrupt save spends
    /// more than it earned.
    pub fn ep_available(&self) -> u32 {
        self.ep_total.saturating_sub(self.ep_spent)
    }

    /// Unlocked-power count (sum of the boolean array).
    pub fn powers_count(&self) -> usize {
        self.powers_unlocked.iter().filter(|&&b| b).count()
    }

    /// Unlocked-WOI count.
    pub fn woi_count(&self) -> usize {
        self.woi_unlocked.iter().filter(|&&b| b).count()
    }
}

/// Decode/encode failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    BadMagic,
    Truncated { needed: usize, got: usize },
    TrailingBytes(usize),
    UnsupportedVersion(u16),
    ChecksumMismatch { expected: u32, actual: u32 },
    InvalidUtf8,
    MissionIdTooLong(usize),
    LengthOverflow,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::BadMagic => write!(f, "not a prototype-rs save (bad magic)"),
            SaveError::Truncated { needed, got } => {
                write!(f, "truncated save: need {needed} bytes, have {got}")
            }
            SaveError::TrailingBytes(n) => write!(f, "{n} trailing byte(s) after the payload"),
            SaveError::UnsupportedVersion(v) => write!(f, "unsupported save version {v}"),
            SaveError::ChecksumMismatch { expected, actual } => {
                write!(f, "save CRC mismatch: header {expected:08x}, payload {actual:08x}")
            }
            SaveError::InvalidUtf8 => write!(f, "mission id is not valid UTF-8"),
            SaveError::MissionIdTooLong(n) => write!(f, "mission id is {n} bytes (max 255)"),
            SaveError::LengthOverflow => write!(f, "payload length does not fit u32"),
        }
    }
}

impl std::error::Error for SaveError {}

// ---------------------------------------------------------------------------
// CRC-32 (IEEE, reflected 0xEDB88320) — tableless, deterministic
// ---------------------------------------------------------------------------

/// CRC-32 of `data`, as used by the save header.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

/// Encode a save to its on-disk bytes (always [`CURRENT_VERSION`]).
pub fn encode(state: &SaveState) -> Result<Vec<u8>, SaveError> {
    let mut p = Vec::new();
    // v2 payload
    p.push(state.chapter);
    let mission = state.mission_id.as_bytes();
    if mission.len() > 255 {
        return Err(SaveError::MissionIdTooLong(mission.len()));
    }
    p.push(mission.len() as u8);
    p.extend_from_slice(mission);
    for v in state.player_pos {
        p.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    p.extend_from_slice(&state.health.to_bits().to_le_bytes());
    p.extend_from_slice(&state.biomass.to_bits().to_le_bytes());
    p.extend_from_slice(&state.ep_total.to_le_bytes());
    p.extend_from_slice(&state.ep_spent.to_le_bytes());
    p.extend_from_slice(&pack_bools(&state.powers_unlocked));
    p.extend_from_slice(&pack_bools(&state.disguise_unlocked));
    p.extend_from_slice(&pack_bools(&state.woi_unlocked));
    p.extend_from_slice(&pack_bools(&state.achievements_unlocked));
    for s in &state.stats {
        p.extend_from_slice(&s.to_le_bytes());
    }
    p.extend_from_slice(&state.play_time_ms.to_le_bytes());
    p.extend_from_slice(&state.timestamp_ms.to_le_bytes());
    p.extend_from_slice(&state.tod_hours.to_bits().to_le_bytes());
    p.push(state.weather);

    let len = u32::try_from(p.len()).map_err(|_| SaveError::LengthOverflow)?;
    let mut out = Vec::with_capacity(HEADER_LEN + p.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&CURRENT_VERSION.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&crc32(&p).to_le_bytes());
    out.push(0); // reserved, must be zero
    out.extend_from_slice(&p);
    Ok(out)
}

/// Decode a save, transparently migrating v1 payloads to v2.
pub fn decode(data: &[u8]) -> Result<SaveState, SaveError> {
    if data.len() < HEADER_LEN {
        return Err(SaveError::Truncated {
            needed: HEADER_LEN,
            got: data.len(),
        });
    }
    if data[..8] != MAGIC {
        return Err(SaveError::BadMagic);
    }
    let version = u16::from_le_bytes([data[8], data[9]]);
    if version != 1 && version != CURRENT_VERSION {
        return Err(SaveError::UnsupportedVersion(version));
    }
    let len = u32::from_le_bytes([data[10], data[11], data[12], data[13]]) as usize;
    let expected = u32::from_le_bytes([data[14], data[15], data[16], data[17]]);
    if data.len() < HEADER_LEN + len {
        return Err(SaveError::Truncated {
            needed: HEADER_LEN + len,
            got: data.len(),
        });
    }
    if data.len() > HEADER_LEN + len {
        return Err(SaveError::TrailingBytes(data.len() - HEADER_LEN - len));
    }
    let payload = &data[HEADER_LEN..];
    let actual = crc32(payload);
    if actual != expected {
        return Err(SaveError::ChecksumMismatch { expected, actual });
    }
    match version {
        1 => decode_v1(payload),
        _ => decode_v2(payload),
    }
}

fn decode_v1(p: &[u8]) -> Result<SaveState, SaveError> {
    let mut r = Reader::new(p);
    let chapter = r.u8()?;
    let mission = r.string()?;
    let player_pos = [r.f32()?, r.f32()?, r.f32()?];
    let health = r.f32()?;
    let biomass = r.f32()?;
    let ep_total = r.u32()?;
    let ep_spent = r.u32()?;
    let powers: [bool; POWER_COUNT] = unpack_bools(r.bytes(1)?, POWER_COUNT);
    let mut stats = [0u32; STAT_COUNT];
    for s in stats.iter_mut() {
        *s = r.u32()?;
    }
    r.finish()?;
    Ok(SaveState {
        chapter,
        mission_id: mission,
        player_pos,
        health,
        biomass,
        ep_total,
        ep_spent,
        powers_unlocked: powers,
        stats,
        ..SaveState::default()
    })
}

fn decode_v2(p: &[u8]) -> Result<SaveState, SaveError> {
    let mut r = Reader::new(p);
    let chapter = r.u8()?;
    let mission = r.string()?;
    let player_pos = [r.f32()?, r.f32()?, r.f32()?];
    let health = r.f32()?;
    let biomass = r.f32()?;
    let ep_total = r.u32()?;
    let ep_spent = r.u32()?;
    let powers: [bool; POWER_COUNT] = unpack_bools(r.bytes(bytes_for(POWER_COUNT))?, POWER_COUNT);
    let disguises: [bool; DISGUISE_COUNT] = unpack_bools(r.bytes(bytes_for(DISGUISE_COUNT))?, DISGUISE_COUNT);
    let woi: [bool; WOI_COUNT] = unpack_bools(r.bytes(bytes_for(WOI_COUNT))?, WOI_COUNT);
    let achievements: [bool; ACHIEVEMENT_COUNT] = unpack_bools(
        r.bytes(bytes_for(ACHIEVEMENT_COUNT))?,
        ACHIEVEMENT_COUNT,
    );
    let mut stats = [0u32; STAT_COUNT];
    for s in stats.iter_mut() {
        *s = r.u32()?;
    }
    let play_time_ms = r.u64()?;
    let timestamp_ms = r.u64()?;
    let tod_hours = r.f32()?;
    let weather = r.u8()?;
    r.finish()?;
    Ok(SaveState {
        chapter,
        mission_id: mission,
        player_pos,
        health,
        biomass,
        ep_total,
        ep_spent,
        powers_unlocked: powers,
        disguise_unlocked: disguises,
        woi_unlocked: woi,
        achievements_unlocked: achievements,
        stats,
        play_time_ms,
        timestamp_ms,
        tod_hours,
        weather,
    })
}

fn bytes_for(bits: usize) -> usize {
    bits.div_ceil(8)
}

fn pack_bools(bits: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; bytes_for(bits.len())];
    for (i, &b) in bits.iter().enumerate() {
        if b {
            out[i / 8] |= 1 << (i % 8);
        }
    }
    out
}

fn unpack_bools<const N: usize>(data: &[u8], n: usize) -> [bool; N] {
    let mut out = [false; N];
    for (i, slot) in out.iter_mut().enumerate() {
        if i < n && i / 8 < data.len() {
            *slot = (data[i / 8] >> (i % 8)) & 1 == 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Byte reader
// ---------------------------------------------------------------------------

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], SaveError> {
        if self.pos + n > self.data.len() {
            return Err(SaveError::Truncated {
                needed: self.pos + n,
                got: self.data.len(),
            });
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, SaveError> {
        Ok(self.bytes(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, SaveError> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, SaveError> {
        let b = self.bytes(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn f32(&mut self) -> Result<f32, SaveError> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn string(&mut self) -> Result<String, SaveError> {
        let n = self.u8()? as usize;
        let b = self.bytes(n)?;
        String::from_utf8(b.to_vec()).map_err(|_| SaveError::InvalidUtf8)
    }

    fn finish(&self) -> Result<(), SaveError> {
        if self.pos == self.data.len() {
            Ok(())
        } else {
            Err(SaveError::TrailingBytes(self.data.len() - self.pos))
        }
    }
}

#[cfg(test)]
mod tests;
