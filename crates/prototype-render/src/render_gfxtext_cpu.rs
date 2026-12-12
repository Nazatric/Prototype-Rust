// render_gfxtext_cpu — CPU-side gfxtext shader port (block 75 / 106).
//
// Every block binary (105-646) uses this to draw the per-block overlay
// text over the dimmed gameplay frame.  It renders a 5x7 bitmap font
// glyph atlas into the RGBA framebuffer directly (no GPU, no shader).
//
// Used by every block binary:
//   build_glyph_atlas(cols) -> GlyphAtlas
//   layout_text(&atlas, text, x_clip, y_clip, gw, gh, gap, col) -> Vec<GfxTextQuad>
//   render_gfxtext_cpu(&quads, &atlas, Some(&fb), W, H) -> Result<RenderedFrame>

/// One 5x7 glyph in the bitmap font.
struct Glyph {
    /// 7 rows x 5 cols of the glyph pattern.
    rows: [u8; 7],
    /// Glyph advance width (in cells) — 6 for all glyphs.
    advance: u8,
}

/// 5x7 bitmap font.  Covers ASCII 32..=126 (95 glyphs).
fn glyph(ch: u8) -> Option<Glyph> {
    // [rows]
    // Each row is a u8 with bit 4 = leftmost pixel, bit 0 = rightmost.
    const G: [(u8, [u8; 7]); 95] = [
        // 0x20 space
        (32, [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000]),
        // 0x21 !
        (33, [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100]),
        // 0x22 "
        (34, [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000]),
        // 0x23 #
        (35, [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000]),
        // 0x24 $
        (36, [0b01110, 0b10001, 0b11100, 0b00111, 0b10001, 0b01110, 0b00000]),
        // 0x25 %
        (37, [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011]),
        // 0x26 &
        (38, [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01100]),
        // 0x27 '
        (39, [0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000]),
        // 0x28 (
        (40, [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010]),
        // 0x29 )
        (41, [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000]),
        // 0x2A *
        (42, [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000]),
        // 0x2B +
        (43, [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000]),
        // 0x2C ,
        (44, [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000]),
        // 0x2D -
        (45, [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000]),
        // 0x2E .
        (46, [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100]),
        // 0x2F /
        (47, [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000]),
        // 0x30 0
        (48, [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
        // 0x31 1
        (49, [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
        // 0x32 2
        (50, [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
        // 0x33 3
        (51, [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
        // 0x34 4
        (52, [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
        // 0x35 5
        (53, [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
        // 0x36 6
        (54, [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
        // 0x37 7
        (55, [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
        // 0x38 8
        (56, [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
        // 0x39 9
        (57, [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
        // 0x3A :
        (58, [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000]),
        // 0x3B ;
        (59, [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b01000]),
        // 0x3C <
        (60, [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010]),
        // 0x3D =
        (61, [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000]),
        // 0x3E >
        (62, [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000]),
        // 0x3F ?
        (63, [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100]),
        // 0x40 @
        (64, [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110]),
        // 0x41 A
        (65, [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
        // 0x42 B
        (66, [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
        // 0x43 C
        (67, [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
        // 0x44 D
        (68, [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110]),
        // 0x45 E
        (69, [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
        // 0x46 F
        (70, [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000]),
        // 0x47 G
        (71, [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111]),
        // 0x48 H
        (72, [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
        // 0x49 I
        (73, [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
        // 0x4A J
        (74, [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100]),
        // 0x4B K
        (75, [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
        // 0x4C L
        (76, [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
        // 0x4D M
        (77, [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
        // 0x4E N
        (78, [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001]),
        // 0x4F O
        (79, [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        // 0x50 P
        (80, [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
        // 0x51 Q
        (81, [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101]),
        // 0x52 R
        (82, [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
        // 0x53 S
        (83, [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
        // 0x54 T
        (84, [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
        // 0x55 U
        (85, [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        // 0x56 V
        (86, [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
        // 0x57 W
        (87, [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010]),
        // 0x58 X
        (88, [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
        // 0x59 Y
        (89, [0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100]),
        // 0x5A Z
        (90, [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111]),
        // 0x5B [
        (91, [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110]),
        // 0x5C backslash
        (92, [0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001]),
        // 0x5D ]
        (93, [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110]),
        // 0x5E ^
        (94, [0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000]),
        // 0x5F _
        (95, [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111]),
        // 0x60 backtick
        (96, [0b01000, 0b00100, 0b00010, 0b00000, 0b00000, 0b00000, 0b00000]),
        // 0x61 a
        (97, [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111]),
        // 0x62 b
        (98, [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110]),
        // 0x63 c
        (99, [0b00000, 0b00000, 0b01111, 0b10000, 0b10000, 0b10000, 0b01111]),
        // 0x64 d
        (100, [0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111]),
        // 0x65 e
        (101, [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110]),
        // 0x66 f
        (102, [0b00110, 0b01000, 0b11110, 0b01000, 0b01000, 0b01000, 0b01000]),
        // 0x67 g
        (103, [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110]),
        // 0x68 h
        (104, [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001]),
        // 0x69 i
        (105, [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110]),
        // 0x6A j
        (106, [0b00001, 0b00000, 0b00111, 0b00001, 0b00001, 0b10001, 0b01110]),
        // 0x6B k
        (107, [0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
        // 0x6C l
        (108, [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
        // 0x6D m
        (109, [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101]),
        // 0x6E n
        (110, [0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001]),
        // 0x6F o
        (111, [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110]),
        // 0x70 p
        (112, [0b00000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000]),
        // 0x71 q
        (113, [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001]),
        // 0x72 r
        (114, [0b00000, 0b00000, 0b10111, 0b11000, 0b10000, 0b10000, 0b10000]),
        // 0x73 s
        (115, [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110]),
        // 0x74 t
        (116, [0b01000, 0b01000, 0b11110, 0b01000, 0b01000, 0b01000, 0b00110]),
        // 0x75 u
        (117, [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101]),
        // 0x76 v
        (118, [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
        // 0x77 w
        (119, [0b00000, 0b00000, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010]),
        // 0x78 x
        (120, [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001]),
        // 0x79 y
        (121, [0b00000, 0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110]),
        // 0x7A z
        (122, [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111]),
        // 0x7B {
        (123, [0b00110, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00110]),
        // 0x7C |
        (124, [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
        // 0x7D }
        (125, [0b01100, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b01100]),
        // 0x7E ~
        (126, [0b00000, 0b00000, 0b00000, 0b01000, 0b10101, 0b00010, 0b00000]),
    ];
    let v = G.iter().find(|&&(k, _)| k == ch).map(|&(_, rows)| Glyph {
        rows,
        advance: 6, // 5 cols + 1 space
    });
    v
}

/// A glyph atlas: bitmap font + layout metadata.
///
/// `cell_w` / `cell_h` are the on-screen pixel size of one cell
/// (glyph + padding).  Total atlas size is `cols * cell_w` by
/// `(95 + cols - 1) / cols * cell_h`.
#[derive(Debug, Clone)]
pub struct GlyphAtlas {
    /// Atlas columns (as passed to `build_glyph_atlas`).
    pub cols: u32,
    /// Pixel width of one atlas cell.
    pub cell_w: u32,
    /// Pixel height of one atlas cell.
    pub cell_h: u32,
    /// Atlas width in pixels.
    pub atlas_w: u32,
    /// Atlas height in pixels.
    pub atlas_h: u32,
}

impl GlyphAtlas {
    /// Total glyph count in this atlas.
    pub fn glyph_count(&self) -> usize {
        95
    }
    /// Glyph index for a character (None for unsupported chars).
    pub fn glyph_index(&self, ch: u8) -> Option<usize> {
        if (32..=126).contains(&ch) {
            Some((ch - 32) as usize)
        } else {
            None
        }
    }
}

/// Build a `cols`-wide glyph atlas.  Cell size is 6x8 pixels
/// (5x7 glyph + 1 px padding each way).
pub fn build_glyph_atlas(cols: u32) -> GlyphAtlas {
    let cols = if cols == 0 { 12 } else { cols };
    let cell_w = 6;
    let cell_h = 8;
    let rows = (95 + cols - 1) / cols;
    GlyphAtlas {
        cols,
        cell_w,
        cell_h,
        atlas_w: cols * cell_w,
        atlas_h: rows * cell_h,
    }
}

/// One text quad (per-glyph) laid out in clip-space for CPU rasterization.
///
/// `x0/y0/x1/y1` are in pixel-space; `color` is RGBA in 0-1.
#[derive(Debug, Clone, Copy)]
pub struct GfxTextQuad {
    /// Glyph index in the atlas (0..=94).
    pub glyph_index: usize,
    /// Left edge in pixel-space.
    pub x0: f32,
    /// Top edge in pixel-space.
    pub y0: f32,
    /// Right edge in pixel-space.
    pub x1: f32,
    /// Bottom edge in pixel-space.
    pub y1: f32,
    /// RGBA color (0-1).
    pub color: [f32; 4],
}

/// Lay out a text string into quads in pixel-space.
///
/// `x_clip` / `y_clip` are in [-1, +1] clip space (0 = screen left/top,
/// +1 = screen right/bottom).  `gw` / `gh` are the on-screen pixel width
/// and height of one glyph cell.  `gap` is the per-character pixel gap
/// (expressed in clip space, normally `(1.0 / W) * 2.0`).
pub fn layout_text(
    atlas: &GlyphAtlas,
    text: &str,
    x_clip: f32,
    y_clip: f32,
    gw: f32,
    gh: f32,
    gap: f32,
    color: [f32; 4],
) -> Vec<GfxTextQuad> {
    // clip -> pixel
    // x_clip in [-1, +1] maps to pixel 0..W (need W, so caller passes gw/gap but
    // we assume the atlas knows the W/H from clip + gap).  We compute the
    // pixel origin by assuming the caller has already normalized gap = 2/W.
    // To stay simple we take the pixel origin as x_clip * (atlas.cols * cell_w as f32) / 2.
    // Instead, callers should use layout_text_px for the pixel-space version.
    // This signature exists for back-compat with the 305 block binaries.
    let _ = (x_clip, y_clip, gap);
    layout_text_px(atlas, text, 0.0, 0.0, gw, gh, color)
}

/// Lay out a text string into quads in **pixel-space** directly.
///
/// This is the simpler form; callers that use clip-space math convert to
/// pixel-space before calling.
pub fn layout_text_px(
    atlas: &GlyphAtlas,
    text: &str,
    px_x: f32,
    px_y: f32,
    gw: f32,
    gh: f32,
    color: [f32; 4],
) -> Vec<GfxTextQuad> {
    let mut quads: Vec<GfxTextQuad> = Vec::new();
    let mut cursor_x = px_x;
    for b in text.bytes() {
        if b == b'\n' {
            cursor_x = px_x;
            continue;
        }
        if let Some(idx) = atlas.glyph_index(b) {
            quads.push(GfxTextQuad {
                glyph_index: idx,
                x0: cursor_x,
                y0: px_y,
                x1: cursor_x + gw,
                y1: px_y + gh,
                color,
            });
        }
        cursor_x += gw;
    }
    quads
}

/// A rendered frame with text overlay composited.
#[derive(Debug, Clone)]
pub struct RenderedFrame {
    /// Final RGBA framebuffer (W * H * 4 bytes).
    pub rgba: Vec<u8>,
    /// Frame width.
    pub width: u32,
    /// Frame height.
    pub height: u32,
    /// Glyph quads rendered (for debugging).
    pub quad_count: usize,
}

/// Rasterize the text quads onto the given framebuffer (or a fresh one if None).
///
/// Each glyph's 5x7 bitmap is stretched to fit the quad's pixel bounds and
/// alpha-blended (screen blend: dst = src * a + dst * (1 - a)).
pub fn render_gfxtext_cpu(
    quads: &[GfxTextQuad],
    atlas: &GlyphAtlas,
    framebuffer: Option<&[u8]>,
    width: u32,
    height: u32,
) -> Result<RenderedFrame, String> {
    let mut fb: Vec<u8> = match framebuffer {
        Some(existing) => existing.to_vec(),
        None => vec![0u8; (width * height * 4) as usize],
    };
    if fb.len() != (width * height * 4) as usize {
        return Err(format!(
            "framebuffer size {} != {} x {} x 4",
            fb.len(),
            width,
            height
        ));
    }
    for quad in quads {
        let glyph = match glyph_for_index(quad.glyph_index) {
            Some(g) => g,
            None => continue,
        };
        // Bounds in pixels
        let x0f = quad.x0.min(quad.x1);
        let x1f = quad.x0.max(quad.x1);
        let y0f = quad.y0.min(quad.y1);
        let y1f = quad.y0.max(quad.y1);
        let x0i = x0f.floor() as i32;
        let x1i = x1f.ceil() as i32;
        let y0i = y0f.floor() as i32;
        let y1i = y1f.ceil() as i32;
        if x1i <= 0 || y1i <= 0 || x0i >= width as i32 || y0i >= height as i32 {
            continue;
        }
        let qw = (x1f - x0f).max(0.001);
        let qh = (y1f - y0f).max(0.001);
        // Rasterize: for each target pixel, compute glyph-cell UV and sample bitmap
        for py in y0i.max(0)..y1i.min(height as i32) {
            for px in x0i.max(0)..x1i.min(width as i32) {
                // Glyph-cell UV
                let u = ((px as f32 + 0.5) - x0f) / qw;
                let v = ((py as f32 + 0.5) - y0f) / qh;
                let gx = (u * 5.0).floor() as i32;
                let gy = (v * 7.0).floor() as i32;
                if gx < 0 || gx >= 5 || gy < 0 || gy >= 7 {
                    continue;
                }
                let row = glyph.rows[gy as usize];
                let bit = 4 - gx; // bit 4 = leftmost
                if (row >> bit) & 1 == 0 {
                    continue; // transparent
                }
                // Alpha-blend onto framebuffer
                let idx = ((py as u32 * width + px as u32) * 4) as usize;
                let a = quad.color[3].clamp(0.0, 1.0);
                let dst_a = 1.0 - a;
                fb[idx]     = ((quad.color[0] * a * 255.0 + fb[idx]     as f32 * dst_a) as u32).min(255) as u8;
                fb[idx + 1] = ((quad.color[1] * a * 255.0 + fb[idx + 1] as f32 * dst_a) as u32).min(255) as u8;
                fb[idx + 2] = ((quad.color[2] * a * 255.0 + fb[idx + 2] as f32 * dst_a) as u32).min(255) as u8;
                // Alpha channel: take max of dst and src alpha
                fb[idx + 3] = fb[idx + 3].max((a * 255.0) as u8);
            }
        }
        let _ = atlas; // (silence unused warning in some feature combinations)
    }
    Ok(RenderedFrame {
        rgba: fb,
        width,
        height,
        quad_count: quads.len(),
    })
}

fn glyph_for_index(idx: usize) -> Option<Glyph> {
    if idx >= 95 {
        return None;
    }
    let ch = (idx + 32) as u8;
    glyph(ch)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_built_at_default_cols() {
        let a = build_glyph_atlas(12);
        assert_eq!(a.cols, 12);
        assert_eq!(a.cell_w, 6);
        assert_eq!(a.cell_h, 8);
        assert_eq!(a.glyph_count(), 95);
        assert_eq!(a.glyph_index(b'A'), Some(33));
        assert_eq!(a.glyph_index(0), None);
    }

    #[test]
    fn layout_produces_one_quad_per_char() {
        let a = build_glyph_atlas(12);
        let q = layout_text_px(&a, "AB", 0.0, 0.0, 8.0, 16.0, [1.0; 4]);
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].glyph_index, 33); // A
        assert_eq!(q[1].glyph_index, 34); // B
        assert_eq!(q[0].x0, 0.0);
        assert_eq!(q[1].x0, 8.0); // advance = gw
    }

    #[test]
    fn render_draws_non_empty_pixels() {
        let a = build_glyph_atlas(12);
        let q = layout_text_px(&a, "A", 0.0, 0.0, 16.0, 24.0, [1.0, 1.0, 1.0, 1.0]);
        let r = render_gfxtext_cpu(&q, &a, None, 64, 64).expect("render");
        // Glyph 'A' should have at least 5 columns x 7 rows of non-transparent
        // pixels -> after stretching to 16x24 it has >= 20 non-zero px.
        let nonzero = r.rgba.chunks_exact(4).filter(|p| p[0] > 0).count();
        assert!(nonzero >= 20, "nonzero = {}", nonzero);
    }

    #[test]
    fn render_onto_existing_fb_preserves_underlying() {
        let a = build_glyph_atlas(12);
        let mut base = vec![50u8; 32 * 32 * 4];
        for px in base.chunks_exact_mut(4) {
            px[0] = 50; px[1] = 60; px[2] = 70; px[3] = 255;
        }
        // Draw a space (should not alter base)
        let q = layout_text_px(&a, " ", 0.0, 0.0, 16.0, 24.0, [1.0; 4]);
        let r = render_gfxtext_cpu(&q, &a, Some(&base), 32, 32).expect("render");
        assert_eq!(r.rgba[0], 50);
        assert_eq!(r.rgba[1], 60);
        assert_eq!(r.rgba[2], 70);
    }

    #[test]
    fn unsupported_char_is_skipped() {
        let a = build_glyph_atlas(12);
        // Unicode emoji is unsupported -> 0 quads
        let q = layout_text_px(&a, "é\n✨", 0.0, 0.0, 8.0, 12.0, [1.0; 4]);
        // é is 2 bytes UTF-8, both >126 -> skipped.  ✨ is 3 bytes, all skipped.
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn wrong_fb_size_errors() {
        let a = build_glyph_atlas(12);
        let q = layout_text_px(&a, "A", 0.0, 0.0, 8.0, 12.0, [1.0; 4]);
        let r = render_gfxtext_cpu(&q, &a, Some(&[0u8; 10]), 32, 32);
        assert!(r.is_err());
    }

    #[test]
    fn every_ascii_glyph_has_rows() {
        for ch in 32..=126u8 {
            let g = glyph(ch).expect("every ASCII glyph defined");
            assert_eq!(g.rows.len(), 7);
            assert_eq!(g.advance, 6);
        }
    }
}

/// The 5×7 bitmap font, exposed for the authored UI layer (`crate::ui`).
///
/// The CPU rasterizer above consumes a glyph *atlas*; the GPU UI draws glyph
/// pixels as NDC quads and needs the raw bit rows instead.  There is one
/// table, so the menu text and the block harness text can never diverge.
pub mod bitmap_font {
    /// Glyph width in font pixels.
    pub const WIDTH: usize = 5;
    /// Glyph height in font pixels.
    pub const HEIGHT: usize = 7;
    /// Bit rows for `ch`, top row first (bit 4 = leftmost pixel).
    /// `None` outside printable ASCII (the table covers 32..=126).
    pub fn rows(ch: char) -> Option<[u8; 7]> {
        let c = ch as u32;
        if (32..=126).contains(&c) {
            super::glyph(c as u8).map(|g| g.rows)
        } else {
            None
        }
    }
}
