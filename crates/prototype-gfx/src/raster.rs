//! Scanline rasterization for decoded glyph outlines.
//!
//! This is deliberately dependency-free: contours are flattened to
//! polylines (16 segments per quadratic), mapped uniformly into a
//! bitmap (font coordinates use the same y-down axis as SWF shapes),
//! and filled with the even-odd rule.  It exists so the D1 glyph tables
//! are not just metadata: the tests below turn real `PrototypeBodyPC`
//! outlines into pixels and check them.

use super::{Contour, Segment};

/// A one-channel coverage bitmap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    /// Row-major coverage, 0 = empty, 255 = fully inside.
    pub coverage: Vec<u8>,
}

impl Bitmap {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            coverage: vec![0; width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.coverage[y * self.width + x]
    }

    pub fn set(&mut self, x: usize, y: usize) {
        self.coverage[y * self.width + x] = 255;
    }

    /// Number of set pixels.
    pub fn covered(&self) -> usize {
        self.coverage.iter().filter(|&&c| c != 0).count()
    }

    /// Bounding box of set pixels as `(x0, y0, x1, y1)`, exclusive end.
    pub fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let mut b: Option<(usize, usize, usize, usize)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x, y) != 0 {
                    b = Some(match b {
                        None => (x, y, x + 1, y + 1),
                        Some((x0, y0, x1, y1)) => {
                            (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
                        }
                    });
                }
            }
        }
        b
    }

    /// Rows of on/off runs, useful for asserting counters and holes.
    pub fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = None;
        for x in 0..self.width {
            let on = self.get(x, y) != 0;
            match (on, start) {
                (true, None) => start = Some(x),
                (false, Some(s)) => {
                    out.push((s, x));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            out.push((s, self.width));
        }
        out
    }
}

/// Flatten one contour into a closed polyline.
pub fn flatten_contour(contour: &Contour, steps: usize) -> Vec<(f64, f64)> {
    let steps = steps.max(2);
    let mut pts = vec![(contour.start.x as f64, contour.start.y as f64)];
    let mut cur = (contour.start.x as f64, contour.start.y as f64);
    for seg in &contour.segments {
        match *seg {
            Segment::Line { to } => {
                cur = (to.x as f64, to.y as f64);
                pts.push(cur);
            }
            Segment::Quad { control, to } => {
                let p0 = cur;
                let p1 = (control.x as f64, control.y as f64);
                let p2 = (to.x as f64, to.y as f64);
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let mt = 1.0 - t;
                    let x = mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0;
                    let y = mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1;
                    pts.push((x, y));
                }
                cur = p2;
            }
        }
    }
    pts
}

/// Rasterize contours with an explicit transform: font units are
/// multiplied by `scale` and translated by `(origin_x, origin_y)`.
/// This is the text-layout entry point (the y axis already grows down
/// in GFX shapes, so ascenders have negative y).
pub fn rasterize_placed(
    contours: &[Contour],
    width: usize,
    height: usize,
    scale: f64,
    origin_x: f64,
    origin_y: f64,
) -> Bitmap {
    let polys: Vec<Vec<(f64, f64)>> = contours
        .iter()
        .map(|c| flatten_contour(c, 16))
        .filter(|p| p.len() >= 2)
        .map(|p| {
            p.into_iter()
                .map(|(x, y)| (x * scale + origin_x, y * scale + origin_y))
                .collect()
        })
        .collect();
    fill_polys(&polys, width, height)
}

/// Rasterize contours into `width × height`, scaling the outline to fit
/// with a two-pixel margin (font coordinates already use the SWF
/// y-down axis, so no flip is applied).
pub fn rasterize(contours: &[Contour], width: usize, height: usize) -> Bitmap {
    let mut polys: Vec<Vec<(f64, f64)>> = contours
        .iter()
        .map(|c| flatten_contour(c, 16))
        .filter(|p| p.len() >= 2)
        .collect();
    if polys.is_empty() || width == 0 || height == 0 {
        return Bitmap::new(width, height);
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in &polys {
        for &(x, y) in p {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    let dx = (max_x - min_x).max(1e-9);
    let dy = (max_y - min_y).max(1e-9);
    let pad = 2.0;
    let scale = ((width as f64 - 2.0 * pad) / dx)
        .min((height as f64 - 2.0 * pad) / dy)
        .max(0.0);
    let off_x = (width as f64 - dx * scale) / 2.0;
    let off_y = (height as f64 - dy * scale) / 2.0;
    for p in polys.iter_mut() {
        for pt in p.iter_mut() {
            let x = (pt.0 - min_x) * scale + off_x;
            // Font glyph coordinates use the same y-down axis as SWF
            // shapes: the baseline is y = 0 and ascenders are negative.
            let y = (pt.1 - min_y) * scale + off_y;
            *pt = (x, y);
        }
    }
    fill_polys(&polys, width, height)
}

/// Even-odd scanline fill of already-transformed closed polylines.
fn fill_polys(polys: &[Vec<(f64, f64)>], width: usize, height: usize) -> Bitmap {
    let mut bitmap = Bitmap::new(width, height);
    if polys.is_empty() || width == 0 || height == 0 {
        return bitmap;
    }

    for py in 0..height {
        let y = py as f64 + 0.5;
        let mut xs: Vec<f64> = Vec::new();
        for p in polys {
            for i in 0..p.len() {
                let (x0, y0) = p[i];
                let (x1, y1) = p[(i + 1) % p.len()];
                if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                    let t = (y - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0));
                }
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let xa = pair[0];
            let xb = pair[1];
            if xb <= xa {
                continue;
            }
            let start = xa.floor().max(0.0) as usize;
            let end = xb.ceil().min(width as f64) as usize;
            for px in start..end {
                let cx = px as f64 + 0.5;
                if cx >= xa && cx < xb {
                    bitmap.set(px, py);
                }
            }
        }
    }
    bitmap
}

#[cfg(test)]
mod tests;
