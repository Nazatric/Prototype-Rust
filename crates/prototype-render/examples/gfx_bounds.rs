//! Print a character's stage-pixel bounds (shape, sprite or text).
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_bounds -- protolist 5 12 16
//! ```

use std::path::PathBuf;

use prototype_gfx::{character_bounds, Matrix, Movie};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protolist".into());
    let dir = fixtures();
    let data = std::fs::read(dir.join(format!("{name}.gfx"))).unwrap();
    let mut movie = Movie::parse(&data).unwrap();
    movie.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    for arg in args {
        let id: u16 = arg.parse().unwrap();
        let kind = if movie.shapes.contains_key(&id) {
            "shape"
        } else if movie.sprites.contains_key(&id) {
            "sprite"
        } else if movie.texts.contains_key(&id) {
            "text"
        } else if movie.images.contains_key(&id) {
            "image"
        } else {
            "?"
        };
        let b = character_bounds(&movie, id, &Matrix::IDENTITY, 0, 0);
        let frames = movie.sprites.get(&id).map(|s| s.frames.len());
        println!("#{id} {kind} frames={frames:?} bounds={b:?}");
    }
}
