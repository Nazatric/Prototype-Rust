//! Kinematic collision against the decoded world triangles.
//!
//! The shipped game uses Havok; this is a replacement, not a port.  It is a
//! deliberately small kinematic solver: a uniform XZ grid of world-space
//! triangles, a ground query for the highest walkable surface under a point,
//! and a penetration resolver that pushes a vertical capsule out of walls.
//!
//! Why a grid: the boot scan decodes ~128 world meshes in the spawn
//! neighbourhood — on the order of 10^5 triangles.  A linear scan per frame
//! would cost more than the renderer.  Each triangle is inserted into every
//! cell its XZ bounding box overlaps, so a query touches 9 cells at most.
//!
//! Nothing here knows about wgpu, Android, or the player type: the world is
//! fed `[f32; 3]` positions and `u32` indices, and answers with heights and
//! corrected positions.  That keeps it unit-testable on the host.

use std::collections::HashMap;

/// One world triangle with its unit normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tri {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub c: [f32; 3],
    pub n: [f32; 3],
}

/// A normal at least this vertical is floor, not wall.
pub const FLOOR_MIN_NY: f32 = 0.55;
/// A normal at most this vertical is a wall the capsule is pushed off.
pub const WALL_MAX_NY: f32 = 0.70;
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The static collision world.  Build it once (boot / member load), query it
/// every frame.
#[derive(Clone, Debug, Default)]
pub struct CollisionWorld {
    tris: Vec<Tri>,
    grid: HashMap<(i32, i32), Vec<u32>>,
    cell: f32,
    built: bool,
}

impl CollisionWorld {
    /// New world with `cell`-metre grid cells.  4 m suits a city block: a
    /// 40×40 m merged street slab covers 100 cells, still cheap.
    pub fn new(cell: f32) -> Self {
        Self {
            tris: Vec::new(),
            grid: HashMap::new(),
            cell: cell.max(0.5),
            built: false,
        }
    }

