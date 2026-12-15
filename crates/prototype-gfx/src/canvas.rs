//! Offline canvas: draw a movie frame to pixels.
//!
//! This exists to *prove* the UI decode end to end without a GPU: it walks
//! a [`Movie`]'s display list, tessellates each shape, applies the
//! placement matrix and colour transform, and writes an RGBA PNG.  The
//! same display list and triangles feed the on-device renderer.
//!
//! ## Bitmap fills
//!
//! The menu and HUD are drawn almost entirely with **bitmap fills**
//! (`protohud__I1.dds`, …).  The pixels are the shipped P3D texture banks
//! inside `art.rcf`; pass an [`ImageAtlas`] built from them and every fill
//! samples its real artwork through the fill matrix's inverse
//! (bitmap pixels → shape twips).  Without an atlas — or for the handful of
//! names the retail install does not ship — a bitmap fill keeps
//! [`BITMAP_PLACEHOLDER`], never a silently stretched neighbour.  Solid
//! fills use their decoded colour; gradients still use the placeholder
//! because no front-end shape in this install uses one.

use std::collections::{BTreeMap, HashMap};

use super::images::ImageAtlas;
use super::movie::{ColorTransform, Movie, PlacedObject};
use super::shape::{FillKind, Matrix};
use super::clip;
use super::tess;

/// Neutral stand-in for a bitmap fill whose external DDS is unavailable.
pub const BITMAP_PLACEHOLDER: [u8; 4] = [88, 94, 102, 255];

