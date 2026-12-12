//! `TextBible` — the shipped UI string table (`art\hud\fe_textbible.p3d`).
//!
//! # Provenance
//!
//! Decoded from `art\hud\fe_textbible.p3d.rz` in the user's own `art.rcf`
//! (member offset 33 210 368, 304 641 B compressed → 956 353 B).  The file
//! is a normal Pure3D container with four top-level `0x18202` holders, one
//! per shipped language: `english`, `french`, `italian`, `spanish` — each
//! carrying all **3 127** keys.
//!
//! # Layout (PROVEN on the 4 retail holders)
//!
//! ```text
//! chunk 0x00018202 "TextBibleHolder"
//!   u8      lang_len        (includes the trailing NUL)
//!   [u8; lang_len]          "english\0"
//!   u32     version         (0 in every language)
//!   u32     count           (3127)
//!   count × (u8 len, [u8; len])          keys, NUL-padded, ASCII
//!   count × u32             start offset into the blob
//!   count × u32             stop offset: start of the next value + 1
//!   chunk 0x00018201 "TextBibleStorage"
//!     u8    name_len        (16 for "Text Bible Data\0")
//!     [u8; name_len]
//!     u32   unknown         (0)
//!     u32   blob_len
//!     [u8; blob_len]        the values, concatenated
//! ```
//!
//! The value for key `i` is `blob[start[i] .. stop[i] - 1]`; the last stop
//! is `blob_len + 1`.  Trailing NULs are trimmed.  Note that the holder
//! chunk's own `size` covers the nested storage chunk as well, so the
//! storage chunk is read from inside the holder payload — not as a
//! sibling top-level chunk.
//!
//! # Why this matters
//!
//! This is the table the retail ActionScript reads with
//! `_global.TextBible.GetString("NEW")`.  Every menu row, option label and
//! objective line in the game lives here, which is why the movies ship
//! literal `Default` placeholders in their `DefineEditText` fields: the
//! text is data, not movie content.

use std::collections::BTreeMap;

use prototype_common::{P3dError, Reader, Result};

use crate::{Chunk, P3dFile};

/// `TextBibleHolder` chunk type.
pub const CHUNK_TYPE_TEXT_BIBLE_HOLDER: u32 = 0x0001_8202;
/// `TextBibleStorage` chunk type (nested inside the holder).
pub const CHUNK_TYPE_TEXT_BIBLE_STORAGE: u32 = 0x0001_8201;

/// One language's string table.
#[derive(Debug, Clone, Default)]
pub struct TextBible {
    /// Language tag exactly as stored (`"english"` in the shipped file).
    pub language: String,
    /// `version` field (0 in every shipped language).
    pub version: u32,
    /// Key → value, in the file's own order.
    pub entries: BTreeMap<String, String>,
}

impl TextBible {
    /// Value for `key`, or `None` when the key is absent.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Number of strings.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the table has no strings.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Every language in one `fe_textbible.p3d`.
#[derive(Debug, Clone, Default)]
pub struct TextBibleSet {
    /// Holders in file order (english first in the shipped file).
    pub languages: Vec<TextBible>,
}

impl TextBibleSet {
    /// Parse all holders out of a decompressed `fe_textbible.p3d`.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let file = P3dFile::parse(data)?;
        let mut languages = Vec::new();
        for chunk in &file.chunks {
            if chunk.chunk_type == CHUNK_TYPE_TEXT_BIBLE_HOLDER {
                languages.push(parse_holder(chunk)?);
            }
        }
        if languages.is_empty() {
            return Err(P3dError::Other(
                "text bible: no 0x18202 TextBibleHolder chunk".to_string(),
            ));
        }
        Ok(Self { languages })
    }

    /// The table for `language` (case-insensitive), e.g. `"english"`.
    pub fn language(&self, language: &str) -> Option<&TextBible> {
        self.languages
            .iter()
            .find(|t| t.language.eq_ignore_ascii_case(language))
    }

    /// English when present, else the first shipped language.
    pub fn default_language(&self) -> Option<&TextBible> {
        self.language("english").or_else(|| self.languages.first())
    }
}

