//! P1-21 probe: load one shipped option page through the same
//! `GfxScreen` the device paints, print its triangle/rect census and
//! write a PNG beside the report.
//!
//! ```sh
//! cargo run -q -p prototype-render --example page_probe -- protovideooption
//! ```

use std::path::PathBuf;

use prototype_render::gfx_ui::GfxScreen;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures")
}

fn load(name: &str) -> GfxScreen {
    let dir = fixtures();
    let data = std::fs::read(dir.join(format!("{name}.gfx"))).unwrap();
    let library = std::fs::read(dir.join("fonts_latin.gfx")).unwrap();
    let d = dir.clone();
    GfxScreen::load(
        name,
        &data,
        move |base| std::fs::read(d.join(format!("{base}.gfx"))).ok(),
        &library,
    )
    .expect("load")
}

fn main() {
    let name = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "protovideooption".into());
    let out = std::env::args().nth(2).unwrap_or_else(|| ".".into());
    let mut screen = load(&name);
    if name == "protovideooption" {
        // The device path performs `mcGammaImageAnchor.Load(...)` from
        // `CustomInitialize02`; mirror it here so the PNG shows the page
        // the player actually gets.
        let dir = fixtures();
        let data = std::fs::read(dir.join("protogammaimage.gfx")).unwrap();
        let gamma = prototype_gfx::Movie::parse(&data).expect("gamma movie");
        let filled = screen
            .movie
            .load_into_placement("mcGammaImageAnchor", &gamma);
        println!("gamma anchor: {filled} clip(s)");
    }
    // Mirror the settled page the device holds: the full-stage screen-change
    // transition is hidden, as are the widgets the page's ActionScript never
    // adds (`mcList`, the unnamed depth-13 gamma strip on VIDEO).
    screen.hide_placement("mcStatic");
    screen.hide_placement("mcList");
    if name == "protovideooption" {
        screen.hide_path("#13");
    }
    let (w, h) = (1280.0f32, 720.0f32);
    let f = screen.frame(2, w, h);
    println!(
        "{name}: {} triangles, {} rects, {} texts, {} buttons",
        f.triangles,
        f.rects.len(),
        f.texts,
        f.buttons.len()
    );
    let mut names: Vec<(&String, &[f32; 4])> = f.rects.iter().collect();
    names.sort_by(|a, b| a.0.cmp(b.0));
    for (n, r) in names {
        println!(
            "  {n:<24} {:>8.1},{:>8.1} .. {:>8.1},{:>8.1}",
            r[0], r[1], r[2], r[3]
        );
    }
    let mut canvas = prototype_gfx::Canvas::new(w as usize, h as usize);
    let bg = screen.background();
    canvas.clear([
        (bg[0] * 255.0) as u8,
        (bg[1] * 255.0) as u8,
        (bg[2] * 255.0) as u8,
    ]);
    for tri in f.verts.chunks_exact(3) {
        let mut t = [[0.0f32; 2]; 3];
        for (k, v) in tri.iter().enumerate() {
            t[k] = [
                (v.pos[0] * 0.5 + 0.5) * w,
                (1.0 - (v.pos[1] * 0.5 + 0.5)) * h,
            ];
        }
        let c = tri[0].color;
        canvas.fill_triangle(
            t,
            [
                (c[0] * 255.0) as u8,
                (c[1] * 255.0) as u8,
                (c[2] * 255.0) as u8,
                (c[3] * 255.0) as u8,
            ],
        );
    }
    let path = PathBuf::from(&out).join(format!("page-{name}.png"));
    std::fs::write(&path, canvas.to_png()).unwrap();
    println!("wrote {}", path.display());
}
