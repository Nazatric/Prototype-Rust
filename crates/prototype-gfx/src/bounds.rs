//! Bounding boxes of display-list characters, in stage pixels.
//!
//! Both renderers need this: the GPU path turns a `ClipDepth` mask into a
//! rectangle and the menu turns a row sprite into a hit target.  Keeping one
//! implementation means a mask and the art it clips can never drift apart.

use crate::{text, tess, Matrix, Movie};

/// Axis-aligned bounds of `character` after `world`, in stage pixels
/// (twips / 20).  `None` when the character draws nothing.
pub fn character_bounds(
    movie: &Movie,
    character: u16,
    world: &Matrix,
    time: usize,
    depth: usize,
) -> Option<[f32; 4]> {
    if depth > 8 {
        return None;
    }
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    let mut any = false;
    let mut add = |x: f32, y: f32| {
        min = [min[0].min(x), min[1].min(y)];
        max = [max[0].max(x), max[1].max(y)];
        any = true;
    };
    let px = |tx: i32, ty: i32| (tx as f32 / 20.0, ty as f32 / 20.0);
    if let Some(shape) = movie.shapes.get(&character) {
        for part in tess::shape_mesh(shape) {
            for tri in &part.triangles {
                for p in tri {
                    let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                    let (x, y) = px(tx, ty);
                    add(x, y);
                }
            }
        }
    } else if movie.sprites.contains_key(&character) {
        let frame = movie.sprite_frame_at(character, time)?;
        for obj in frame {
            let m = obj.matrix.concat(world);
            if let Some(r) = character_bounds(movie, obj.character, &m, time, depth + 1) {
                add(r[0], r[1]);
                add(r[2], r[3]);
            }
        }
    } else if let Some(field) = movie.texts.get(&character) {
        for g in text::layout(field, movie) {
            for r in &g.contours {
                for p in std::iter::once(&r.start).chain(r.segments.iter().map(|s| match s {
                    crate::Segment::Line { to } => to,
                    crate::Segment::Quad { to, .. } => to,
                })) {
                    let (tx, ty) = world.apply(p.x, p.y);
                    let (x, y) = px(tx, ty);
                    add(x, y);
                }
            }
        }
    }
    any.then(|| [min[0], min[1], max[0], max[1]])
}
