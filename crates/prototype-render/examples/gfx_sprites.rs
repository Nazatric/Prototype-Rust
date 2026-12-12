//! Dump every sprite of a shipped GFx movie: frame count, frame labels and
//! the characters on each frame.  Used to find a list-button component's
//! selected/unselected art when ActionScript composes rows at runtime.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_sprites -- protolist
//! ```

use std::path::PathBuf;

use prototype_gfx::Movie;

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

fn kind(movie: &Movie, ch: u16) -> &'static str {
    if movie.shapes.contains_key(&ch) {
        "shape"
    } else if movie.sprites.contains_key(&ch) {
        "sprite"
    } else if movie.texts.contains_key(&ch) {
        "text"
    } else if movie.images.contains_key(&ch) {
        "image"
    } else {
        "?"
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "protolist".into());
    let movie = load(&name);
    for (id, sprite) in &movie.sprites {
        println!("sprite #{id}: {} frames", sprite.frames.len());
        for (i, frame) in sprite.frames.iter().enumerate() {
            let items: Vec<String> = frame
                .iter()
                .map(|o| {
                    format!(
                        "d{}{}{}",
                        o.depth,
                        o.name
                            .as_deref()
                            .map(|n| format!(" {n}"))
                            .unwrap_or_default(),
                        format!(" {}({})", kind(&movie, o.character), o.character)
                    )
                })
                .collect();
            if items != ["d1 shape(0)"] && !items.is_empty() {
                println!("  f{i}: {}", items.join(", "));
            }
        }
    }
}
