//! `Movie`: the GFX timeline — dictionary and display list.
//!
//! The two shipped front-end movies are not single images: `protomainmenu.gfx`
//! holds **201 frames** of a 60 fps menu (a `mcMenu` panel, six
//! `mcBtnNew`/`mcBtnContinue`/`mcBtnOptions`/`mcBtnExtra`/`mcBtnQuit`/
//! `mcBtnDev` buttons at a 29.1 px pitch, and an overlay), and
//! `protohud.gfx` holds the single-frame HUD (30 fps, 1 frame) with 29
//! HTML text fields on a 1280×720 stage.
//!
//! This module turns the tag stream into what a renderer needs:
//!
//! * the **dictionary** — shapes, sprites, edit texts, external images,
//!   imported assets and exported names;
//! * the **display list** for every frame, as the ordered set of placed
//!   objects (depth, character, transform, colour transform, instance
//!   name) after applying `PlaceObject2`/`RemoveObject2`/`ShowFrame`;
//! * each `DefineSprite`'s own timeline, so nested buttons render.
//!
//! ## Grammar (measured)
//!
//! `PlaceObject2` flags are the SWF 8 byte
//! `[clipActions 0x80][clipDepth 0x40][name 0x20][ratio 0x10]`
//! `[cxform 0x08][matrix 0x04][character 0x02][move 0x01]`; fields follow
//! in that order. A `move` record without a character updates the depth in
//! place — the menu's button fade-ins are exactly that.
//!
//! `DefineExternalImage` (tag 1001, Scaleform) is
//! `[charId u16][reserved u16][width u16][height u16][nameLen u16][name]`;
//! the name is the on-disk image, e.g. `protohud__I1.dds`. The images are
//! **not** inside the .gfx — they are separate `textures\...dds` members
//! loaded by the engine, so [`ExternalImage`] is a reference, not pixels.
//!
//! ## Confidence
//!
//! * PROVEN: the tag layout, the frame counts, the display list of
//!   `protomainmenu.gfx` frame 0 (six named buttons at the measured
//!   transforms), the 29 HUD edit texts and their HTML, the 142 external
//!   images, and the imported asset names — all pinned by tests.
//! * UNKNOWN: `DefineSprite` frame selection at runtime (we render frame 0
//!   unless the caller asks otherwise) and ActionScript-driven text, which
//!   comes from the game's own scripts, not the movie.

use std::collections::BTreeMap;
use std::ops::Range;

use super::font::{BitReader, Font};
use super::shape::{decode_define_shape, is_shape_tag, FillKind, Matrix, Shape};
use super::{GfxError, GfxFile};

pub const TAG_SHOW_FRAME: u16 = 1;
pub const TAG_PLACE_OBJECT: u16 = 4;
pub const TAG_REMOVE_OBJECT: u16 = 5;
pub const TAG_SET_BACKGROUND_COLOR: u16 = 9;
pub const TAG_PLACE_OBJECT2: u16 = 26;
/// GFx `PlaceObject3`.  Unlike the SWF 9 tag there is no second flag
/// byte: the payload is `flags u8, depth u16, …`, exactly like
/// `PlaceObject2`.  The shipped `protolist.gfx` places its label text
/// (`TextLabelLeft`, char 7) with this tag, which is why the row buttons
/// had an empty `mcLabel` until it was decoded.
pub const TAG_PLACE_OBJECT3: u16 = 70;
pub const TAG_REMOVE_OBJECT2: u16 = 28;
pub const TAG_DEFINE_EDIT_TEXT: u16 = 37;
pub const TAG_DEFINE_SPRITE: u16 = 39;
pub const TAG_FRAME_LABEL: u16 = 43;
pub const TAG_EXPORT_ASSETS: u16 = 56;
pub const TAG_IMPORT_ASSETS2: u16 = 71;
/// Scaleform `DefineExternalImage` / `DefineExternalImage2`.
pub const TAG_DEFINE_EXTERNAL_IMAGE: u16 = 1001;

/// A colour transform: `out = in * mul / 256 + add`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorTransform {
    /// 8.8 fixed multipliers for R, G, B, A.
    pub mul: [i16; 4],
    /// 8-bit adds for R, G, B, A.
    pub add: [i16; 4],
}

impl Default for ColorTransform {
    fn default() -> Self {
        Self {
            mul: [256; 4],
            add: [0; 4],
        }
    }
}

impl ColorTransform {
    /// Apply to a non-premultiplied colour.
    pub fn apply(&self, c: [u8; 4]) -> [u8; 4] {
        let f = |i: usize| -> u8 {
            let v = (c[i] as i32 * self.mul[i] as i32) / 256 + self.add[i] as i32;
            v.clamp(0, 255) as u8
        };
        [f(0), f(1), f(2), f(3)]
    }

    /// `true` when this transform is a **flat tint**: the RGB multiplier is
    /// zero and the bias supplies the whole colour, so
    /// `texel * mul + add == add` for every texel.
    ///
    /// Flash's "Tint 100%" colour effect produces exactly this transform,
    /// and the shipped UI uses it for every red highlight band (they sit on
    /// a `4x4` black bitmap and only the bias makes them red).  A renderer
    /// that can only modulate a texture must draw such a fill as a solid
    /// quad in `add`, not as `texel * add` (which is black).
    ///
    /// [EVIDENCE: `protolist.gfx` `protoslider` frame 1, object depth 1 on
    /// `protolist__I11.dds` → `storage__I6.dds` (4x4 black) with
    /// `mul=[0,0,0] add=[200,0,0]`]
    pub fn is_flat_tint(&self) -> bool {
        self.mul[0] == 0 && self.mul[1] == 0 && self.mul[2] == 0
            && (self.add[0] != 0 || self.add[1] != 0 || self.add[2] != 0)
    }

    /// Compose this placement's transform with the one its ancestors carry.
    ///
    /// Flash applies a child's `CXFORM` first, then the parent's:
    /// `((c * m_child + a_child) * m_parent + a_parent)`, so the resulting
    /// multiplier is `m_child * m_parent` and the add is
    /// `a_child * m_parent + a_parent`.  The shipped HUD relies on this:
    /// the ability wheel's `powerring` placement is alpha 0 and must hide
    /// every `Node*`/`selectWedge*` child underneath it, and
    /// `mcLargeBracket`'s two bracket sprites are alpha 0 as well.
    pub fn compose(&self, parent: &Self) -> Self {
        let m = |i: usize| -> i16 {
            ((self.mul[i] as i32 * parent.mul[i] as i32) / 256).clamp(-32768, 32767) as i16
        };
        let a = |i: usize| -> i16 {
            ((self.add[i] as i32 * parent.mul[i] as i32) / 256 + parent.add[i] as i32)
                .clamp(-32768, 32767) as i16
        };
        Self {
            mul: [m(0), m(1), m(2), m(3)],
            add: [a(0), a(1), a(2), a(3)],
        }
    }
}

/// One object on a display list.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedObject {
    pub depth: u16,
    pub character: u16,
    pub matrix: Matrix,
    pub color: ColorTransform,
    /// 0..=65535 timeline position within a sprite instance.
    pub ratio: u16,
    pub name: Option<String>,
    pub clip_depth: Option<u16>,
    /// `PlaceObject2` flag byte (`0` for the older `PlaceObject`).
    ///
    /// Move records (character 0) only carry the fields their flags
    /// name; a matrix-only move must keep the previous colour transform
    /// or the menu's fade-in would snap to opaque on its first move.
    pub flags: u8,
}

/// A bitmap the movie expects to load from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalImage {
    pub id: u16,
    pub width: u16,
    pub height: u16,
    /// Archive member name, e.g. `protohud__I1.dds`.
    pub file: String,
}

/// A `DefineEditText`: the HTML text fields the HUD uses.
#[derive(Debug, Clone, PartialEq)]
pub struct EditText {
    pub id: u16,
    /// Field box in twips, `(xmin, xmax, ymin, ymax)`.
    pub bounds: (i32, i32, i32, i32),
    pub flags: u16,
    pub font_id: Option<u16>,
    pub font_height: u16,
    pub text_color: [u8; 4],
    pub max_length: Option<u16>,
    /// ActionScript variable path, e.g. `_level0...txtLabel.text`.
    pub variable: String,
    /// The default HTML body shipped in the tag.
    pub html: String,
    pub align: u8,
    pub left_margin: i32,
    pub right_margin: i32,
    pub indent: i32,
    pub leading: i32,
}

