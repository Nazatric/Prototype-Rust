//! `prototype-gfx` — a real Scaleform GFX container reader.
//!
//! The repo previously had "GFx glyph" demo blocks that only rendered a
//! bitmap font atlas and printed invented proof text; no GFX byte was
//! ever parsed.  This crate replaces that with the actual container
//! walk, verified against the two shipped GFX fixtures:
//!
//! * `protohud.gfx` (142 192 B, 612 tags, exactly one DefineFont3)
//! * `protomainmenu.gfx` (16 539 B, 511 tags, no DefineFont)
//!
//! ## Header
//!
//! `GFX` + version byte, u32 file length, a variable-length SWF `RECT`
//! (5-bit Nbits + 4×Nbits signed twips), u16 frame rate (8.8 fixed),
//! u16 frame count, then the tag stream.  The RECT width differs per
//! file, which is why a fixed 21-byte header is wrong: the fixtures
//! start their tags at `0x15` (Nbits 16) and `0x14` (Nbits 14).
//!
//! ## Tags
//!
//! Standard SWF short header: u16 LE, `code = word >> 6`,
//! `len = word & 0x3f`; `len == 0x3f` means a u32 length follows.  The
//! walk is fail-closed: a tag that would run past the declared file
//! length, a non-zero tail, or a missing final byte is an error.
//!
//! ## Fonts
//!
//! `DefineFont2` (48) and `DefineFont3` (75) carry a name and a language
//! code in their common prefix; `DefineFont` (10) only has a font id.
//! [`GfxFile::fonts`] returns exactly what those bytes prove — id, flags,
//! language and name — and deliberately does **not** invent glyph
//! outlines.  The shipped `protohud.gfx` font tag is only 34 bytes
//! (`91 00 04 01 11 "PrototypeDigital\0" …`), i.e. it carries no useful
//! outline table; full glyph extraction remains an honest deferral.

#![forbid(unsafe_code)]

use std::fmt;
use std::ops::Range;

pub mod font;
pub mod raster;
/// Block 95 (M1): the real `DefineShape*` decoder behind the menu and HUD
/// movies.
pub mod shape;
/// Block 96 (M1): the movie timeline — dictionary, display list, texts and
/// external-image references.
pub mod movie;
/// Block 96 (M1): filled contours to triangles (the shipped UI has no
/// curves-in-fills and no strokes, so ear clipping is exact).
pub mod tess;
/// Block 96 (M1): offline frame rendering to PNG, to prove the decode.
pub mod canvas;
/// Block 96 (M1): HTML text fields drawn with the real shipped fonts.
pub mod text;
/// Block 101 (M1): the shipped `*__I*.dds` bitmaps packed into one atlas the
/// GPU and the offline canvas sample through the same UVs.
pub mod images;

pub mod bounds;
pub mod clip;

pub use bounds::{character_bounds, character_bounds_labeled};
pub use canvas::{Canvas, Stats};
pub use images::{AtlasEntry, AtlasImage, ImageAtlas, WHITE_UV};
pub use movie::{ColorTransform, EditText, ExternalImage, FontFace, Movie, PlacedObject, Sprite};
pub use tess::{shape_mesh, shape_mesh_with_strokes, stroke_mesh, FillMesh};
pub use text::{layout, Align, Paragraph, Run, TextGlyph};

pub use font::{Contour, Font, FontLayout, GlyphInfo, Point, Segment};
pub use shape::{
    decode_define_shape, is_shape_tag, FillKind, LineStyle, Matrix, Shape, ShapeFill, ShapeStroke,
};
pub use raster::Bitmap;

/// GFX magic.
pub const MAGIC: [u8; 3] = *b"GFX";
/// DefineFont (SWF v3 style, id only).
pub const TAG_DEFINE_FONT: u16 = 10;
/// DefineShape (solid fills, RGB).
pub const TAG_DEFINE_SHAPE: u16 = 2;
/// DefineShape2 (extended style arrays).
pub const TAG_DEFINE_SHAPE2: u16 = 22;
/// DefineShape3 (RGBA colours).
pub const TAG_DEFINE_SHAPE3: u16 = 32;
/// DefineShape4 (RGBA, edge bounds + flags before the style arrays).
pub const TAG_DEFINE_SHAPE4: u16 = 83;
/// DefineFont2 (name + language + glyph table).
pub const TAG_DEFINE_FONT2: u16 = 48;
/// DefineFont3 (like 2, twip coordinates).
pub const TAG_DEFINE_FONT3: u16 = 75;

