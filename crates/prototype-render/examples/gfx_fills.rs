//! Print every fill in a shape character, including gradient stops/matrices.
//!
//! ```sh
//! cargo run -p prototype-render --example gfx_fills -- protolist 5 12
//! cargo run -p prototype-render --example gfx_fills -- protodevmenu-dev
//! ```

use std::path::PathBuf;

use prototype_gfx::{FillKind, Movie, tess};

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "protolist".into());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures");
    let (base, all) = match name.as_str() {
        "protodevmenu-dev" => ("protodevmenu", true),
        other => (other, false),
    };
    let data = std::fs::read(dir.join(format!("{base}.gfx"))).unwrap();
    let mut movie = Movie::parse(&data).unwrap();
    movie.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(dir.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    let ids: Vec<u16> = if all {
        movie.shapes.keys().copied().collect()
    } else {
        args.map(|a| a.parse().unwrap()).collect()
    };
    for id in ids {
        let Some(shape) = movie.shapes.get(&id) else {
            println!("#{id} not a shape");
            continue;
        };
        println!("#{id}: {} fills, {} strokes", shape.fills.len(), shape.strokes.len());
        for (i, fill) in shape.fills.iter().enumerate() {
            match &fill.style {
                FillKind::Solid(c) => println!("  fill {i}: solid #{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3]),
                FillKind::Bitmap { bitmap_id, matrix } => {
                    let file = movie.images.get(bitmap_id).map(|im| im.file.as_str());
                    println!(
                        "  fill {i}: bitmap #{bitmap_id} {file:?} matrix a={} b={} c={} d={} tx={} ty={}",
                        matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty
                    );
                }
                FillKind::LinearGradient { matrix, stops } => {
                    println!("  fill {i}: linear gradient matrix a={} b={} c={} d={} tx={} ty={} stops={stops:?}", matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty);
                }
                FillKind::RadialGradient { matrix, focal, stops } => {
                    println!("  fill {i}: radial gradient focal={focal} matrix a={} b={} c={} d={} tx={} ty={} stops={stops:?}", matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty);
                }
                other => println!("  fill {i}: {other:?}"),
            }
        }
        let _ = tess::shape_mesh(shape);
    }
}
