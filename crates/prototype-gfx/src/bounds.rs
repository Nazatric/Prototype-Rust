//! Bounding boxes of display-list characters, in stage pixels.
//!
//! Both renderers need this: the GPU path turns a `ClipDepth` mask into a
//! rectangle and the menu turns a row sprite into a hit target.  Keeping one
//! implementation means a mask and the art it clips can never drift apart.

use std::collections::HashMap;

use crate::{tess, text, EditText, Matrix, Movie};

/// Axis-aligned bounds of `character` after `world`, in stage pixels
/// (twips / 20).  `None` when the character draws nothing.
pub fn character_bounds(
    movie: &Movie,
    character: u16,
    world: &Matrix,
    time: usize,
    depth: usize,
) -> Option<[f32; 4]> {
    character_bounds_with(movie, character, world, time, depth, None, &HashMap::new())
}

/// Label-aware bounds: `labels` maps a placement name to the HTML the screen
/// draws over the movie's placeholder (`mcOptionBtn0` ->
/// `<p align="left">CONTROLS</p>`).  Without this a hit target covers the
/// shipped `Default` text, not the wider string the player taps.
pub fn character_bounds_labeled(
    movie: &Movie,
    character: u16,
    world: &Matrix,
    time: usize,
    depth: usize,
    labels: &HashMap<&str, &str>,
    inherited: Option<&str>,
) -> Option<[f32; 4]> {
    character_bounds_with(movie, character, world, time, depth, inherited, labels)
}

fn character_bounds_with(
    movie: &Movie,
    character: u16,
    world: &Matrix,
    time: usize,
    depth: usize,
    inherited: Option<&str>,
    labels: &HashMap<&str, &str>,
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
        for part in tess::shape_mesh_with_strokes(shape) {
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
            let label = obj
                .name
                .as_deref()
                .and_then(|n| labels.get(n).copied())
                .or(inherited);
            if let Some(r) =
                character_bounds_with(movie, obj.character, &m, time, depth + 1, label, labels)
            {
                add(r[0], r[1]);
                add(r[2], r[3]);
            }
        }
    } else if let Some(field) = movie.texts.get(&character) {
        // A row's label override replaces the field's HTML, so its glyphs
        // are what the hit rectangle must cover.
        let override_field;
        let field = match inherited {
            Some(html) => {
                override_field = EditText {
                    html: html.to_string(),
                    ..field.clone()
                };
                &override_field
            }
            None => field,
        };
        let mut glyphs = false;
        for g in text::layout(field, movie) {
            for r in &g.contours {
                for p in std::iter::once(&r.start).chain(r.segments.iter().map(|s| match s {
                    crate::Segment::Line { to } => to,
                    crate::Segment::Quad { to, .. } => to,
                })) {
                    let (tx, ty) = world.apply(p.x, p.y);
                    let (x, y) = px(tx, ty);
                    add(x, y);
                    glyphs = true;
                }
            }
        }
        // An empty field still has its shipped design-time box.  The hint
        // bars are empty until ActionScript fills them, and the page has to
        // hit-test the bar the player sees, not only painted glyphs.
        if !glyphs {
            let (x0, x1, y0, y1) = field.bounds;
            for (tx, ty) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                let (tx, ty) = world.apply(tx, ty);
                let (x, y) = px(tx, ty);
                add(x, y);
            }
        }
    }
    any.then(|| [min[0], min[1], max[0], max[1]])
}