    /// Add one triangle.  Returns false when it is degenerate (zero area) or
    /// contains a non-finite coordinate, in which case nothing is stored.
    pub fn push_triangle(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> bool {
        if ![a, b, c].iter().flatten().all(|v| v.is_finite()) {
            return false;
        }
        let n = cross(sub(b, a), sub(c, a));
        let len = dot(n, n).sqrt();
        if !(len > 1e-12) {
            return false;
        }
        // A vertical wall projects to a *line* in XZ; that is expected and
        // `closest_xz` handles it through the edges, so no XZ-area guard.
        self.tris.push(Tri {
            a,
            b,
            c,
            n: [n[0] / len, n[1] / len, n[2] / len],
        });
        self.built = false;
        true
    }

    /// Add a mesh: positions in world space, `indices` in triples.  A trailing
    /// partial triple is ignored.  Returns the number of accepted triangles.
    pub fn push_mesh(&mut self, positions: &[[f32; 3]], indices: &[u32]) -> usize {
        let mut added = 0;
        for tri in indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                continue;
            }
            if self.push_triangle(positions[i0], positions[i1], positions[i2]) {
                added += 1;
            }
        }
        added
    }

    /// Spatial index build.  Cheap to call twice; the grid is replaced.
    pub fn finish(&mut self) {
        self.grid.clear();
        let cell = self.cell;
        for (i, t) in self.tris.iter().enumerate() {
            let (x0, x1) = (t.a[0].min(t.b[0]).min(t.c[0]), t.a[0].max(t.b[0]).max(t.c[0]));
            let (z0, z1) = (t.a[2].min(t.b[2]).min(t.c[2]), t.a[2].max(t.b[2]).max(t.c[2]));
            let (cx0, cx1) = ((x0 / cell).floor() as i32, (x1 / cell).floor() as i32);
            let (cz0, cz1) = ((z0 / cell).floor() as i32, (z1 / cell).floor() as i32);
            // A sky-sized quad would otherwise fill the grid; cap the span.
            if (cx1 - cx0) > 4096 || (cz1 - cz0) > 4096 {
                continue;
            }
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    self.grid.entry((cx, cz)).or_default().push(i as u32);
                }
            }
        }
        self.built = true;
    }

    /// Number of triangles in the world.
    pub fn tri_count(&self) -> usize {
        self.tris.len()
    }

    /// Number of occupied grid cells.
    pub fn cell_count(&self) -> usize {
        self.grid.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }

    fn cell_of(&self, x: f32, z: f32) -> (i32, i32) {
        (
            (x / self.cell).floor() as i32,
            (z / self.cell).floor() as i32,
        )
    }

    /// Walk the 3×3 cell neighbourhood of `(x, z)` (needed because a wall in
    /// the next cell can still be within capsule radius).
    fn nearby(&self, x: f32, z: f32, f: impl FnMut(&Tri)) {
        let (cx, cz) = self.cell_of(x, z);
        let mut f = f;
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = self.grid.get(&(cx + dx, cz + dz)) {
                    for &i in list {
                        f(&self.tris[i as usize]);
                    }
                }
            }
        }
    }

    /// Height of the highest walkable surface at `(x, z)` that is not above
    /// `max_y`.  `None` when there is no floor there (a hole, or outside the
    /// loaded neighbourhood).
    pub fn ground_height(&self, x: f32, z: f32, max_y: f32) -> Option<f32> {
        if !self.built || self.tris.is_empty() {
            return None;
        }
        let mut best: Option<f32> = None;
        self.nearby(x, z, |t| {
            if t.n[1].abs() < FLOOR_MIN_NY {
                return;
            }
            let Some(y) = plane_y_at(t, x, z) else { return };
            if y > max_y + 1e-3 {
                return;
            }
            if !inside_xz(t, x, z) {
                return;
            }
            best = Some(best.map_or(y, |b: f32| b.max(y)));
        });
        best
    }

    /// Push a vertical capsule (feet at `pos`, `height` tall, `radius` wide)
    /// out of walls.  Returns the corrected feet position.
    ///
    /// Four passes, each applying the deepest overlap, because a corner can
    /// need two directions.  Horizontal only — vertical motion is the ground
    /// query's job.
    pub fn push_out(&self, pos: [f32; 3], radius: f32, height: f32) -> [f32; 3] {
        if !self.built || self.tris.is_empty() || !(radius > 0.0) {
            return pos;
        }
        let mut p = pos;
        let feet = p[1];
        let head = p[1] + height.max(0.1);
        for _ in 0..4 {
            let mut deepest: Option<(f32, f32, f32)> = None; // (pen, dx, dz)
            self.nearby(p[0], p[2], |t| {
                if t.n[1].abs() > WALL_MAX_NY {
                    return;
                }
                let (ty0, ty1) = (
                    t.a[1].min(t.b[1]).min(t.c[1]),
                    t.a[1].max(t.b[1]).max(t.c[1]),
                );
                // A wall that tops out at or below the feet is a step, not
                // an obstacle.
                if ty1 <= feet + 1e-3 || ty0 > head {
                    return;
                }
                let (qx, qz, d) = closest_xz(t, p[0], p[2]);
                if d >= radius {
                    return;
                }
                let (dx, dz) = if d > 1e-5 {
                    ((p[0] - qx) / d, (p[2] - qz) / d)
                } else {
                    // Centre is inside the wall's XZ footprint: leave along
                    // the face's horizontal normal, on the side we are on.
                    let hl = (t.n[0] * t.n[0] + t.n[2] * t.n[2]).sqrt();
                    if hl < 1e-6 {
                        (0.0, 0.0)
                    } else {
                        let (nx, nz) = (t.n[0] / hl, t.n[2] / hl);
                        let side = nx * (p[0] - t.a[0]) + nz * (p[2] - t.a[2]);
                        if side >= 0.0 {
                            (nx, nz)
                        } else {
                            (-nx, -nz)
                        }
                    }
                };
                if dx == 0.0 && dz == 0.0 {
                    return;
                }
                let pen = radius - d;
                if deepest.map_or(true, |(b, _, _)| pen > b) {
                    deepest = Some((pen, dx, dz));
                }
            });
            let Some((pen, dx, dz)) = deepest else { break };
            p[0] += dx * pen;
            p[2] += dz * pen;
        }
        p
    }
}

