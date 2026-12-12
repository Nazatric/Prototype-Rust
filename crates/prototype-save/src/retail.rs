//! Retail (2009 PC) save-container decoder.
//!
//! This module decodes the *container* written by the retail
//! `prototypeenginef.dll`.  The layout below is not guessed: it is
//! cross-checked against the engine code and against the three real
//! saves in `/storage/emulated/0/Antigem/Saves/`.
//!
//! Evidence in `prototypeenginef.dll` (image base `0x1000_0000`):
//!
//! * `fcn.108749f0` — slot/profile writer.  It builds a `0xD8`-byte
//!   header and then writes the body buffer.  The body buffer length is
//!   the global `[0x11316720]` for slots and `[0x11316724]` for the
//!   profile, i.e. `0x4000` and `0x1400`.
//! * `fcn.108748a0` — header reader.  It requires the file size to be
//!   `body_capacity + 0xD8` and reads exactly `0xD8` header bytes.
//! * `fcn.10874cc0` — body reader.  It reads `body_capacity` bytes and
//!   compares a checksum.
//! * `0x10646100` — checksum updater.  It is an MSB-first CRC-32
//!   (`crc = (crc << 8) ^ table[((crc >> 24) ^ byte) & 0xFF]`), seeded
//!   with `0xFFFF_FFFF` and with no final XOR, i.e. CRC-32/MPEG-2.
//!
//! Checksum order (from `fcn.10874cc0`):
//!
//! ```text
//! crc = crc32_mpeg2(header[0x00..0x80], 0xFFFF_FFFF)
//! crc = crc32_mpeg2(header[0xC0..0xC8], crc)
//! crc = crc32_mpeg2(body,               crc)
//! ```
//!
//! and the result must equal the little-endian `u32` at `header[0xD4]`.
//!
//! Header layout (verified against the real saves):
//!
//! ```text
//! 0x00..0x80  slot display name, UTF-16LE, NUL padded
//! 0x80..0xC0  difficulty string, UTF-16LE, NUL padded
//! 0xC0..0xC8  u64 save counter (monotonically increasing per save)
//! 0xD4..0xD8  u32 CRC-32/MPEG-2 checksum
//! ```
//!
//! Everything else in the header (`0xC8..0xD4`) is not covered by the
//! checksum and contains engine leftovers; it is exposed as opaque
//! bytes rather than given a false meaning.
//!
//! Body layout (fixed capacity buffer):
//!
//! ```text
//! body[0x00..0x04]  u32 used length, including these 8 bytes
//! body[0x04..0x08]  u32 payload magic (slot 0x2A742C13, profile 0x287DFE05)
//! body[0x08..used]  engine-private payload
//! body[used..]      zero padding to the fixed capacity
//! ```
//!
//! Inner payload (decoded structurally):
//!
//! ```text
//! 0x00  u32 lead          (82 profile, 87 slots)
//! 0x04  u32 pool_bytes    (pool_count * 4)
//! 0x08  u32 pool_count
//! 0x0C  u32 reserved0
//! 0x10  u32 reserved1
//! 0x14  u32[pool_count]   pool values
//! then  entry[key u64, width u32, units u32, flags u32, aux u32, value[width]]
//! ```
//!
//! The table consumes the payload exactly: 260 entries in each slot and
//! 123 in the profile, with strictly increasing keys.  The mission name
//! is entry `0x01df_e015_9013_4b99` (`e01m02` in slot A, `e01m01` in
//! slot B).  Key hashing and the meaning of most values are still
//! unresolved; the structural decode is what is claimed here.  The
//! container decoder remains fail-closed: wrong size, bad used length,
//! malformed inner table or a checksum mismatch are hard errors.

use std::fmt;

/// Fixed retail header length.
pub const HEADER_LEN: usize = 0xD8;
/// Fixed slot body capacity (`[0x11316720]`).
pub const SLOT_BODY_LEN: usize = 0x4000;
/// Fixed profile body capacity (`[0x11316724]`).
pub const PROFILE_BODY_LEN: usize = 0x1400;
/// A real slot file is exactly this many bytes.
pub const SLOT_FILE_LEN: usize = HEADER_LEN + SLOT_BODY_LEN; // 0x40D8
/// A real profile file is exactly this many bytes.
pub const PROFILE_FILE_LEN: usize = HEADER_LEN + PROFILE_BODY_LEN; // 0x14D8

