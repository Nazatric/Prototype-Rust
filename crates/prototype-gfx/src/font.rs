//! DefineFont2/DefineFont3 table decoding, including real glyph outlines.
//!
//! A `DefineFont3` payload is not just a name: after the id/flags/lang/name
//! prefix it stores
//!
//! ```text
//! u16 numGlyphs
//! offsetTable[numGlyphs]   u16 (or u32 when flags bit 3 is set),
//!                          relative to the start of the offset table
//! u16/u32 codeTableOffset  relative to the same base
//! codeTable[numGlyphs]     u16/u32 codepoints
//! [layout]                 ascent, descent, leading (i16 each) and
//!                          advance[numGlyphs] (u16)
//! glyphs                   consecutive SHAPE records
//! ```
//!
//! The shape records are the ordinary SWF `SHAPE` grammar with the style
//! arrays omitted: a 4-bit fill count, a 4-bit line count, then
//! style-change / straight-edge / curved-edge records in a bit stream.
//! The decoder below follows that grammar and returns contours in twips.
//! Every boundary is validated; malformed tables fail with an error
//! instead of producing invented geometry.

use super::GfxError;

/// One point in a glyph outline, in twips, y up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// A drawing segment.  Quadratic curves are the only curve type in SWF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    Line {
        to: Point,
    },
    Quad {
        control: Point,
        to: Point,
    },
}

/// A closed contour (the decoder closes it implicitly back to `start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contour {
    pub start: Point,
    pub segments: Vec<Segment>,
}

/// Horizontal metrics of a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontLayout {
    pub ascent: i32,
    pub descent: i32,
    pub leading: i32,
}

/// One glyph's table entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphInfo {
    pub code: u32,
    pub advance: i32,
    /// Shape-record bytes, relative to the start of the font tag payload.
    pub shape: std::ops::Range<usize>,
}

/// A fully parsed DefineFont2/DefineFont3 table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    pub tag_code: u16,
    pub header_offset: usize,
    pub font_id: u16,
    pub flags: u8,
    pub language: u8,
    pub name: String,
    pub layout: Option<FontLayout>,
    pub glyphs: Vec<GlyphInfo>,
    /// Offset-table base within the tag payload (needed to decode shapes).
    pub table_base: usize,
}