impl EditText {
    pub fn has_text(&self) -> bool {
        self.flags & 0x0080 != 0
    }
    pub fn word_wrap(&self) -> bool {
        self.flags & 0x0040 != 0
    }
    pub fn multiline(&self) -> bool {
        self.flags & 0x0020 != 0
    }
    pub fn password(&self) -> bool {
        self.flags & 0x0010 != 0
    }
    pub fn read_only(&self) -> bool {
        self.flags & 0x0008 != 0
    }
    pub fn has_layout(&self) -> bool {
        self.flags & 0x2000 != 0
    }
    pub fn html_mode(&self) -> bool {
        self.flags & 0x0200 != 0
    }
}

/// HTML face name -> shipped font family (DLL table at file offset `0xE18BD8`).
pub const FONT_ALIASES: [(&str, &str); 4] = [
    ("TitleFont", "PrototypeTitlePC"),
    ("BodyFont", "PrototypeBodyPC"),
    ("DigitalFont", "PrototypeDigital"),
    ("SubtitleFont", "PrototypeSubtitle"),
];

/// First character id handed out when merging a global font library.
pub const LIBRARY_BASE: u16 = 0x9000;

/// A decoded font plus the tag payload its glyph outlines are cut from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub font: Font,
    pub payload: Vec<u8>,
}

/// A shape tag the decoder could not read (see [`Movie::skipped_shapes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedShape {
    pub tag_code: u16,
    /// The character id stored in the tag's first two bytes.
    pub id: u16,
    pub len: usize,
}

/// A `DefineSprite` and its own timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Sprite {
    pub id: u16,
    /// Declared frame count; must equal `frames.len()`.
    pub frame_count: u16,
    pub frames: Vec<Vec<PlacedObject>>,
    /// First frame whose `DoAction` runs a top-level `stop()`.  Measured in
    /// the retail UI movies: `protoButton` (protocontrols sprite 19) stops
    /// on frame 0, which is why the shipped buttons do not blink even
    /// though their sprite has three state frames.
    pub stop: Option<usize>,
}

/// The movie: dictionary plus timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Movie {
    pub stage: (f32, f32),
    pub frame_rate: f32,
    /// The header's frame count (must match `frames.len()`).
    pub frame_count: u16,
    pub background: Option<[u8; 3]>,
    pub shapes: BTreeMap<u16, Shape>,
    pub sprites: BTreeMap<u16, Sprite>,
    pub texts: BTreeMap<u16, EditText>,
    pub images: BTreeMap<u16, ExternalImage>,
    /// Fonts defined in this movie (`DefineFont2`/`DefineFont3`).
    pub fonts: BTreeMap<u16, FontFace>,
    /// Font family names (`PrototypeBodyPC`) -> character id.
    pub fonts_by_name: BTreeMap<String, u16>,
    /// Localised strings keyed `$NAME` (from the game's text bible, when
    /// available).  Text fields are laid out with these substituted.
    pub strings: BTreeMap<String, String>,
    /// `ExportAssets`: (name, character id).
    pub exports: Vec<(String, u16)>,
    /// `ImportAssets2`: (url, character id, name).
    pub imports: Vec<(String, u16, String)>,
    /// `FrameLabel`: frame index -> label.
    pub labels: BTreeMap<usize, String>,
    /// The display list after each `ShowFrame`.
    pub frames: Vec<Vec<PlacedObject>>,
    /// First main-timeline frame whose `DoAction` runs a top-level `stop()`.
    /// The shipped main menu stops at frame 41 (`MAIN_INTRO`); frames 42+
    /// are the transition overlay and are never shown.  Measured from the
    /// movie's own `DoAction` tag, not guessed.
    pub stop_frame: Option<usize>,
    /// Shape tags that failed to decode.  Empty on the shipped corpus since
    /// P1-21 (`DefineShape4`'s `LINESTYLE2` flag word is understood), but the
    /// mechanism stays: a shape tag from a newer format must drop its
    /// placements instead of corrupting the display list.
    pub skipped_shapes: Vec<SkippedShape>,
}

// ---------------------------------------------------------------------------
// Byte helpers
// ---------------------------------------------------------------------------

fn u16_at(p: &[u8], i: &mut usize) -> Result<u16, GfxError> {
    if *i + 2 > p.len() {
        return Err(GfxError::BadShape);
    }
    let v = u16::from_le_bytes([p[*i], p[*i + 1]]);
    *i += 2;
    Ok(v)
}

fn cstr_at(p: &[u8], i: &mut usize) -> Result<String, GfxError> {
    let start = *i;
    let end = p[start..]
        .iter()
        .position(|&b| b == 0)
        .map(|n| start + n)
        .ok_or(GfxError::BadShape)?;
    let s = String::from_utf8_lossy(&p[start..end]).into_owned();
    *i = end + 1;
    Ok(s)
}

/// Read a `MATRIX` starting at `*i`; the cursor advances by whole bytes.
fn matrix_at(p: &[u8], i: &mut usize) -> Result<Matrix, GfxError> {
    let mut r = BitReader::new(&p[*i..]);
    let mut m = Matrix::IDENTITY;
    if r.ub(1)? == 1 {
        let n = r.ub(5)?;
        m.a = r.sb(n)?;
        m.d = r.sb(n)?;
    }
    if r.ub(1)? == 1 {
        let n = r.ub(5)?;
        m.b = r.sb(n)?;
        m.c = r.sb(n)?;
    }
    let n = r.ub(5)?;
    m.tx = r.sb(n)?;
    m.ty = r.sb(n)?;
    *i += r.bit_pos().div_ceil(8);
    Ok(m)
}

fn cxform_at(p: &[u8], i: &mut usize) -> Result<ColorTransform, GfxError> {
    let mut r = BitReader::new(&p[*i..]);
    let mut c = ColorTransform::default();
    let has_add = r.ub(1)? == 1;
    let has_mul = r.ub(1)? == 1;
    let n = r.ub(4)?;
    if has_mul {
        for k in 0..4 {
            c.mul[k] = r.sb(n)? as i16;
        }
    }
    if has_add {
        for k in 0..4 {
            c.add[k] = r.sb(n)? as i16;
        }
    }
    *i += r.bit_pos().div_ceil(8);
    Ok(c)
}

