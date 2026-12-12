//! The UI image atlas: the shipped `*__I*.dds` bitmaps, packed for one draw.
//!
//! The retail movies address their artwork by **external file name**
//! (`protohud__I1.dds`, `protomainmenu__I1.dds`, …).  The DLL resolves that
//! name to an archive member — measured: the names live as `DefineExternalImage`
//! tags, and the pixels live in P3D texture banks inside `art.rcf`
//! (`art\hud\fe_ingame.p3d.rz` alone carries 237 of them) — and decodes the
//! DDS.  This module is the second half: one RGBA8 texture that both the GPU
//! path and the offline canvas sample through the same UV rectangles.
//!
//! ## Layout contract
//!
//! * Texel `(0, 0)` is **opaque white** and is what untextured vertices
//!   sample ([`WHITE_UV`]), so one pipeline can draw solid geometry, text and
//!   bitmaps in their real z-order instead of batching by material.
//! * Images are shelf-packed from `(2, 2)` with a **1-px replicated border**
//!   so bilinear filtering never pulls a neighbour's colour in.
//! * The atlas is exactly as tall as the packing needs (not a power of two):
//!   the shipped UI art for every front-end page is ~8.0 M px, so a square
//!   4096² atlas would waste 2× the memory.
//! * An image that does not fit stays out of `entries`; the caller keeps its
//!   placeholder colour and the miss is logged — never silently stretched.
//!
//! Everything here is CPU-only; `prototype-render` uploads `rgba` once.

use std::collections::HashMap;

/// UV of the opaque-white texel every untextured vertex samples.
pub const WHITE_UV: [f32; 2] = [0.0, 0.0];

/// Where one bitmap lives inside the atlas, in normalised UV.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasEntry {
    pub u0: f32,
    pub v0: f32,
    /// `u` span of the image inside the atlas (`u0 + du` is its right edge).
    pub du: f32,
    /// `v` span of the image inside the atlas.
    pub dv: f32,
    /// Source size in texels — a fill's pixel coordinate divides by this.
    pub width: u16,
    pub height: u16,
}

impl AtlasEntry {
    /// Map a bitmap-pixel coordinate (`x`, `y` in texels, may exceed the
    /// image for a tiled fill) to atlas UV.
    pub fn uv(&self, x: f32, y: f32) -> [f32; 2] {
        let u = x / self.width.max(1) as f32;
        let v = y / self.height.max(1) as f32;
        [self.u0 + u * self.du, self.v0 + v * self.dv]
    }

    /// [`uv`](Self::uv) clamped to the image's own rectangle — Flash's
    /// *clipped* bitmap fill.  A fill matrix that runs past the edge repeats
    /// the last texel instead of reading the atlas's neighbouring image
    /// (which is what the GPU would do with an unclamped UV).
    pub fn uv_clamped(&self, x: f32, y: f32) -> [f32; 2] {
        self.uv(
            x.clamp(0.0, self.width.max(1) as f32),
            y.clamp(0.0, self.height.max(1) as f32),
        )
    }
}

/// One packed UI atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageAtlas {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, `width * height * 4`.
    pub rgba: Vec<u8>,
    entries: HashMap<String, AtlasEntry>,
    /// Names that were offered but did not fit.
    pub skipped: Vec<String>,
}

/// One image offered to [`ImageAtlas::pack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasImage {
    /// Archive member name the movie references (`protohud__I1.dds`).
    pub name: String,
    /// Source size in texels — must match `rgba`'s `4 * w * h`.
    pub width: u16,
    pub height: u16,
    /// Row-major RGBA8.
    pub rgba: Vec<u8>,
}

/// Shelf placement of one image, in atlas texels.
#[derive(Debug, Clone, Copy)]
struct Slot {
    index: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Deterministic order: tallest first, then by name.  The same inputs always
/// produce the same UVs (and therefore the same PNG).
fn order(images: &[AtlasImage]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..images.len()).collect();
    order.sort_by(|&a, &b| {
        images[b]
            .height
            .cmp(&images[a].height)
            .then_with(|| images[a].name.cmp(&images[b].name))
    });
    order
}

