//! Dump one GFx movie exactly as parsed: root placements, the character each
//! one references, the import table, and which ids the movie owns.
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example gfx_raw -- protooptions
//! ```

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "protooptions".into());
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/{name}.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).expect("read fixture");
    let m = prototype_gfx::Movie::parse(&bytes).expect("parse");
    println!(
        "{name}: {:.0}x{:.0} {} frames, stop={:?}",
        m.stage.0, m.stage.1, m.frame_count, m.stop_frame
    );
    println!("imports:");
    for (url, local, export) in &m.imports {
        println!("  local {local} <- {export} from {url}");
    }
    println!("owned: {} shapes, {} sprites, {} texts, {} images", m.shapes.len(), m.sprites.len(), m.texts.len(), m.images.len());
    if !m.exports.is_empty() {
        println!("exports:");
        for (name, id) in &m.exports {
            println!("  {name} -> char#{id}");
        }
    }
    for (i, list) in m.frames.iter().enumerate() {
        println!("frame {i}:");
        for o in list {
            let kind = if m.shapes.contains_key(&o.character) {
                "shape"
            } else if m.sprites.contains_key(&o.character) {
                "sprite"
            } else if m.texts.contains_key(&o.character) {
                "text"
            } else if m.images.contains_key(&o.character) {
                "image"
            } else {
                "MISSING"
            };
            println!(
                "  d{} {} char#{} {kind}",
                o.depth,
                o.name.as_deref().unwrap_or("-"),
                o.character
            );
        }
    }
    let mut ids: Vec<u16> = m.sprites.keys().copied().collect();
    ids.sort_unstable();
    println!("sprite ids: {ids:?}");
    let mut ids: Vec<u16> = m.shapes.keys().copied().collect();
    ids.sort_unstable();
    println!("shape ids: {ids:?}");
}
