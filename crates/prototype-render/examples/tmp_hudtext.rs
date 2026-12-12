//! Scratch: print every `protohud.gfx` text field's shipped HTML.

use std::path::PathBuf;

use prototype_render::gfx_ui::GfxScreen;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype-p3d/tests/fixtures");
    let library = std::fs::read(dir.join("fonts_latin.gfx")).unwrap();
    let data = std::fs::read(dir.join("protohud.gfx")).unwrap();
    let d = dir.clone();
    let screen = GfxScreen::load(
        "protohud",
        &data,
        move |base| std::fs::read(d.join(format!("{base}.gfx"))).ok(),
        &library,
    )
    .unwrap();
    for (id, t) in &screen.movie.texts {
        println!("{id}: {}", t.html);
    }
}
