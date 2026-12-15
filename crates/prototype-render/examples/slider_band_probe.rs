//! Print the placements a page's slider symbol carries on each sprite frame,
//! so the focus band's authored colour transforms can be read straight from
//! the shipped page movie instead of being inferred from `protolist.gfx`.
//!
//! ```sh
//! cargo run -q --release -p prototype-render --example slider_band_probe -- protoaudiooption sldMusic
//! ```

use std::path::PathBuf;

use prototype_gfx::{character_bounds, FillKind, Matrix, Movie, PlacedObject};

fn load(name: &str) -> Movie {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures");
    let data = std::fs::read(dir.join(format!("{name}.gfx"))).expect("read movie");
    let mut m = Movie::parse(&data).expect("parse movie");
    m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        Movie::parse(&std::fs::read(dir.join(format!("{base}.gfx"))).ok()?).ok()
    });
    m
}

fn find<'a>(movie: &'a Movie, objects: &'a [PlacedObject], want: &str) -> Option<(&'a PlacedObject, u16)> {
    for obj in objects {
        if obj.name.as_deref() == Some(want) {
            return Some((obj, obj.character));
        }
        if let Some(sprite) = movie.sprites.get(&obj.character) {
            for frame in &sprite.frames {
                if let Some(found) = find(movie, frame, want) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn dump(movie: &Movie, objects: &[PlacedObject], world: &Matrix, indent: usize) {
    for obj in objects {
        let m = obj.matrix.concat(world);
        let b = character_bounds(movie, obj.character, &m, 0, indent.min(7));
        println!(
            "{:indent$}d{:<3} {:<16} #{:<6} a={}+{} rgb={:?}+{:?} clip={:?} flags={:#04x} bounds={:?}",
            "",
            obj.depth,
            obj.name.as_deref().unwrap_or("-"),
            obj.character,
            obj.color.mul[3],
            obj.color.add[3],
            &obj.color.mul[..3],
            &obj.color.add[..3],
            obj.clip_depth,
            obj.flags,
            b.map(|r| [
                (r[0] * 10.0).round() / 10.0,
                (r[1] * 10.0).round() / 10.0,
                (r[2] * 10.0).round() / 10.0,
                (r[3] * 10.0).round() / 10.0,
            ]),
            indent = indent * 2
        );
        if let Some(shape) = movie.shapes.get(&obj.character) {
            let mesh = prototype_gfx::tess::shape_mesh_with_strokes(shape);
            let tris: usize = mesh.iter().map(|p| p.triangles.len()).sum();
            println!(
                "{:indent$}shape #{:<6} parts={} fills={} tris={}",
                "",
                obj.character,
                mesh.len(),
                shape.fills.len(),
                tris,
                indent = indent * 2 + 2
            );
            if std::env::var_os("TRIS").is_some() {
                for (pi, part) in mesh.iter().enumerate() {
                    for tri in &part.triangles {
                        println!(
                            "{:indent$}t{pi} {:?}",
                            "",
                            tri.iter()
                                .map(|p| [
                                    ((m.a as f32 * p[0] as f32 + m.c as f32 * p[1] as f32)
                                        / 20.0
                                        + m.tx as f32 / 20.0)
                                        .round()
                                        * 10.0
                                        / 10.0,
                                    ((m.b as f32 * p[0] as f32 + m.d as f32 * p[1] as f32)
                                        / 20.0
                                        + m.ty as f32 / 20.0)
                                        .round()
                                        * 10.0
                                        / 10.0
                                ])
                                .collect::<Vec<_>>(),
                            indent = indent * 2 + 2
                        );
                    }
                }
            }
            for part in &shape.fills {
                match &part.style {
                    FillKind::Bitmap { bitmap_id, .. } => println!(
                        "{:indent$}fill bitmap#{} {}",
                        "",
                        bitmap_id,
                        movie
                            .images
                            .get(bitmap_id)
                            .map(|i| i.file.as_str())
                            .unwrap_or("?"),
                        indent = indent * 2 + 2
                    ),
                    FillKind::Solid(c) => println!(
                        "{:indent$}fill solid {c:?}",
                        "",
                        indent = indent * 2 + 2
                    ),
                    other => println!("{:indent$}fill {other:?}", "", indent = indent * 2 + 2),
                }
            }
        }
        if let Some(sprite) = movie.sprites.get(&obj.character) {
            let all = std::env::var_os("ALL_FRAMES").is_some() && indent <= 3;
            let count = if all { sprite.frames.len() } else { 1 };
            for (fi, frame) in sprite.frames.iter().take(count).enumerate() {
                if all && indent <= 2 {
                    println!("{:indent$}-- sprite #{:<6} frame {fi}", "", obj.character, indent = indent * 2 + 2);
                }
                dump(movie, frame, &m, indent + 1);
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let movie_name = args.next().unwrap_or_else(|| "protoaudiooption".into());
    let want = args.next().unwrap_or_else(|| "sldMusic".into());
    let movie = load(&movie_name);
    let frame = movie.frames.first().expect("root frame");
    let (_, id) = find(&movie, frame, &want).unwrap_or_else(|| panic!("no placement named {want}"));
    let sprite = movie.sprites.get(&id).unwrap_or_else(|| panic!("#{id} is not a sprite"));
    println!("{movie_name}.{want} = sprite #{id}, {} frame(s)", sprite.frames.len());
    for (i, objects) in sprite.frames.iter().enumerate() {
        println!(" frame {i}:");
        dump(&movie, objects, &Matrix::IDENTITY, 1);
    }
}
