//! P1-21 probe: dump every `DefineShape*` tag in a shipped movie and
//! report whether `decode_define_shape` accepts it, with the payload hex
//! when it does not.
//!
//! ```sh
//! cargo run -q -p prototype-gfx --example shape_probe -- protovideooption
//! ```

fn main() {
    let name = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "protovideooption".into());
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/{name}.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).expect("read fixture");
    let f = prototype_gfx::GfxFile::parse(&bytes).expect("parse");
    let shapes: Vec<_> = f
        .tags
        .iter()
        .filter(|t| prototype_gfx::is_shape_tag(t.code))
        .collect();
    println!("{name}: {} tag(s), {} shape tag(s)", f.tags.len(), shapes.len());
    for t in shapes {
        let p = &bytes[t.payload.clone()];
        match prototype_gfx::decode_define_shape(t.code, p) {
            Ok(s) => println!(
                "  @{:#x} tag {} id {} OK: {} fill(s) {} stroke(s), bounds {:?}",
                t.header_offset,
                t.code,
                s.shape_id,
                s.fills.len(),
                s.strokes.len(),
                s.bounds
            ),
            Err(e) => {
                println!(
                    "  @{:#x} tag {} id {} FAIL {e:?} ({} B)",
                    t.header_offset,
                    t.code,
                    u16::from_le_bytes([p[0], p[1]]),
                    p.len()
                );
                print!("    hex:");
                for b in p {
                    print!(" {b:02x}");
                }
                println!();
            }
        }
    }
}
