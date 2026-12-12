//! Per-movie census of what the renderer would actually draw, frame by frame:
//! fill kinds, bitmap usage per image, nested sprite depth, and clip depths.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_census -- protostart.gfx
//! cargo run -p prototype-render --example gfx_census -- protomainmenu.gfx 0,41
//! ```
//!
//! Written to answer a specific question the reference screenshots raised:
//! the menu's background art and the title's logo bitmap do not appear in our
//! renders, so either the movie does not draw them at that frame or the
//! traversal is missing them.  This counts what is reachable from the root
//! display list with the same traversal `gfx_ui::GfxScreen::frame` uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use prototype_gfx::shape::FillKind;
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

#[derive(Default)]
struct Visit {
    /// image id -> (triangles, first frame)
    images: BTreeMap<u16, (usize, usize)>,
    /// solid fills drawn, by colour
    solids: BTreeMap<[u8; 4], usize>,
    gradients: usize,
    unsupported: usize,
    shape_triangles: usize,
    text_triangles: usize,
    sprite_visits: usize,
    /// placements with a clip depth (mask layers)
    clips: usize,
    max_depth: usize,
    /// image drawn somewhere but with no shape triangle (definitions only)
    images_defined: usize,
}

fn walk(
    m: &Movie,
    list: &[PlacedObject],
    frame: usize,
    depth: usize,
    v: &mut Visit,
    drawn: &mut BTreeMap<u16, usize>,
) {
    v.max_depth = v.max_depth.max(depth);
    for o in list {
        if o.clip_depth.is_some() {
            v.clips += 1;
        }
        if let Some(shape) = m.shapes.get(&o.character) {
            for part in prototype_gfx::tess::shape_mesh(shape) {
                match &part.style {
                    FillKind::Bitmap { bitmap_id, .. } => {
                        let e = drawn.entry(*bitmap_id).or_insert(0);
                        *e += part.triangles.len();
                    }
                    FillKind::Solid(c) => {
                        *v.solids.entry(*c).or_default() += 1;
                    }
                    FillKind::LinearGradient { .. } | FillKind::RadialGradient { .. } => {
                        v.gradients += 1;
                    }
                    FillKind::Unsupported(u) => {
                        v.unsupported += 1;
                        eprintln!("    unsupported fill kind {u} in shape {}", o.character);
                    }
                }
                v.shape_triangles += part.triangles.len();
            }
        } else if m.sprites.contains_key(&o.character) {
            v.sprite_visits += 1;
            if depth < 8 {
                // Same rule as the renderer: the nested sprite shows the frame
                // its own clock is on.  Use the root frame for now — the
                // renderer's `sprite_frame_at` does the same.
                if let Some(f) = m.sprite_frame_at(o.character, frame) {
                    walk(m, f, frame, depth + 1, v, drawn);
                }
            }
        } else if m.texts.contains_key(&o.character) {
            let field = &m.texts[&o.character];
            for (tris, _) in prototype_gfx::text::tessellate(field, m) {
                v.text_triangles += tris.len();
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protostart.gfx".into());
    let fix = fixtures();
    let m = load_movie(&fix, &name);

    let frames: Vec<usize> = match args.next() {
        Some(s) => s
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect(),
        None => {
            let mut v = vec![0usize];
            if let Some(s) = m.stop_frame {
                v.push(s);
            }
            v.push(m.frame_count.saturating_sub(1) as usize);
            v.dedup();
            v
        }
    };

    println!(
        "{name}: {} frames, defined images {}",
        m.frame_count,
        m.images.len()
    );
    for f in &frames {
        let mut v = Visit::default();
        let mut drawn: BTreeMap<u16, usize> = BTreeMap::new();
        if let Some(list) = m.frames.get(*f) {
            walk(&m, list, *f, 0, &mut v, &mut drawn);
        }
        println!(
            "  frame {f}: {} tris (text {}), {} sprite visit(s), max depth {}, {} clip(s)",
            v.shape_triangles, v.text_triangles, v.sprite_visits, v.max_depth, v.clips
        );
        println!(
            "    fills: {} gradient(s), {} unsupported",
            v.gradients, v.unsupported
        );
        let mut imgs: Vec<String> = Vec::new();
        for (id, tris) in &drawn {
            let file = m.images.get(id).map(|i| i.file.as_str()).unwrap_or("<shape>");
            imgs.push(format!("{file} id {id}: {tris} tri"));
        }
        if !imgs.is_empty() {
            for i in imgs {
                println!("    bitmap {i}");
            }
        }
        let mut solids: Vec<(&[u8; 4], &usize)> = v.solids.iter().collect();
        solids.sort_by(|a, b| b.1.cmp(a.1));
        let list: Vec<String> = solids
            .iter()
            .take(6)
            .map(|(c, n)| format!("#{:02x}{:02x}{:02x}{:02x}×{n}", c[0], c[1], c[2], c[3]))
            .collect();
        if !list.is_empty() {
            println!("    solid fills: {}", list.join(" "));
        }
    }
}
