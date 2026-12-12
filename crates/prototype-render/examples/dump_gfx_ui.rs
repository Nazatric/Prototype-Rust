//! Render the real GFx front-end through `prototype_render::gfx_ui` (the
//! path the device uses) into a PNG, and print the hit rectangles.
//!
//!   cargo run -p prototype-render --example dump_gfx_ui -- <outdir>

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
    .unwrap()
}

/// Real row labels: the shipped movies place one shared text field with the
/// placeholder `Default` in every row, and retail ActionScript fills it from
/// `_global.TextBible.GetString("$NEW")` …  This mirrors what
/// `prototype_android::frontend` does at load time.
const MENU_LABELS: [(&str, &str); 5] = [
    ("New", "NEW"),
    ("Continue", "CONTINUE"),
    ("Options", "OPTIONS"),
    ("Extra", "EXTRAS"),
    ("Quit", "QUIT"),
];

fn apply_real_labels(screen: &mut GfxScreen) -> usize {
    let archive = std::path::PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
    if !archive.is_file() {
        println!("  (no art.rcf: rows keep the shipped `Default` placeholder)");
        return 0;
    }
    let mut file = std::fs::File::open(&archive).unwrap();
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).unwrap();
    let want = prototype_rcf::hash_name(r"art\hud\fe_textbible.p3d.rz");
    let Some(entry) = entries.iter().find(|e| e.name_hash == want) else {
        println!("  (fe_textbible.p3d.rz missing)");
        return 0;
    };
    let data = prototype_rcf::read_member_payload(&mut file, entry).unwrap();
    let set = prototype_p3d::textbible::TextBibleSet::parse(&data).unwrap();
    let bible = set.default_language().unwrap();
    let mut n = 0;
    for (row, key) in MENU_LABELS {
        if let Some(text) = bible.get(key) {
            screen.set_button_label(row, text);
            n += 1;
        }
    }
    screen.set_button_label("Dev", "DEV MENU");
    println!(
        "  bible: {} keys ({}) -> {n} row labels + DEV MENU",
        bible.len(),
        bible.language
    );
    n
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "catalogs".into());
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    // Optional: the `mcOverlay` frame to advance to (the menu's border /
    // MAIN MENU header intro).  Unset = 0, the state the file ships.
    let overlay: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let (w, h) = (1280.0f32, 720.0f32);

    // 41 is where `protomainmenu.gfx` runs its own `stop()`; that is
    // the state the device now holds (see `Movie::stop_frame`).
    for (name, frame) in [("protomainmenu", 41usize), ("protohud", 0)] {
        let mut screen = load(name);
        if name == "protomainmenu" {
            apply_real_labels(&mut screen);
        }
        if name == "protohud" {
            // Same HUD state the device holds: the unmasked minimap sprite
            // is hidden until its runtime transform/feed exists.
            screen.hide_placement("map");
        }
        let f = screen.frame_with_overlay(frame, overlay, w, h);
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
        let path = out.join(format!("ui-{name}-frame{frame}-ov{overlay}.png"));
        std::fs::write(&path, canvas.to_png()).unwrap();
        println!(
            "{}: {} objects? {} triangles, {} texts, {} buttons -> {}",
            name,
            f.texts,
            f.triangles,
            f.texts,
            f.buttons.len(),
            path.display()
        );
        for b in &f.buttons {
            println!(
                "  button {:<9} rect {:>7.1},{:>7.1} .. {:>7.1},{:>7.1}  ({:.1}x{:.1})",
                b.name,
                b.rect[0],
                b.rect[1],
                b.rect[2],
                b.rect[3],
                b.rect[2] - b.rect[0],
                b.rect[3] - b.rect[1]
            );
        }
    }
}