/// Dry-run the shelf packing: returns the slots that fit and the atlas height.
fn layout(images: &[AtlasImage], max_width: u32) -> (Vec<Slot>, Vec<String>, u32) {
    let max_width = max_width.max(8);
    let (mut pen_x, mut pen_y, mut shelf_h) = (2u32, 2u32, 0u32);
    let mut slots = Vec::new();
    let mut skipped = Vec::new();
    for index in order(images) {
        let img = &images[index];
        let (w, h) = (img.width as u32, img.height as u32);
        if w == 0 || h == 0 || img.rgba.len() < (w * h * 4) as usize {
            skipped.push(img.name.clone());
            continue;
        }
        // 1-px border on every side, plus a 1-texel gutter.
        let bw = w + 2;
        if bw + 4 > max_width {
            skipped.push(img.name.clone());
            continue;
        }
        if pen_x + bw + 1 > max_width {
            pen_x = 2;
            pen_y += shelf_h + 2;
            shelf_h = 0;
        }
        slots.push(Slot { index, x: pen_x + 1, y: pen_y + 1, w, h });
        pen_x += bw + 2;
        shelf_h = shelf_h.max(h);
    }
    (slots, skipped, (pen_y + shelf_h + 2).max(2).div_ceil(4) * 4)
}

impl ImageAtlas {
    /// The 1×1 white atlas used when no artwork resolved.
    pub fn white() -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
            entries: HashMap::new(),
            skipped: Vec::new(),
        }
    }

    /// Pack `images` into an atlas at most `max_width` texels wide.  The
    /// height is the exact packing height (rounded up to a multiple of 4).
    pub fn pack(images: &[AtlasImage], max_width: u32) -> Self {
        let (slots, skipped, height) = layout(images, max_width);
        let width = max_width.max(8);
        let mut atlas = Self {
            width,
            height,
            rgba: vec![255; (width as usize) * (height as usize) * 4],
            entries: HashMap::new(),
            skipped,
        };
        let w = width as usize;
        for slot in &slots {
            let img = &images[slot.index];
            let (iw, ih) = (slot.w as usize, slot.h as usize);
            let (ox, oy) = (slot.x as usize, slot.y as usize);
            let px = &img.rgba;
            // Interior.
            for y in 0..ih {
                let src = y * iw * 4;
                let dst = ((oy + y) * w + ox) * 4;
                atlas.rgba[dst..dst + iw * 4].copy_from_slice(&px[src..src + iw * 4]);
            }
            // 1-px replicated border (bilinear never sees a neighbour).
            for y in 0..ih {
                let left = y * iw * 4;
                let right = (y * iw + iw - 1) * 4;
                let dl = ((oy + y) * w + ox - 1) * 4;
                let dr = ((oy + y) * w + ox + iw) * 4;
                atlas.rgba[dl..dl + 4].copy_from_slice(&px[left..left + 4]);
                atlas.rgba[dr..dr + 4].copy_from_slice(&px[right..right + 4]);
            }
            for x in 0..iw {
                let top = x * 4;
                let bottom = ((ih - 1) * iw + x) * 4;
                let dt = ((oy - 1) * w + ox + x) * 4;
                let db = ((oy + ih) * w + ox + x) * 4;
                atlas.rgba[dt..dt + 4].copy_from_slice(&px[top..top + 4]);
                atlas.rgba[db..db + 4].copy_from_slice(&px[bottom..bottom + 4]);
            }
            for (dx, dy, sx, sy) in [
                (ox - 1, oy - 1, 0usize, 0usize),
                (ox + iw, oy - 1, iw - 1, 0),
                (ox - 1, oy + ih, 0, ih - 1),
                (ox + iw, oy + ih, iw - 1, ih - 1),
            ] {
                let s = (sy * iw + sx) * 4;
                let d = (dy * w + dx) * 4;
                atlas.rgba[d..d + 4].copy_from_slice(&px[s..s + 4]);
            }
            atlas.entries.insert(
                img.name.clone(),
                AtlasEntry {
                    u0: ox as f32 / width as f32,
                    v0: oy as f32 / height as f32,
                    du: iw as f32 / width as f32,
                    dv: ih as f32 / height as f32,
                    width: iw as u16,
                    height: ih as u16,
                },
            );
        }
        atlas
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, name: &str) -> Option<AtlasEntry> {
        self.entries.get(name).copied()
    }

    /// Publish `name` as another name for an image already in the atlas.
    ///
    /// The retail `SharedImageTable` does exactly this: a movie references
    /// `protohud__I101.dds`, whose aliased target is the real chunk
    /// (`protonewpopup__I15.dds`).  Returns `false` when `from` is absent or
    /// `name` is already present, so a real image never loses to an alias.
    pub fn alias(&mut self, name: &str, from: &str) -> bool {
        if self.entries.contains_key(name) {
            return false;
        }
        match self.entries.get(from).copied() {
            Some(e) => {
                self.entries.insert(name.to_string(), e);
                true
            }
            None => false,
        }
    }

    /// Bilinear sample at a normalised atlas coordinate — the space
    /// [`crate::gfx_ui`] vertices carry, for offline proofs of the GPU path.
    /// `WHITE_UV` lands on the opaque-white texel.
    pub fn texel(&self, uv: [f32; 2]) -> [u8; 4] {
        let px = |x: f32, y: f32| -> [u8; 4] {
            let x = x.clamp(0.0, self.width as f32 - 1.0);
            let y = y.clamp(0.0, self.height as f32 - 1.0);
            let i = ((y as usize) * self.width as usize + x as usize) * 4;
            [
                self.rgba[i],
                self.rgba[i + 1],
                self.rgba[i + 2],
                self.rgba[i + 3],
            ]
        };
        let x = uv[0].clamp(0.0, 1.0) * (self.width as f32 - 1.0);
        let y = uv[1].clamp(0.0, 1.0) * (self.height as f32 - 1.0);
        let (fx, fy) = (x.floor(), y.floor());
        let (tx, ty) = (x - fx, y - fy);
        let p00 = px(fx, fy);
        let p10 = px(fx + 1.0, fy);
        let p01 = px(fx, fy + 1.0);
        let p11 = px(fx + 1.0, fy + 1.0);
        let mut out = [0u8; 4];
        for k in 0..4 {
            let a = p00[k] as f32 * (1.0 - tx) + p10[k] as f32 * tx;
            let b = p01[k] as f32 * (1.0 - tx) + p11[k] as f32 * tx;
            out[k] = (a * (1.0 - ty) + b * ty).round().clamp(0.0, 255.0) as u8;
        }
        out
    }

    /// Bilinear sample of one image at bitmap-pixel coordinates.  `None`
    /// when the image is not in the atlas.
    ///
    /// The coordinate is clamped to the entry's own rectangle (not the whole
    /// atlas): a fill matrix that runs past the image edge must repeat its
    /// last texel, never read the neighbouring image's pixels.
    pub fn sample(&self, name: &str, x: f32, y: f32) -> Option<[u8; 4]> {
        let e = self.entry(name)?;
        let w = self.width as usize;
        let x0 = e.u0 * self.width as f32;
        let y0 = e.v0 * self.height as f32;
        let lo = |a: f32, b: f32| a.clamp(0.0, (b - 1.0).max(0.0));
        let x = lo(x, e.width as f32);
        let y = lo(y, e.height as f32);
        let px = |x: f32, y: f32| -> [u8; 4] {
            let ax = (x0 + x - 0.5).clamp(0.0, self.width as f32 - 1.0);
            let ay = (y0 + y - 0.5).clamp(0.0, self.height as f32 - 1.0);
            let i = ((ay as usize) * w + ax as usize) * 4;
            [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
        };
        let fx = x.floor();
        let fy = y.floor();
        let (tx, ty) = (x - fx, y - fy);
        let p00 = px(fx, fy);
        let p10 = px(fx + 1.0, fy);
        let p01 = px(fx, fy + 1.0);
        let p11 = px(fx + 1.0, fy + 1.0);
        let mut out = [0u8; 4];
        for k in 0..4 {
            let a = p00[k] as f32 * (1.0 - tx) + p10[k] as f32 * tx;
            let b = p01[k] as f32 * (1.0 - tx) + p11[k] as f32 * tx;
            out[k] = (a * (1.0 - ty) + b * ty).round().clamp(0.0, 255.0) as u8;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(name: &str, w: u16, h: u16, px: [u8; 4]) -> AtlasImage {
        AtlasImage {
            name: name.to_string(),
            width: w,
            height: h,
            rgba: px.repeat((w as usize) * (h as usize)),
        }
    }

    #[test]
    fn white_atlas_is_one_texel() {
        let a = ImageAtlas::white();
        assert_eq!((a.width, a.height, a.rgba.len()), (1, 1, 4));
        assert_eq!(a.rgba, [255, 255, 255, 255]);
        assert!(a.entry("protohud__I1.dds").is_none());
    }

    #[test]
    fn packing_preserves_pixels_and_uvs() {
        let a = ImageAtlas::pack(
            &[
                img("red", 4, 4, [255, 0, 0, 255]),
                img("blue", 8, 4, [0, 0, 255, 255]),
            ],
            64,
        );
        assert_eq!(a.len(), 2);
        assert_eq!(a.skipped.len(), 0);
        assert_eq!(a.sample("red", 0.0, 0.0), Some([255, 0, 0, 255]));
        assert_eq!(a.sample("blue", 7.0, 3.0), Some([0, 0, 255, 255]));
        let e = a.entry("red").unwrap();
        let uv = e.uv(0.0, 0.0);
        assert!((uv[0] - e.u0).abs() < 1e-6 && (uv[1] - e.v0).abs() < 1e-6);
        let uv = e.uv(4.0, 4.0);
        assert!((uv[0] - (e.u0 + e.du)).abs() < 1e-6);
        assert!((uv[1] - (e.v0 + e.dv)).abs() < 1e-6);
    }

    #[test]
    fn clamped_uv_never_leaves_the_image_rectangle() {
        let a = ImageAtlas::pack(&[img("tile", 8, 4, [7, 8, 9, 255])], 64);
        let e = a.entry("tile").unwrap();
        for (x, y) in [(-40.0, -9.0), (0.0, 0.0), (8.0, 4.0), (99.0, 12.0)] {
            let uv = e.uv_clamped(x, y);
            assert!(uv[0] >= e.u0 - 1e-6 && uv[0] <= e.u0 + e.du + 1e-6, "{uv:?}");
            assert!(uv[1] >= e.v0 - 1e-6 && uv[1] <= e.v0 + e.dv + 1e-6, "{uv:?}");
        }
        assert_eq!(e.uv_clamped(-3.0, -3.0), e.uv(0.0, 0.0));
        assert_eq!(e.uv_clamped(100.0, 100.0), e.uv(8.0, 4.0));
    }

    #[test]
    fn height_is_exactly_what_packing_needs() {
        let a = ImageAtlas::pack(&[img("small", 16, 16, [1, 2, 3, 4])], 256);
        assert_eq!(a.width, 256);
        assert!(a.height >= 18 && a.height <= 24, "height {}", a.height);
        assert_eq!(a.rgba.len(), (a.width * a.height * 4) as usize);
    }

    #[test]
    fn oversized_image_is_skipped_not_stretched() {
        let a = ImageAtlas::pack(&[img("big", 64, 64, [9; 4])], 16);
        assert!(a.is_empty());
        assert_eq!(a.skipped, vec!["big".to_string()]);
    }
}
