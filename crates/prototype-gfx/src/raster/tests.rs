//! Raster tests against the real `PrototypeBodyPC` outlines.

use super::*;
use crate::{GfxFile, TAG_DEFINE_FONT3};

fn fixture() -> Vec<u8> {
    let path = format!(
        "{}/../prototype-gfx/tests/fixtures/fonts1.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn glyph(data: &[u8], code: u32) -> Vec<crate::Contour> {
    let gfx = GfxFile::parse(data).expect("parse");
    let font = &gfx.font_tables().expect("font tables")[0];
    assert_eq!(font.tag_code, TAG_DEFINE_FONT3);
    let idx = font
        .glyphs
        .iter()
        .position(|g| g.code == code)
        .unwrap_or_else(|| panic!("code {code}"));
    gfx.glyph_contours(font, idx).expect("contours")
}

#[test]
fn uppercase_a_rasterizes_to_legs_and_a_counter() {
    let data = fixture();
    let contours = glyph(&data, 65);
    let bmp = rasterize(&contours, 64, 64);
    let covered = bmp.covered();
    assert!(covered > 150, "'A' covered only {covered} pixels");
    assert!(covered < 64 * 64, "'A' filled the whole bitmap");
    let (x0, y0, x1, y1) = bmp.bounds().expect("bounds");
    assert!(x0 >= 2 && y0 >= 2 && x1 <= 62 && y1 <= 62, "margin");
    // Near the baseline an 'A' has two separate legs.
    let row = y1.saturating_sub(3).min(63);
    let runs = bmp.runs(row);
    assert!(
        runs.len() >= 2,
        "baseline row {row} should have two legs, got {runs:?}"
    );
}

#[test]
fn lowercase_o_has_an_empty_counter() {
    let data = fixture();
    let contours = glyph(&data, 111);
    let bmp = rasterize(&contours, 64, 64);
    let covered = bmp.covered();
    assert!(covered > 100, "'o' covered only {covered} pixels");
    let (x0, y0, x1, y1) = bmp.bounds().expect("bounds");
    let cx = (x0 + x1) / 2;
    let cy = (y0 + y1) / 2;
    assert_eq!(bmp.get(cx, cy), 0, "the centre of 'o' must be a hole");
}

#[test]
fn space_is_empty_at_every_size() {
    let data = fixture();
    let contours = glyph(&data, 32);
    assert!(contours.is_empty());
    for (w, h) in [(8, 8), (32, 32), (64, 64)] {
        let bmp = rasterize(&contours, w, h);
        assert_eq!(bmp.covered(), 0);
    }
}

#[test]
fn placed_raster_honours_origin_and_scale() {
    let data = fixture();
    let contours = glyph(&data, 65);
    // GFX font units are large (thousands per em), so 1.0 would be far
    // wider than any sane bitmap.  Pick a scale that renders the real
    // outline at ~300 px, leaving room for the +60 px origin.
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    for c in &contours {
        for (x, _) in flatten_contour(c, 16) {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
        }
    }
    let glyph_w = (max_x - min_x).max(1.0);
    let scale = 300.0 / glyph_w;
    let at_ten = rasterize_placed(&contours, 512, 512, scale, 10.0, 400.0);
    let at_sixty = rasterize_placed(&contours, 512, 512, scale, 60.0, 400.0);
    let (ax0, _, ax1, _) = at_ten.bounds().expect("A at 10");
    let (bx0, _, bx1, _) = at_sixty.bounds().expect("A at 60");
    assert!(
        (ax1 - ax0).abs_diff(bx1 - bx0) <= 1,
        "same scale must keep the width: {} vs {}",
        ax1 - ax0,
        bx1 - bx0
    );
    let shift = bx0 as i64 - ax0 as i64;
    assert!((49..=51).contains(&shift), "expected a 50 px shift, got {shift}");

    let double = rasterize_placed(&contours, 1024, 1024, scale * 2.0, 10.0, 800.0);
    let (dx0, _, dx1, _) = double.bounds().expect("A at 2x");
    let single_w = (ax1 - ax0) as f64;
    let double_w = (dx1 - dx0) as f64;
    let ratio = double_w / single_w;
    assert!(
        (1.8..=2.2).contains(&ratio),
        "2x scale should double the width, got {ratio}"
    );
}

#[test]
fn bitmap_geometry_helpers_are_consistent() {
    let mut bmp = Bitmap::new(10, 4);
    assert_eq!(bmp.covered(), 0);
    assert_eq!(bmp.bounds(), None);
    bmp.set(2, 1);
    bmp.set(7, 3);
    assert_eq!(bmp.covered(), 2);
    assert_eq!(bmp.bounds(), Some((2, 1, 8, 4)));
    assert_eq!(bmp.runs(1), vec![(2, 3)]);
    assert_eq!(bmp.runs(3), vec![(7, 8)]);
}