/// Walk a tag list (the whole file or one `DefineSprite` body).
fn walk_tags(p: &[u8]) -> Result<Vec<(u16, Range<usize>)>, GfxError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 2 <= p.len() {
        let word = u16::from_le_bytes([p[i], p[i + 1]]);
        let code = word >> 6;
        let mut len = (word & 0x3f) as usize;
        i += 2;
        if len == 0x3f {
            if i + 4 > p.len() {
                return Err(GfxError::BadShape);
            }
            len = u32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]) as usize;
            i += 4;
        }
        if i + len > p.len() {
            return Err(GfxError::BadShape);
        }
        out.push((code, i..i + len));
        i += len;
        if code == 0 {
            break;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// `true` when an AVM1 action stream contains a top-level `ActionStop`
/// (opcode 7).  Records with the high bit set carry a u16 length; the rest
/// are single-byte actions.  Nested blocks (`ActionIf`, …) are opaque here,
/// which is enough for the shipped movies: the main menu's stop is a bare
/// `stop()` at frame 41 and `protoButton` stops on every state frame.
fn action_has_stop(payload: &[u8]) -> bool {
    let mut i = 0usize;
    while i < payload.len() {
        let code = payload[i];
        i += 1;
        if code == 0 {
            break;
        }
        if code >= 0x80 {
            if i + 2 > payload.len() {
                break;
            }
            let len = u16::from_le_bytes([payload[i], payload[i + 1]]) as usize;
            i += 2 + len;
        } else if code == 0x07 {
            return true;
        }
    }
    false
}

/// The first timeline frame that executes a top-level `stop()`.
fn timeline_stop(data: &[u8], tags: &[(u16, Range<usize>)]) -> Option<usize> {
    let mut frame = 0usize;
    for (code, range) in tags {
        match *code {
            // `ShowFrame` closes the frame whose content tags preceded it;
            // a `DoAction` placed after it belongs to the next frame.
            1 => frame += 1,
            12 if action_has_stop(&data[range.clone()]) => return Some(frame),
            _ => {}
        }
    }
    None
}

impl Movie {
    /// Parse a complete movie member.
    pub fn parse(data: &[u8]) -> Result<Self, GfxError> {
        let gfx = GfxFile::parse(data)?;
        let mut movie = Movie {
            stage: gfx.stage_px(),
            frame_rate: gfx.frame_rate_fps() as f32,
            frame_count: gfx.frame_count,
            background: None,
            shapes: BTreeMap::new(),
            sprites: BTreeMap::new(),
            texts: BTreeMap::new(),
            images: BTreeMap::new(),
            fonts: BTreeMap::new(),
            fonts_by_name: BTreeMap::new(),
            strings: BTreeMap::new(),
            exports: Vec::new(),
            imports: Vec::new(),
            labels: BTreeMap::new(),
            frames: Vec::new(),
            stop_frame: None,
            skipped_shapes: Vec::new(),
        };
        let top: Vec<(u16, Range<usize>)> = gfx
            .tags
            .iter()
            .map(|t| (t.code, t.payload.clone()))
            .collect();
        movie.collect_definitions(data, &top)?;
        for (font, payload) in gfx.font_objects()? {
            if !font.name.is_empty() {
                movie
                    .fonts_by_name
                    .insert(font.name.clone(), font.font_id);
            }
            movie.fonts.insert(
                font.font_id,
                FontFace {
                    font,
                    payload: payload.to_vec(),
                },
            );
        }
        movie.frames = build_timeline(data, &top);
        movie.stop_frame = timeline_stop(data, &top);
        for (id, count, payload) in sprite_bodies(data, &top) {
            let inner = walk_tags(&payload)?;
            let frames = build_timeline(&payload, &inner);
            let stop = timeline_stop(&payload, &inner);
            movie.sprites.insert(
                id,
                Sprite {
                    id,
                    frame_count: count,
                    frames,
                    stop,
                },
            );
        }
        movie.collect_top_level(data, &top);
        Ok(movie)
    }

    fn collect_definitions(
        &mut self,
        data: &[u8],
        tags: &[(u16, Range<usize>)],
    ) -> Result<(), GfxError> {
        for (code, range) in tags {
            let p = &data[range.clone()];
            if is_shape_tag(*code) {
                match decode_define_shape(*code, p) {
                    Ok(s) => {
                        self.shapes.insert(s.shape_id, s);
                    }
                    Err(_) => {
                        let id = if p.len() >= 2 {
                            u16::from_le_bytes([p[0], p[1]])
                        } else {
                            0
                        };
                        self.skipped_shapes.push(SkippedShape {
                            tag_code: *code,
                            id,
                            len: p.len(),
                        });
                    }
                }
            } else if *code == TAG_DEFINE_SPRITE {
                if p.len() < 2 {
                    return Err(GfxError::BadShape);
                }
                // SWF `DefineSprite`: id u16, frameCount u16, then tags.
                if p.len() < 4 {
                    return Err(GfxError::BadShape);
                }
                let body = &p[4..];
                let inner = walk_tags(body)?;
                self.collect_definitions(body, &inner)?;
            } else if *code == TAG_DEFINE_EDIT_TEXT {
                let t = parse_edit_text(p)?;
                self.texts.insert(t.id, t);
            } else if *code == TAG_DEFINE_EXTERNAL_IMAGE {
                let img = parse_external_image(p)?;
                self.images.insert(img.id, img);
            }
        }
        Ok(())
    }

    fn collect_top_level(&mut self, data: &[u8], tags: &[(u16, Range<usize>)]) {
        let mut frame = 0usize;
        for (code, range) in tags {
            match *code {
                TAG_SHOW_FRAME => frame += 1,
                TAG_SET_BACKGROUND_COLOR => {
                    let p = &data[range.clone()];
                    if p.len() >= 3 {
                        self.background = Some([p[0], p[1], p[2]]);
                    }
                }
                TAG_EXPORT_ASSETS => {
                    let p = &data[range.clone()];
                    let mut i = 0usize;
                    let n = u16_at(p, &mut i).unwrap_or(0);
                    for _ in 0..n {
                        let id = match u16_at(p, &mut i) {
                            Ok(v) => v,
                            Err(_) => break,
                        };
                        match cstr_at(p, &mut i) {
                            Ok(name) => self.exports.push((name, id)),
                            Err(_) => break,
                        }
                    }
                }
                TAG_IMPORT_ASSETS2 => {
                    let p = &data[range.clone()];
                    let mut i = 0usize;
                    let url = match cstr_at(p, &mut i) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    // Measured: two reserved bytes (`01 00`), then the count.
                    // (SWF's ImportAssets2 has URL, reserved u8, reserved
                    // u16; Scaleform writes `01 00` here.)
                    if i + 2 > p.len() {
                        continue;
                    }
                    i += 2;
                    let n = u16_at(p, &mut i).unwrap_or(0);
                    for _ in 0..n {
                        let id = match u16_at(p, &mut i) {
                            Ok(v) => v,
                            Err(_) => break,
                        };
                        match cstr_at(p, &mut i) {
                            Ok(name) => self.imports.push((url.clone(), id, name)),
                            Err(_) => break,
                        }
                    }
                }
                TAG_FRAME_LABEL => {
                    let p = &data[range.clone()];
                    let mut i = 0usize;
                    if let Ok(name) = cstr_at(p, &mut i) {
                        self.labels.insert(frame, name);
                    }
                }
                _ => {}
            }
        }
    }

    /// A named export, e.g. `protomainmenu` -> its character id.
    pub fn exported(&self, name: &str) -> Option<u16> {
        self.exports
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, id)| *id)
    }
}

/// Collect `(sprite id, body bytes)` for every `DefineSprite`, including
/// nested ones.
fn sprite_bodies(data: &[u8], tags: &[(u16, Range<usize>)]) -> Vec<(u16, u16, Vec<u8>)> {
    let mut out = Vec::new();
    for (code, range) in tags {
        if *code == TAG_DEFINE_SPRITE {
            let p = &data[range.clone()];
            if p.len() >= 4 {
                let id = u16::from_le_bytes([p[0], p[1]]);
                let count = u16::from_le_bytes([p[2], p[3]]);
                let body = p[4..].to_vec();
                if let Ok(inner) = walk_tags(&body) {
                    out.extend(sprite_bodies(&body, &inner));
                }
                out.push((id, count, body));
            }
        }
    }
    out
}

/// Build a timeline by replaying the display-list tags.
fn build_timeline(data: &[u8], tags: &[(u16, Range<usize>)]) -> Vec<Vec<PlacedObject>> {
    let mut current: BTreeMap<u16, PlacedObject> = BTreeMap::new();
    let mut frames = Vec::new();
    for (code, range) in tags {
        let p = &data[range.clone()];
        match *code {
            TAG_PLACE_OBJECT2 | TAG_PLACE_OBJECT3 => {
                if let Ok(obj) = if *code == TAG_PLACE_OBJECT2 {
                    parse_place_object2(p)
                } else {
                    parse_place_object3(p)
                } {
                    let depth = obj.depth;
                    if obj.character == 0 {
                        if let Some(slot) = current.get_mut(&depth) {
                            if obj.flags & 0x04 != 0 {
                                slot.matrix = obj.matrix;
                            }
                            if obj.flags & 0x08 != 0 {
                                slot.color = obj.color;
                            }
                            if obj.name.is_some() {
                                slot.name = obj.name;
                            }
                            if obj.flags & 0x10 != 0 {
                                slot.ratio = obj.ratio;
                            }
                            if obj.clip_depth.is_some() {
                                slot.clip_depth = obj.clip_depth;
                            }
                        }
                    } else {
                        current.insert(depth, obj);
                    }
                }
            }
            TAG_PLACE_OBJECT => {
                if let Ok(obj) = parse_place_object(p) {
                    current.insert(obj.depth, obj);
                }
            }
            TAG_REMOVE_OBJECT2 => {
                if p.len() >= 2 {
                    let depth = u16::from_le_bytes([p[0], p[1]]);
                    current.remove(&depth);
                }
            }
            TAG_REMOVE_OBJECT => {
                if p.len() >= 2 {
                    let len = u16::from_le_bytes([p[0], p[1]]) as usize;
                    let mut i = 2;
                    for _ in 0..len {
                        let id = match u16_at(p, &mut i) {
                            Ok(v) => v,
                            Err(_) => break,
                        };
                        current.remove(&id);
                    }
                }
            }
            TAG_SHOW_FRAME => {
                frames.push(current.values().cloned().collect());
            }
            _ => {}
        }
    }
    frames
}