/// A parse failure.  Every variant is reachable from real bytes and is
/// exercised by the tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GfxError {
    TooShort,
    BadMagic,
    DeclaredLength { declared: u32, actual: usize },
    TruncatedTag { offset: usize },
    TagOverrun { offset: usize, code: u16, len: u32 },
    TrailingBytes(usize),
    ShortFontTag(usize),
    BadGlyphTable,
    BadGlyphShape,
    BadShape,
    GlyphIndexOutOfRange(usize),
}

impl fmt::Display for GfxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GfxError::TooShort => write!(f, "file is shorter than the GFX header"),
            GfxError::BadMagic => write!(f, "not a GFX file (bad magic)"),
            GfxError::DeclaredLength { declared, actual } => write!(
                f,
                "GFX declares {declared} bytes but the payload has {actual}"
            ),
            GfxError::TruncatedTag { offset } => {
                write!(f, "truncated tag header at {offset:#x}")
            }
            GfxError::TagOverrun { offset, code, len } => write!(
                f,
                "tag {code} at {offset:#x} claims {len} bytes past the end"
            ),
            GfxError::TrailingBytes(n) => write!(f, "{n} byte(s) after the final tag"),
            GfxError::ShortFontTag(n) => write!(f, "font tag is only {n} byte(s)"),
            GfxError::BadGlyphTable => write!(f, "font glyph table is inconsistent"),
            GfxError::BadGlyphShape => write!(f, "glyph shape record is truncated or malformed"),
            GfxError::BadShape => write!(f, "shape record is truncated or malformed"),
            GfxError::GlyphIndexOutOfRange(i) => write!(f, "glyph index {i} is out of range"),
        }
    }
}

impl std::error::Error for GfxError {}

/// One tag's location.  `payload` indexes the original file bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub code: u16,
    pub header_offset: usize,
    pub payload: Range<usize>,
}

impl Tag {
    pub fn len(&self) -> usize {
        self.payload.len()
    }

    pub fn is_empty(&self) -> bool {
        self.payload.is_empty()
    }
}

/// A parsed DefineFont2/3 metadata prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontTag {
    pub tag_code: u16,
    pub header_offset: usize,
    pub font_id: u16,
    pub flags: u8,
    pub language: u8,
    pub name: String,
    pub payload_len: usize,
}

/// A parsed GFX file.  The tag payloads borrow the input.
#[derive(Debug, Clone)]
pub struct GfxFile<'a> {
    data: &'a [u8],
    pub version: u8,
    pub declared_len: u32,
    /// RECT Nbits as stored (the fixture values are 14 and 16).
    pub rect_bits: u8,
    /// Stage RECT in twips, `(xmin, xmax, ymin, ymax)` as the header stores it.
    pub bounds: (i32, i32, i32, i32),
    /// Raw 8.8 fixed-point frame rate.
    pub frame_rate_raw: u16,
    pub frame_count: u16,
    pub tags: Vec<Tag>,
}

impl<'a> GfxFile<'a> {
    /// Parse a complete GFX member.
    pub fn parse(data: &'a [u8]) -> Result<Self, GfxError> {
        if data.len() < 12 {
            return Err(GfxError::TooShort);
        }
        if data[..3] != MAGIC {
            return Err(GfxError::BadMagic);
        }
        let version = data[3];
        let declared_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        if declared_len as usize != data.len() {
            return Err(GfxError::DeclaredLength {
                declared: declared_len,
                actual: data.len(),
            });
        }
        let rect_bits = data[8] >> 3;
        let rect_bytes = (5 + 4 * rect_bits as usize).div_ceil(8);
        let bounds = {
            let mut r = font::BitReader::new(&data[8..8 + rect_bytes]);
            let n = r.ub(5)?;
            if n == 0 {
                return Err(GfxError::TooShort);
            }
            (r.sb(n)?, r.sb(n)?, r.sb(n)?, r.sb(n)?)
        };
        let mut pos = 8 + rect_bytes;
        if pos + 4 > data.len() {
            return Err(GfxError::TooShort);
        }
        let frame_rate_raw = u16::from_le_bytes([data[pos], data[pos + 1]]);
        let frame_count = u16::from_le_bytes([data[pos + 2], data[pos + 3]]);
        pos += 4;

        let mut tags = Vec::new();
        loop {
            if pos == data.len() {
                break;
            }
            if pos + 2 > data.len() {
                return Err(GfxError::TruncatedTag { offset: pos });
            }
            let header_offset = pos;
            let word = u16::from_le_bytes([data[pos], data[pos + 1]]);
            let code = word >> 6;
            let mut len = (word & 0x3f) as u32;
            pos += 2;
            if len == 0x3f {
                if pos + 4 > data.len() {
                    return Err(GfxError::TruncatedTag { offset: pos });
                }
                len = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
                pos += 4;
            }
            let end = pos
                .checked_add(len as usize)
                .ok_or(GfxError::TagOverrun {
                    offset: header_offset,
                    code,
                    len,
                })?;
            if end > data.len() {
                return Err(GfxError::TagOverrun {
                    offset: header_offset,
                    code,
                    len,
                });
            }
            tags.push(Tag {
                code,
                header_offset,
                payload: pos..end,
            });
            pos = end;
            if code == 0 && len == 0 {
                break;
            }
        }
        if pos != data.len() {
            return Err(GfxError::TrailingBytes(data.len() - pos));
        }
        Ok(Self {
            data,
            version,
            declared_len,
            rect_bits,
            bounds,
            frame_rate_raw,
            frame_count,
            tags,
        })
    }