/// Display-name field length in the header.
pub const NAME_LEN: usize = 0x80;
/// Difficulty field length in the header.
pub const DIFFICULTY_LEN: usize = 0x40;
/// Save-counter offset in the header.
pub const COUNTER_OFF: usize = 0xC0;
/// Checksum offset in the header.
pub const CHECKSUM_OFF: usize = 0xD4;
/// Body header length (used length + magic).
pub const BODY_HEADER_LEN: usize = 8;

/// Magic observed at `body[4..8]` in a retail slot save.
pub const SLOT_BODY_MAGIC: u32 = 0x2A74_2C13;
/// Magic observed at `body[4..8]` in a retail profile save.
pub const PROFILE_BODY_MAGIC: u32 = 0x287D_FE05;

/// Which retail file this container is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetailKind {
    Slot,
    Profile,
}

impl RetailKind {
    pub fn body_capacity(self) -> usize {
        match self {
            RetailKind::Slot => SLOT_BODY_LEN,
            RetailKind::Profile => PROFILE_BODY_LEN,
        }
    }

    pub fn file_len(self) -> usize {
        HEADER_LEN + self.body_capacity()
    }

    pub fn expected_magic(self) -> u32 {
        match self {
            RetailKind::Slot => SLOT_BODY_MAGIC,
            RetailKind::Profile => PROFILE_BODY_MAGIC,
        }
    }
}

/// Decode/validation failure for a retail container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetailError {
    /// File is not one of the two retail sizes.
    BadLength { expected: usize, got: usize },
    /// Declared used length is smaller than the 8-byte body header or
    /// larger than the fixed body capacity.
    BadUsedLength { used: u32, capacity: usize },
    /// Body magic does not match the kind implied by the file size.
    BadBodyMagic { expected: u32, got: u32 },
    /// Stored checksum differs from the recomputed one.
    ChecksumMismatch { expected: u32, actual: u32 },
    /// A header UTF-16 field is not valid UTF-16.
    BadUtf16 { field: &'static str },
}

impl fmt::Display for RetailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RetailError::BadLength { expected, got } => {
                write!(f, "retail save: expected {expected} bytes, got {got}")
            }
            RetailError::BadUsedLength { used, capacity } => {
                write!(f, "retail save: used length {used} outside 8..={capacity}")
            }
            RetailError::BadBodyMagic { expected, got } => {
                write!(f, "retail save: body magic {got:#010x}, expected {expected:#010x}")
            }
            RetailError::ChecksumMismatch { expected, actual } => {
                write!(f, "retail save: checksum {actual:#010x}, expected {expected:#010x}")
            }
            RetailError::BadUtf16 { field } => {
                write!(f, "retail save: {field} is not valid UTF-16")
            }
        }
    }
}

impl std::error::Error for RetailError {}

/// A parsed retail save container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetailSave {
    pub kind: RetailKind,
    /// Slot display name (e.g. `UNEXPECTED FAMILY( 1 )`) or `PROFILE`.
    pub name: String,
    /// Difficulty string from `header[0x80..0xC0]` (e.g. `NORMAL`).
    pub difficulty: String,
    /// The checksummed 64-bit save counter at `header[0xC0..0xC8]`.
    pub counter: u64,
    /// Stored CRC-32/MPEG-2 checksum.
    pub checksum: u32,
    /// Whole fixed-capacity body buffer (`0x4000` slot, `0x1400` profile).
    pub body: Vec<u8>,
}

impl RetailSave {
    /// Declared used length of the body, including the 8-byte body header.
    pub fn body_used(&self) -> u32 {
        u32::from_le_bytes(self.body[0..4].try_into().unwrap())
    }

    /// Body magic (`0x2A742C13` slot, `0x287DFE05` profile).
    pub fn body_magic(&self) -> u32 {
        u32::from_le_bytes(self.body[4..8].try_into().unwrap())
    }