fn pstring(r: &mut Reader<'_>) -> Result<String> {
    let len = r.read_u8()? as usize;
    let bytes = r.read_bytes(len)?;
    // Keys are NUL-padded to the length byte; values may end in NUL too.
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

fn parse_holder(chunk: &Chunk<'_>) -> Result<TextBible> {
    let mut r = Reader::new(chunk.payload);
    let language = pstring(&mut r)?;
    let version = r.read_u32()?;
    let count = r.read_u32()? as usize;
    // A malformed count must not allocate gigabytes.
    if count > 65_536 {
        return Err(P3dError::Other(format!(
            "text bible: implausible key count {count}"
        )));
    }
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        keys.push(pstring(&mut r)?);
    }
    let mut starts = Vec::with_capacity(count);
    for _ in 0..count {
        starts.push(r.read_u32()? as usize);
    }
    let mut stops = Vec::with_capacity(count);
    for _ in 0..count {
        stops.push(r.read_u32()? as usize);
    }

    // The string blob is a nested chunk inside the holder's payload.
    let consumed = chunk.payload.len() - r.remaining();
    let (child, _) = Chunk::parse(&chunk.payload[consumed..], 0)?;
    if child.chunk_type != CHUNK_TYPE_TEXT_BIBLE_STORAGE {
        return Err(P3dError::Other(format!(
            "text bible: expected 0x{CHUNK_TYPE_TEXT_BIBLE_STORAGE:08X} storage, got 0x{:08X}",
            child.chunk_type
        )));
    }
    let mut sr = Reader::new(child.payload);
    let _name = pstring(&mut sr)?;
    let _unknown = sr.read_u32()?;
    let blob_len = sr.read_u32()? as usize;
    let blob = sr.read_bytes(blob_len.min(sr.remaining()))?;

    let mut entries = BTreeMap::new();
    for (i, key) in keys.iter().enumerate() {
        let start = starts[i].min(blob.len());
        // `stop` points one past the next value's first byte.
        let end = stops[i].saturating_sub(1).min(blob.len());
        let raw = if start <= end { &blob[start..end] } else { &[][..] };
        let cut = raw.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
        let value = String::from_utf8_lossy(&raw[..cut]).into_owned();
        entries.insert(key.clone(), value);
    }

    Ok(TextBible {
        language,
        version,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(chunk_type: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(12 + payload.len());
        v.extend_from_slice(&chunk_type.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&((12 + payload.len()) as u32).to_le_bytes());
        v.extend_from_slice(payload);
        v
    }

    fn pstr(s: &str) -> Vec<u8> {
        let mut v = vec![s.len() as u8];
        v.extend_from_slice(s.as_bytes());
        v
    }

    /// Synthetic two-key bible: exercises the offsets and the nested
    /// storage chunk inside the holder payload.
    fn synthetic() -> Vec<u8> {
        let blob = b"New Game\0Continue\0".to_vec(); // 18 B, each value NUL-terminated
        let mut storage = pstr("Text Bible Data\0");
        storage.extend_from_slice(&0u32.to_le_bytes());
        storage.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        storage.extend_from_slice(&blob);

        let mut holder = pstr("english\0");
        holder.extend_from_slice(&0u32.to_le_bytes()); // version
        holder.extend_from_slice(&2u32.to_le_bytes()); // count
        holder.extend_from_slice(&pstr("NEW\0"));
        holder.extend_from_slice(&pstr("CONTINUE\0"));
        for start in [0u32, 9] {
            holder.extend_from_slice(&start.to_le_bytes());
        }
        for stop in [10u32, 19] {
            holder.extend_from_slice(&stop.to_le_bytes());
        }
        holder.extend_from_slice(&chunk(CHUNK_TYPE_TEXT_BIBLE_STORAGE, &storage));

        let mut file = Vec::new();
        file.extend_from_slice(b"P3D\xff");
        file.extend_from_slice(&12u32.to_le_bytes());
        let with_chunk = chunk(CHUNK_TYPE_TEXT_BIBLE_HOLDER, &holder);
        file.extend_from_slice(&((12 + with_chunk.len()) as u32).to_le_bytes());
        file.extend_from_slice(&with_chunk);
        file
    }

    #[test]
    fn parses_the_holder_and_its_nested_storage() {
        let set = TextBibleSet::parse(&synthetic()).unwrap();
        assert_eq!(set.languages.len(), 1);
        let en = set.default_language().unwrap();
        assert_eq!(en.language, "english");
        assert_eq!(en.version, 0);
        assert_eq!(en.len(), 2);
        assert_eq!(en.get("NEW"), Some("New Game"));
        assert_eq!(en.get("CONTINUE"), Some("Continue"));
        assert_eq!(en.get("MISSING"), None);
    }

    #[test]
    fn rejects_a_file_without_a_holder() {
        let mut file = Vec::new();
        file.extend_from_slice(b"P3D\xff");
        file.extend_from_slice(&12u32.to_le_bytes());
        file.extend_from_slice(&12u32.to_le_bytes());
        assert!(TextBibleSet::parse(&file).is_err());
    }

    /// The retail archive is a user file; the test only runs when the
    /// game data is present at the documented path.
    #[test]
    fn the_shipped_bible_carries_the_menu_labels() {
        let path = "/storage/emulated/0/Antigem/art.rcf";
        if !std::path::Path::new(path).is_file() {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        }
        let mut f = std::fs::File::open(path).unwrap();
        let (_h, entries) = prototype_rcf::parse_directory(&mut f).unwrap();
        let want = prototype_rcf::hash_name(r"art\hud\fe_textbible.p3d.rz");
        let entry = entries
            .iter()
            .find(|e| e.name_hash == want)
            .expect("fe_textbible.p3d.rz in art.rcf");
        let data = prototype_rcf::read_member_payload(&mut f, entry).unwrap();
        let set = TextBibleSet::parse(&data).unwrap();
        assert_eq!(set.languages.len(), 4, "four shipped languages");
        let en = set.language("english").unwrap();
        assert_eq!(en.len(), 3127, "keys per language");
        for (key, expect) in [
            ("NEW", "NEW"),
            ("CONTINUE", "CONTINUE"),
            ("OPTIONS", "OPTIONS"),
            ("EXTRAS", "EXTRAS"),
            ("QUIT", "QUIT"),
            ("MAIN_MENU", "MAIN MENU"),
            ("DIFFICULTY_SELECT", "DIFFICULTY"),
        ] {
            assert_eq!(en.get(key), Some(expect), "key {key}");
        }
    }
}