fn parse_place_object2(p: &[u8]) -> Result<PlacedObject, GfxError> {
    parse_place_object_flags(p, 0, false)
}

/// GFx `PlaceObject3` (tag 70): `flags1 u8, flags2 u8, depth u16`, then the
/// same optional fields as `PlaceObject2` in flags1 order.  The SWF 9
/// filter/blend/clip-action block after the name is skipped — none of the
/// shipped UI movies use it for anything a frame needs.
fn parse_place_object3(p: &[u8]) -> Result<PlacedObject, GfxError> {
    parse_place_object_flags(p, 0, true)
}

fn parse_place_object_flags(
    p: &[u8],
    mut i: usize,
    skip_flags2: bool,
) -> Result<PlacedObject, GfxError> {
    if p.len() <= i {
        return Err(GfxError::BadShape);
    }
    let flags = p[i];
    i += 1;
    if skip_flags2 {
        // `PlaceObject3` carries a second flag byte (blend/filter list);
        // every shipped front-end placement has it zero, so it is skipped.
        i += 1;
    }
    let depth = u16_at(p, &mut i)?;
    let mut obj = PlacedObject {
        depth,
        character: 0,
        matrix: Matrix::IDENTITY,
        color: ColorTransform::default(),
        ratio: 0,
        name: None,
        clip_depth: None,
        flags,
    };
    let has_character = flags & 0x02 != 0;
    if has_character {
        obj.character = u16_at(p, &mut i)?;
    }
    if flags & 0x04 != 0 {
        obj.matrix = matrix_at(p, &mut i)?;
    }
    if flags & 0x08 != 0 {
        obj.color = cxform_at(p, &mut i)?;
    }
    if flags & 0x10 != 0 {
        obj.ratio = u16_at(p, &mut i)?;
    }
    if flags & 0x20 != 0 {
        obj.name = Some(cstr_at(p, &mut i)?);
    }
    if flags & 0x40 != 0 {
        obj.clip_depth = Some(u16_at(p, &mut i)?);
    }
    // clip actions (0x80) follow; not needed to draw.
    Ok(obj)
}

fn parse_place_object(p: &[u8]) -> Result<PlacedObject, GfxError> {
    let mut i = 0usize;
    let character = u16_at(p, &mut i)?;
    let depth = u16_at(p, &mut i)?;
    let matrix = matrix_at(p, &mut i)?;
    // A colour transform may follow; the shipped UI does not use tag 4.
    Ok(PlacedObject {
        depth,
        character,
        matrix,
        color: ColorTransform::default(),
        ratio: 0,
        name: None,
        clip_depth: None,
        flags: 0,
    })
}

fn parse_external_image(p: &[u8]) -> Result<ExternalImage, GfxError> {
    // Measured over all 155 shipped image tags: the body is
    //   charId u16 | version u16 (=14) | width u16 | height u16
    //   | pad u8 (=0) | nameLen u8 | name[nameLen]
    // `nameLen` is the byte at offset 9, not a u16.  Checked exactly:
    // 142/142 HUD and 13/13 menu names have length == p[9].
    let mut i = 0usize;
    let id = u16_at(p, &mut i)?;
    let _version = u16_at(p, &mut i)?;
    let width = u16_at(p, &mut i)?;
    let height = u16_at(p, &mut i)?;
    if i + 2 > p.len() {
        return Err(GfxError::BadShape);
    }
    let _pad = p[i];
    let name_len = p[i + 1] as usize;
    i += 2;
    if i + name_len > p.len() {
        return Err(GfxError::BadShape);
    }
    let file = String::from_utf8_lossy(&p[i..i + name_len]).into_owned();
    Ok(ExternalImage {
        id,
        width,
        height,
        file,
    })
}

fn parse_edit_text(p: &[u8]) -> Result<EditText, GfxError> {
    let mut i = 0usize;
    let id = u16_at(p, &mut i)?;
    let bounds = {
        let mut r = BitReader::new(&p[i..]);
        r.align();
        let n = r.ub(5)?;
        let b = (r.sb(n)?, r.sb(n)?, r.sb(n)?, r.sb(n)?);
        i += r.bit_pos().div_ceil(8);
        b
    };
    let flags = u16_at(p, &mut i)?;
    let font_id = if flags & 0x0001 != 0 {
        Some(u16_at(p, &mut i)?)
    } else {
        None
    };
    if flags & 0x8000 != 0 {
        let _font_class = cstr_at(p, &mut i)?;
    }
    let font_height = u16_at(p, &mut i)?;
    let text_color = if flags & 0x0004 != 0 {
        let mut c = [255u8; 4];
        for v in c.iter_mut() {
            if i >= p.len() {
                return Err(GfxError::BadShape);
            }
            *v = p[i];
            i += 1;
        }
        c
    } else {
        [0, 0, 0, 255]
    };
    let max_length = if flags & 0x0002 != 0 {
        Some(u16_at(p, &mut i)?)
    } else {
        None
    };
    let (mut align, mut left, mut right, mut indent, mut leading) = (0u8, 0, 0, 0, 0);
    if flags & 0x2000 != 0 {
        if i + 1 > p.len() {
            return Err(GfxError::BadShape);
        }
        align = p[i];
        i += 1;
        left = u16_at(p, &mut i)? as i16 as i32;
        right = u16_at(p, &mut i)? as i16 as i32;
        indent = u16_at(p, &mut i)? as i16 as i32;
        leading = u16_at(p, &mut i)? as i16 as i32;
    }
    let variable = cstr_at(p, &mut i)?;
    let html = if flags & 0x0080 != 0 {
        cstr_at(p, &mut i)?
    } else {
        String::new()
    };
    Ok(EditText {
        id,
        bounds,
        flags,
        font_id,
        font_height,
        text_color,
        max_length,
        variable,
        html,
        align,
        left_margin: left,
        right_margin: right,
        indent,
        leading,
    })
}