    /// Engine-private payload (everything after the 8-byte body header,
    /// truncated to the declared used length).
    pub fn payload(&self) -> &[u8] {
        let used = self.body_used() as usize;
        &self.body[BODY_HEADER_LEN..used]
    }

    /// Zero-padding after the declared used length.
    pub fn padding(&self) -> &[u8] {
        let used = self.body_used() as usize;
        &self.body[used..]
    }
}

// ---------------------------------------------------------------------------
// Inner payload: the table written after the 8-byte body header
// ---------------------------------------------------------------------------

/// Length of the inner-payload preamble.
pub const INNER_HEADER_LEN: usize = 20;
/// Length of one inner-payload entry header (key + 4 words).
pub const INNER_ENTRY_HEADER_LEN: usize = 24;

/// Preamble of the decoded inner payload.
///
/// All three retail fixtures share this shape:
///
/// ```text
/// 0x00  u32 lead          (82 in the profile, 87 in both slots)
/// 0x04  u32 pool_bytes    (always `pool_count * 4`)
/// 0x08  u32 pool_count
/// 0x0C  u32 reserved0     (0 in slots, 1 in the profile)
/// 0x10  u32 reserved1     (always 0)
/// 0x14  u32[pool_count]   pool values
/// ```
///
/// `pool_bytes == pool_count * 4` is what makes the preamble
/// self-delimiting; the parser relies on it and rejects files where it
/// does not hold.  The meaning of `lead`, the reserved words and the
/// pool values is not yet established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerHeader {
    pub lead: u32,
    pub pool_bytes: u32,
    pub pool_count: u32,
    pub reserved0: u32,
    pub reserved1: u32,
    pub pool: Vec<u32>,
}

/// One keyed value in the inner payload.
///
/// The on-disk form (verified byte-exactly on all three real saves) is:
///
/// ```text
/// 0x00  u64 key
/// 0x08  u32 width      value length in bytes
/// 0x0C  u32 units      32-bit word count for numeric values; observed
///                      as 1 or 64 on string/blob values
/// 0x10  u32 flags      0/1 numeric, 2 string/blob (observed)
/// 0x14  u32 aux        always 0 in the retail fixtures
/// 0x18  u8[width]      value
/// ```
///
/// Entries are contiguous and consume the payload exactly.  All three
/// real fixtures store keys strictly increasing (the map is serialized
/// in key order), but ordering is reported rather than assumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerEntry {
    pub key: u64,
    pub width: u32,
    pub units: u32,
    pub flags: u32,
    pub aux: u32,
    pub value: Vec<u8>,
}

impl InnerEntry {
    /// The value as a NUL-terminated UTF-8 string when `flags == 2`.
    ///
    /// This is deliberately strict: the whole prefix before the first
    /// NUL must be valid UTF-8.  It is how the real mission names
    /// (`e01m01`, `e01m02`) are recovered.
    pub fn as_c_str(&self) -> Option<&str> {
        if self.flags != 2 {
            return None;
        }
        let end = self.value.iter().position(|&b| b == 0)?;
        std::str::from_utf8(&self.value[..end]).ok()
    }

    /// The recovered engine name for this entry's key, when known.
    ///
    /// The mapping comes from `prototype_save::keys`; it is the engine's
    /// 64-bit UID hash of a printable string found in the retail binary.
    pub fn known_name(&self) -> Option<&'static str> {
        crate::keys::key_name(self.key)
    }
}

/// Fully decoded inner payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetailInner {
    pub header: InnerHeader,
    pub entries: Vec<InnerEntry>,
    /// True when every key is strictly greater than the previous one.
    pub keys_sorted: bool,
}

impl RetailInner {
    /// Look up one key.
    pub fn get(&self, key: u64) -> Option<&InnerEntry> {
        self.entries.iter().find(|e| e.key == key)
    }

    /// Total value bytes carried by the table.
    pub fn value_bytes(&self) -> usize {
        self.entries.iter().map(|e| e.value.len()).sum()
    }
}

