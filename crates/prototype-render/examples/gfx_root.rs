//! Dump the root display list of a shipped GFx movie, per frame.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_root -- protodevmenu
//! ```

use std::path::PathBuf;

use prototype_gfx::{character_bounds, Matrix, Movie};

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "protodevmenu".into());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures");
    let data = std::fs::read(dir.join(format!("{name}.gfx"))).unwrap();
    let mut movie = Movie::parse(&data).unwrap();
    movie.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    println!(
        "{name}: stage {:?} frames {} sprites {} shapes {} texts {}",
        movie.stage,
        movie.frames.len(),
        movie.sprites.len(),
        movie.shapes.len(),
        movie.texts.len()
    );
    for (i, frame) in movie.frames.iter().enumerate() {
        println!("frame {i}: {} placements", frame.len());
        for o in frame {
            let b = character_bounds(&movie, o.character, &o.matrix, 0, 0);
            let kind = if movie.shapes.contains_key(&o.character) {
                "shape"
            } else if movie.sprites.contains_key(&o.character) {
                "sprite"
            } else if movie.texts.contains_key(&o.character) {
                "text"
            } else if movie.images.contains_key(&o.character) {
                "image"
            } else {
                "?"
            };
            let m = &o.matrix;
            println!(
                "  d{:<3} {:<22} {kind:<6} #{:<6} scale=({:.3},{:.3}) t=({:.1},{:.1}) bounds={:?}",
                o.depth,
                o.name.as_deref().unwrap_or("-"),
                o.character,
                m.a as f32 / 65536.0,
                m.d as f32 / 65536.0,
                m.tx as f32 / 20.0,
                m.ty as f32 / 20.0,
                b.map(|r| [
                    (r[0] * 10.0).round() / 10.0,
                    (r[1] * 10.0).round() / 10.0,
                    (r[2] * 10.0).round() / 10.0,
                    (r[3] * 10.0).round() / 10.0
                ])
            );
        }
        break;
    }
    let _ = Matrix::IDENTITY;
}
