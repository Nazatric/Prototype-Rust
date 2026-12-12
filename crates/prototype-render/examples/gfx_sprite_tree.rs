//! Print one sprite's nested display tree with stage-pixel bounds.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_sprite_tree -- protolist 44
//! ```

use std::path::PathBuf;

use prototype_gfx::{character_bounds, tess, Matrix, Movie, PlacedObject};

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

fn walk(movie: &Movie, objects: &[PlacedObject], parent: &Matrix, depth: usize, max: usize) {
    if depth > max {
        return;
    }
    for obj in objects {
        let world = obj.matrix.concat(parent);
        let b = character_bounds(movie, obj.character, &world, 0, depth);
        println!(
            "{:indent$}d{:<3} {:<20} char#{} {:?} t=({:.1},{:.1}) a={}+{} rgb={:?}+{:?}",
            "",
            obj.depth,
            obj.name.as_deref().unwrap_or("-"),
            obj.character,
            b.map(|r| [r[0].round(), r[1].round(), r[2].round(), r[3].round()]),
            obj.matrix.tx as f32 / 20.0,
            obj.matrix.ty as f32 / 20.0,
            obj.color.mul[3] / 256,
            obj.color.add[3],
            &obj.color.mul[..3],
            &obj.color.add[..3],
            indent = depth * 2
        );
        if let Some(s) = movie.sprites.get(&obj.character) {
            if let Some(frame) = s.frames.first() {
                walk(movie, frame, &world, depth + 1, max);
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protolist".into());
    let id: u16 = args.next().and_then(|s| s.parse().ok()).unwrap_or(44);
    let movie = load(&name);
    let Some(sprite) = movie.sprites.get(&id) else {
        println!("no sprite #{id}");
        return;
    };
    println!("sprite #{id}: {} frames", sprite.frames.len());
    if movie.shapes.contains_key(&id) {
        let b = character_bounds(&movie, id, &Matrix::IDENTITY, 0, 0);
        println!("  shape {b:?}");
    }
    for (i, frame) in sprite.frames.iter().enumerate() {
        println!("frame {i}:");
        walk(&movie, frame, &Matrix::IDENTITY, 1, 4);
        if i >= 2 && std::env::var_os("SPRITE_ALL").is_none() {
            break;
        }
    }
}
