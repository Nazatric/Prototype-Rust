//! Dump one shipped GFx movie's text fields and where they are placed.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_texts -- protodevmenu
//! ```
//!
//! The dev menu's row labels are text fields set by ActionScript, so the port
//! needs to know every field's character id, variable path, font and box.

use std::path::PathBuf;

use prototype_gfx::{Movie, PlacedObject};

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

fn print_texts(movie: &Movie, prefix: &str) {
    for (id, t) in &movie.texts {
        let html: String = t.html.replace(['\n', '\r'], " ").chars().take(70).collect();
        println!(
            "{prefix}text#{id} var={:?} box={:?} font={:?}/{} colour={:?} max={:?} align={} html={html:?}",
            t.variable,
            t.bounds,
            t.font_id,
            t.font_height,
            t.text_color,
            t.max_length,
            t.align
        );
    }
}

fn walk(movie: &Movie, objects: &[PlacedObject], depth: usize) {
    for obj in objects {
        println!(
            "{:indent$}d{:<3} {:<20} {}#{}",
            "",
            obj.depth,
            obj.name.as_deref().unwrap_or("-"),
            kind(movie, obj.character),
            obj.character,
            indent = depth * 2
        );
        if let Some(sprite) = movie.sprites.get(&obj.character) {
            if let Some(frame) = sprite.frames.first() {
                walk(movie, frame, depth + 1);
            }
        }
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "protodevmenu".into());
    let movie = load(&name);
    println!(
        "{name}: stage {:?}, {} frames, {} shapes, {} sprites, {} texts, {} images, {} fonts",
        movie.stage,
        movie.frames.len(),
        movie.shapes.len(),
        movie.sprites.len(),
        movie.texts.len(),
        movie.images.len(),
        movie.fonts.len()
    );
    println!("exports: {:?}", movie.exports);
    println!("imports: {:?}", movie.imports);
    println!(
        "fonts: {:?}",
        movie.fonts_by_name.keys().collect::<Vec<_>>()
    );
    print_texts(&movie, "  ");
    for (i, frame) in movie.frames.iter().enumerate() {
        println!("frame {i}:");
        walk(&movie, frame, 1);
    }
    for (id, sprite) in &movie.sprites {
        for (i, frame) in sprite.frames.iter().enumerate() {
            let has_text = frame
                .iter()
                .any(|o| movie.texts.contains_key(&o.character));
            if has_text {
                println!("sprite#{id} frame {i}:");
                walk(&movie, frame, 1);
            }
        }
    }
}
