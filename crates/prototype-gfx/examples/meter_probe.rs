//! Print the colour transforms the shipped `protoslider` meter uses.
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example meter_probe
//! ```

fn main() {
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/protolist.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).expect("read protolist.gfx");
    let m = prototype_gfx::Movie::parse(&bytes).expect("parse");
    for id in [31u16, 34u16] {
        let Some(sprite) = m.sprites.get(&id) else {
            println!("sprite {id} missing");
            continue;
        };
        println!("sprite {id}: {} frame(s)", sprite.frames.len());
        for (fi, frame) in sprite.frames.iter().enumerate() {
            for o in frame {
                println!(
                    "  frame {fi} depth {} char#{} {:?} mul={:?} add={:?}",
                    o.depth, o.character, o.name, o.color.mul, o.color.add
                );
            }
        }
    }
}