impl Movie {
    /// Look a font up by HTML face name, following the engine's aliases
    /// (`TitleFont` -> `PrototypeTitlePC`, `BodyFont` -> `PrototypeBodyPC`,
    /// `DigitalFont` -> `PrototypeDigital`, `SubtitleFont` ->
    /// `PrototypeSubtitle`; the table is at DLL file offset `0xE18BD8`).
    pub fn font(&self, face: &str) -> Option<&FontFace> {
        // A face resolves through the engine alias table when the alias is
        // registered (`BodyFont` -> `PrototypeBodyPC`), then its literal
        // family name.  The shipped data uses both spellings: the main menu
        // library registers the aliases, while `fonts_latin.gfx` (merged for
        // the option pages) publishes literal `BodyFont`/`TitleFont`/
        // `SubtitleFont`, and the option components ask for `BodyFont`.
        let aliased = FONT_ALIASES
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(face))
            .map(|(_, real)| *real);
        let id = aliased
            .and_then(|real| self.fonts_by_name.get(real))
            .or_else(|| self.fonts_by_name.get(face))?;
        self.fonts.get(id)
    }

    /// Merge a global font library (`art/hud/fonts_latin.gfx`).
    ///
    /// The engine loads that movie once, outside any front-end movie, and
    /// resolves HTML faces by family name; it is not imported with
    /// `ImportAssets2`.  Copying its four faces here lets a HUD draw its
    /// clock (`PrototypeDigital`) even though `protohud.gfx` only imports
    /// `TitleFont` and `BodyFont`.
    ///
    /// Existing characters are never overwritten: the library's fonts get
    /// fresh ids above `LIBRARY_BASE`.
    pub fn merge_font_library(&mut self, lib: &Movie) -> usize {
        let mut n = 0usize;
        let mut next = LIBRARY_BASE;
        for face in lib.fonts.values() {
            while self.fonts.contains_key(&next) {
                next = next.wrapping_add(1);
            }
            let mut f = face.clone();
            f.font.font_id = next;
            f.font.header_offset = 0;
            self.fonts_by_name
                .insert(f.font.name.clone(), next);
            self.fonts.insert(next, f);
            n += 1;
        }
        n
    }

    /// Remove every placement with `name` from the root timeline and from
    /// every sprite timeline.  Returns how many were removed.
    ///
    /// Used for HUD elements whose retail transform/mask is set by
    /// ActionScript that this build does not run yet: drawing them in their
    /// design-time transform is worse than not drawing them.  The removal is
    /// logged with the count, so a hidden element is never silent.
    pub fn remove_placement(&mut self, name: &str) -> usize {
        let mut n = 0usize;
        let mut strip = |list: &mut Vec<PlacedObject>| {
            let before = list.len();
            list.retain(|o| o.name.as_deref() != Some(name));
            n += before - list.len();
        };
        for frame in &mut self.frames {
            strip(frame);
        }
        for sprite in self.sprites.values_mut() {
            for frame in &mut sprite.frames {
                strip(frame);
            }
        }
        n
    }

    /// Total glyph count across every font in the movie.
    pub fn glyph_count(&self) -> usize {
        self.fonts.values().map(|f| f.font.glyphs.len()).sum()
    }

    /// A sprite instance's frame at `time`, looping like Flash does.
    ///
    /// Flash starts an instance at its own frame 0 when placed and advances
    /// it one frame per parent `ShowFrame`; using the parent timeline index
    /// modulo the sprite length reproduces a looping movie clip.
    pub fn sprite_frame_at(&self, id: u16, time: usize) -> Option<&Vec<PlacedObject>> {
        let s = self.sprites.get(&id)?;
        if s.frames.is_empty() {
            return None;
        }
        // A sprite that stops on its first frame is a UI state machine
        // (the shipped `protoButton` stops on UnHighlight/Highlight/
        // Disabled); the retail build changes it from ActionScript, which
        // this decoder does not run, so it holds its first frame.  A
        // sprite without a stop loops with the parent timeline.
        let idx = match s.stop {
            Some(stop) => time.min(stop).min(s.frames.len() - 1),
            None => time % s.frames.len(),
        };
        Some(&s.frames[idx])
    }

    /// Frame `index` of a sprite, ignoring its `stop()` tags.
    ///
    /// A stopped sprite is a UI state machine; the caller that knows the
    /// state it wants (the front-end page reveal) uses this instead of the
    /// parent-clock rule in [`sprite_frame_at`](Self::sprite_frame_at).
    pub fn sprite_frame_raw(&self, id: u16, index: usize) -> Option<&Vec<PlacedObject>> {
        let s = self.sprites.get(&id)?;
        if s.frames.is_empty() {
            return None;
        }
        Some(&s.frames[index.min(s.frames.len() - 1)])
    }

    /// The frame the main timeline shows after `seconds`, honouring a
    /// `stop()` the movie's own `DoAction` runs.  Movies without a stop
    /// loop, as Flash does.
    pub fn playhead(&self, seconds: f32) -> usize {
        let n = self.frames.len().max(1);
        let raw = (seconds.max(0.0) * self.frame_rate.max(1.0)) as usize;
        match self.stop_frame {
            Some(stop) => raw.min(stop).min(n - 1),
            None => raw % n,
        }
    }

    /// Merge the characters this movie imports with `ImportAssets2`.
    ///
    /// `resolve` maps the import URL (`protocontrols.swf`) to the sibling
    /// movie; the caller reads it from the same archive.  Each imported
    /// name is looked up in the other movie's `ExportAssets` table and the
    /// character graph (sprite -> shape/text/image) is deep-copied into
    /// this dictionary under the **local** character id the placement
    /// records already use.
    ///
    /// Returns how many imports were resolved; unresolved names are left
    /// alone (their placed objects simply have no definition, as before).
    pub fn link_imports<F>(&mut self, mut resolve: F) -> usize
    where
        F: FnMut(&str) -> Option<Movie>,
    {
        self.link_with(&mut resolve)
    }

    /// Non-generic body so nested imports do not recurse in the type system.
    fn link_with(&mut self, resolve: &mut dyn FnMut(&str) -> Option<Movie>) -> usize {
        let mut cache: BTreeMap<String, Movie> = BTreeMap::new();
        let mut linked = 0usize;
        let imports = self.imports.clone();
        for (url, local_id, name) in imports {
            let other = match cache.get(&url) {
                Some(m) => m,
                None => {
                    let Some(mut m) = resolve(&url) else {
                        continue;
                    };
                    // A movie can import from a movie that imports another.
                    let nested = m.imports.clone();
                    if !nested.is_empty() {
                        m.link_with(&mut *resolve);
                    }
                    cache.insert(url.clone(), m);
                    cache.get(&url).unwrap()
                }
            };
            let Some(&src_id) = other
                .exports
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, id)| id)
            else {
                continue;
            };
            // Font imports: `ExportAssets` in `gfxfontlib.gfx` maps the
            // HTML face name (`BodyFont`) straight to a `DefineFont` id.
            if let Some(face) = other.exports.iter().find(|(n, _)| *n == name).and_then(|(_, id)| other.fonts.get(id)) {
                let mut f = face.clone();
                f.font.font_id = local_id;
                f.font.header_offset = 0;
                self.fonts_by_name
                    .insert(f.font.name.clone(), local_id);
                self.fonts.insert(local_id, f);
                // HTML already uses the family name; also register the
                // export alias so both spellings resolve.
                self.fonts_by_name.insert(name.clone(), local_id);
                linked += 1;
                continue;
            }
            if std::env::var_os("GFX_IMPORTS").is_some() {
                eprintln!(
                    "import {url}: local {local_id} <- {name} (src {src_id}), own sh/sp/tx/im {}/{}/{}/{}",
                    self.shapes.contains_key(&local_id),
                    self.sprites.contains_key(&local_id),
                    self.texts.contains_key(&local_id),
                    self.images.contains_key(&local_id)
                );
            }
            // Guard against clobbering a character the importer already owns.
            if self.shapes.contains_key(&local_id)
                || self.sprites.contains_key(&local_id)
                || self.texts.contains_key(&local_id)
                || self.images.contains_key(&local_id)
            {
                continue;
            }
            let mut map = BTreeMap::new();
            let mut next = 0x8000u16;
            map.insert(src_id, local_id);
            if clone_character(other, self, src_id, local_id, &mut map, &mut next) {
                linked += 1;
            }
        }
        linked
    }
}

