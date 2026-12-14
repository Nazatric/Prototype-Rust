//! `DefineShape` / `DefineShape2` / `DefineShape3` decoding.
//!
//! The two shipped front-end movies (`protomainmenu.gfx`, `protohud.gfx`)
//! carry 162 shapes between them and nothing else draws the UI: every
//! menu background, button, ring and panel is a filled/outlined path in
//! one of these tags.  This module turns those bytes into the same
//! [`Contour`] form the font decoder produces, grouped by fill and line
//! style, so the renderer can tessellate and draw real Flash geometry
//! instead of authored placeholders.
//!
//! ## Grammar (SWF 8, as shipped)
//!
//! ```text
//! shape_id      u16
//! bounds        RECT            (byte-aligned start; leaves the cursor mid-byte)
//! fill styles   u8 count [0xFF => u16], then per style
//! line styles   u8 count [0xFF => u16], then per style
//! n_fill_bits   u4, n_line_bits u4   (byte-aligned start)
//! records       SHAPERECORD stream, bit-packed
//! ```
//!
//! Everything except the record stream is read through byte-aligned
//! primitives, exactly like Scaleform's `GFxStream::ReadU8` (which calls
//! `Align()` first) and like `GFx_ReadFillStyles`/`GFx_ReadLineStyles`
//! (`AlignStream()` before every individual style).  That is why a style
//! array never starts at the bit where the bounds RECT happened to end.
//!
//! Gradient fills pack their spread/interpolation flags into the high
//! nibble of the stop count — there is no separate flags byte
//! (`GFxFillStyle::Read`): `count & 0x0F` stops, `count & 0xF0` flags.
//!
//! Style indices are 1-based; index 0 means "none".  Fill style 0 is the
//! fill on the *left* of the edge direction and fill style 1 the one on
//! the right, so fill-0 contours are reversed to keep a single winding
//! convention (nonzero fill) and let counters come out as holes.
//! Geometry is stored in twips (1/20 px) with the same y-up convention as
//! the fonts.
//!
//! ## MoveTo origin
//!
//! `MOVETO` is an absolute position in the shape's coordinate space.
//! Replaying the shipped Prototype movies as relative deltas accumulates
//! error and throws panels outside the shape bounds; absolute
//! coordinates land every contour inside the declared RECT (and match
//! what the font decoder already proved on the same engine's glyphs).


use super::font::{BitReader, Contour, Segment};
use super::GfxError;

/// One fill style.
#[derive(Debug, Clone, PartialEq)]
pub enum FillKind {
    /// Straight colour, non-premultiplied RGBA (alpha 255 for v1/v2
    /// tags, which carry no alpha).
    Solid([u8; 4]),
    /// Linear gradient with its transform matrix and colour stops.
    LinearGradient {
        matrix: Matrix,
        stops: Vec<GradientStop>,
    },
    /// Radial gradient.
    RadialGradient {
        matrix: Matrix,
        focal: f32,
        stops: Vec<GradientStop>,
    },
    /// A bitmap (texture) fill: character id + transform.
    Bitmap { bitmap_id: u16, matrix: Matrix },
    /// Style type this build does not produce; kept so parsing can
    /// continue past it without inventing geometry.
    Unsupported(u8),
}

/// One gradient colour stop: ratio 0..=255 and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradientStop {
    pub ratio: u8,
    pub color: [u8; 4],
}

/// The 2×3 SWF transform matrix: `[a b; c d]` plus twip translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matrix {
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub d: i32,
    pub tx: i32,
    pub ty: i32,
}

impl Matrix {
    pub const IDENTITY: Self = Self {
        a: 1 << 16,
        b: 0,
        c: 0,
        d: 1 << 16,
        tx: 0,
        ty: 0,
    };

    /// Apply to a point (fixed 16.16 scale, translation in twips).
    pub fn apply(&self, x: i32, y: i32) -> (i32, i32) {
        let fx = ((self.a as i64 * x as i64 + self.c as i64 * y as i64) >> 16) as i32;
        let fy = ((self.b as i64 * x as i64 + self.d as i64 * y as i64) >> 16) as i32;
        (fx + self.tx, fy + self.ty)
    }

    /// The matrix as `[a, b, c, d, tx, ty]` with unit scale and pixel
    /// translation — the form the renderer wants.
    pub fn to_px(&self) -> [f32; 6] {
        [
            self.a as f32 / 65536.0,
            self.b as f32 / 65536.0,
            self.c as f32 / 65536.0,
            self.d as f32 / 65536.0,
            self.tx as f32 / 20.0,
            self.ty as f32 / 20.0,
        ]
    }

