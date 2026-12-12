//! Tessellation: filled contours to triangles.
//!
//! Of the 176 filled contours across the menu and HUD every one is a single
//! closed contour (mostly quads) and there are no stroke styles, so ear
//! clipping is exact there.  Glyphs are different: almost every letter has
//! counters (`D`, `e`, `a`, `8`), so [`triangulate_contours`] bridges holes
//! into the outer ring and then ear-clips the merged polygon.
//!
//! Coordinates come in as shape twips, y-down; the renderer applies the
//! placement matrix.  Curves are flattened to `STEPS` line segments.

use super::font::{Contour, Segment};
use super::shape::{FillKind, Shape};

/// Line segments per quadratic curve.
pub const STEPS: usize = 8;

/// Flatten a closed contour to a polyline (no duplicate closing point).
pub fn flatten(c: &Contour) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    out.push([c.start.x as f32, c.start.y as f32]);
    let mut cur = [c.start.x as f32, c.start.y as f32];
    for s in &c.segments {
        match s {
            Segment::Line { to } => {
                cur = [to.x as f32, to.y as f32];
                out.push(cur);
            }
            Segment::Quad { control, to } => {
                let p0 = cur;
                let p1 = [control.x as f32, control.y as f32];
                let p2 = [to.x as f32, to.y as f32];
                for k in 1..=STEPS {
                    let t = k as f32 / STEPS as f32;
                    let u = 1.0 - t;
                    out.push([
                        u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0],
                        u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1],
                    ]);
                }
                cur = p2;
            }
        }
    }
    // Drop a duplicated closing point so the polygon is open.
    if out.len() > 1 {
        let a = out[0];
        let b = *out.last().unwrap();
        if (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4 {
            out.pop();
        }
    }
    out
}