/// Decode/validation failure for the inner payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InnerError {
    /// Payload is shorter than the 20-byte preamble.
    TooShort { got: usize },
    /// `pool_bytes` is not exactly four times `pool_count`.
    PoolBytesMismatch { pool_bytes: u32, pool_count: u32 },
    /// The declared pool runs past the end of the payload.
    PoolOverflow { needed: usize, have: usize },
    /// Fewer than 24 bytes remain for an entry header.
    BadEntryHeader { index: usize, offset: usize },
    /// An entry's value runs past the end of the payload.
    EntryOverflow {
        index: usize,
        offset: usize,
        width: u32,
        remaining: usize,
    },
    /// The payload contains a preamble but no entries.
    MissingEntries,
}

impl fmt::Display for InnerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InnerError::TooShort { got } => {
                write!(f, "retail inner payload: {got} bytes, need at least {INNER_HEADER_LEN}")
            }
            InnerError::PoolBytesMismatch {
                pool_bytes,
                pool_count,
            } => write!(
                f,
                "retail inner payload: pool_bytes {pool_bytes} != pool_count {pool_count} * 4"
            ),
            InnerError::PoolOverflow { needed, have } => {
                write!(f, "retail inner payload: pool needs {needed} bytes, have {have}")
            }
            InnerError::BadEntryHeader { index, offset } => write!(
                f,
                "retail inner payload: entry {index} header at {offset:#x} is truncated"
            ),
            InnerError::EntryOverflow {
                index,
                offset,
                width,
                remaining,
            } => write!(
                f,
                "retail inner payload: entry {index} at {offset:#x} has width {width}, only {remaining} bytes remain"
            ),
            InnerError::MissingEntries => {
                write!(f, "retail inner payload: no keyed entries")
            }
        }
    }
}

impl std::error::Error for InnerError {}

fn u32_at(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(data[off..off + 4].try_into().unwrap())
}

fn u64_at(data: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(data[off..off + 8].try_into().unwrap())
}

/// Decode the inner payload table.
///
/// This is fail-closed: a malformed preamble, a pool that does not
/// match its declared size, a truncated entry header, a value that
/// runs past the buffer or an empty table are all hard errors.  There
/// is no heuristic scanning and no trailing-byte tolerance.
pub fn parse_inner(payload: &[u8]) -> Result<RetailInner, InnerError> {
    if payload.len() < INNER_HEADER_LEN {
        return Err(InnerError::TooShort {
            got: payload.len(),
        });
    }
    let lead = u32_at(payload, 0);
    let pool_bytes = u32_at(payload, 4);
    let pool_count = u32_at(payload, 8);
    let reserved0 = u32_at(payload, 12);
    let reserved1 = u32_at(payload, 16);
    if pool_bytes != pool_count.saturating_mul(4) {
        return Err(InnerError::PoolBytesMismatch {
            pool_bytes,
            pool_count,
        });
    }
    let pool_end = INNER_HEADER_LEN + pool_bytes as usize;
    if pool_end > payload.len() {
        return Err(InnerError::PoolOverflow {
            needed: pool_end,
            have: payload.len(),
        });
    }
    let mut pool = Vec::with_capacity(pool_count as usize);
    for i in 0..pool_count as usize {
        pool.push(u32_at(payload, INNER_HEADER_LEN + i * 4));
    }

    let mut entries = Vec::new();
    let mut offset = pool_end;
    let mut previous_key = None;
    let mut keys_sorted = true;
    while offset < payload.len() {
        let index = entries.len();
        if payload.len() - offset < INNER_ENTRY_HEADER_LEN {
            return Err(InnerError::BadEntryHeader { index, offset });
        }
        let key = u64_at(payload, offset);
        let width = u32_at(payload, offset + 8);
        let units = u32_at(payload, offset + 12);
        let flags = u32_at(payload, offset + 16);
        let aux = u32_at(payload, offset + 20);
        let value_start = offset + INNER_ENTRY_HEADER_LEN;
        let remaining = payload.len() - value_start;
        if width as usize > remaining {
            return Err(InnerError::EntryOverflow {
                index,
                offset,
                width,
                remaining,
            });
        }
        if let Some(previous) = previous_key {
            if key <= previous {
                keys_sorted = false;
            }
        }
        previous_key = Some(key);
        entries.push(InnerEntry {
            key,
            width,
            units,
            flags,
            aux,
            value: payload[value_start..value_start + width as usize].to_vec(),
        });
        offset = value_start + width as usize;
    }
    if entries.is_empty() {
        return Err(InnerError::MissingEntries);
    }
    Ok(RetailInner {
        header: InnerHeader {
            lead,
            pool_bytes,
            pool_count,
            reserved0,
            reserved1,
            pool,
        },
        entries,
        keys_sorted,
    })
}