impl Font {
    /// Decode glyph `index`'s outline from the font tag payload.
    pub fn contours(&self, payload: &[u8], index: usize) -> Result<Vec<Contour>, GfxError> {
        let g = self
            .glyphs
            .get(index)
            .ok_or(GfxError::GlyphIndexOutOfRange(index))?;
        if g.shape.end > payload.len() || g.shape.start > g.shape.end {
            return Err(GfxError::BadGlyphTable);
        }
        decode_shape(&payload[g.shape.clone()])
    }
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

pub(crate) fn parse_font(tag_code: u16, header_offset: usize, p: &[u8]) -> Result<Font, GfxError> {
    if p.len() < 2 {
        return Err(GfxError::ShortFontTag(p.len()));
    }
    let font_id = u16::from_le_bytes([p[0], p[1]]);
    if tag_code == super::TAG_DEFINE_FONT {
        return Ok(Font {
            tag_code,
            header_offset,
            font_id,
            flags: 0,
            language: 0,
            name: String::new(),
            layout: None,
            glyphs: Vec::new(),
            table_base: 0,
        });
    }
    if p.len() < 5 {
        return Err(GfxError::ShortFontTag(p.len()));
    }
    let flags = p[2];
    let language = p[3];
    let name_len = p[4] as usize;
    if 5 + name_len + 2 > p.len() {
        return Err(GfxError::ShortFontTag(p.len()));
    }
    let raw = &p[5..5 + name_len];
    let name_end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let name = String::from_utf8_lossy(&raw[..name_end]).into_owned();

    let wide_offsets = flags & 0x08 != 0;
    let wide_codes = flags & 0x10 != 0;
    let has_layout = flags & 0x80 != 0;

    let mut pos = 5 + name_len;
    let num_glyphs = read_u16(p, &mut pos)? as usize;
    let table_base = pos;
    let code_size = if wide_codes { 4 } else { 2 };

    let mut offsets = Vec::with_capacity(num_glyphs);
    for _ in 0..num_glyphs {
        let v = if wide_offsets {
            read_u32(p, &mut pos)? as usize
        } else {
            read_u16(p, &mut pos)? as usize
        };
        offsets.push(v);
    }
    let code_table_rel = if wide_offsets {
        read_u32(p, &mut pos)? as usize
    } else {
        read_u16(p, &mut pos)? as usize
    };

    if offsets.len() != num_glyphs {
        return Err(GfxError::BadGlyphTable);
    }
    for (i, &o) in offsets.iter().enumerate() {
        let end = if i + 1 < offsets.len() {
            offsets[i + 1]
        } else {
            code_table_rel
        };
        if o > end || table_base + end > p.len() {
            return Err(GfxError::BadGlyphTable);
        }
    }
    if table_base + code_table_rel + num_glyphs * code_size > p.len() {
        return Err(GfxError::BadGlyphTable);
    }

    let mut codes = Vec::with_capacity(num_glyphs);
    let mut at = table_base + code_table_rel;
    for _ in 0..num_glyphs {
        let c = if wide_codes {
            let v = read_u32(p, &mut at)?;
            v
        } else {
            read_u16(p, &mut at)? as u32
        };
        codes.push(c);
    }

    let mut layout = None;
    let mut advances = vec![0i32; num_glyphs];
    if has_layout {
        // Ascent, descent, leading, then one advance per glyph.
        if at + 6 + num_glyphs * 2 > p.len() {
            return Err(GfxError::BadGlyphTable);
        }
        let ascent = i16::from_le_bytes([p[at], p[at + 1]]) as i32;
        let descent = i16::from_le_bytes([p[at + 2], p[at + 3]]) as i32;
        let leading = i16::from_le_bytes([p[at + 4], p[at + 5]]) as i32;
        at += 6;
        for adv in advances.iter_mut() {
            *adv = u16::from_le_bytes([p[at], p[at + 1]]) as i32;
            at += 2;
        }
        layout = Some(FontLayout {
            ascent,
            descent,
            leading,
        });
    }

    let mut glyphs = Vec::with_capacity(num_glyphs);
    for i in 0..num_glyphs {
        let start = table_base + offsets[i];
        let end = table_base
            + if i + 1 < num_glyphs {
                offsets[i + 1]
            } else {
                code_table_rel
            };
        glyphs.push(GlyphInfo {
            code: codes[i],
            advance: advances[i],
            shape: start..end,
        });
    }

    Ok(Font {
        tag_code,
        header_offset,
        font_id,
        flags,
        language,
        name,
        layout,
        glyphs,
        table_base,
    })
}

fn read_u16(p: &[u8], pos: &mut usize) -> Result<u16, GfxError> {
    if *pos + 2 > p.len() {
        return Err(GfxError::BadGlyphTable);
    }
    let v = u16::from_le_bytes([p[*pos], p[*pos + 1]]);
    *pos += 2;
    Ok(v)
}

fn read_u32(p: &[u8], pos: &mut usize) -> Result<u32, GfxError> {
    if *pos + 4 > p.len() {
        return Err(GfxError::BadGlyphTable);
    }
    let v = u32::from_le_bytes([p[*pos], p[*pos + 1], p[*pos + 2], p[*pos + 3]]);
    *pos += 4;
    Ok(v)
}

// ---------------------------------------------------------------------------
// SHAPE bit-stream decoding
// ---------------------------------------------------------------------------

pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    pub(crate) fn ub(&mut self, n: u32) -> Result<u32, GfxError> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = self.bit / 8;
            if byte >= self.data.len() {
                return Err(GfxError::BadGlyphShape);
            }
            let b = (self.data[byte] >> (7 - (self.bit % 8))) & 1;
            v = (v << 1) | b as u32;
            self.bit += 1;
        }
        Ok(v)
    }

    pub(crate) fn sb(&mut self, n: u32) -> Result<i32, GfxError> {
        if n == 0 {
            return Ok(0);
        }
        let raw = self.ub(n)? as i32;
        let sign = 1i32 << (n - 1);
        if raw & sign != 0 {
            Ok(raw - (1i32 << n))
        } else {
            Ok(raw)
        }
    }

    /// Read an unsigned little-endian u16 at the current BYTE boundary.
    pub(crate) fn u16_le(&mut self) -> Result<u16, GfxError> {
        if self.bit % 8 != 0 {
            return Err(GfxError::BadShape);
        }
        let at = self.bit / 8;
        if at + 2 > self.data.len() {
            return Err(GfxError::BadShape);
        }
        let v = u16::from_le_bytes([self.data[at], self.data[at + 1]]);
        self.bit += 16;
        Ok(v)
    }

    /// Skip to the next byte boundary (`GFxStream::Align`).
    pub(crate) fn align(&mut self) {
        self.bit = (self.bit + 7) & !7;
    }

    /// Current bit position.
    pub(crate) fn bit_pos(&self) -> usize {
        self.bit
    }

    /// Total bits available.
    pub(crate) fn bit_len(&self) -> usize {
        self.data.len() * 8
    }

    /// An aligned `UB[8]` — this is what the shipped loader's `ReadU8`
    /// does: it calls `EnsureBufferSize1`, which aligns the stream first.
    /// Everything in a shape after the bounds goes through these, so the
    /// bit cursor must not be assumed byte-aligned from the caller.
    pub(crate) fn u8_tag(&mut self) -> Result<u8, GfxError> {
        self.align();
        let at = self.bit / 8;
        if at >= self.data.len() {
            return Err(GfxError::BadShape);
        }
        self.bit += 8;
        Ok(self.data[at])
    }

    /// An aligned little-endian `UI16`.
    pub(crate) fn u16_tag(&mut self) -> Result<u16, GfxError> {
        self.u16_le()
    }

    /// An aligned little-endian `SI16`.
    pub(crate) fn s16_tag(&mut self) -> Result<i16, GfxError> {
        Ok(self.u16_tag()? as i16)
    }
}

