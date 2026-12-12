//! Polygon clipping against a rectangle, for Flash `ClipDepth` masks.
//!
//! The shipped HUD draws its health bars by placing a mask shape with
//! `ClipDepth` and then drawing the bar underneath it.  The mask shape
//! itself is never visible; it only limits what the following objects at
//! lower depths paint.  Flash masks can be arbitrary outlines, but every
//! mask this install's HUD uses is axis-aligned (bars and the square
//! minimap backing), so an axis-aligned rectangle is the honest
//! approximation that can be checked against the movie.
//!
//! The clipper carries `(position, uv)` pairs so a textured triangle keeps
//! its sampling across the cut edge.

/// One clipped vertex: stage-space position plus the texture coordinate.
pub type ClipVertex = ([f32; 2], [f32; 2]);

/// Clip `poly` to `[x0, y0, x1, y1]` (Sutherland–Hodgman, four planes).
///
/// Returns the clipped polygon in order.  Fewer than three vertices means
/// the polygon is entirely outside and must not be drawn.
pub fn rect(poly: &[ClipVertex], r: [f32; 4]) -> Vec<ClipVertex> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let [x0, y0, x1, y1] = r;
    let mut out: Vec<ClipVertex> = poly.to_vec();
    // (axis, limit, keep_greater)
    let planes = [(0usize, x0, true), (0, x1, false), (1, y0, true), (1, y1, false)];
    for (axis, limit, greater) in planes {
        if out.is_empty() {
            return out;
        }
        let input = std::mem::take(&mut out);
        for i in 0..input.len() {
            let cur = input[i];
            let prev = input[(i + input.len() - 1) % input.len()];
            let cur_in = if greater {
                cur.0[axis] >= limit
            } else {
                cur.0[axis] <= limit
            };
            let prev_in = if greater {
                prev.0[axis] >= limit
            } else {
                prev.0[axis] <= limit
            };
            if cur_in != prev_in {
                let denom = cur.0[axis] - prev.0[axis];
                if denom.abs() > f32::EPSILON {
                    let t = (limit - prev.0[axis]) / denom;
                    let p = [
                        prev.0[0] + (cur.0[0] - prev.0[0]) * t,
                        prev.0[1] + (cur.0[1] - prev.0[1]) * t,
                    ];
                    let uv = [
                        prev.1[0] + (cur.1[0] - prev.1[0]) * t,
                        prev.1[1] + (cur.1[1] - prev.1[1]) * t,
                    ];
                    out.push((p, uv));
                }
            }
            if cur_in {
                out.push(cur);
            }
        }
    }
    out
}

/// Intersection of two rectangles, used when masks nest.
pub fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<ClipVertex> {
        vec![
            ([x0, y0], [0.0, 0.0]),
            ([x1, y0], [1.0, 0.0]),
            ([x1, y1], [1.0, 1.0]),
            ([x0, y1], [0.0, 1.0]),
        ]
    }

    #[test]
    fn clips_a_square_in_half() {
        let out = rect(&sq(0.0, 0.0, 10.0, 10.0), [0.0, 0.0, 5.0, 10.0]);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|v| v.0[0] <= 5.0 + 1e-3));
        assert!(out.iter().any(|v| (v.0[0] - 5.0).abs() < 1e-3));
    }

    #[test]
    fn keeps_uv_across_the_cut() {
        let out = rect(&sq(0.0, 0.0, 10.0, 10.0), [0.0, 0.0, 2.5, 10.0]);
        let on_cut: Vec<f32> = out
            .iter()
            .filter(|v| (v.0[0] - 2.5).abs() < 1e-3)
            .map(|v| v.1[0])
            .collect();
        assert_eq!(on_cut.len(), 2);
        assert!((on_cut[0] - 0.25).abs() < 1e-3, "{on_cut:?}");
    }

    #[test]
    fn outside_is_empty() {
        assert!(rect(&sq(0.0, 0.0, 1.0, 1.0), [2.0, 2.0, 3.0, 3.0]).is_empty());
        assert!(rect(&sq(0.0, 0.0, 1.0, 1.0), [0.0, 0.0, 0.5, 0.5]).len() == 4);
    }
}
