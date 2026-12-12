//! Debug one glyph's contour structure and tessellation area.
use prototype_gfx::{tess, Movie};

fn main() {
    let fix = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../prototype-p3d/tests/fixtures/fonts_latin.gfx"
    );
    let data = std::fs::read(fix).expect("fonts");
    let mut m = Movie::parse(&data).expect("parse");
    let lib = Movie::parse(&data).unwrap();
    m.merge_font_library(&lib);
    let face = m.font("BodyFont").expect("BodyFont");
    for ch in ['D', 'A', 'e', '8', 'O'] {
        let i = face
            .font
            .glyphs
            .iter()
            .position(|g| g.code == ch as u32)
            .unwrap();
        let contours = face.font.contours(&face.payload, i).unwrap();
        let rings: Vec<Vec<[f32; 2]>> = contours.iter().map(tess::flatten).collect();
        let areas: Vec<f32> = rings
            .iter()
            .map(|r| {
                let mut a = 0.0;
                for i in 0..r.len() {
                    let p = r[i];
                    let q = r[(i + 1) % r.len()];
                    a += p[0] * q[1] - q[0] * p[1];
                }
                a * 0.5
            })
            .collect();
        let tris = tess::triangulate_contours(&rings);
        let tri_area: f32 = tris
            .iter()
            .map(|t| {
                ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                    - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
                    .abs()
                    * 0.5
            })
            .sum();
        if std::env::var("RING").is_ok() && ch == 'D' {
            for (k, r) in rings.iter().enumerate() {
                eprintln!("ring {k}:");
                for (i, p) in r.iter().enumerate() {
                    eprintln!("  {i}: {:.0},{:.0}", p[0], p[1]);
                }
            }
        }
        eprintln!(
            "{ch}: {} contours, areas {:?}, {} verts, {} tris, area {tri_area:.0}",
            contours.len(),
            areas.iter().map(|a| a.round()).collect::<Vec<_>>(),
            rings.iter().map(|r| r.len()).sum::<usize>(),
            tris.len()
        );
    }
}