/// An RGBA8 image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Row-major RGBA.
    pub rgba: Vec<u8>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    pub fn clear(&mut self, rgb: [u8; 3]) {
        for px in self.rgba.chunks_exact_mut(4) {
            px[0] = rgb[0];
            px[1] = rgb[1];
            px[2] = rgb[2];
            px[3] = 255;
        }
    }

    /// Source-over a colour into one pixel.
    fn blend(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = (y * self.width + x) * 4;
        let a = c[3] as u32;
        if a == 0 {
            return;
        }
        let inv = 255 - a;
        for k in 0..3 {
            self.rgba[i + k] =
                ((c[k] as u32 * a + self.rgba[i + k] as u32 * inv) / 255) as u8;
        }
        self.rgba[i + 3] = 255;
    }

    /// Rasterise one triangle with 2×2 supersampling.
    pub fn fill_triangle(&mut self, t: [[f32; 2]; 3], colour: [u8; 4]) {
        self.fill_triangle_shaded(t, |_, _| colour);
    }

    /// Rasterise one triangle, asking `shade` for the colour at each of the
    /// four sub-samples (2×2 supersampling).  `shade` receives the pixel
    /// centre in canvas pixels; a textured fill interpolates its UVs.
    pub fn fill_triangle_shaded<F>(&mut self, t: [[f32; 2]; 3], shade: F)
    where
        F: Fn(f32, f32) -> [u8; 4],
    {
        let (a, b, c) = (t[0], t[1], t[2]);
        let min_x = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
        let max_x = (a[0].max(b[0]).max(c[0]).ceil() as isize).clamp(0, self.width as isize);
        let min_y = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
        let max_y = (a[1].max(b[1]).max(c[1]).ceil() as isize).clamp(0, self.height as isize);
        if max_x <= min_x as isize || max_y <= min_y as isize {
            return;
        }
        let edge = |p: [f32; 2], q: [f32; 2], x: f32, y: f32| {
            (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0])
        };
        let area = edge(a, b, c[0], c[1]) + edge(b, c, a[0], a[1]) + edge(c, a, b[0], b[1]);
        let positive = area >= 0.0;
        let offsets = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
        for y in min_y..max_y as usize {
            for x in min_x..max_x as usize {
                let mut sum = [0u32; 4];
                let mut hits = 0u32;
                for (ox, oy) in offsets {
                    let px = x as f32 + ox;
                    let py = y as f32 + oy;
                    let w0 = edge(b, c, px, py);
                    let w1 = edge(c, a, px, py);
                    let w2 = edge(a, b, px, py);
                    let inside = if positive {
                        w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
                    } else {
                        w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0
                    };
                    if inside {
                        let c = shade(px, py);
                        for k in 0..4 {
                            sum[k] += c[k] as u32;
                        }
                        hits += 1;
                    }
                }
                if hits > 0 {
                    let mut c = [0u8; 4];
                    for k in 0..3 {
                        c[k] = (sum[k] / hits) as u8;
                    }
                    // Straight alpha: colour comes from the covered samples,
                    // coverage scales alpha (the 2×2 average).
                    c[3] = (sum[3] / 4) as u8;
                    self.blend(x, y, c);
                }
            }
        }
    }

    /// Encode as a PNG (stored deflate blocks; no dependencies).
    pub fn to_png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.height * (1 + self.width * 4));
        for y in 0..self.height {
            raw.push(0u8); // filter: none
            let row = &self.rgba[y * self.width * 4..(y + 1) * self.width * 4];
            raw.extend_from_slice(row);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(self.width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(self.height as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        chunk(&mut out, b"IHDR", &ihdr);
        let mut z = vec![0x78, 0x01]; // zlib header, no preset dict
        let mut i = 0;
        while i < raw.len() {
            let n = (raw.len() - i).min(65535);
            let last = i + n == raw.len();
            z.push(if last { 1 } else { 0 });
            z.extend_from_slice(&(n as u16).to_le_bytes());
            z.extend_from_slice(&(!(n as u16)).to_le_bytes());
            z.extend_from_slice(&raw[i..i + n]);
            i += n;
        }
        z.extend_from_slice(&adler32(&raw).to_be_bytes());
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finish().to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &v in data {
        a = (a + v as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct Crc(u32);

impl Crc {
    fn new() -> Self {
        Crc(0xffff_ffff)
    }
    fn update(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= b as u32;
            for _ in 0..8 {
                let mask = (self.0 & 1).wrapping_neg();
                self.0 = (self.0 >> 1) ^ (0xedb8_8320 & mask);
            }
        }
    }
    fn finish(self) -> u32 {
        self.0 ^ 0xffff_ffff
    }
}

/// Total triangles drawn, for tests and diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub triangles: usize,
    pub objects: usize,
    pub texts: usize,
    /// Shape parts drawn with a real bitmap fill (atlas hit).
    pub textured: usize,
}

/// Which fill colour to use for a style.
fn style_colour(style: &FillKind) -> [u8; 4] {
    match style {
        FillKind::Solid(c) => *c,
        _ => BITMAP_PLACEHOLDER,
    }
}

/// Draw one frame of a movie into a fresh canvas at `scale`.
pub fn render_frame(movie: &Movie, frame: usize, scale: f32) -> (Canvas, Stats) {
    render_frame_with_atlas(movie, frame, scale, &ImageAtlas::white())
}

/// Draw one frame with the shipped UI artwork: every bitmap fill samples
/// `atlas` at the texel its fill matrix maps the vertex to.
pub fn render_frame_with_atlas(
    movie: &Movie,
    frame: usize,
    scale: f32,
    atlas: &ImageAtlas,
) -> (Canvas, Stats) {
    render_frame_with_atlas_overlay(movie, frame, 0, scale, atlas)
}

/// Same as [`render_frame_with_atlas`], but advances the `mcOverlay` child
/// timeline to `overlay` frames (retail ActionScript plays it; the file
/// stops it on frame 0).
pub fn render_frame_with_atlas_overlay(
    movie: &Movie,
    frame: usize,
    overlay: usize,
    scale: f32,
    atlas: &ImageAtlas,
) -> (Canvas, Stats) {
    render_frame_with_atlas_labels(movie, frame, overlay, scale, atlas, &HashMap::new())
}

/// Same as [`render_frame_with_atlas_overlay`], with text overrides keyed by
/// the name of the placement they cover (`mcBtnContinue`,
/// `mcScreenName`, …).  This is the offline mirror of the device path's
/// [`crate::GfxScreen::set_placement_label`], so a menu preview shows the
/// same strings the app assigns.
pub fn render_frame_with_atlas_labels(
    movie: &Movie,
    frame: usize,
    overlay: usize,
    scale: f32,
    atlas: &ImageAtlas,
    labels: &HashMap<String, String>,
) -> (Canvas, Stats) {
    let w = (movie.stage.0 * scale).round().max(1.0) as usize;
    let h = (movie.stage.1 * scale).round().max(1.0) as usize;
    let mut canvas = Canvas::new(w, h);
    canvas.clear(movie.background.unwrap_or([0, 0, 0]));
    let mut stats = Stats::default();
    let objects = movie
        .frames
        .get(frame)
        .or_else(|| movie.frames.last())
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    draw_list(
        movie,
        objects,
        &Matrix::IDENTITY,
        scale,
        &mut canvas,
        &mut stats,
        0,
        frame,
        overlay,
        atlas,
        labels,
        None,
        &ColorTransform::default(),
    );
    (canvas, stats)
}

fn draw_list(
    movie: &Movie,
    objects: &[PlacedObject],
    parent: &Matrix,
    scale: f32,
    canvas: &mut Canvas,
    stats: &mut Stats,
    depth: usize,
    time: usize,
    overlay_time: usize,
    atlas: &ImageAtlas,
    labels: &HashMap<String, String>,
    inherited: Option<&str>,
    color: &ColorTransform,
) {
    if depth > 8 {
        return;
    }
    // Active `ClipDepth` mask: rectangle in canvas pixels plus the depth at
    // which the mask stops applying.  The mask object itself is a stencil
    // and is never painted.
    let mut mask: Option<([f32; 4], u16)> = None;
    for obj in objects {
        if let Some((_, cd)) = mask {
            if obj.depth >= cd {
                mask = None;
            }
        }
        stats.objects += 1;
        let world = obj.matrix.concat(parent);
        // Flash composes nested CXFORMs: an invisible sprite hides every
        // child it draws.  The shipped HUD relies on it (see
        // `ColorTransform::compose`), so the transform is carried down.
        let world_color = obj.color.compose(color);
        if let Some(cd) = obj.clip_depth {
            let r = super::character_bounds(movie, obj.character, &world, time, depth + 1)
                .map(|b| [b[0] * scale, b[1] * scale, b[2] * scale, b[3] * scale]);
            mask = match (r, mask) {
                (Some(r), Some((old, _))) => Some((clip::intersect(r, old), cd)),
                (Some(r), None) => Some((r, cd)),
                (None, _) => None,
            };
            continue;
        }
        let clip_rect = mask.map(|(r, _)| r);
        // A named placement carries its own label; a row's label is
        // inherited by everything the button sprite draws.
        let label = obj
            .name
            .as_deref()
            .and_then(|n| labels.get(n))
            .map(String::as_str)
            .or(inherited);
        if let Some(shape) = movie.shapes.get(&obj.character) {
            for part in tess::shape_mesh_with_strokes(shape) {
                let mut colour = style_colour(&part.style);
                colour = world_color.apply(colour);
                if colour[3] == 0 {
                    continue;
                }
                // Bitmap fill: the matrix maps bitmap pixels -> shape twips,
                // so its inverse maps each vertex to the texel it samples.
                // The DDS's own pixel is 20 twips wide, like every shape unit.
                let texture = match &part.style {
                    FillKind::Bitmap { bitmap_id, matrix } => {
                        let file = movie.images.get(bitmap_id).map(|i| i.file.as_str());
                        let entry = file.and_then(|f| atlas.entry(f));
                        let inv = matrix.inverse_px();
                        match (file, entry, inv) {
                            (Some(file), Some(_), Some(m)) => Some((file.to_string(), m)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some((name, inv)) = texture {
                    // The full CXFORM, not just the multiplier: GFx is
                    // `texel * mul / 256 + add`, and Flash's "Tint 100%"
                    // (mul 0, colour in add) is everywhere in the shipped
                    // menus.  Folding the transform into one tint byte would
                    // turn those bands black.
                    stats.textured += 1;
                    for tri in &part.triangles {
                        let mut t = [[0.0f32; 2]; 3];
                        let mut uv = [[0.0f32; 2]; 3];
                        for (k, p) in tri.iter().enumerate() {
                            let (x, y) = (p[0].round() as i32, p[1].round() as i32);
                            let (wx, wy) = world.apply(x, y);
                            t[k] = [wx as f32 / 20.0 * scale, wy as f32 / 20.0 * scale];
                            let bx = inv[0] * x as f32 + inv[2] * y as f32 + inv[4];
                            let by = inv[1] * x as f32 + inv[3] * y as f32 + inv[5];
                            // `inverse_px` lands in bitmap pixels, the same
                            // space `AtlasEntry::uv` consumes.
                            uv[k] = [bx, by];
                        }
                        for (t, uv) in clip_triangle(t, uv, clip_rect) {
                            canvas.fill_triangle_shaded(t, |px, py| {
                                let (l0, l1, l2) = barycentric(t, px, py);
                                let u = l0 * uv[0][0] + l1 * uv[1][0] + l2 * uv[2][0];
                                let v = l0 * uv[0][1] + l1 * uv[1][1] + l2 * uv[2][1];
                                let texel =
                                    atlas.sample(&name, u, v).unwrap_or(BITMAP_PLACEHOLDER);
                                modulate_bias(texel, &world_color)
                            });
                            stats.triangles += 1;
                        }
                    }
                    continue;
                }
                for tri in &part.triangles {
                    let mut t = [[0.0f32; 2]; 3];
                    for (k, p) in tri.iter().enumerate() {
                        let (x, y) = (p[0].round() as i32, p[1].round() as i32);
                        let (wx, wy) = world.apply(x, y);
                        t[k] = [wx as f32 / 20.0 * scale, wy as f32 / 20.0 * scale];
                    }
                    for (t, _uv) in clip_triangle(t, [[0.0; 2]; 3], clip_rect) {
                        canvas.fill_triangle(t, colour);
                        stats.triangles += 1;
                    }
                }
            }
        } else if movie.sprites.contains_key(&obj.character) {
            let t = if obj.name.as_deref() == Some("mcOverlay") {
                overlay_time
            } else {
                time
            };
            if let Some(frame) = movie.sprite_frame_at(obj.character, t) {
                draw_list(
                    movie, frame, &world, scale, canvas, stats, depth + 1, time, overlay_time,
                    atlas, labels, label, &world_color,
                );
            }
        } else if let Some(field) = movie.texts.get(&obj.character) {
            stats.texts += 1;
            // A label override names the placement that owns the field.
            let override_field;
            let field = match label {
                Some(html) => {
                    override_field = crate::EditText {
                        html: html.to_string(),
                        ..field.clone()
                    };
                    &override_field
                }
                None => field,
            };
            // Glyph outlines are already in the field's own twips, so they
            // take the same placement matrix as a shape.
            for (tris, colour) in super::text::tessellate(field, movie) {
                let colour = world_color.apply(colour);
                if colour[3] == 0 {
                    continue;
                }
                for tri in &tris {
                    let mut t = [[0.0f32; 2]; 3];
                    for (k, p) in tri.iter().enumerate() {
                        let (x, y) = (p[0].round() as i32, p[1].round() as i32);
                        let (wx, wy) = world.apply(x, y);
                        t[k] = [wx as f32 / 20.0 * scale, wy as f32 / 20.0 * scale];
                    }
                    for (t, _uv) in clip_triangle(t, [[0.0; 2]; 3], clip_rect) {
                        canvas.fill_triangle(t, colour);
                        stats.triangles += 1;
                    }
                }
            }
        }
    }
}

/// Clip one triangle (with per-vertex UV) to `rect`, returning a triangle
/// fan that keeps the interpolated UVs across the cut edge.
fn clip_triangle(
    t: [[f32; 2]; 3],
    uv: [[f32; 2]; 3],
    rect: Option<[f32; 4]>,
) -> Vec<([[f32; 2]; 3], [[f32; 2]; 3])> {
    let Some(r) = rect else {
        return vec![(t, uv)];
    };
    let poly = [(t[0], uv[0]), (t[1], uv[1]), (t[2], uv[2])];
    let out = clip::rect(&poly, r);
    let mut fan = Vec::with_capacity(out.len().saturating_sub(2));
    for k in 1..out.len().saturating_sub(1) {
        fan.push((
            [out[0].0, out[k].0, out[k + 1].0],
            [out[0].1, out[k].1, out[k + 1].1],
        ));
    }
    fan
}

/// Barycentric weights of `p` inside triangle `t` (sum = 1).
fn barycentric(t: [[f32; 2]; 3], x: f32, y: f32) -> (f32, f32, f32) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    if d.abs() < 1e-12 {
        return (1.0, 0.0, 0.0);
    }
    let l0 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / d;
    let l1 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / d;
    (l0, l1, 1.0 - l0 - l1)
}

/// The GFx colour transform applied per texel:
/// `out = texel * mul / 256 + add`.
///
/// Dropping the `add` term is not harmless: Flash's "Tint 100%" is
/// `mul = 0` with the colour in `add`, so a modulate-only path draws the
/// shipped red highlight bands (4x4 black bitmaps + a red bias) black.
///
/// [EVIDENCE: `protolist.gfx` `protoslider` frame 1, depth 1 on
/// `protolist__I11.dds` → `storage__I6.dds` (4x4 black), `mul=[0,0,0]
/// add=[200,0,0]`; retail `audio menu.jpg` MUSIC row is a red band]
fn modulate_bias(texel: [u8; 4], bias: &ColorTransform) -> [u8; 4] {
    let f = |i: usize| -> u8 {
        let v = (texel[i] as i32 * bias.mul[i] as i32) / 256 + bias.add[i] as i32;
        v.clamp(0, 255) as u8
    };
    [f(0), f(1), f(2), f(3)]
}


/// Number of coloured pixels, for proofs.
pub fn covered_pixels(canvas: &Canvas, background: [u8; 3]) -> usize {
    canvas
        .rgba
        .chunks_exact(4)
        .filter(|p| p[0] != background[0] || p[1] != background[1] || p[2] != background[2])
        .count()
}

/// Sort a display list by depth, the order Flash draws it.
pub fn by_depth(objects: &[PlacedObject]) -> BTreeMap<u16, &PlacedObject> {
    objects.iter().map(|o| (o.depth, o)).collect()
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

    /// Resolve `ImportAssets2` URLs (`protocontrols.swf`) to the sibling
    /// `.gfx` member we extracted from the same archive.
    fn load_with_imports(name: &str) -> Movie {
        let data = fixture(name);
        let mut m = Movie::parse(&data).expect("parse");
        let linked = m.link_imports(|url| {
            let base = url.strip_suffix(".swf")?;
            let bytes = std::fs::read(format!(
                "{}/../prototype-p3d/tests/fixtures/{base}.gfx",
                env!("CARGO_MANIFEST_DIR")
            ))
            .ok()?;
            Movie::parse(&bytes).ok()
        });
        assert!(linked >= 2, "{name}: linked {linked}");
        // The labels are `DefineEditText` using the engine-wide font library;
        // without it the glyphs have no outlines and the rows paint nothing.
        // This is the same merge `gfx_ui::GfxScreen::load` does on device.
        let lib = fixture("fonts_latin.gfx");
        let lib = Movie::parse(&lib).expect("parse fonts_latin");
        let fonts = m.merge_font_library(&lib);
        assert!(fonts >= 3, "{name}: {fonts} library fonts");
        m
    }

    #[test]
    fn main_menu_renders_the_button_column() {
        let m = load_with_imports("protomainmenu.gfx");
        // Frame 0 has the menu panel but every button's colour transform is
        // still `alpha = 0`; the shipped movie fades them in by frame 27 and
        // its own `stop()` holds frame 41 (measured, see `Movie::stop_frame`).
        assert_eq!(m.frames[0].len(), 8);
        assert_eq!(m.stop_frame, Some(41));
        let (canvas, stats) = render_frame(&m, m.playhead(1e6), 0.5); // 640x360
        assert_eq!((canvas.width, canvas.height), (640, 360));
        assert!(stats.triangles >= 20, "{stats:?}");
        let bg = [0, 0, 0];
        let lit = covered_pixels(&canvas, bg);
        assert!(lit > 5000, "{lit} lit pixels");

        // The six buttons sit at x = 275.85 px and y = 244.25..389.75 px in
        // the 1280x720 stage (29.1 px pitch); at 0.5 scale that is x ~ 138,
        // y 122.1..194.9.
        for y in [122usize, 137, 151, 166, 180, 195] {
            let mut hits = 0;
            for yy in y.saturating_sub(2)..(y + 3).min(canvas.height) {
                for x in 130..200 {
                    let p = canvas.pixel(x, yy);
                    if p[..3] != bg {
                        hits += 1;
                    }
                }
            }
            assert!(hits > 50, "button band at y={y} painted {hits} px");
        }
    }

    #[test]
    fn hud_frame_zero_covers_the_stage() {
        // The device links the HUD's `ImportAssets2` siblings before it
        // draws: most of the file's geometry lives in the imported
        // `buttonhint`/`stdoverlay` movies (measured: 100 triangles raw vs
        // 93,660 linked).  Rendering the raw parse would test a build the
        // game never runs.
        let m = load_with_imports("protohud.gfx");
        let (canvas, stats) = render_frame(&m, 0, 0.5);
        assert!(stats.objects > 100, "{stats:?}");
        assert!(stats.triangles > 10_000, "{stats:?}");
        let lit = covered_pixels(&canvas, m.background.unwrap_or([0, 0, 0]));
        assert!(lit > 20_000, "{lit} lit pixels");
    }

    #[test]
    fn png_starts_with_the_signature() {
        let mut c = Canvas::new(4, 3);
        c.clear([10, 20, 30]);
        let png = c.to_png();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..pnge(png.len())], b"IEND");
    }

    fn pnge(n: usize) -> usize {
        n - 4
    }
}
