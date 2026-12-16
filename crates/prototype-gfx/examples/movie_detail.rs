//! Dump one shipped GFx movie's display tree in enough detail to lay a
//! screen out by hand: every owned character (sprite/shape/text/image), its
//! placements with names and matrices, and every edit-text field's box,
//! variable, font and default HTML.
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example movie_detail -- protocredits
//! ```
//!
//! Takes a movie name from `crates/prototype-p3d/tests/fixtures`, or a path
//! when the argument ends in `.gfx`.

use prototype_gfx::Movie;
use std::collections::BTreeSet;

fn matrix(m: &prototype_gfx::Matrix) -> String {
    format!(
        "tx={:.1} ty={:.1} sx={:.3} sy={:.3}",
        m.tx as f32 / 20.0,
        m.ty as f32 / 20.0,
        m.a as f32 / 65536.0,
        m.d as f32 / 65536.0
    )
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "protocredits".into());
    let path = if arg.ends_with(".gfx") {
        arg.clone()
    } else {
        format!(
            "{}/../prototype-p3d/tests/fixtures/{arg}.gfx",
            env!("CARGO_MANIFEST_DIR")
        )
    };
    let bytes = std::fs::read(&path).expect("read movie");
    let m = Movie::parse(&bytes).expect("parse");
    println!(
        "{arg}: {}x{} {} frame(s), fps {}",
        m.stage.0, m.stage.1, m.frames.len(), m.frame_rate
    );
    if !m.imports.is_empty() {
        println!("imports:");
        for (url, a, b) in &m.imports {
            println!("  {url} (local {a} ..= {b})");
        }
    }
    if !m.exports.is_empty() {
        println!("exports:");
        for (name, id) in &m.exports {
            println!("  {name} -> char#{id}");
        }
    }
    println!("root:");
    for (fi, list) in m.frames.iter().enumerate() {
        for o in list {
            println!(
                "  f{fi} d{} char#{} {:?} {}",
                o.depth,
                o.character,
                o.name,
                matrix(&o.matrix)
            );
        }
    }
    let mut ids: BTreeSet<u16> = BTreeSet::new();
    ids.extend(m.sprites.keys().copied());
    ids.extend(m.shapes.keys().copied());
    ids.extend(m.texts.keys().copied());
    ids.extend(m.images.keys().copied());
    for id in ids {
        if let Some(sp) = m.sprites.get(&id) {
            println!("sprite {id}: {} frame(s), stop {:?}", sp.frames.len(), sp.stop);
            for (fi, list) in sp.frames.iter().enumerate().take(4) {
                for o in list {
                    println!(
                        "  f{fi} d{} char#{} {:?} {} flags 0x{:02x}",
                        o.depth,
                        o.character,
                        o.name,
                        matrix(&o.matrix),
                        o.flags
                    );
                }
            }
        } else if let Some(s) = m.shapes.get(&id) {
            let b = s.bounds;
            println!(
                "shape {id} tag {}: bounds [{:.1},{:.1} .. {:.1},{:.1}] {} fill(s) {} stroke(s)",
                s.tag_code,
                b.0 as f32 / 20.0,
                b.1 as f32 / 20.0,
                b.2 as f32 / 20.0,
                b.3 as f32 / 20.0,
                s.fills.len(),
                s.strokes.len()
            );
            for (i, f) in s.fills.iter().enumerate() {
                println!("    fill {i}: {:?}", f.style);
            }
        } else if let Some(t) = m.texts.get(&id) {
            let (x0, x1, y0, y1) = t.bounds;
            println!(
                "text {id}: box [{:.1},{:.1} .. {:.1},{:.1}] font {:?} h{} colour {:?} align {} var {:?}",
                x0 as f32 / 20.0,
                y0 as f32 / 20.0,
                x1 as f32 / 20.0,
                y1 as f32 / 20.0,
                t.font_id,
                t.font_height,
                t.text_color,
                t.align,
                t.variable
            );
            println!("    html {:?}", t.html);
        } else if let Some(img) = m.images.get(&id) {
            println!("image {id}: {}x{} {}", img.width, img.height, img.file);
        }
    }
}
