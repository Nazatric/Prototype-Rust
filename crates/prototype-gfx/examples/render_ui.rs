//! Render the shipped front-end movies to PNG, offline.
//!
//! Proves the decode end to end: dictionary, imported characters, display
//! list, tessellation, placement matrices and colour transforms all feed the
//! same code the on-device renderer uses.
//!
//! ```sh
//! cargo run -p prototype-gfx --example render_ui -- /path/to/out
//! ```
//!
//! Bitmap fills are painted with [`prototype_gfx::canvas::BITMAP_PLACEHOLDER`]
//! because their external `*.dds` members are not in this game-data install;
//! geometry, layout and text-field boxes are real.

use std::path::PathBuf;

use prototype_gfx::{canvas, Movie};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../prototype-p3d/tests/fixtures")
}

/// Load `name` plus everything it imports via `ImportAssets2`.
fn load(fix: &PathBuf, name: &str) -> Movie {
    let data = std::fs::read(fix.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut m = Movie::parse(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
    let linked = m.link_imports(|url| {
        let base = url.strip_suffix(".swf")?;
        let bytes = std::fs::read(fix.join(format!("{base}.gfx"))).ok()?;
        Movie::parse(&bytes).ok()
    });
    // The engine loads `fonts_latin.gfx` globally, outside any movie.
    let lib = std::fs::read(fix.join("fonts_latin.gfx")).expect("fonts_latin.gfx");
    let lib = Movie::parse(&lib).expect("fonts_latin");
    let fonts = m.merge_font_library(&lib);
    eprintln!(
        "{name}: {:.0}x{:.0} stage, {} frames, {} shapes, {} sprites, {} texts, {} images, {} imports linked",
        m.stage.0,
        m.stage.1,
        m.frame_count,
        m.shapes.len(),
        m.sprites.len(),
        m.texts.len(),
        m.images.len(),
        linked,
        );
    eprintln!("  {fonts} library fonts merged, {} glyphs total", m.glyph_count());
    m
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("catalogs"));
    std::fs::create_dir_all(&out).expect("create output dir");
    let fix = fixtures();

    // Main menu, mid fade-in so all six buttons are opaque.
    let menu = load(&fix, "protomainmenu.gfx");
    let (canvas, stats) = canvas::render_frame(&menu, 30, 1.0);
    let path = out.join("ui-mainmenu-frame30.png");
    std::fs::write(&path, canvas.to_png()).expect("write png");
    eprintln!(
        "{}: {}x{}, {} objects, {} triangles, {} text fields",
        path.display(),
        canvas.width,
        canvas.height,
        stats.objects,
        stats.triangles,
        stats.texts
    );

    // HUD frame 0.
    let hud = load(&fix, "protohud.gfx");
    let (canvas, stats) = canvas::render_frame(&hud, 0, 1.0);
    let path = out.join("ui-hud.png");
    std::fs::write(&path, canvas.to_png()).expect("write png");
    eprintln!(
        "{}: {}x{}, {} objects, {} triangles, {} text fields",
        path.display(),
        canvas.width,
        canvas.height,
        stats.objects,
        stats.triangles,
        stats.texts
    );
}
