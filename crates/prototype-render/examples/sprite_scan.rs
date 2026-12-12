//! Walk ONE sprite's own timeline in a shipped `.gfx` and report what each
//! frame would draw (objects, non-empty text, bitmap ids) — the tool behind
//! the front-end overlay work.
//!
//! ```sh
//! cargo run --release -p prototype-render --example sprite_scan -- \
//!     protomainmenu.gfx 5 0,20,41,80,120,156
//! ```
//!
//! `protomainmenu.gfx`'s `mcOverlay` (character 5, 157 frames) holds the menu's
//! frame/border art, the `MAIN MENU` screen name and the control hints, but it
//! is stopped on frame 0 in the shipped data; retail ActionScript advances it.
//! This prints what is reachable at each frame so the port can pick the real
//! state instead of guessing.

use std::path::{Path, PathBuf};

use prototype_gfx::{Movie, PlacedObject};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load_movie(fix: &Path, name: &str) -> Movie {
    let data = std::fs::read(fix.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut m = Movie::parse(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
    m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(fix.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    let lib = std::fs::read(fix.join("fonts_latin.gfx")).expect("fonts_latin.gfx");
    let lib = Movie::parse(&lib).expect("fonts_latin");
    m.merge_font_library(&lib);
    m
}

fn text_of(m: &Movie, id: u16) -> Option<String> {
    let field = m.texts.get(&id)?;
    let raw = &field.html;
    // The stored markup is what the movie carries; show it one line.
    Some(raw.replace('\n', " "))
}

fn walk(
    m: &Movie,
    list: &[PlacedObject],
    depth: usize,
    out: &mut Vec<String>,
) {
    if depth > 10 {
        return;
    }
    for o in list {
        let pad = "  ".repeat(depth + 1);
        if let Some(shape) = m.shapes.get(&o.character) {
            let mut bitmaps = Vec::new();
            for part in prototype_gfx::tess::shape_mesh(shape) {
                if let prototype_gfx::shape::FillKind::Bitmap { bitmap_id, .. } = part.style {
                    let name = m
                        .images
                        .get(&bitmap_id)
                        .map(|i| i.file.as_str())
                        .unwrap_or("<?>");
                    bitmaps.push(format!("{name}#{bitmap_id} {}tri", part.triangles.len()));
                }
            }
            out.push(format!(
                "{pad}shape {} a={} {}",
                o.character,
                o.color.mul[3],
                bitmaps.join(", ")
            ));
        } else if let Some(sp) = m.sprites.get(&o.character) {
            let name = o.name.as_deref().unwrap_or("");
            let fw = o.matrix.a as f64 / 65536.0;
            let fh = o.matrix.d as f64 / 65536.0;
            out.push(format!(
                "{pad}sprite {} {name:?} {}f stop={:?} a={} pos=({:.1},{:.1}) scale=({fw:.3},{fh:.3})",
                o.character,
                sp.frames.len(),
                sp.stop,
                o.color.mul[3],
                o.matrix.tx as f64 / 20.0,
                o.matrix.ty as f64 / 20.0,
            ));
        } else if let Some(t) = text_of(m, o.character) {
            let field = &m.texts[&o.character];
            out.push(format!(
                "{pad}text {} {:?} {:?} a={} size={}",
                o.character,
                o.name.as_deref().unwrap_or(""),
                t,
                o.color.mul[3],
                field.font_height,
            ));
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protomainmenu.gfx".into());
    let sprite: u16 = args
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    let frames: Vec<usize> = match args.next() {
        Some(s) => s
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect(),
        None => vec![0],
    };
    let m = load_movie(&fixtures(), &name);

    let Some(sp) = m.sprites.get(&sprite) else {
        panic!("{name}: no sprite character {sprite}");
    };
    println!(
        "{name}: sprite {sprite} — {} frames, stop={:?}",
        sp.frames.len(),
        sp.stop
    );
    for f in frames {
        let Some(list) = sp.frames.get(f) else {
            println!("  frame {f}: <out of range>");
            continue;
        };
        let mut out = Vec::new();
        walk(&m, list, 0, &mut out);
        println!("  frame {f}: {} object(s)", out.len());
        for line in out.iter().take(60) {
            println!("{line}");
        }
        if out.len() > 60 {
            println!("    … {} more", out.len() - 60);
        }
    }
}