fn area(poly: &[[f32; 2]]) -> f32 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        a += p[0] * q[1] - q[0] * p[1];
    }
    a * 0.5
}

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn point_in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// Ear-clip a simple polygon (no holes) into triangles, counter-clockwise.
pub fn triangulate(poly: &[[f32; 2]]) -> Vec<[[f32; 2]; 3]> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut pts: Vec<[f32; 2]> = poly.to_vec();
    if area(&pts) < 0.0 {
        pts.reverse();
    }
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len() - 2);
    let mut guard = 0;
    while idx.len() > 3 {
        let n = idx.len();
        let mut clipped = false;
        for i in 0..n {
            let ia = idx[(i + n - 1) % n];
            let ib = idx[i];
            let ic = idx[(i + 1) % n];
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= 1e-6 {
                continue; // reflex or degenerate
            }
            let mut contains = false;
            for &j in &idx {
                if j == ia || j == ib || j == ic {
                    continue;
                }
                if point_in_triangle(pts[j], a, b, c) {
                    contains = true;
                    break;
                }
            }
            if contains {
                continue;
            }
            out.push([a, b, c]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // Degenerate input: fan the rest so geometry is still drawn.
            for i in 1..idx.len() - 1 {
                out.push([pts[idx[0]], pts[idx[i]], pts[idx[i + 1]]]);
            }
            return out;
        }
        guard += 1;
        if guard > poly.len() + 1 {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([pts[idx[0]], pts[idx[1]], pts[idx[2]]]);
    }
    out
}

/// Triangulate a fill made of several closed contours, holes included.
///
/// Used for glyphs: almost every letter has counters (`D`, `e`, `a`, `8`),
/// and the outlines arrive as nested rings with opposite winding.  The
/// polygon is cut into horizontal trapezoids at every vertex y, spans are
/// paired by the even-odd rule and consecutive bands whose active edges do
/// not change are merged into one trapezoid, so a curved glyph costs a
/// handful of quads instead of one per flattening step.
///
/// This is exact for straight edges, cannot get stuck on duplicate bridge
/// vertices the way ear clipping can, and is what makes the shipped fonts
/// legible.
pub fn triangulate_contours(contours: &[Vec<[f32; 2]>]) -> Vec<[[f32; 2]; 3]> {
    #[derive(Clone, Copy)]
    struct Edge {
        /// Top endpoint (smaller y).
        a: [f32; 2],
        b: [f32; 2],
        /// +1 when the ring runs downward in ring order, -1 upward.
        ///
        /// Font glyphs are unions of *overlapping* sub-paths with the same
        /// winding (a `TitleFont` `T` is two big diagonally split quads plus
        /// a counter).  Pairing edges two at a time (even-odd) cancels the
        /// overlap and paints the letter in horizontal stripes; accumulating
        /// this sign and keeping every non-zero span is the non-zero rule
        /// Flash actually fills with.
        dir: i32,
    }
    let mut edges: Vec<Edge> = Vec::new();
    for ring in contours {
        if ring.len() < 3 {
            continue;
        }
        for i in 0..ring.len() {
            let p = ring[i];
            let q = ring[(i + 1) % ring.len()];
            if p[1] == q[1] {
                continue;
            }
            let down = p[1] < q[1];
            edges.push(if down {
                Edge { a: p, b: q, dir: 1 }
            } else {
                Edge { a: q, b: p, dir: -1 }
            });
        }
    }
    if edges.is_empty() {
        return Vec::new();
    }
    let x_at = |e: &Edge, y: f32| -> f32 {
        let t = (y - e.a[1]) / (e.b[1] - e.a[1]);
        e.a[0] + t * (e.b[0] - e.a[0])
    };

    let mut ys: Vec<f32> = edges.iter().flat_map(|e| [e.a[1], e.b[1]]).collect();
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    // One trapezoid: two edges, from `top` to `bottom`.
    struct Trap {
        left: usize,
        right: usize,
        top: f32,
        bottom: f32,
    }
    let mut traps: Vec<Trap> = Vec::new();
    let mut open: Vec<Trap> = Vec::new();
    for w in ys.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        let mid = 0.5 * (y0 + y1);
        let mut active: Vec<(f32, usize)> = edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.a[1] < mid && e.b[1] > mid)
            .map(|(i, e)| (x_at(e, mid), i))
            .collect();
        active.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Non-zero winding: a span runs while the accumulated sign is not 0.
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut wind = 0i32;
        let mut start: Option<usize> = None;
        for &(_, i) in &active {
            let before = wind;
            wind += edges[i].dir;
            if before == 0 && wind != 0 {
                start = Some(i);
            } else if before != 0 && wind == 0 {
                if let Some(left) = start.take() {
                    spans.push((left, i));
                }
            }
        }
        let same = open.len() == spans.len()
            && open
                .iter()
                .zip(&spans)
                .all(|(t, s)| t.left == s.0 && t.right == s.1);
        if same {
            for t in open.iter_mut() {
                t.bottom = y1;
            }
        } else {
            traps.append(&mut open);
            open = spans
                .into_iter()
                .map(|(left, right)| Trap {
                    left,
                    right,
                    top: y0,
                    bottom: y1,
                })
                .collect();
        }
    }
    traps.append(&mut open);

    let mut out = Vec::with_capacity(traps.len() * 2);
    for t in traps {
        let (le, re) = (edges[t.left], edges[t.right]);
        let (y0, y1) = (t.top, t.bottom);
        let l0 = [x_at(&le, y0), y0];
        let l1 = [x_at(&le, y1), y1];
        let r0 = [x_at(&re, y0), y0];
        let r1 = [x_at(&re, y1), y1];
        // Skip slivers (a span that only exists for rounding).
        if (r0[0] - l0[0]).abs() < 1e-3 && (r1[0] - l1[0]).abs() < 1e-3 {
            continue;
        }
        let flip = cross(l0, r0, r1) < 0.0;
        if flip {
            out.push([l0, r1, r0]);
            out.push([l0, l1, r1]);
        } else {
            out.push([l0, r0, r1]);
            out.push([l0, r1, l1]);
        }
    }
    out
}