/// Decode a glyph SHAPE record into contours.
pub fn decode_shape(data: &[u8]) -> Result<Vec<Contour>, GfxError> {
    let mut r = BitReader::new(data);
    let fill_bits = r.ub(4)?;
    let line_bits = r.ub(4)?;
    if fill_bits > 15 || line_bits > 15 {
        return Err(GfxError::BadGlyphShape);
    }

    let mut contours: Vec<Contour> = Vec::new();
    let mut current: Option<(Point, Vec<Segment>)> = None;
    let mut pos = Point { x: 0, y: 0 };
    // Style state, kept for correctness of the record grammar.

    loop {
        let type_flag = r.ub(1)?;
        if type_flag == 0 {
            // Style change or end record.
            let new_styles = r.ub(1)?;
            let line_style = r.ub(1)?;
            let fill_style1 = r.ub(1)?;
            let fill_style0 = r.ub(1)?;
            let move_to = r.ub(1)?;
            if new_styles == 0 && line_style == 0 && fill_style1 == 0 && fill_style0 == 0 && move_to == 0 {
                break;
            }
            if move_to == 1 {
                let bits = r.ub(5)?;
                let dx = r.sb(bits)?;
                let dy = r.sb(bits)?;
                // GFX shape MoveTo deltas are absolute coordinates, not
                // relative to the previous contour (measured against the
                // real Prototype fonts: relative would throw inner
                // counters outside the glyph; absolute nests them).
                pos.x = dx;
                pos.y = dy;
                if let Some((start, segs)) = current.take() {
                    if !segs.is_empty() {
                        contours.push(Contour {
                            start,
                            segments: segs,
                        });
                    }
                }
                current = Some((pos, Vec::new()));
            }
            if fill_style0 == 1 {
                let _ = r.ub(fill_bits)?;
            }
            if fill_style1 == 1 {
                let _ = r.ub(fill_bits)?;
            }
            if line_style == 1 {
                let _ = r.ub(line_bits)?;
            }
            if new_styles == 1 {
                return Err(GfxError::BadGlyphShape);
            }
        } else {
            let straight = r.ub(1)?;
            let bits = r.ub(4)? + 2;
            if straight == 1 {
                let general = r.ub(1)?;
                let (dx, dy) = if general == 1 {
                    (r.sb(bits)?, r.sb(bits)?)
                } else {
                    let vertical = r.ub(1)?;
                    if vertical == 1 {
                        (0, r.sb(bits)?)
                    } else {
                        (r.sb(bits)?, 0)
                    }
                };
                pos.x += dx;
                pos.y += dy;
                if let Some((_, segs)) = current.as_mut() {
                    segs.push(Segment::Line { to: pos });
                }
            } else {
                let cx = r.sb(bits)?;
                let cy = r.sb(bits)?;
                let ax = r.sb(bits)?;
                let ay = r.sb(bits)?;
                let control = Point {
                    x: pos.x + cx,
                    y: pos.y + cy,
                };
                let to = Point {
                    x: control.x + ax,
                    y: control.y + ay,
                };
                pos = to;
                if let Some((_, segs)) = current.as_mut() {
                    segs.push(Segment::Quad { control, to });
                }
            }
        }
    }

    if let Some((start, segs)) = current.take() {
        if !segs.is_empty() {
            contours.push(Contour { start, segments: segs });
        }
    }
    Ok(contours)
}