    /// Inverse of [`Matrix::to_px`] as `[a, b, c, d, tx, ty]` in the same
    /// convention (`x' = a·x + c·y + tx`, `y' = b·x + d·y + ty`).
    ///
    /// Inverse fill matrix: shape **twips → texels**, as
    /// `[ia, ib, ic, id, itx, ity]` with `x' = ia·x + ic·y + itx`.
    ///
    /// A SWF bitmap fill matrix maps texels → twips: its linear part counts
    /// twips per texel (`20<<16` is one pixel per texel) and its translation
    /// is in twips.  The renderers feed a vertex in **twips** (the shape's
    /// own units), so the inverse must scale by `65536/scale` and use the raw
    /// translation — not `to_px()`, whose translation is already in pixels.
    ///
    /// Block 104: the old version mixed the two unit systems (pixel
    /// translation with twip input), so every bitmap fill sampled a small
    /// patch of its texture — the menu column and the HUD were smears of a
    /// few texels.  `None` when the linear part is singular.
    pub fn inverse_px(&self) -> Option<[f32; 6]> {
        let (a, b, c, d) = (
            self.a as f64,
            self.b as f64,
            self.c as f64,
            self.d as f64,
        );
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let s = 65536.0 / det;
        let (ia, ib, ic, id) = (s * d, -s * b, -s * c, s * a);
        let (tx, ty) = (self.tx as f64, self.ty as f64);
        Some([
            ia as f32,
            ib as f32,
            ic as f32,
            id as f32,
            (-(ia * tx + ic * ty)) as f32,
            (-(ib * tx + id * ty)) as f32,
        ])
    }

    /// Compose `self` under `parent` (parent ∘ self).
    pub fn concat(&self, parent: &Matrix) -> Matrix {
        // Fixed point composition: child first, then parent.
        let mul = |x: i32, y: i32| -> i32 {
            (((x as i64) * (y as i64)) >> 16) as i32
        };
        let (tx, ty) = parent.apply(self.tx, self.ty);
        Matrix {
            a: mul(parent.a, self.a) + mul(parent.c, self.b),
            b: mul(parent.b, self.a) + mul(parent.d, self.b),
            c: mul(parent.a, self.c) + mul(parent.c, self.d),
            d: mul(parent.b, self.c) + mul(parent.d, self.d),
            tx,
            ty,
        }
    }
}

/// One outline style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineStyle {
    pub width_twips: u16,
    pub color: [u8; 4],
}

/// One fill: its style plus every closed contour drawn with it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeFill {
    pub style: FillKind,
    pub contours: Vec<Contour>,
}

/// One stroke: its style plus every contour it outlines.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeStroke {
    pub style: LineStyle,
    pub contours: Vec<Contour>,
}

/// A fully decoded `DefineShape*` tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub tag_code: u16,
    pub shape_id: u16,
    /// Declared bounds `(xmin, ymin, xmax, ymax)` in twips.
    pub bounds: (i32, i32, i32, i32),
    pub fills: Vec<ShapeFill>,
    pub strokes: Vec<ShapeStroke>,
}

impl Shape {
    /// Every point of every contour, fills and strokes.
    pub fn points(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        let fills = self
            .fills
            .iter()
            .flat_map(|f| f.contours.iter())
            .flat_map(|c| contour_points(c));
        let strokes = self
            .strokes
            .iter()
            .flat_map(|s| s.contours.iter())
            .flat_map(|c| contour_points(c));
        fills.chain(strokes)
    }

    /// Number of contours across all fills and strokes.
    pub fn contour_count(&self) -> usize {
        self.fills.iter().map(|f| f.contours.len()).sum::<usize>()
            + self.strokes.iter().map(|s| s.contours.len()).sum::<usize>()
    }
}

fn contour_points(c: &Contour) -> Vec<(i32, i32)> {
    let mut v = vec![(c.start.x, c.start.y)];
    for s in &c.segments {
        match s {
            Segment::Line { to } => v.push((to.x, to.y)),
            Segment::Quad { control, to } => {
                v.push((control.x, control.y));
                v.push((to.x, to.y));
            }
        }
    }
    v
}