/// The plane height of `t` at `(x, z)`; `None` for a vertical plane.
fn plane_y_at(t: &Tri, x: f32, z: f32) -> Option<f32> {
    if t.n[1].abs() < 1e-6 {
        return None;
    }
    Some(t.a[1] - (t.n[0] * (x - t.a[0]) + t.n[2] * (z - t.a[2])) / t.n[1])
}

fn edge(x: f32, z: f32, ax: f32, az: f32, bx: f32, bz: f32) -> (f32, f32, f32) {
    let (ex, ez) = (bx - ax, bz - az);
    let len2 = ex * ex + ez * ez;
    let t = if len2 > 1e-12 {
        (((x - ax) * ex + (z - az) * ez) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qz) = (ax + ex * t, az + ez * t);
    let (dx, dz) = (x - qx, z - qz);
    (qx, qz, (dx * dx + dz * dz).sqrt())
}

/// Nearest point of the triangle's XZ projection to `(x, z)`.
fn closest_xz(t: &Tri, x: f32, z: f32) -> (f32, f32, f32) {
    if inside_xz(t, x, z) {
        return (x, z, 0.0);
    }
    let mut best = edge(x, z, t.a[0], t.a[2], t.b[0], t.b[2]);
    for (ax, az, bx, bz) in [
        (t.b[0], t.b[2], t.c[0], t.c[2]),
        (t.c[0], t.c[2], t.a[0], t.a[2]),
    ] {
        let e = edge(x, z, ax, az, bx, bz);
        if e.2 < best.2 {
            best = e;
        }
    }
    best
}

/// Barycentric point-in-triangle in the XZ plane (orientation independent).
fn inside_xz(t: &Tri, x: f32, z: f32) -> bool {
    let sign = |ax: f32, az: f32, bx: f32, bz: f32, px: f32, pz: f32| {
        (px - bx) * (az - bz) - (ax - bx) * (pz - bz)
    };
    let d1 = sign(t.a[0], t.a[2], t.b[0], t.b[2], x, z);
    let d2 = sign(t.b[0], t.b[2], t.c[0], t.c[2], x, z);
    let d3 = sign(t.c[0], t.c[2], t.a[0], t.a[2], x, z);
    let neg = d1 < -1e-9 || d2 < -1e-9 || d3 < -1e-9;
    let pos = d1 > 1e-9 || d2 > 1e-9 || d3 > 1e-9;
    !(neg && pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10×10 m floor at y = 5, two triangles.
    fn floor_world() -> CollisionWorld {
        let mut w = CollisionWorld::new(4.0);
        w.push_triangle([-5.0, 5.0, -5.0], [5.0, 5.0, -5.0], [5.0, 5.0, 5.0]);
        w.push_triangle([-5.0, 5.0, -5.0], [5.0, 5.0, 5.0], [-5.0, 5.0, 5.0]);
        w.finish();
        w
    }

    /// A wall in the x = 1 plane, z ∈ [-5, 5], y ∈ [0, 3].
    fn wall_world() -> CollisionWorld {
        let mut w = CollisionWorld::new(4.0);
        w.push_triangle([1.0, 0.0, -5.0], [1.0, 0.0, 5.0], [1.0, 3.0, 5.0]);
        w.push_triangle([1.0, 0.0, -5.0], [1.0, 3.0, 5.0], [1.0, 3.0, -5.0]);
        w.finish();
        w
    }

    #[test]
    fn ground_returns_the_floor_height() {
        let w = floor_world();
        assert_eq!(w.ground_height(0.0, 0.0, 6.0), Some(5.0));
        assert_eq!(w.ground_height(-4.5, 4.5, 6.0), Some(5.0));
        // Outside the quad.
        assert_eq!(w.ground_height(20.0, 0.0, 6.0), None);
    }

    #[test]
    fn ground_ignores_surfaces_above_the_search_ceiling() {
        let w = floor_world();
        assert_eq!(w.ground_height(0.0, 0.0, 4.0), None);
    }

    #[test]
    fn ground_is_the_highest_of_stacked_floors() {
        let mut w = floor_world();
        // A raised sidewalk at y = 5.4 over half the quad.
        w.push_triangle([0.0, 5.4, -5.0], [5.0, 5.4, -5.0], [5.0, 5.4, 5.0]);
        w.push_triangle([0.0, 5.4, -5.0], [5.0, 5.4, 5.0], [0.0, 5.4, 5.0]);
        w.finish();
        assert_eq!(w.ground_height(2.0, 0.0, 8.0), Some(5.4));
        assert_eq!(w.ground_height(-2.0, 0.0, 8.0), Some(5.0));
    }

    #[test]
    fn wall_pushes_the_capsule_out_to_its_radius() {
        let w = wall_world();
        // 0.2 m from the wall on the +x side, radius 0.4.
        let p = w.push_out([1.2, 0.0, 0.0], 0.4, 1.8);
        assert!((p[0] - 1.4).abs() < 1e-4, "{p:?}");
        assert!((p[2] - 0.0).abs() < 1e-4);
    }

    #[test]
    fn wall_pushes_the_other_way_too() {
        let w = wall_world();
        let p = w.push_out([0.8, 0.0, 0.0], 0.4, 1.8);
        assert!((p[0] - 0.6).abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn nothing_happens_when_out_of_range_or_above_the_wall() {
        let w = wall_world();
        let far = w.push_out([3.0, 0.0, 0.0], 0.4, 1.8);
        assert_eq!(far, [3.0, 0.0, 0.0]);
        // Standing on top of the 3 m wall: the capsule no longer overlaps it.
        let high = w.push_out([1.2, 3.0, 0.0], 0.4, 1.8);
        assert_eq!(high, [1.2, 3.0, 0.0]);
    }

    #[test]
    fn floor_is_not_a_wall() {
        let w = floor_world();
        let p = w.push_out([0.0, 5.0, 0.0], 0.4, 1.8);
        assert_eq!(p, [0.0, 5.0, 0.0]);
    }

    #[test]
    fn triangles_are_indexed_across_cell_borders() {
        let w = wall_world();
        assert!(w.cell_count() >= 2);
        // A query 0.1 m inside the neighbouring cell still finds the wall.
        let p = w.push_out([1.2, 0.0, 3.95], 0.4, 1.8);
        assert!(p[0] > 1.0, "{p:?}");
    }

    #[test]
    fn degenerate_and_non_finite_triangles_are_rejected() {
        let mut w = CollisionWorld::new(4.0);
        assert!(!w.push_triangle([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]));
        assert!(!w.push_triangle(
            [0.0, f32::NAN, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0]
        ));
        assert_eq!(w.tri_count(), 0);
        w.finish();
        assert_eq!(w.ground_height(0.0, 0.0, 0.0), None);
    }

    #[test]
    fn push_mesh_skips_out_of_range_indices() {
        let mut w = CollisionWorld::new(4.0);
        let verts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(w.push_mesh(&verts, &[0, 1, 2, 0, 1, 9]), 1);
    }

    #[test]
    fn an_empty_world_is_a_no_op() {
        let w = CollisionWorld::new(4.0);
        assert_eq!(w.ground_height(0.0, 0.0, 100.0), None);
        assert_eq!(w.push_out([1.0, 2.0, 3.0], 0.4, 1.8), [1.0, 2.0, 3.0]);
    }
}
