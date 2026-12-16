//! Dump the display list of `protoselectdifficulty.gfx` (root, `mcButtons`,
//! `protoButton`, `mcStorageBackdrop`) so the port can place the difficulty
//! rows without an AVM1 interpreter.
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example difficulty_probe
//! ```

use std::path::PathBuf;

use prototype_gfx::Movie;

fn dump(movie: &Movie, id: u16, depth: usize, seen: &mut Vec<u16>) {
    let pad = " ".repeat(depth * 2);
    if seen.contains(&id) {
        println!("{pad}#{id} (seen)");
        return;
    }
    seen.push(id);
    if let Some(sprite) = movie.sprites.get(&id) {
        for (fi, frame) in sprite.frames.iter().enumerate().take(2) {
            println!("{pad}sprite #{id} frame {fi}: {} placements", frame.len());
            for o in frame {
                println!(
                    "{pad}  d{:2} {:?} char#{} t=({:.2},{:.2}) s=({:.3},{:.3}) skew={}",
                    o.depth,
                    o.name,
                    o.character,
                    o.matrix.tx as f64 / 20.0,
                    o.matrix.ty as f64 / 20.0,
                    o.matrix.a as f64 / 65536.0,
                    o.matrix.d as f64 / 65536.0,
                    (o.matrix.b != 0 || o.matrix.c != 0) as u8
                );
            }
        }
    } else if let Some(shape) = movie.shapes.get(&id) {
        println!("{pad}shape #{id}: {} fills", shape.fills.len());
    } else if let Some(text) = movie.texts.get(&id) {
        let preview: String = text.html.chars().take(60).collect();
        println!(
            "{pad}text #{id}: h={} color={:?} align={} bounds={:?} html={preview:?}",
            text.font_height, text.text_color, text.align, text.bounds
        );
    } else {
        println!("{pad}char #{id}: not in this movie");
    }
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures");
    let data = std::fs::read(dir.join("protoselectdifficulty.gfx")).expect("read");
    let mut movie = Movie::parse(&data).expect("parse");
    movie.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    println!(
        "stage {:?} rate {:.1} frames {} sprites {} shapes {} texts {}",
        movie.stage,
        movie.frame_rate,
        movie.frames.len(),
        movie.sprites.len(),
        movie.shapes.len(),
        movie.texts.len()
    );
    println!("imports: {:?}", movie.imports);
    let mut seen = Vec::new();
    for o in &movie.frames[0] {
        println!(
            "root d{:2} {:?} char#{} t=({:.2},{:.2})",
            o.depth,
            o.name,
            o.character,
            o.matrix.tx as f64 / 20.0,
            o.matrix.ty as f64 / 20.0
        );
        dump(&movie, o.character, 1, &mut seen);
    }
    // The button component the rows are instances of.
    for id in [13u16, 6, 17] {
        println!("--- char #{id} ---");
        dump(&movie, id, 0, &mut seen);
    }
    if let Some(s) = movie.sprites.get(&14) {
        println!("--- mcButtons #14 frame timeline ({}) ---", s.frames.len());
        for (fi, frame) in s.frames.iter().enumerate() {
            let a: Vec<String> = frame
                .iter()
                .map(|o| {
                    format!(
                        "{}:a{}",
                        o.name.as_deref().unwrap_or("-"),
                        o.color.mul[3]
                    )
                })
                .collect();
            println!("f{fi:02}: {}", a.join(" "));
        }
    }
}
