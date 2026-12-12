//! Rasterise a string with a shipped font, for visual proof of the glyphs.
//!
//! ```sh
//! cargo run -p prototype-gfx --example render_text -- out.png "DEFAULT" 96 BodyFont
//! ```

use prototype_gfx::canvas::Canvas;
use prototype_gfx::movie::EditText;
use prototype_gfx::Movie;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "text.png".into());
    let text = args.next().unwrap_or_else(|| "DEFAULT 0123 :".into());
    let size: u16 = args.next().and_then(|s| s.parse().ok()).unwrap_or(64);
    let face = args.next().unwrap_or_else(|| "BodyFont".into());

    let fix = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../prototype-p3d/tests/fixtures/fonts_latin.gfx"
    );
    let data = std::fs::read(fix).expect("fonts_latin.gfx");
    let mut m = Movie::parse(&data).expect("parse");
    let lib = Movie::parse(&data).expect("parse lib");
    m.merge_font_library(&lib);

    let field = EditText {
        id: 1,
        // 1000 px wide, 200 px tall (twips are 1/20 px).
        bounds: (0, 20000, 0, 4000),
        flags: 0x0080,
        font_id: None,
        font_height: size * 20,
        text_color: [255, 255, 255, 255],
        max_length: None,
        variable: String::new(),
        html: format!(
            "<p align=\"left\"><font face=\"{face}\" size=\"{size}\" color=\"#ffffff\">{text}</font></p>"
        ),
        align: 0,
        left_margin: 0,
        right_margin: 0,
        indent: 0,
        leading: 0,
    };

    let mut canvas = Canvas::new(1000, 200);
    canvas.clear([0, 0, 0]);
    let mut n = 0;
    for (tris, colour) in prototype_gfx::text::tessellate(&field, &m) {
        for t in &tris {
            let mut px = [[0.0f32; 2]; 3];
            for (k, p) in t.iter().enumerate() {
                px[k] = [p[0] / 20.0, p[1] / 20.0];
            }
            canvas.fill_triangle(px, colour);
            n += 1;
        }
    }
    std::fs::write(&out, canvas.to_png()).expect("write");
    eprintln!("{n} triangles -> {out}");
}
