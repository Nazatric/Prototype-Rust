//! P1-21 probe: who places a given character in a shipped movie?
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example refs_probe -- protovideooption 3
//! ```

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protovideooption".into());
    let want: u16 = args.next().and_then(|s| s.parse().ok()).unwrap_or(3);
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/{name}.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).expect("read fixture");
    let m = prototype_gfx::Movie::parse(&bytes).expect("parse");
    println!(
        "{name}: shape {want} present = {}, sprites = {}",
        m.shapes.contains_key(&want),
        m.sprites.len()
    );
    for (i, list) in m.frames.iter().enumerate() {
        for o in list {
            if o.character == want {
                println!("  root frame {i} depth {} places {want}", o.depth);
            }
        }
    }
    let mut ids: Vec<u16> = m.sprites.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let sprite = &m.sprites[&id];
        for (fi, list) in sprite.frames.iter().enumerate() {
            for o in list {
                if o.character == want {
                    println!("  sprite {id} frame {fi} depth {} places {want}", o.depth);
                }
            }
        }
    }
    if let Some(sp) = m.sprites.get(&want) {
        println!("  sprite {want}: {} frame(s)", sp.frames.len());
        for (fi, list) in sp.frames.iter().enumerate() {
            let parts: Vec<String> = list
                .iter()
                .map(|o| format!("d{} char#{} {:?}", o.depth, o.character, o.name))
                .collect();
            println!("    frame {fi}: {}", parts.join(", "));
        }
    }
    if let Some(s) = m.shapes.get(&want) {
        println!(
            "  shape tag {}: {} fill(s), {} stroke(s), bounds {:?}",
            s.tag_code,
            s.fills.len(),
            s.strokes.len(),
            s.bounds
        );
        for (i, st) in s.strokes.iter().enumerate() {
            println!(
                "    stroke {i}: {:?} width {} · {} contour(s)",
                st.style.color,
                st.style.width_twips,
                st.contours.len()
            );
        }
    }
}
