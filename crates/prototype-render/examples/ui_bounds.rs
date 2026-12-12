//! Print every bitmap-fill shape reachable from a movie frame, with its
//! world-space bounding box in stage pixels (1280×720 for the menu).
//!
//! ```sh
//! cargo run --release -p prototype-render --example ui_bounds -- \
//!     protomainmenu.gfx 41 0
//! ```
//!
//! Arguments: movie, root frame, `mcOverlay` frame.  The point is to find
//! where the menu's frame/border art really sits, rather than guessing from
//! a flat-tint render (which hides the textures).

use std::path::PathBuf;

use prototype_gfx::shape::FillKind;
use prototype_gfx::{Matrix, Movie, PlacedObject};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load(name: &str) -> Movie {
    let dir = fixtures();
    let data = std::fs::read(dir.join(name)).unwrap();
    let mut m = Movie::parse(&data).unwrap();
    m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    m
}

struct Row {
    name: String,
    rect: [f32; 4],
    tris: usize,
    alpha: u8,
}

fn walk(
    m: &Movie,
    list: &[PlacedObject],
    parent: &Matrix,
    depth: usize,
    time: usize,
    overlay: usize,
    out: &mut Vec<Row>,
) {
    if depth > 10 {
        return;
    }
    for o in list {
        let world = o.matrix.concat(parent);
        if let Some(shape) = m.shapes.get(&o.character) {
            let mut min = [f32::INFINITY; 2];
            let mut max = [f32::NEG_INFINITY; 2];
            let mut name = String::from("solid");
            let mut tris = 0;
            for part in prototype_gfx::tess::shape_mesh(shape) {
                if let FillKind::Bitmap { bitmap_id, .. } = part.style {
                    if let Some(img) = m.images.get(&bitmap_id) {
                        name = img.file.clone();
                    }
                }
                for tri in &part.triangles { println!("    raw tri {:?}", tri); }
                    for tri in &part.triangles {
                        for p in tri {
                            let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                            let (x, y) = (tx as f32 / 20.0, ty as f32 / 20.0);
                            if let Some(m) = matrix.inverse_px() {
                                let bx = m[0] * x + m[2] * y + m[4];
                                let by = m[1] * x + m[3] * y + m[5];
                                println!("    stage ({x:.1},{y:.1}) -> bitmap ({bx:.1},{by:.1})");
                            }
                        }
                    }
                }
                for tri in &part.triangles {
                    tris += 1;
                    for p in tri {
                        let (tx, ty) = world.apply(p[0].round() as i32, p[1].round() as i32);
                        min = [min[0].min(tx as f32 / 20.0), min[1].min(ty as f32 / 20.0)];
                        max = [max[0].max(tx as f32 / 20.0), max[1].max(ty as f32 / 20.0)];
                    }
                }
            }
            if tris > 0 {
                out.push(Row {
                    name,
                    rect: [min[0], min[1], max[0], max[1]],
                    tris,
                    alpha: (o.color.mul[3] >> 8) as u8,
                });
            }
        } else if let Some(sp) = m.sprites.get(&o.character) {
            let t = if o.name.as_deref() == Some("mcOverlay") {
                overlay
            } else {
                time
            };
            let _ = sp;
            if let Some(frame) = m.sprite_frame_at(o.character, t) {
                walk(m, frame, &world, depth + 1, time, overlay, out);
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protomainmenu.gfx".into());
    let frame: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(41);
    let overlay: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let time: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(frame);
    let m = load(&name);
    let objects = m.frames.get(frame).map(|v| v.as_slice()).unwrap_or(&[]);
    let mut rows = Vec::new();
    walk(&m, objects, &Matrix::IDENTITY, 0, time, overlay, &mut rows);
    println!(
        "{name} frame {frame} time {time}, mcOverlay {overlay}: {} bitmap shapes",
        rows.len()
    );
    rows.sort_by(|a, b| {
        (a.rect[1], a.rect[0])
            .partial_cmp(&(b.rect[1], b.rect[0]))
            .unwrap()
    });
    for r in rows {
        println!(
            "  {:<28} {:>7.1},{:>7.1} .. {:>7.1},{:>7.1}  ({:>7.1}x{:>6.1})  {} tri  a={}",
            r.name,
            r.rect[0],
            r.rect[1],
            r.rect[2],
            r.rect[3],
            r.rect[2] - r.rect[0],
            r.rect[3] - r.rect[1],
            r.tris,
            r.alpha
        );
    }
}