impl Movie {
    /// Emulate a movie clip's runtime `Load`: put the ROOT display list of
    /// `loaded` inside the clip the root timeline places under `name`.
    ///
    /// `protovideooption.gfx`'s `CustomInitialize02` calls
    /// `mcGammaImageAnchor.Load("protogammaimage.gfx")`; the anchor is
    /// placed (root depth 29) but its character is never defined, because
    /// the definition only exists once the ActionScript runs.  The loader
    /// replaces the clip's content with the loaded movie's root timeline, so
    /// this builds a sprite under the anchor's own character id whose frames
    /// are the loaded movie's root frames, cloning every referenced
    /// character (and its bitmap fills) into this movie.
    ///
    /// Returns how many anchor clips were filled; `0` when no placement has
    /// that name, which the caller logs (the page then keeps its empty
    /// anchor rather than inventing art).
    ///
    /// [EVIDENCE: `protovideooption.gfx` root frame 0 `d29
    /// mcGammaImageAnchor char#25` with no `char#25` definition;
    /// `protogammaimage.gfx` is 214 B: root `d1 - char#3` sprite -> `d1 -
    /// char#2` shape (bitmap fill `protogammaimage__I1.dds`)]
    pub fn load_into_placement(&mut self, name: &str, loaded: &Movie) -> usize {
        let mut ids: Vec<u16> = Vec::new();
        for frame in &self.frames {
            for obj in frame {
                if obj.name.as_deref() == Some(name) && obj.character != 0 {
                    ids.push(obj.character);
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        let mut filled = 0;
        for id in ids {
            let mut map = BTreeMap::new();
            let mut next = 0x8000u16;
            let mut frames = Vec::with_capacity(loaded.frames.len());
            for frame in &loaded.frames {
                let mut out = Vec::with_capacity(frame.len());
                for obj in frame {
                    let mut o = obj.clone();
                    if o.character != 0 {
                        let child = match map.get(&o.character) {
                            Some(id) => Some(*id),
                            None => {
                                while self.shapes.contains_key(&next)
                                    || self.sprites.contains_key(&next)
                                    || self.texts.contains_key(&next)
                                    || self.images.contains_key(&next)
                                {
                                    next = next.wrapping_add(1);
                                }
                                let fresh = next;
                                next = next.wrapping_add(1);
                                map.insert(o.character, fresh);
                                if clone_character(loaded, self, o.character, fresh, &mut map, &mut next) {
                                    Some(fresh)
                                } else {
                                    map.remove(&o.character);
                                    next = fresh;
                                    None
                                }
                            }
                        };
                        o.character = child.unwrap_or(0);
                    }
                    out.push(o);
                }
                frames.push(out);
            }
            if frames.is_empty() {
                continue;
            }
            self.sprites.insert(
                id,
                Sprite {
                    id,
                    frame_count: frames.len() as u16,
                    frames,
                    stop: None,
                },
            );
            filled += 1;
        }
        filled
    }
}

/// Deep-copy one character from `src` into `dst` under `dst_id`.
///
/// Returns false when the source character is not in `src`'s dictionaries at
/// all — the parser skips shapes it cannot decode (`protolist.gfx` ships one,
/// the `protoslider` fill art), and a *dangling* child id is far worse than a
/// missing one: the caller would hand out an id that a later import can then
/// define as a completely different character, so e.g. the audio page's
/// slider drew another component's 954 px black bar over its own label.
/// Callers drop the placement instead.
fn clone_character(
    src: &Movie,
    dst: &mut Movie,
    src_id: u16,
    dst_id: u16,
    map: &mut BTreeMap<u16, u16>,
    next: &mut u16,
) -> bool {
    if let Some(shape) = src.shapes.get(&src_id) {
        let mut s = shape.clone();
        s.shape_id = dst_id;
        // Bitmap fills name an image character by id.  Those images are
        // not listed in `ImportAssets2` (only the exported symbols are),
        // so a cloned shape would keep pointing at the *source* movie's
        // image ids — which the destination may not own, or may own as a
        // different picture.  Clone and remap every referenced bitmap.
        for fill in &mut s.fills {
            if let FillKind::Bitmap { bitmap_id, .. } = &mut fill.style {
                *bitmap_id = clone_image_id(src, dst, *bitmap_id, map, next);
            }
        }
        dst.shapes.insert(dst_id, s);
        return true;
    }
    if let Some(text) = src.texts.get(&src_id) {
        let mut t = text.clone();
        t.id = dst_id;
        dst.texts.insert(dst_id, t);
        return true;
    }
    if let Some(img) = src.images.get(&src_id) {
        let mut i = img.clone();
        i.id = dst_id;
        dst.images.insert(dst_id, i);
        return true;
    }
    let Some(sprite) = src.sprites.get(&src_id) else {
        return false;
    };
    let mut frames = Vec::with_capacity(sprite.frames.len());
    for frame in &sprite.frames {
        let mut out = Vec::with_capacity(frame.len());
        for obj in frame {
            let mut o = obj.clone();
            if o.character != 0 {
                // A character the parser could not decode must not get a
                // reserved id: nothing is defined there, and the next import
                // starts its own id allocation at `0x8000`, so the placement
                // would silently resolve to a different component's art.
                let child = match map.get(&o.character) {
                    Some(id) => Some(*id),
                    None => {
                        while dst.shapes.contains_key(&*next)
                            || dst.sprites.contains_key(&*next)
                            || dst.texts.contains_key(&*next)
                            || dst.images.contains_key(&*next)
                        {
                            *next = next.wrapping_add(1);
                        }
                        let id = *next;
                        *next = next.wrapping_add(1);
                        // Reserve before recursing: a movie's sprites can
                        // reference each other, and the renderer recursing on an
                        // unresolved id would clone it again instead of reusing
                        // the copy that is already being built.
                        let before = id;
                        map.insert(o.character, id);
                        if clone_character(src, dst, o.character, id, map, next) {
                            Some(id)
                        } else {
                            // Nothing was defined, so nothing was allocated:
                            // give the id back and the next import starts
                            // where this one did.
                            map.remove(&o.character);
                            *next = before;
                            None
                        }
                    }
                };
                match child {
                    Some(id) => o.character = id,
                    // `0` is the empty placement: nothing is drawn, and no
                    // later character can be addressed by it.
                    None => o.character = 0,
                }
            }
            out.push(o);
        }
        frames.push(out);
    }
    dst.sprites.insert(
        dst_id,
        Sprite {
            id: dst_id,
            frame_count: frames.len() as u16,
            frames,
            stop: sprite.stop,
        },
    );
    true
}

/// Map one bitmap-fill image id from the source movie into `dst`,
/// deep-copying the image character the first time it is seen.
fn clone_image_id(
    src: &Movie,
    dst: &mut Movie,
    src_id: u16,
    map: &mut BTreeMap<u16, u16>,
    next: &mut u16,
) -> u16 {
    if let Some(id) = map.get(&src_id) {
        return *id;
    }
    let Some(img) = src.images.get(&src_id) else {
        // A fill can reference an id the movie never defines; keep it so
        // the renderer's placeholder path is still chosen explicitly.
        return src_id;
    };
    while dst.shapes.contains_key(&*next)
        || dst.sprites.contains_key(&*next)
        || dst.texts.contains_key(&*next)
        || dst.images.contains_key(&*next)
    {
        *next = next.wrapping_add(1);
    }
    let dst_id = *next;
    *next = next.wrapping_add(1);
    map.insert(src_id, dst_id);
    let mut image = img.clone();
    image.id = dst_id;
    dst.images.insert(dst_id, image);
    dst_id
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../prototype-p3d/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    /// P1-22: `mcGammaImageAnchor.Load("protogammaimage.gfx")` — the anchor
    /// placement exists with an undefined character; loading the 214 B
    /// gradient movie must define it (sprite -> shape -> bitmap image).
    #[test]
    fn a_loaded_movie_fills_the_anchor_clip() {
        let mut page = Movie::parse(&fixture("protovideooption.gfx")).expect("page");
        let anchor = page
            .frames
            .iter()
            .flat_map(|f| f.iter())
            .find(|o| o.name.as_deref() == Some("mcGammaImageAnchor"))
            .expect("the page places the anchor")
            .character;
        assert!(anchor != 0, "the anchor names a character id");
        assert!(!page.sprites.contains_key(&anchor), "undefined until Load()");

        let loaded = Movie::parse(&fixture("protogammaimage.gfx")).expect("gamma movie");
        assert_eq!(page.load_into_placement("mcGammaImageAnchor", &loaded), 1);

        let sprite = page.sprites.get(&anchor).expect("anchor defined");
        assert_eq!(sprite.frames.len(), 1, "the gradient movie has one frame");
        let child = sprite.frames[0]
            .iter()
            .find(|o| o.character != 0)
            .expect("the loaded root places its sprite");
        assert!(page.sprites.contains_key(&child.character), "child cloned");
        // The bitmap fill's image came along (the gradient band's pixels).
        let shape = page
            .shapes
            .values()
            .find(|s| {
                s.fills
                    .iter()
                    .any(|f| matches!(f.style, FillKind::Bitmap { .. }))
            })
            .expect("a bitmap-filled shape was cloned");
        let bitmap = shape
            .fills
            .iter()
            .find_map(|f| match &f.style {
                FillKind::Bitmap { bitmap_id, .. } => Some(*bitmap_id),
                _ => None,
            })
            .unwrap();
        assert!(
            page.images.contains_key(&bitmap),
            "image {bitmap} cloned with the shape"
        );
        // A second anchor name that does not exist is a clean no-op.
        assert_eq!(page.load_into_placement("nope", &loaded), 0);
    }

    #[test]
    fn linking_siblings_adds_them_without_losing_the_page_characters() {
        // Measured from `protoselectdifficulty.gfx`: it owns sprites
        // 4,6,8,9,10,14,17,18,19,20,21 and imports `StdOverlay` (local 12),
        // `protoButton` (local 13) and `StaticTransition` (local 11).
        // Linking must add the imports and keep every character the page
        // itself places — clobbering `mcButtons` (sprite 14) is what leaves
        // a page with a header and no rows.
        let page = fixture("protoselectdifficulty.gfx");
        let mut m = Movie::parse(&page).expect("parse page");
        let own_sprites: Vec<u16> = m.sprites.keys().copied().collect();
        let own_shapes: Vec<u16> = m.shapes.keys().copied().collect();
        assert!(own_sprites.contains(&14), "page owns mcButtons: {own_sprites:?}");
        let linked = m.link_imports(|url| match url {
            "stdoverlay.swf" => Movie::parse(&fixture("stdoverlay.gfx")).ok(),
            "protocontrols.swf" => Movie::parse(&fixture("protocontrols.gfx")).ok(),
            "protostatictransition.swf" => {
                Movie::parse(&fixture("protostatictransition.gfx")).ok()
            }
            _ => None,
        });
        assert!(linked >= 3, "linked {linked} imports");
        for id in own_sprites {
            assert!(
                m.sprites.contains_key(&id),
                "page sprite {id} survived linking (shapes now {:?})",
                m.shapes.keys().collect::<Vec<_>>()
            );
        }
        for id in own_shapes {
            assert!(m.shapes.contains_key(&id), "page shape {id} survived");
        }
        // The imported characters exist under their local ids.
        for id in [11u16, 12, 13] {
            assert!(
                m.sprites.contains_key(&id) || m.shapes.contains_key(&id),
                "imported character {id} linked"
            );
        }
    }

    /// An empty dictionary/timeline to hang a hand-built import on.  The
    /// struct has no `Default` because every field matters to the parser.
    fn empty_movie() -> Movie {
        Movie {
            stage: (1280.0, 720.0),
            frame_rate: 60.0,
            frame_count: 1,
            background: None,
            shapes: BTreeMap::new(),
            sprites: BTreeMap::new(),
            texts: BTreeMap::new(),
            images: BTreeMap::new(),
            fonts: BTreeMap::new(),
            fonts_by_name: BTreeMap::new(),
            strings: BTreeMap::new(),
            exports: Vec::new(),
            imports: Vec::new(),
            labels: BTreeMap::new(),
            frames: Vec::new(),
            stop_frame: None,
            skipped_shapes: Vec::new(),
        }
    }

    fn placement(depth: u16, character: u16) -> PlacedObject {
        PlacedObject {
            depth,
            character,
            matrix: Matrix::IDENTITY,
            color: ColorTransform::default(),
            ratio: 0,
            name: None,
            clip_depth: None,
            flags: 0x06,
        }
    }

    /// A sprite that places a character the parser never decoded (the
    /// `DefineShape4` ids, `Movie::skipped_shapes`) must drop that placement
    /// instead of reserving an id for it.
    ///
    /// Reserving an id is what put a 954 px black bar behind the video
    /// options: the dangling placement got id `0x8000`, and the next
    /// `ImportAssets2` — whose own allocation also starts at `0x8000` —
    /// redefined that id as a different component's sprite, so the page
    /// pointed the hole in its own art at somebody else's backdrop.
    ///
    /// [EVIDENCE: `protolist.gfx` skipped `DefineShape4` id 32, 40 B;
    /// `protovideooption.gfx` skipped `DefineShape4` id 3, 85 B]
    #[test]
    fn an_undecodable_placement_is_dropped_not_given_a_reserved_id() {
        let mut src = empty_movie();
        src.shapes.insert(
            20,
            Shape {
                tag_code: 2,
                shape_id: 20,
                bounds: (0, 0, 20, 20),
                fills: Vec::new(),
                strokes: Vec::new(),
            },
        );
        src.sprites.insert(
            10,
            Sprite {
                id: 10,
                frame_count: 1,
                // Depth 1 is the `DefineShape4` the parser skipped; depth 2
                // is a character that really exists.
                frames: vec![vec![placement(1, 7), placement(2, 20)]],
                stop: None,
            },
        );

        let mut dst = empty_movie();
        let mut map = BTreeMap::new();
        let mut next = 0x8000u16;
        map.insert(10, 5u16);
        assert!(clone_character(&src, &mut dst, 10, 5, &mut map, &mut next));

        let sprite = dst.sprites.get(&5).expect("sprite cloned");
        let frame = &sprite.frames[0];
        assert_eq!(frame.len(), 2, "both placements kept");
        assert_eq!(frame[0].character, 0, "the skipped character is dropped");
        let real = frame[1].character;
        assert!(
            dst.shapes.contains_key(&real),
            "the decoded character resolves: {real} not in {:?}",
            dst.shapes.keys().collect::<Vec<_>>()
        );
        // Exactly one id was handed out and it went to the decoded character:
        // the hole gave its id back, so a later import starts where this one
        // did and cannot collide with a dangling placement.
        assert_eq!(next, 0x8001, "one allocation, not two");
        assert_eq!(real, 0x8000, "the reclaimed id went to the real shape");
        assert_eq!(dst.sprites.len(), 1);
        assert_eq!(dst.shapes.len(), 1);
    }

    /// Two sprites that place each other must still clone once each: the
    /// entry has to be reserved before the recursive call, or the renderer
    /// recurses forever (or, worse, re-clones the sprite it is building and
    /// loses every frame written so far).
    #[test]
    fn mutually_referencing_sprites_clone_once() {
        let mut src = empty_movie();
        src.sprites.insert(
            11,
            Sprite {
                id: 11,
                frame_count: 1,
                frames: vec![vec![placement(1, 12)]],
                stop: None,
            },
        );
        src.sprites.insert(
            12,
            Sprite {
                id: 12,
                frame_count: 1,
                frames: vec![vec![placement(1, 11)]],
                stop: None,
            },
        );

        let mut dst = empty_movie();
        let mut map = BTreeMap::new();
        let mut next = 0x8000u16;
        // `link_with` reserves the exported id before cloning, which is what
        // stops the cycle: sprite 12's placement of 11 resolves to the copy
        // that is already being built.
        map.insert(11, 1u16);
        assert!(clone_character(&src, &mut dst, 11, 1, &mut map, &mut next));
        assert_eq!(dst.sprites.len(), 2, "one copy of each sprite");
        let other = dst.sprites[&1].frames[0][0].character;
        assert_eq!(other, dst.sprites.keys().copied().max().unwrap());
        assert_eq!(dst.sprites[&other].frames[0][0].character, 1);
        assert_eq!(next, 0x8001, "two sprites, two ids");
    }

    /// End to end on the shipped pages: after every import is merged, no
    /// placement anywhere in the dictionary may point at an id the movie does
    /// not define.  A dangling id is exactly the shape of the black-bar bug,
    /// and this catches it without knowing which component went missing.
    #[test]
    fn the_linked_pages_have_no_dangling_placements() {
        let fixtures = format!("{}/../prototype-p3d/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
        let load = |name: &str| Movie::parse(&fixture(name).as_slice()).ok();
        let resolve = |url: &str| {
            let base = url.strip_suffix(".swf").unwrap_or(url);
            std::fs::read(format!("{fixtures}/{base}.gfx"))
                .ok()
                .and_then(|d| Movie::parse(&d).ok())
        };
        for name in [
            "protovideooption.gfx",
            "protoaudiooption.gfx",
            "protocontrolleroption.gfx",
            "protooptions.gfx",
        ] {
            let mut m = load(name).expect(name);
            let linked = m.link_imports(resolve);
            assert!(linked > 0, "{name}: no imports linked");
            let mut dangling = Vec::new();
            let mut check = |sprite_id: u16, objects: &[PlacedObject]| {
                for o in objects {
                    if o.character != 0
                        && !m.shapes.contains_key(&o.character)
                        && !m.sprites.contains_key(&o.character)
                        && !m.texts.contains_key(&o.character)
                        && !m.images.contains_key(&o.character)
                    {
                        dangling.push((sprite_id, o.depth, o.character));
                    }
                }
            };
            for (id, sprite) in &m.sprites {
                for frame in &sprite.frames {
                    check(*id, frame);
                }
            }
            for frame in &m.frames {
                check(0, frame);
            }
            // The page's own art can place the `DefineShape4` the parser
            // skipped (`protovideooption.gfx` sprite 4 -> id 3); that is a
            // known hole, an id that came from an import is not.
            let skipped: Vec<u16> = m.skipped_shapes.iter().map(|s| s.id).collect();
            let unexpected: Vec<_> = dangling
                .iter()
                .filter(|(_, _, c)| !skipped.contains(c))
                .collect();
            assert!(
                unexpected.is_empty(),
                "{name}: dangling {unexpected:?} (skipped {skipped:?})"
            );
        }
    }

    #[test]
    fn the_main_menu_timeline_stops_on_its_own_action() {
        let data = fixture("protomainmenu.gfx");
        let m = Movie::parse(&data).expect("parse menu");
        // Measured from the tag stream: `DoAction 0700` after 41
        // `ShowFrame`s.  Frames 42+ add the overlay that fades the rows out.
        assert_eq!(m.stop_frame, Some(41));
        assert_eq!(m.playhead(0.0), 0);
        assert_eq!(m.playhead(0.5), 30);
        assert_eq!(m.playhead(60.0), 41);
        assert_eq!(m.playhead(1e6), 41);
    }

    #[test]
    fn the_button_sprite_stops_on_its_unhighlight_frame() {
        let data = fixture("protocontrols.gfx");
        let m = Movie::parse(&data).expect("parse controls");
        let b = m.sprites.get(&19).expect("state sprite");
        // Three state frames, each with its own `stop()`; the player holds
        // the first one, which is the normal (unhighlighted) button.
        assert_eq!(b.frames.len(), 3);
        assert_eq!(b.stop, Some(0));
        assert_eq!(m.sprite_frame_at(19, 0).unwrap(), &b.frames[0]);
        assert_eq!(m.sprite_frame_at(19, 100).unwrap(), &b.frames[0]);
    }

    #[test]
    fn main_menu_frame_zero_is_the_real_layout() {
        let data = fixture("protomainmenu.gfx");
        let m = Movie::parse(&data).expect("parse menu");
        assert_eq!(m.stage, (1280.0, 720.0));
        assert_eq!(m.frame_rate, 60.0);
        assert_eq!(m.frame_count, 201);
        assert_eq!(m.frames.len(), 201);
        assert_eq!(m.sprites.len(), 15);
        assert_eq!(m.shapes.len(), 13);
        assert!(m.skipped_shapes.is_empty());
        // The menu exports one package register, not itself.
        assert_eq!(
            m.exports,
            vec![("__Packages.commonregisters".to_string(), 43u16)]
        );

        let f0 = &m.frames[0];
        let names: Vec<&str> = f0.iter().filter_map(|o| o.name.as_deref()).collect();
        for want in [
            "mcMenu",
            "mcBtnNew",
            "mcBtnContinue",
            "mcBtnOptions",
            "mcBtnExtra",
            "mcBtnQuit",
            "mcBtnDev",
            "mcOverlay",
        ] {
            assert!(names.contains(&want), "missing {want} in {names:?}");
        }
        // The six buttons are a vertical column at x = 275.85 px, 29.1 px apart.
        let mut ys: Vec<f32> = f0
            .iter()
            .filter(|o| o.name.as_deref().is_some_and(|n| n.starts_with("mcBtn")))
            .map(|o| o.matrix.to_px()[5])
            .collect();
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(ys.len(), 6);
        for w in ys.windows(2) {
            assert!((w[1] - w[0] - 29.1).abs() < 0.05, "{ys:?}");
        }
        let x = f0
            .iter()
            .find(|o| o.name.as_deref() == Some("mcBtnNew"))
            .unwrap()
            .matrix
            .to_px()[4];
        assert!((x - 275.85).abs() < 0.01, "{x}");
        // Button character is sprite 4.
        assert_eq!(
            f0.iter()
                .find(|o| o.name.as_deref() == Some("mcBtnNew"))
                .unwrap()
                .character,
            4
        );
    }

    #[test]
    fn hud_has_one_frame_and_the_real_text_fields() {
        let data = fixture("protohud.gfx");
        let m = Movie::parse(&data).expect("parse hud");
        assert_eq!(m.stage, (1280.0, 720.0));
        assert_eq!(m.frame_rate, 30.0);
        assert_eq!(m.frame_count, 1);
        assert!(m.frames.len() >= 1);
        assert_eq!(m.texts.len(), 29);
        assert_eq!(m.sprites.len(), 241);
        assert_eq!(m.shapes.len(), 162);
        assert_eq!(m.images.len(), 142);
        assert!(m.skipped_shapes.is_empty());

        let clock = m
            .texts
            .values()
            .find(|t| t.html.contains("88:88:88"))
            .expect("clock field");
        // The shipped clock is PrototypeDigital 35, colour #660000.
        assert!(clock.html.contains("PrototypeDigital"));
        assert!(clock.html.contains("size=\"35\""));
        assert!(clock.html.contains("#660000"));
        assert!(clock.html.contains("align=\"center\""));

        let power = m
            .texts
            .values()
            .find(|t| t.html.contains("PowerName"))
            .expect("power label");
        assert!(power.html.contains("TitleFont"));
        assert!(power.html.contains("#ffffff"));

        // Every external image name is a real DDS reference.
        assert!(m.images.values().all(|i| i.file.ends_with(".dds")));
        assert!(m.images.values().any(|i| i.file == "protohud__I1.dds"));
    }

    #[test]
    fn imports_name_the_sub_movies() {
        let data = fixture("protohud.gfx");
        let m = Movie::parse(&data).expect("parse hud");
        let urls: Vec<&str> = m.imports.iter().map(|(u, _, _)| u.as_str()).collect();
        assert!(urls.contains(&"gfxfontlib.swf"), "{urls:?}");
        assert!(urls.contains(&"buttonhint.swf"));
        assert!(m
            .imports
            .iter()
            .any(|(_, _, n)| n == "BodyFont"));
        assert!(m
            .imports
            .iter()
            .any(|(_, _, n)| n == "TitleFont"));
    }

    #[test]
    fn every_extracted_ui_movie_parses() {
        let dir = format!(
            "{}/../prototype-p3d/tests/fixtures",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut n = 0;
        let mut skipped = 0usize;
        for entry in std::fs::read_dir(&dir).expect("fixtures dir") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("gfx") {
                continue;
            }
            let data = std::fs::read(&path).expect("read");
            let m = Movie::parse(&data)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(
                m.frames.len(),
                m.frame_count as usize,
                "{} show-frame count",
                path.display()
            );
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            // P1-21: the six stroke-only `DefineShape4` tags (tag 83) that
            // used to be skipped decode now, with real stroke geometry.
            // `LINESTYLE2`'s flag word was being read as colour bytes.
            let want_shape4: &[u16] = match file.as_str() {
                "protolist.gfx" => &[32],
                "protocontrolleroptionkeyboard.gfx" => &[3],
                "protocontrolleroptiongamepad.gfx" => &[3],
                "protosaveload.gfx" => &[7],
                "protoselectdifficulty.gfx" => &[7],
                "protovideooption.gfx" => &[3],
                _ => &[],
            };
            for id in want_shape4 {
                let shape = m
                    .shapes
                    .get(id)
                    .unwrap_or_else(|| panic!("{}: DefineShape4 id {id} missing", path.display()));
                assert_eq!(shape.tag_code, 83, "{}", path.display());
                assert!(!shape.strokes.is_empty(), "{}: hollow shape", path.display());
                let contours: usize = shape
                    .strokes
                    .iter()
                    .map(|s| s.contours.len())
                    .sum();
                assert!(contours >= 1, "{}: no stroke contours", path.display());
                // The video page's frame is five 2 px dark-red stroke
                // styles (`0028` width, `990000ff`) — the preview art that
                // was missing while tag 83 failed.
                if file == "protovideooption.gfx" {
                    assert_eq!(shape.fills.len(), 0, "stroke-only shape");
                    assert_eq!(shape.strokes[0].style.color, [0x99, 0x00, 0x00, 0xff]);
                    assert_eq!(shape.strokes[0].style.width_twips, 40);
                    // A tall, thin vertical band (56 × 9 252 twips): the
                    // page's left rail, not a full-bleed backdrop.
                    let (w, h) = (
                        shape.bounds.2 - shape.bounds.0,
                        shape.bounds.3 - shape.bounds.1,
                    );
                    assert!(w > 0 && h > 5000 && h > w * 50, "band {w}×{h}");
                }
            }
            skipped += m.skipped_shapes.len();
            n += 1;
        }
        assert!(n >= 26, "only {n} movies in the fixtures dir");
        // P1-21: every shipped movie now decodes every shape tag it owns.
        assert_eq!(skipped, 0, "no shipped UI shape tag is skipped any more");
    }
}