/// One fill style's triangles, still in shape space.
#[derive(Debug, Clone, PartialEq)]
pub struct FillMesh {
    /// Index into `shape.fills`.
    pub fill: usize,
    pub style: FillKind,
    pub triangles: Vec<[[f32; 2]; 3]>,
}

impl FillMesh {
    /// Total area of the triangles, in square twips.
    pub fn area(&self) -> f32 {
        self.triangles
            .iter()
            .map(|t| cross(t[0], t[1], t[2]).abs() * 0.5)
            .sum()
    }
}

/// Triangulate every filled contour of a shape.
///
/// Each contour becomes its own group of triangles.  Holes (a second
/// contour in the same fill style) are not bridged — the shipped UI has
/// none, and silently triangulating a hole as solid would be wrong.
pub fn shape_mesh(shape: &Shape) -> Vec<FillMesh> {
    let mut out = Vec::new();
    for (i, fill) in shape.fills.iter().enumerate() {
        let tris = if fill.contours.len() > 1 {
            let rings: Vec<Vec<[f32; 2]>> =
                fill.contours.iter().map(|c| flatten(c)).collect();
            triangulate_contours(&rings)
        } else {
            let mut tris = Vec::new();
            for contour in &fill.contours {
                tris.extend(triangulate(&flatten(contour)));
            }
            tris
        };
        out.push(FillMesh {
            fill: i,
            style: fill.style.clone(),
            triangles: tris,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GfxFile;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../prototype-p3d/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn shapes_of(name: &str) -> Vec<Shape> {
        let data = fixture(name);
        let gfx = GfxFile::parse(&data).expect("parse");
        let mut out = Vec::new();
        for t in &gfx.tags {
            if crate::shape::is_shape_tag(t.code) {
                out.push(
                    crate::shape::decode_define_shape(t.code, &data[t.payload.clone()])
                        .expect("shape"),
                );
            }
        }
        out
    }

    #[test]
    fn a_square_becomes_two_triangles() {
        let poly = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        let tris = triangulate(&poly);
        assert_eq!(tris.len(), 2);
        let a: f32 = tris.iter().map(|t| cross(t[0], t[1], t[2]).abs() * 0.5).sum();
        assert!((a - 1600.0).abs() < 1e-3, "{a}");
    }

    #[test]
    fn clockwise_input_is_normalised() {
        let poly = [[0.0, 0.0], [0.0, 40.0], [40.0, 40.0], [40.0, 0.0]];
        assert!(area(&poly) < 0.0);
        let tris = triangulate(&poly);
        assert_eq!(tris.len(), 2);
        for t in &tris {
            assert!(cross(t[0], t[1], t[2]) > 0.0, "triangle not CCW");
        }
    }

    #[test]
    fn every_shipped_shape_tessellates_to_its_own_area() {
        // 162 HUD + 13 menu shapes; each fill is one contour, so the
        // triangle area must equal the shoelace area of the contour.
        let mut total = 0.0f64;
        for name in ["protohud.gfx", "protomainmenu.gfx"] {
            for s in shapes_of(name) {
                for m in shape_mesh(&s) {
                    assert!(!m.triangles.is_empty(), "shape {} empty", s.shape_id);
                    let contour_area: f32 = s.fills[m.fill]
                        .contours
                        .iter()
                        .map(|c| area(&flatten(c)).abs())
                        .sum();
                    let mesh_area = m.area();
                    assert!(
                        (contour_area - mesh_area).abs() <= contour_area * 0.02 + 1.0,
                        "shape {} fill {}: contour {contour_area} mesh {mesh_area}",
                        s.shape_id,
                        m.fill
                    );
                    total += mesh_area as f64;
                }
            }
        }
        assert!(total > 1.0e7, "{total}");
    }
}