/// Decode one `DefineShape*` tag payload.
pub fn decode_define_shape(
    tag_code: u16,
    payload: &[u8],
) -> Result<Shape, GfxError> {
    let mut r = BitReader::new(payload);
    let shape_id = r.u16_tag()?;
    let bounds = read_rect(&mut r)?;
    if tag_code == super::TAG_DEFINE_SHAPE4 {
        // Extra edge bounds, then one flags byte (`GFxConstShapeNoStylesDef::Read`).
        let _ = read_rect(&mut r)?;
        let _ = r.u8_tag()?;
    }
    let mut fill_styles = read_fill_styles(&mut r, tag_code)?;
    let mut line_styles = read_line_styles(&mut r, tag_code)?;

    let records = decode_shape_records(&mut r, &mut fill_styles, &mut line_styles, tag_code)?;

    Ok(Shape {
        tag_code,
        shape_id,
        bounds,
        fills: records.fills,
        strokes: records.strokes,
    })
}

/// Read a `RECT` as four signed twips values.
///
/// The loader aligns before a RECT (`GFxStream::ReadRect` calls
/// `Align()` first) and leaves the cursor on the last bit of the last
/// value; the next byte-aligned primitive realigns.
fn read_rect(r: &mut BitReader<'_>) -> Result<(i32, i32, i32, i32), GfxError> {
    r.align();
    let bits = r.ub(5)?;
    if bits == 0 || bits > 31 {
        return Err(GfxError::BadShape);
    }
    let x0 = r.sb(bits)?;
    let x1 = r.sb(bits)?;
    let y0 = r.sb(bits)?;
    let y1 = r.sb(bits)?;
    if x0 > x1 || y0 > y1 {
        return Err(GfxError::BadShape);
    }
    Ok((x0, y0, x1, y1))
}

pub(crate) fn read_u8_any(r: &mut BitReader<'_>) -> Result<u8, GfxError> {
    r.u8_tag()
}

pub(crate) fn read_colour(r: &mut BitReader<'_>, with_alpha: bool) -> Result<[u8; 4], GfxError> {
    let r_ = read_u8_any(r)?;
    let g = read_u8_any(r)?;
    let b = read_u8_any(r)?;
    let a = if with_alpha { read_u8_any(r)? } else { 255 };
    Ok([r_, g, b, a])
}

pub(crate) fn read_matrix(r: &mut BitReader<'_>) -> Result<Matrix, GfxError> {
    let mut m = Matrix::IDENTITY;
    if r.ub(1)? == 1 {
        let bits = r.ub(5)?;
        m.a = r.sb(bits)?;
        m.d = r.sb(bits)?;
    }
    if r.ub(1)? == 1 {
        let bits = r.ub(5)?;
        m.b = r.sb(bits)?;
        m.c = r.sb(bits)?;
    }
    let bits = r.ub(5)?;
    m.tx = r.sb(bits)?;
    m.ty = r.sb(bits)?;
    Ok(m)
}

/// Read one fill-style array (`GFx_ReadFillStyles`).
///
/// The count is a byte; only `DefineShape2+` uses the `0xFF` escape.  Each
/// style is preceded by an explicit align, so a gradient matrix that ends
/// mid-byte does not corrupt the next style.
pub(crate) fn read_fill_styles(r: &mut BitReader<'_>, tag_code: u16) -> Result<Vec<FillKind>, GfxError> {
    let with_alpha = tag_code >= super::TAG_DEFINE_SHAPE3;
    let n = read_fill_style_count(r, tag_code)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        r.align();
        let kind = read_u8_any(r)?;
        let f = match kind {
            0x00 => FillKind::Solid(read_colour(r, with_alpha)?),
            0x10 => {
                let matrix = read_matrix(r)?;
                let stops = read_gradient(r, with_alpha)?;
                FillKind::LinearGradient { matrix, stops }
            }
            0x12 | 0x13 => {
                let matrix = read_matrix(r)?;
                let stops = read_gradient(r, with_alpha)?;
                let focal = if kind == 0x13 {
                    f32::from(r.s16_tag()?) / 256.0
                } else {
                    0.0
                };
                FillKind::RadialGradient {
                    matrix,
                    focal,
                    stops,
                }
            }
            0x40..=0x43 => {
                let bitmap_id = r.u16_tag()?;
                let matrix = read_matrix(r)?;
                FillKind::Bitmap { bitmap_id, matrix }
            }
            other => FillKind::Unsupported(other),
        };
        out.push(f);
    }
    Ok(out)
}

fn read_fill_style_count(r: &mut BitReader<'_>, tag_code: u16) -> Result<usize, GfxError> {
    let n = read_u8_any(r)?;
    if n == 0xFF && tag_code > super::TAG_DEFINE_SHAPE {
        Ok(r.u16_tag()? as usize)
    } else {
        Ok(n as usize)
    }
}