    /// Stage size in pixels (`RECT` is twips).
    pub fn stage_px(&self) -> (f32, f32) {
        (
            (self.bounds.1 - self.bounds.0) as f32 / 20.0,
            (self.bounds.3 - self.bounds.2) as f32 / 20.0,
        )
    }

    pub fn frame_rate_fps(&self) -> f64 {
        self.frame_rate_raw as f64 / 256.0
    }

    pub fn payload(&self, tag: &Tag) -> &'a [u8] {
        &self.data[tag.payload.clone()]
    }

    /// Fully parsed font tables, paired with the tag payload needed to
    /// decode their glyph outlines.
    pub fn font_objects(&self) -> Result<Vec<(font::Font, &'a [u8])>, GfxError> {
        let mut out = Vec::new();
        for tag in &self.tags {
            if tag.code == TAG_DEFINE_FONT
                || tag.code == TAG_DEFINE_FONT2
                || tag.code == TAG_DEFINE_FONT3
            {
                let p = self.payload(tag);
                out.push((font::parse_font(tag.code, tag.header_offset, p)?, p));
            }
        }
        Ok(out)
    }

    /// Every DefineFont/DefineFont2/DefineFont3 tag, with the metadata
    /// fields the bytes actually encode.
    pub fn fonts(&self) -> Result<Vec<FontTag>, GfxError> {
        let mut out = Vec::new();
        for tag in &self.tags {
            if tag.code != TAG_DEFINE_FONT
                && tag.code != TAG_DEFINE_FONT2
                && tag.code != TAG_DEFINE_FONT3
            {
                continue;
            }
            let p = self.payload(tag);
            if p.len() < 2 {
                return Err(GfxError::ShortFontTag(p.len()));
            }
            let font_id = u16::from_le_bytes([p[0], p[1]]);
            // DefineFont (10) has no name/language prefix.
            if tag.code == TAG_DEFINE_FONT {
                out.push(FontTag {
                    tag_code: tag.code,
                    header_offset: tag.header_offset,
                    font_id,
                    flags: 0,
                    language: 0,
                    name: String::new(),
                    payload_len: p.len(),
                });
                continue;
            }
            if p.len() < 5 {
                return Err(GfxError::ShortFontTag(p.len()));
            }
            let flags = p[2];
            let language = p[3];
            let name_len = p[4] as usize;
            if 5 + name_len > p.len() {
                return Err(GfxError::ShortFontTag(p.len()));
            }
            let raw = &p[5..5 + name_len];
            let name_end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            let name = String::from_utf8_lossy(&raw[..name_end]).into_owned();
            out.push(FontTag {
                tag_code: tag.code,
                header_offset: tag.header_offset,
                font_id,
                flags,
                language,
                name,
                payload_len: p.len(),
            });
        }
        Ok(out)
    }

    /// Fully parsed DefineFont2/DefineFont3 tables: codepoints, advances,
    /// layout and byte ranges for every glyph shape.  DefineFont (tag 10)
    /// entries appear with zero glyphs because they really carry none.
    pub fn font_tables(&self) -> Result<Vec<Font>, GfxError> {
        let mut out = Vec::new();
        for tag in &self.tags {
            if tag.code == TAG_DEFINE_FONT || tag.code == TAG_DEFINE_FONT2 || tag.code == TAG_DEFINE_FONT3 {
                out.push(font::parse_font(tag.code, tag.header_offset, self.payload(tag))?);
            }
        }
        Ok(out)
    }

    /// Decode one glyph outline from a font returned by [`Self::font_tables`].
    pub fn glyph_contours(&self, font: &Font, index: usize) -> Result<Vec<Contour>, GfxError> {
        let tag = self
            .tags
            .iter()
            .find(|t| t.header_offset == font.header_offset)
            .ok_or(GfxError::BadGlyphTable)?;
        font.contours(self.payload(tag), index)
    }
}

#[cfg(test)]
mod tests;