impl RetailSave {
    /// Decode the inner payload table.
    pub fn inner(&self) -> Result<RetailInner, InnerError> {
        parse_inner(self.payload())
    }
}

/// MSB-first CRC-32 update, matching `0x10646100` in the retail DLL.
///
/// Polynomial `0x04C1_1DB7`, no reflection, no final XOR.  With seed
/// `0xFFFF_FFFF` this is CRC-32/MPEG-2 (check value `0x0376_E6E7` for
/// `123456789`).
pub fn crc32_mpeg2(data: &[u8], seed: u32) -> u32 {
    let mut crc = seed;
    for &byte in data {
        crc ^= (byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Compute the container checksum exactly as `fcn.10874cc0` does.
pub fn container_checksum(header: &[u8], body: &[u8]) -> u32 {
    debug_assert!(header.len() >= HEADER_LEN);
    let mut crc = crc32_mpeg2(&header[0..NAME_LEN], 0xFFFF_FFFF);
    crc = crc32_mpeg2(&header[COUNTER_OFF..COUNTER_OFF + 8], crc);
    crc32_mpeg2(body, crc)
}

fn decode_utf16_field(bytes: &[u8], field: &'static str) -> Result<String, RetailError> {
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| RetailError::BadUtf16 { field })
}

fn parse_with_kind(bytes: &[u8], kind: RetailKind) -> Result<RetailSave, RetailError> {
    if bytes.len() != kind.file_len() {
        return Err(RetailError::BadLength {
            expected: kind.file_len(),
            got: bytes.len(),
        });
    }
    let (header, body) = bytes.split_at(HEADER_LEN);
    let stored = u32::from_le_bytes(header[CHECKSUM_OFF..CHECKSUM_OFF + 4].try_into().unwrap());
    let actual = container_checksum(header, body);
    if stored != actual {
        return Err(RetailError::ChecksumMismatch {
            expected: stored,
            actual,
        });
    }
    let used = u32::from_le_bytes(body[0..4].try_into().unwrap());
    if used < BODY_HEADER_LEN as u32 || used as usize > kind.body_capacity() {
        return Err(RetailError::BadUsedLength {
            used,
            capacity: kind.body_capacity(),
        });
    }
    let magic = u32::from_le_bytes(body[4..8].try_into().unwrap());
    if magic != kind.expected_magic() {
        return Err(RetailError::BadBodyMagic {
            expected: kind.expected_magic(),
            got: magic,
        });
    }
    Ok(RetailSave {
        kind,
        name: decode_utf16_field(&header[0..NAME_LEN], "name")?,
        difficulty: decode_utf16_field(
            &header[NAME_LEN..NAME_LEN + DIFFICULTY_LEN],
            "difficulty",
        )?,
        counter: u64::from_le_bytes(
            header[COUNTER_OFF..COUNTER_OFF + 8].try_into().unwrap(),
        ),
        checksum: stored,
        body: body.to_vec(),
    })
}

/// Parse a retail slot save (`slot-A.bin`, `slot-B.bin`).
pub fn parse_slot(bytes: &[u8]) -> Result<RetailSave, RetailError> {
    parse_with_kind(bytes, RetailKind::Slot)
}

/// Parse a retail profile save (`profile.bin`).
pub fn parse_profile(bytes: &[u8]) -> Result<RetailSave, RetailError> {
    parse_with_kind(bytes, RetailKind::Profile)
}

/// Parse either retail file, dispatching on the exact file size.
pub fn parse(bytes: &[u8]) -> Result<RetailSave, RetailError> {
    match bytes.len() {
        SLOT_FILE_LEN => parse_slot(bytes),
        PROFILE_FILE_LEN => parse_profile(bytes),
        got => Err(RetailError::BadLength {
            expected: SLOT_FILE_LEN,
            got,
        }),
    }
}

/// Directory holding the retail saves used by the fixture tests.
pub const DEFAULT_SAVE_DIR: &str = "/storage/emulated/0/Antigem/Saves";

#[cfg(test)]
mod tests {
    use super::*;

    fn read_fixture(name: &str) -> Option<Vec<u8>> {
        let dir = std::env::var("PROTOTYPE_SAVE_DIR").unwrap_or_else(|_| DEFAULT_SAVE_DIR.into());
        let path = std::path::Path::new(&dir).join(name);
        match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                eprintln!("skipping fixture {}: {e}", path.display());
                None
            }
        }
    }

    #[test]
    fn crc32_mpeg2_check_value() {
        assert_eq!(crc32_mpeg2(b"123456789", 0xFFFF_FFFF), 0x0376_E6E7);
    }

    #[test]
    fn crc32_mpeg2_is_seedable() {
        let a = crc32_mpeg2(b"hello ", 0xFFFF_FFFF);
        let b = crc32_mpeg2(b"world", a);
        assert_eq!(b, crc32_mpeg2(b"hello world", 0xFFFF_FFFF));
    }

    #[test]
    fn parses_real_slot_a() {
        let Some(bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        assert_eq!(bytes.len(), SLOT_FILE_LEN);
        let save = parse_slot(&bytes).expect("slot-A parses");
        assert_eq!(save.kind, RetailKind::Slot);
        assert_eq!(save.name, "UNEXPECTED FAMILY( 1 )");
        assert_eq!(save.difficulty, "NORMAL");
        assert_eq!(save.counter, 6);
        assert_eq!(save.body_used(), 0x37D4);
        assert_eq!(save.body_magic(), SLOT_BODY_MAGIC);
        assert_eq!(save.checksum, container_checksum(&bytes[..HEADER_LEN], &save.body));
        // The payload is engine-private, but the real file pins its shape.
        assert_eq!(save.payload().len(), 0x37D4 - BODY_HEADER_LEN);
        assert!(save.padding().iter().all(|&b| b == 0));
    }

    #[test]
    fn parses_real_slot_b() {
        let Some(bytes) = read_fixture("slot-B.bin") else {
            return;
        };
        let save = parse_slot(&bytes).expect("slot-B parses");
        assert_eq!(save.name, "MEMORY IN DEATH( 2 )");
        assert_eq!(save.difficulty, "NORMAL");
        assert_eq!(save.counter, 0x21);
        assert_eq!(save.body_used(), 0x37D4);
        assert_eq!(save.body_magic(), SLOT_BODY_MAGIC);
    }

    #[test]
    fn parses_real_profile() {
        let Some(bytes) = read_fixture("profile.bin") else {
            return;
        };
        assert_eq!(bytes.len(), PROFILE_FILE_LEN);
        let save = parse_profile(&bytes).expect("profile parses");
        assert_eq!(save.kind, RetailKind::Profile);
        assert_eq!(save.name, "PROFILE");
        assert_eq!(save.counter, 2);
        assert_eq!(save.body_used(), 0xF40);
        assert_eq!(save.body_magic(), PROFILE_BODY_MAGIC);
        assert!(save.padding().iter().all(|&b| b == 0));
    }

    #[test]
    fn rejects_corrupt_body_byte() {
        let Some(mut bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        let idx = HEADER_LEN + 16;
        bytes[idx] ^= 0x01;
        assert!(matches!(
            parse_slot(&bytes),
            Err(RetailError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn rejects_corrupt_name_byte() {
        let Some(mut bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        bytes[0] ^= 0x01;
        assert!(matches!(
            parse_slot(&bytes),
            Err(RetailError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn rejects_wrong_size() {
        assert!(matches!(
            parse_slot(&[0u8; 16]),
            Err(RetailError::BadLength { .. })
        ));
        assert!(matches!(
            parse_profile(&[0u8; SLOT_FILE_LEN]),
            Err(RetailError::BadLength { .. })
        ));
    }

    fn inner_of(bytes: &[u8], kind: RetailKind) -> RetailInner {
        match kind {
            RetailKind::Slot => parse_slot(bytes).unwrap().inner().unwrap(),
            RetailKind::Profile => parse_profile(bytes).unwrap().inner().unwrap(),
        }
    }

    #[test]
    fn slot_inner_table_parses_exactly() {
        for (name, expected_counter) in [("slot-A.bin", 6u64), ("slot-B.bin", 0x21)] {
            let Some(bytes) = read_fixture(name) else {
                continue;
            };
            let save = parse_slot(&bytes).unwrap();
            assert_eq!(save.counter, expected_counter);
            let inner = save.inner().expect("inner table parses");
            assert_eq!(inner.header.lead, 87);
            assert_eq!(inner.header.pool_count, 255);
            assert_eq!(inner.header.pool_bytes, 255 * 4);
            assert_eq!(inner.header.reserved0, 0);
            assert_eq!(inner.header.reserved1, 0);
            assert_eq!(inner.header.pool.len(), 255);
            assert_eq!(inner.entries.len(), 260);
            assert!(inner.keys_sorted);
            assert_eq!(inner.value_bytes(), 7004);
            assert_eq!(inner.entries.iter().filter(|e| e.flags == 2).count(), 3);
            // Every entry is contiguous and ends exactly at the payload end.
            let consumed: usize = inner
                .entries
                .iter()
                .map(|e| INNER_ENTRY_HEADER_LEN + e.width as usize)
                .sum();
            assert_eq!(INNER_HEADER_LEN + inner.header.pool_bytes as usize + consumed, save.payload().len());
        }
    }

    #[test]
    fn slot_mission_name_differs_between_saves() {
        const MISSION_KEY: u64 = 0x01df_e015_9013_4b99;
        let Some(a) = read_fixture("slot-A.bin") else {
            return;
        };
        let Some(b) = read_fixture("slot-B.bin") else {
            return;
        };
        let a = inner_of(&a, RetailKind::Slot);
        let b = inner_of(&b, RetailKind::Slot);
        assert_eq!(a.get(MISSION_KEY).unwrap().as_c_str(), Some("e01m02"));
        assert_eq!(b.get(MISSION_KEY).unwrap().as_c_str(), Some("e01m01"));
        let a_keys: Vec<u64> = a.entries.iter().map(|e| e.key).collect();
        let b_keys: Vec<u64> = b.entries.iter().map(|e| e.key).collect();
        assert_eq!(a_keys, b_keys, "both retail slots share the same key schema");
        let changed = a
            .entries
            .iter()
            .zip(&b.entries)
            .filter(|(x, y)| x.value != y.value)
            .count();
        assert_eq!(changed, 25);
    }

    #[test]
    fn profile_inner_table_parses_exactly() {
        let Some(bytes) = read_fixture("profile.bin") else {
            return;
        };
        let save = parse_profile(&bytes).unwrap();
        let inner = save.inner().expect("profile inner table parses");
        assert_eq!(inner.header.lead, 82);
        assert_eq!(inner.header.pool_count, 1);
        assert_eq!(inner.header.pool, vec![0]);
        assert_eq!(inner.header.reserved0, 1);
        assert_eq!(inner.header.reserved1, 0);
        assert_eq!(inner.entries.len(), 123);
        assert_eq!(inner.value_bytes(), 920);
        assert_eq!(inner.entries.iter().filter(|e| e.flags == 2).count(), 2);
        assert!(inner.keys_sorted);
        let consumed: usize = inner
            .entries
            .iter()
            .map(|e| INNER_ENTRY_HEADER_LEN + e.width as usize)
            .sum();
        assert_eq!(INNER_HEADER_LEN + inner.header.pool_bytes as usize + consumed, save.payload().len());
    }

    #[test]
    fn retail_keys_resolve_to_engine_names() {
        let Some(bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        let inner = inner_of(&bytes, RetailKind::Slot);
        let mission = inner.get(0x01df_e015_9013_4b99).unwrap();
        assert_eq!(mission.known_name(), Some("Proto_Save_NextStoryMission"));
        assert_eq!(mission.as_c_str(), Some("e01m02"));
        assert_eq!(
            inner
                .get(0xf045_55d1_0db7_0f37)
                .unwrap()
                .known_name(),
            Some("Proto_Save_MissionsCompleted")
        );
        let named = inner.entries.iter().filter(|e| e.known_name().is_some()).count();
        assert_eq!(named, 44, "44 slot keys are named by engine strings");
    }

    fn u32_value(entry: &InnerEntry) -> u32 {
        u32::from_le_bytes(entry.value[..4].try_into().unwrap())
    }

    fn f32_triplet(entry: &InnerEntry) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for (index, slot) in out.iter_mut().enumerate() {
            let start = index * 4;
            *slot = f32::from_le_bytes(entry.value[start..start + 4].try_into().unwrap());
        }
        out
    }

    #[test]
    fn retail_slot_values_decode() {
        let Some(bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        let inner = inner_of(&bytes, RetailKind::Slot);
        let get = |name: &str| inner.get(crate::keys::uid_hash(name)).unwrap();
        assert_eq!(u32_value(get("Proto_Save_ProtoVersion")), 1);
        assert_eq!(u32_value(get("Proto_Save_Difficulty")), 1);
        let played = get("Stat: Time Played");
        assert_eq!(
            u32::from_le_bytes(played.value[4..8].try_into().unwrap()),
            147_109
        );
        assert_eq!(
            f32_triplet(get("Proto_Save_SpawnPosition")),
            [392.5, 12.0, -332.0]
        );
        assert_eq!(
            f32_triplet(get("Proto_Save_SpawnFacing")),
            [-0.0, -0.0, -1.0]
        );
        let completed = get("Proto_Save_MissionsCompleted");
        assert_eq!(completed.width, 2048);
        assert_eq!(&completed.value[..6], b"e01m01");
    }

    #[test]
    fn slot_a_mission_array_starts_with_e01m01() {
        let Some(bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        let inner = inner_of(&bytes, RetailKind::Slot);
        let completed = inner
            .get(crate::keys::uid_hash("Proto_Save_MissionsCompleted"))
            .unwrap();
        assert_eq!(completed.width, 2048);
        assert_eq!(&completed.value[..6], b"e01m01");
        assert!(completed.value[6..32].iter().all(|&byte| byte == 0));
        assert!(completed.value[32..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn profile_keys_resolve_to_engine_names() {
        let Some(bytes) = read_fixture("profile.bin") else {
            return;
        };
        let inner = inner_of(&bytes, RetailKind::Profile);
        let named = inner.entries.iter().filter(|e| e.known_name().is_some()).count();
        assert_eq!(named, 122, "122 of 123 profile keys are named");
        assert_eq!(
            inner.get(0x2922_5fea_1a72_28f3).unwrap().known_name(),
            Some("PictureKey")
        );
        assert_eq!(
            inner
                .get(0xa608_1ddf_b7dc_a62d)
                .unwrap()
                .known_name(),
            Some("SettingsMouseSensitivity")
        );
    }

    #[test]
    fn profile_and_slot_keys_are_disjoint() {
        let Some(a) = read_fixture("slot-A.bin") else {
            return;
        };
        let Some(p) = read_fixture("profile.bin") else {
            return;
        };
        let a = inner_of(&a, RetailKind::Slot);
        let p = inner_of(&p, RetailKind::Profile);
        assert!(a.entries.iter().all(|x| p.get(x.key).is_none()));
    }

    #[test]
    fn inner_rejects_truncated_payload() {
        let Some(bytes) = read_fixture("slot-A.bin") else {
            return;
        };
        let save = parse_slot(&bytes).unwrap();
        let payload = save.payload();
        assert!(matches!(
            parse_inner(&payload[..payload.len() - 1]),
            Err(InnerError::EntryOverflow { .. }) | Err(InnerError::BadEntryHeader { .. })
        ));
        assert!(matches!(
            parse_inner(&payload[..INNER_HEADER_LEN - 1]),
            Err(InnerError::TooShort { .. })
        ));
    }

    #[test]
    fn inner_rejects_inconsistent_pool() {
        let Some(bytes) = read_fixture("profile.bin") else {
            return;
        };
        let save = parse_profile(&bytes).unwrap();
        let mut payload = save.payload().to_vec();
        payload[4] ^= 0x04; // pool_bytes no longer equals pool_count * 4
        assert!(matches!(
            parse_inner(&payload),
            Err(InnerError::PoolBytesMismatch { .. })
        ));
    }
}