/// `GFxFillStyle::Read`'s gradient branch: after the matrix comes a single
/// byte whose low nibble is the stop count and whose high nibble is flags.
fn read_gradient(r: &mut BitReader<'_>, with_alpha: bool) -> Result<Vec<GradientStop>, GfxError> {
    let packed = read_u8_any(r)?;
    let n = (packed & 0x0F) as usize;
    if n == 0 {
        return Err(GfxError::BadShape);
    }
    let mut stops = Vec::with_capacity(n);
    for _ in 0..n {
        let ratio = read_u8_any(r)?;
        stops.push(GradientStop {
            ratio,
            color: read_colour(r, with_alpha)?,
        });
    }
    Ok(stops)
}

/// Read one line-style array (`GFx_ReadLineStyles`).
///
/// `DefineShape4` (tag 83) swaps `LINESTYLE` for the SWF 8 `LINESTYLE2`:
/// after the width comes a 16-bit flag word (`StartCapStyle` 2,
/// `JoinStyle` 2, `HasFillFlag` 1, `NoHScaleFlag` 1, `NoVScaleFlag` 1,
/// `PixelHintingFlag` 1, `Reserved` 5, `NoClose` 1, `EndCapStyle` 2),
/// then either a nested `FILLSTYLE` (`HasFillFlag` set) or an RGBA
/// colour.  Reading those two extra bytes as a colour is what made the
/// stroke-only `DefineShape4` tags in `protovideooption.gfx` and
/// `protolist.gfx` fail (`BadShape`): every style after the first
/// started two bytes early.
///
/// [EVIDENCE: SWF 19 `LINESTYLE2`; `protovideooption.gfx` tag 83 id 3
/// (85 B) decodes with five 8-byte styles `0028 | 0000 | 990000ff`,
/// `0028 | 0140 | 990000ff`, … and `NumFillBits/NumLineBits` = `0x03`
/// at byte 61; `protolist.gfx` tag 83 id 32 (40 B) the same way]
pub(crate) fn read_line_styles(r: &mut BitReader<'_>, tag_code: u16) -> Result<Vec<LineStyle>, GfxError> {
    let with_alpha = tag_code >= super::TAG_DEFINE_SHAPE3;
    let n = read_line_style_count(r)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        r.align();
        let width = r.u16_tag()?;
        let color = if tag_code == super::TAG_DEFINE_SHAPE4 {
            // The flag word is a packed bit field, not a `UI16`: read it
            // in file order (`StartCapStyle` 2, `JoinStyle` 2,
            // `HasFillFlag` 1, `NoHScaleFlag` 1, `NoVScaleFlag` 1,
            // `PixelHintingFlag` 1, then `Reserved` 5, `NoClose` 1,
            // `EndCapStyle` 2).
            let hi = r.u8_tag()?;
            let _lo = r.u8_tag()?;
            let has_fill = hi & 0x08 != 0;
            if has_fill {
                // A styled stroke carries a whole FILLSTYLE instead of a
                // colour.  Solid fills give us the stroke colour; the
                // gradient/bitmap kinds keep their geometry (the width)
                // and paint white, which is honest but visible.
                let mut style = read_fill_styles(r, super::TAG_DEFINE_SHAPE3)?;
                match style.pop() {
                    Some(FillKind::Solid(rgba)) => rgba,
                    _ => [255, 255, 255, 255],
                }
            } else {
                read_colour(r, true)?
            }
        } else {
            read_colour(r, with_alpha)?
        };
        out.push(LineStyle {
            width_twips: width,
            color,
        });
    }
    Ok(out)
}

fn read_line_style_count(r: &mut BitReader<'_>) -> Result<usize, GfxError> {
    // The `0xFF` escape applies to every tag version for line styles.
    let n = read_u8_any(r)?;
    if n == 0xFF {
        Ok(r.u16_tag()? as usize)
    } else {
        Ok(n as usize)
    }
}

/// Count the tag types this module can decode.
pub fn is_shape_tag(code: u16) -> bool {
    code == super::TAG_DEFINE_SHAPE
        || code == super::TAG_DEFINE_SHAPE2
        || code == super::TAG_DEFINE_SHAPE3
        || code == super::TAG_DEFINE_SHAPE4
}

// ---------------------------------------------------------------------------
// Shape-record stream
// ---------------------------------------------------------------------------

/// Which style list (and index) a contour belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Fill0(usize),
    Fill1(usize),
    Line(usize),
}

struct Open {
    target: Target,
    start: super::font::Point,
    segs: Vec<Segment>,
}

