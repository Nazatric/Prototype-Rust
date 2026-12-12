//! Print one shipped GFx movie's display tree, with names, character ids,
//! stage-pixel bounds and text fields.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_tree -- protohud 0
//! ```
//!
//! Arguments: movie name (a `.gfx` in `prototype-p3d/tests/fixtures`),
//! root frame, optional `mcOverlay` frame.  This is a read-only look at the
//! real data: it exists so HUD states and page stacks are chosen from the
//! movie's own placement names, not guessed.

use std::path::PathBuf;

use prototype_gfx::text;
use prototype_gfx::{tess, Matrix, Movie, PlacedObject, Segment};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load(name: &str) -> Movie {
    let dir = fixtures();
    let data = std::fs::read(dir.join(format!("{name}.gfx"))).unwrap();
    let mut m = Movie::parse(&data).unwrap();
    m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    m
}

fn bounds(movie: &Movie, character: u16, world: &Matrix, time: usize, depth: usize) -> Option<[f32; 4]> {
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
            if let Some(r) = bounds(movie, obj.character, &m, time, depth + 1) {
                add(r[0], r[1]);
                add(r[2], r[3]);
            }
        }
    } else if let Some(field) = movie.texts.get(&character) {
        for g in text::layout(field, movie) {
            for r in &g.contours {
                for p in std::iter::once(&r.start).chain(r.segments.iter().map(|s| match s {
                    Segment::Line { to } => to,
                    Segment::Quad { to, .. } => to,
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

fn kind(movie: &Movie, c: u16) -> String {
    if let Some(shape) = movie.shapes.get(&c) {
        let fills: Vec<String> = tess::shape_mesh(shape)
            .iter()
            .map(|p| match &p.style {
                prototype_gfx::FillKind::Bitmap { bitmap_id, .. } => movie
                    .images
                    .get(bitmap_id)
                    .map(|i| i.file.clone())
                    .unwrap_or_else(|| "?".into()),
                prototype_gfx::FillKind::Solid(c) => format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3]),
                other => format!("{other:?}"),
            })
            .collect();
        if fills.is_empty() {
            "shape".into()
        } else {
            format!("shape {:?}", fills)
        }
    } else if let Some(s) = movie.sprites.get(&c) {
        format!("sprite({} frames, stop={:?})", s.frame_count, s.stop)
    } else if let Some(t) = movie.texts.get(&c) {
        let html = t.html.replace(['\n', '\r'], " ");
        let html: String = html.chars().take(60).collect();
        format!("text#{c} {:?} html={html:?}", t.id)
    } else if let Some(i) = movie.images.get(&c) {
        format!("image {}", i.file)
    } else {
        format!("char#{c}")
    }
}

fn walk(
    movie: &Movie,
    list: &[PlacedObject],
    world: &Matrix,
    time: usize,
    depth: usize,
) {
    for obj in list {
        let m = obj.matrix.concat(world);
        let b = bounds(movie, obj.character, &m, time, depth)
            .map(|r| format!("{:>7.1},{:>7.1} .. {:>7.1},{:>7.1}", r[0], r[1], r[2], r[3]))
            .unwrap_or_else(|| "-".into());
        let name = obj.name.as_deref().unwrap_or("");
        let alpha = obj.color.apply([255, 255, 255, 255])[3];
        println!(
            "{:indent$}d{:<3} {:<22} {:<28} a={:<3} clip={:?} {b}",
            "",
            obj.depth,
            name,
            kind(movie, obj.character),
            alpha,
            obj.clip_depth,
            indent = depth * 2 + 2
        );
        if depth < 3 {
            if movie.sprites.contains_key(&obj.character) {
                if let Some(frame) = movie.sprite_frame_at(obj.character, time) {
                    walk(movie, frame, &m, time, depth + 1);
                }
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protohud".into());
    let frame: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let movie = load(&name);
    println!(
        "{name}: {:.0}x{:.0} @ {:.0} fps, {} frames, stop={:?}, bg={:?}, {} shapes, {} sprites, {} texts, {} images",
        movie.stage.0,
        movie.stage.1,
        movie.frame_rate,
        movie.frame_count,
        movie.stop_frame,
        movie.background,
        movie.shapes.len(),
        movie.sprites.len(),
        movie.texts.len(),
        movie.images.len()
    );
    if let Some(sprite_name) = args.next() {
        // `gfx_tree protooptions 0 mcOptionBtn0` — dump every frame of the
        // named sprite, to see which state holds the label text.
        let find = |name: &str| -> Option<u16> {
            let mut hit = None;
            for list in &movie.frames {
                for o in list {
                    if o.name.as_deref() == Some(name) {
                        hit = Some(o.character);
                    }
                }
            }
            for sp in movie.sprites.values() {
                for list in &sp.frames {
                    for o in list {
                        if o.name.as_deref() == Some(name) {
                            hit = Some(o.character);
                        }
                    }
                }
            }
            hit
        };
        match find(&sprite_name) {
            Some(id) => {
                let sp = &movie.sprites[&id];
                println!("sprite {sprite_name} char#{id}: {} frames", sp.frames.len());
                for (i, list) in sp.frames.iter().enumerate() {
                    println!(" frame {i}:");
                    walk(&movie, list, &Matrix::IDENTITY, i, 1);
                }
            }
            None => println!("no sprite named {sprite_name}"),
        }
        return;
    }
    if let Some(list) = movie.frames.get(frame).or_else(|| movie.frames.last()) {
        println!("frame {frame} root display list:");
        walk(&movie, list, &Matrix::IDENTITY, frame, 0);
    }
    println!("texts:");
    for (id, t) in &movie.texts {
        let html: String = t.html.replace(['\n', '\r'], " ").chars().take(90).collect();
        println!("  text#{id} bounds {:?} html={html:?}", t.bounds);
    }
}