/// The record stream's output: contours grouped by their style.
pub(crate) struct Geometry {
    pub fills: Vec<ShapeFill>,
    pub strokes: Vec<ShapeStroke>,
}

/// Decode the bit-packed record stream of a `DefineShape*` tag.
///
/// Style arrays are passed by `&mut` because `StateNewStyles` appends to
/// them mid-stream (the shipped loader keeps a growing array and offsets
/// each index by `fillBase`/`lineBase`); the updated arrays are what the
/// caller keeps.
pub(crate) fn decode_shape_records(
    r: &mut BitReader<'_>,
    fill_styles: &mut Vec<FillKind>,
    line_styles: &mut Vec<LineStyle>,
    tag_code: u16,
) -> Result<Geometry, GfxError> {
    r.align();
    let mut n_fill_bits = r.ub(4)?;
    let mut n_line_bits = r.ub(4)?;
    let mut fill_base = 0usize;
    let mut line_base = 0usize;
    let (mut f0, mut f1, mut ln): (usize, usize, usize) = (0, 0, 0);

    let mut fill_contours: Vec<Vec<Contour>> = vec![Vec::new(); fill_styles.len()];
    let mut line_contours: Vec<Vec<Contour>> = vec![Vec::new(); line_styles.len()];
    let mut open: Vec<Open> = Vec::new();
    let mut pos = super::font::Point { x: 0, y: 0 };

    loop {
        if r.ub(1)? == 0 {
            // Style change / end record.  The five bits are MSB-first:
            // 0x10 new styles, 0x08 line, 0x04 fill1, 0x02 fill0, 0x01 move.
            let new_styles = r.ub(1)?;
            let line_style = r.ub(1)?;
            let fill_style1 = r.ub(1)?;
            let fill_style0 = r.ub(1)?;
            let move_to = r.ub(1)?;
            if new_styles == 0 && line_style == 0 && fill_style1 == 0 && fill_style0 == 0
                && move_to == 0
            {
                break;
            }
            // A style change also ends the path being built: the loader
            // closes the current edge path and the next path starts at the
            // current position (`GFxShape.cpp` increments `totalPathsCount`
            // on each of these flags).
            let style_change = line_style == 1 || fill_style1 == 1 || fill_style0 == 1;
            if move_to == 1 || style_change {
                flush(&mut open, &mut fill_contours, &mut line_contours);
            }
            if move_to == 1 {
                let bits = r.ub(5)?;
                let x = r.sb(bits)?;
                let y = r.sb(bits)?;
                // Absolute, not relative (see the module docs).
                pos.x = x;
                pos.y = y;
            }
            if fill_style0 == 1 && n_fill_bits > 0 {
                let local = r.ub(n_fill_bits)? as usize;
                f0 = if local == 0 { 0 } else { local + fill_base };
            }
            if fill_style1 == 1 && n_fill_bits > 0 {
                let local = r.ub(n_fill_bits)? as usize;
                f1 = if local == 0 { 0 } else { local + fill_base };
            }
            if line_style == 1 && n_line_bits > 0 {
                let local = r.ub(n_line_bits)? as usize;
                ln = if local == 0 { 0 } else { local + line_base };
            }
            if move_to == 1 || style_change {
                if f0 > 0 {
                    open.push(Open {
                        target: Target::Fill0(f0 - 1),
                        start: pos,
                        segs: Vec::new(),
                    });
                }
                if f1 > 0 {
                    open.push(Open {
                        target: Target::Fill1(f1 - 1),
                        start: pos,
                        segs: Vec::new(),
                    });
                }
                if ln > 0 {
                    open.push(Open {
                        target: Target::Line(ln - 1),
                        start: pos,
                        segs: Vec::new(),
                    });
                }
            }
            if new_styles == 1 {
                flush(&mut open, &mut fill_contours, &mut line_contours);
                let more_fills = read_fill_styles(r, tag_code)?;
                let more_lines = read_line_styles(r, tag_code)?;
                fill_base = fill_styles.len();
                line_base = line_styles.len();
                fill_styles.extend(more_fills);
                line_styles.extend(more_lines);
                fill_contours.resize(fill_styles.len(), Vec::new());
                line_contours.resize(line_styles.len(), Vec::new());
                r.align();
                n_fill_bits = r.ub(4)?;
                n_line_bits = r.ub(4)?;
            }
        } else {
            let straight = r.ub(1)? == 1;
            let bits = r.ub(4)? + 2;
            if straight {
                let general = r.ub(1)? == 1;
                let (dx, dy) = if general {
                    (r.sb(bits)?, r.sb(bits)?)
                } else if r.ub(1)? == 1 {
                    (0, r.sb(bits)?)
                } else {
                    (r.sb(bits)?, 0)
                };
                pos.x += dx;
                pos.y += dy;
                for o in open.iter_mut() {
                    o.segs.push(Segment::Line { to: pos });
                }
            } else {
                let cx = r.sb(bits)?;
                let cy = r.sb(bits)?;
                let ax = r.sb(bits)?;
                let ay = r.sb(bits)?;
                let control = super::font::Point {
                    x: pos.x + cx,
                    y: pos.y + cy,
                };
                let to = super::font::Point {
                    x: control.x + ax,
                    y: control.y + ay,
                };
                pos = to;
                for o in open.iter_mut() {
                    o.segs.push(Segment::Quad { control, to });
                }
            }
        }
    }
    flush(&mut open, &mut fill_contours, &mut line_contours);

    let mut fills = Vec::new();
    for (i, style) in fill_styles.iter().enumerate() {
        if let Some(c) = fill_contours.get(i) {
            if !c.is_empty() {
                fills.push(ShapeFill {
                    style: style.clone(),
                    contours: c.clone(),
                });
            }
        }
    }
    let mut strokes = Vec::new();
    for (i, style) in line_styles.iter().enumerate() {
        if let Some(c) = line_contours.get(i) {
            if !c.is_empty() {
                strokes.push(ShapeStroke {
                    style: *style,
                    contours: c.clone(),
                });
            }
        }
    }
    Ok(Geometry { fills, strokes })
}

/// Close every open contour into its style's list.
///
/// Fill-0 contours are reversed: in SWF, fill style 0 sits on the left of
/// the edge direction and fill style 1 on the right, so normalising both
/// to one winding makes counters drop out as holes under nonzero fill.
fn flush(
    open: &mut Vec<Open>,
    fill_contours: &mut [Vec<Contour>],
    line_contours: &mut [Vec<Contour>],
) {
    for o in open.drain(..) {
        if o.segs.is_empty() {
            continue;
        }
        let c = Contour {
            start: o.start,
            segments: o.segs,
        };
        let c = match o.target {
            Target::Fill0(_) => reverse_contour(&c),
            _ => c,
        };
        match o.target {
            Target::Fill0(i) | Target::Fill1(i) => {
                if let Some(v) = fill_contours.get_mut(i) {
                    v.push(c);
                }
            }
            Target::Line(i) => {
                if let Some(v) = line_contours.get_mut(i) {
                    v.push(c);
                }
            }
        }
    }
}

/// Reverse a closed contour's direction.
fn reverse_contour(c: &Contour) -> Contour {
    let mut pts: Vec<super::font::Point> = vec![c.start];
    for s in &c.segments {
        match s {
            Segment::Line { to } => pts.push(*to),
            Segment::Quad { control, to } => {
                pts.push(*control);
                pts.push(*to);
            }
        }
    }
    // Build backwards: walk the polyline in reverse, emitting the same
    // segment types (a quad keeps its control point).
    let mut segments = Vec::with_capacity(c.segments.len());
    for i in (0..c.segments.len()).rev() {
        let anchor = if i == 0 { c.start } else { segment_end(&c.segments[i - 1]) };
        segments.push(match c.segments[i] {
            Segment::Line { .. } => Segment::Line { to: anchor },
            Segment::Quad { control, .. } => Segment::Quad { control, to: anchor },
        });
    }
    Contour {
        start: *pts.last().expect("non-empty contour"),
        segments,
    }
}

fn segment_end(s: &Segment) -> super::font::Point {
    match s {
        Segment::Line { to } => *to,
        Segment::Quad { to, .. } => *to,
    }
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

    /// Decode every DefineShape* tag of a movie.
    fn shapes_of(name: &str) -> Vec<Shape> {
        let data = fixture(name);
        let gfx = super::super::GfxFile::parse(&data).expect("parse gfx");
        let mut out = Vec::new();
        for t in &gfx.tags {
            if is_shape_tag(t.code) {
                out.push(
                    decode_define_shape(t.code, &data[t.payload.clone()])
                        .unwrap_or_else(|e| panic!("{name} shape at {:#x}: {e}", t.header_offset)),
                );
            }
        }
        out
    }

    #[test]
    fn main_menu_shapes_decode_with_real_geometry() {
        let shapes = shapes_of("protomainmenu.gfx");
        assert_eq!(shapes.len(), 13, "12 DefineShape + 1 DefineShape2");
        assert!(shapes.iter().all(|s| s.contour_count() > 0), "empty shape");
        let fills: usize = shapes.iter().map(|s| s.fills.len()).sum();
        let contours: usize = shapes.iter().map(|s| s.contour_count()).sum();
        // Measured: 13 shapes -> 14 filled contours, every one a textured
        // quad (the menu art is bitmap-filled; the images are external
        // `protomainmenu__I*.dds` members, see the module docs).
        assert_eq!(fills, 14);
        assert_eq!(contours, 14);
        assert!(shapes
            .iter()
            .flat_map(|s| s.fills.iter())
            .all(|f| matches!(f.style, FillKind::Bitmap { .. })));
        // Every contour point must lie inside the declared bounds (plus a
        // stroke-width of slack).  A wrong bit offset after the bounds RECT
        // desynchronises the style arrays and throws points far outside.
        for s in &shapes {
            let (x0, y0, x1, y1) = s.bounds;
            let slack = 400; // 20 px
            for (x, y) in s.points() {
                assert!(
                    x >= x0 - slack && x <= x1 + slack && y >= y0 - slack && y <= y1 + slack,
                    "shape {} point ({x},{y}) outside {:?}",
                    s.shape_id,
                    s.bounds
                );
            }
        }
    }

    #[test]
    fn every_hud_shape_decodes_completely() {
        let shapes = shapes_of("protohud.gfx");
        assert_eq!(shapes.len(), 162, "150 DefineShape + 12 DefineShape2");
        // All 162 must decode and carry geometry.  This is the regression
        // that pinned the byte-aligned style-array start: reading the fill
        // count at the bit the bounds RECT ended on desynchronises 161 of
        // them and reports impossible style counts.
        assert!(shapes.iter().all(|s| s.contour_count() > 0));
        // Measured: 176 fill styles carry geometry — 167 textured, 9 solid.
        let fills: usize = shapes.iter().map(|s| s.fills.len()).sum();
        assert_eq!(fills, 176);
        let solid = shapes
            .iter()
            .flat_map(|s| s.fills.iter())
            .filter(|f| matches!(f.style, FillKind::Solid(_)))
            .count();
        assert_eq!(solid, 9);
        // Bitmap ids are real character ids (1..=142), not unread garbage.
        let ids: Vec<u16> = shapes
            .iter()
            .flat_map(|s| s.fills.iter())
            .filter_map(|f| match f.style {
                FillKind::Bitmap { bitmap_id, .. } => Some(bitmap_id),
                _ => None,
            })
            .collect();
        assert!(ids.iter().all(|&id| id > 0 && id <= 0x1000), "{ids:?}");
        // The nine solid colours are real RGB (tag-2 shapes carry no alpha,
        // so the decoder must fill in 255 rather than 0).
        let colours: Vec<[u8; 4]> = shapes
            .iter()
            .flat_map(|s| s.fills.iter())
            .filter_map(|f| match f.style {
                FillKind::Solid(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(colours.iter().any(|c| c[..3] != [0, 0, 0]), "all black");
        assert!(colours.iter().all(|c| c[3] == 255), "v1 alpha must be opaque");
        // Every shape's points stay inside its RECT.
        for s in &shapes {
            let (x0, y0, x1, y1) = s.bounds;
            for (x, y) in s.points() {
                assert!(
                    x >= x0 - 400 && x <= x1 + 400 && y >= y0 - 400 && y <= y1 + 400,
                    "shape {} point ({x},{y}) outside {:?}",
                    s.shape_id,
                    s.bounds
                );
            }
        }
    }

    #[test]
    fn fill_zero_contours_are_reversed() {
        use super::super::font::Point;
        let c = Contour {
            start: Point { x: 0, y: 0 },
            segments: vec![
                Segment::Line { to: Point { x: 10, y: 0 } },
                Segment::Line { to: Point { x: 10, y: 10 } },
            ],
        };
        let r = reverse_contour(&c);
        assert_eq!(r.start, Point { x: 10, y: 10 });
        assert_eq!(
            r.segments,
            vec![
                Segment::Line { to: Point { x: 10, y: 0 } },
                Segment::Line { to: Point { x: 0, y: 0 } },
            ]
        );
    }

    #[test]
    fn gradient_count_packs_flags_in_the_high_nibble() {
        // A parser that reads a separate flags byte would take 0x83 as the
        // flags and the following ratio byte as the count, then desync.
        let mut w = BitWriter::default();
        w.u16(1);
        w.rect(7, 0, 40, 0, 40);
        w.align();
        w.u8(1); // one fill style
        w.u8(0x10); // linear gradient
        w.matrix_identity();
        w.u8(0x83); // 3 stops | 0x80 flag
        for i in 0..3 {
            w.u8(i * 100);
            w.u8(10);
            w.u8(20);
            w.u8(30);
        }
        w.u8(0); // no line styles
        let payload = w.finish();

        let mut r = BitReader::new(&payload);
        let _id = r.u16_tag().unwrap();
        let _bounds = read_rect(&mut r).unwrap();
        let fills = read_fill_styles(&mut r, super::super::TAG_DEFINE_SHAPE).unwrap();
        assert_eq!(fills.len(), 1);
        match &fills[0] {
            FillKind::LinearGradient { stops, .. } => {
                assert_eq!(stops.len(), 3);
                assert_eq!(stops[2].ratio, 200);
                assert_eq!(stops[2].color, [10, 20, 30, 255]);
            }
            other => panic!("expected linear gradient, got {other:?}"),
        }
        // The cursor must land exactly on the line-style count byte.
        r.align();
        assert_eq!(r.bit_pos() / 8, payload.len() - 1);
    }

    /// Minimal MSB-first bit writer, only what the tests above need.
    #[derive(Default)]
    struct BitWriter {
        bits: Vec<bool>,
    }

    impl BitWriter {
        fn u(&mut self, value: u32, n: u32) {
            for i in (0..n).rev() {
                self.bits.push((value >> i) & 1 == 1);
            }
        }
        fn s(&mut self, value: i32, n: u32) {
            let mask = if n == 32 { u32::MAX } else { (1u32 << n) - 1 };
            self.u(value as u32 & mask, n);
        }
        fn u8(&mut self, v: u8) {
            self.align();
            self.u(v as u32, 8);
        }
        fn u4(&mut self, v: u8) {
            self.u(v as u32, 4);
        }
        fn u16(&mut self, v: u16) {
            // little-endian at the current byte boundary
            self.align();
            self.u8((v & 0xFF) as u8);
            self.u8((v >> 8) as u8);
        }
        fn align(&mut self) {
            while self.bits.len() % 8 != 0 {
                self.bits.push(false);
            }
        }
        fn rect(&mut self, nbits: u32, x0: i32, x1: i32, y0: i32, y1: i32) {
            self.u(nbits, 5);
            self.s(x0, nbits);
            self.s(x1, nbits);
            self.s(y0, nbits);
            self.s(y1, nbits);
        }
        fn matrix_identity(&mut self) {
            self.u(0, 1); // no scale
            self.u(0, 1); // no rotate
            self.u(1, 5); // translate bits = 1
            self.s(0, 1);
            self.s(0, 1);
        }
        fn finish(mut self) -> Vec<u8> {
            self.align();
            let mut out = vec![0u8; self.bits.len() / 8];
            for (i, b) in self.bits.iter().enumerate() {
                if *b {
                    out[i / 8] |= 1 << (7 - (i % 8));
                }
            }
            out
        }
    }

    /// Block 104: a bitmap fill matrix maps texels to twips (`20<<16` = one
    /// pixel per texel).  The inverse must land on texel 0..width for the
    /// shape's own twip corners, not a 1/20 patch in the middle.
    #[test]
    fn fill_inverse_maps_twips_to_texels() {
        let m = Matrix {
            a: 20 << 16,
            b: 0,
            c: 0,
            d: 20 << 16,
            tx: -2560,
            ty: -2560,
        };
        let inv = m.inverse_px().expect("invertible");
        let map = |x: f32, y: f32| {
            (
                inv[0] * x + inv[2] * y + inv[4],
                inv[1] * x + inv[3] * y + inv[5],
            )
        };
        assert_eq!(map(-2560.0, -2560.0), (0.0, 0.0));
        assert_eq!(map(2560.0, 2560.0), (256.0, 256.0));
        assert_eq!(map(0.0, 0.0), (128.0, 128.0));
        // A matrix without translation samples symmetrically.
        let t = Matrix {
            a: 20 << 16,
            b: 0,
            c: 0,
            d: 20 << 16,
            tx: 0,
            ty: 0,
        };
        let inv = t.inverse_px().unwrap();
        assert!((inv[0] * 20.0 - 1.0).abs() < 1e-6, "{inv:?}");
    }

    #[test]
    fn degenerate_payload_is_an_error_not_a_panic() {
        assert!(decode_define_shape(super::super::TAG_DEFINE_SHAPE, &[]).is_err());
        assert!(decode_define_shape(super::super::TAG_DEFINE_SHAPE, &[0; 4]).is_err());
    }
}
