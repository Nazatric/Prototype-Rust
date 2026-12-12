//! Tests against the two shipped GFX fixtures plus synthetic malformed
//! streams.  The fixture numbers (612/511 tags, one font) were measured
//! on the real bytes, not copied from a demo.

use super::*;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../prototype-p3d/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn protohud_walks_every_tag_to_exact_eof() {
    let data = fixture("protohud.gfx");
    let gfx = GfxFile::parse(&data).expect("parse protohud");
    assert_eq!(gfx.version, 8);
    assert_eq!(gfx.declared_len as usize, data.len());
    assert_eq!(gfx.rect_bits, 16);
    assert_eq!(gfx.tags.len(), 612);
    let last = gfx.tags.last().expect("tags");
    assert_eq!(last.code, 0);
    assert_eq!(last.len(), 0);
    assert_eq!(last.payload.end, data.len());
}

#[test]
fn protohud_font_is_real_and_named() {
    let data = fixture("protohud.gfx");
    let gfx = GfxFile::parse(&data).expect("parse protohud");
    let fonts = gfx.fonts().expect("fonts");
    assert_eq!(fonts.len(), 1, "the fixture carries one DefineFont3");
    let f = &fonts[0];
    assert_eq!(f.tag_code, TAG_DEFINE_FONT3);
    assert_eq!(f.font_id, 0x0091);
    assert_eq!(f.flags, 0x04);
    assert_eq!(f.language, 1);
    assert_eq!(f.name, "PrototypeDigital");
    assert_eq!(f.payload_len, 34, "the whole font tag is only 34 bytes");
}

#[test]
fn mainmenu_has_no_fonts_but_is_fully_indexed() {
    let data = fixture("protomainmenu.gfx");
    let gfx = GfxFile::parse(&data).expect("parse mainmenu");
    assert_eq!(gfx.rect_bits, 16);
    assert_eq!(gfx.tags.len(), 511);
    assert!(gfx.fonts().expect("fonts").is_empty());
    assert_eq!(gfx.tags.last().unwrap().payload.end, data.len());
}

#[test]
fn variable_rect_width_is_honoured() {
    // A 14-bit RECT moves the first tag to 0x14; this is the real header
    // shape of the tiny texture GFX members in art.rcf.
    let nbits = 14u8;
    let rect_bytes = (5 + 4 * nbits as usize).div_ceil(8);
    let mut v = Vec::new();
    v.extend_from_slice(b"GFX\x08");
    let payload_len = 2usize; // one end tag
    let total = 8 + rect_bytes + 4 + payload_len;
    v.extend_from_slice(&(total as u32).to_le_bytes());
    let mut rect = vec![0u8; rect_bytes];
    rect[0] = nbits << 3;
    v.extend_from_slice(&rect);
    v.extend_from_slice(&0u16.to_le_bytes()); // frame rate
    v.extend_from_slice(&1u16.to_le_bytes()); // frame count
    v.extend_from_slice(&0u16.to_le_bytes()); // End tag
    let gfx = GfxFile::parse(&v).expect("synthetic 14-bit rect");
    assert_eq!(gfx.rect_bits, 14);
    assert_eq!(gfx.tags.len(), 1);
    assert_eq!(gfx.tags[0].header_offset, 8 + rect_bytes + 4);
}

#[test]
fn bad_magic_and_bad_lengths_fail_closed() {
    let data = fixture("protohud.gfx");
    let mut bad = data.clone();
    bad[0] = b'X';
    assert!(matches!(GfxFile::parse(&bad), Err(GfxError::BadMagic)));

    let mut bad = data.clone();
    bad[4] ^= 0x01;
    assert!(matches!(
        GfxFile::parse(&bad),
        Err(GfxError::DeclaredLength { .. })
    ));

    assert!(matches!(GfxFile::parse(&data[..8]), Err(GfxError::TooShort)));
}

#[test]
fn tag_overrun_is_an_error_not_a_silent_stop() {
    // nbits 16 => 9 rect bytes; then 4 header bytes; then a tag that
    // claims 8 payload bytes while only 2 follow.
    let mut v = Vec::new();
    v.extend_from_slice(b"GFX\x08");
    let total = 8 + 9 + 4 + 2 + 2;
    v.extend_from_slice(&(total as u32).to_le_bytes());
    let mut rect = vec![0u8; 9];
    rect[0] = 16 << 3;
    v.extend_from_slice(&rect);
    v.extend_from_slice(&0u16.to_le_bytes());
    v.extend_from_slice(&0u16.to_le_bytes());
    // code=1, len=8 => word = (1 << 6) | 8
    v.extend_from_slice(&(((1u16 << 6) | 8).to_le_bytes()));
    v.extend_from_slice(&[0, 0]);
    match GfxFile::parse(&v) {
        Err(GfxError::TagOverrun { code, len, .. }) => {
            assert_eq!(code, 1);
            assert_eq!(len, 8);
        }
        other => panic!("expected TagOverrun, got {other:?}"),
    }
}

#[test]
fn trailing_bytes_after_end_tag_are_rejected() {
    let data = fixture("protohud.gfx");
    let mut long = data.clone();
    long.extend_from_slice(&[0, 0]);
    let n = (long.len() as u32).to_le_bytes();
    long[4..8].copy_from_slice(&n);
    assert!(
        matches!(GfxFile::parse(&long), Err(GfxError::TrailingBytes(2))),
        "two zero bytes after the End tag"
    );
}

fn real_font_fixture() -> Vec<u8> {
    let path = format!(
        "{}/../prototype-gfx/tests/fixtures/fonts1.gfx",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn real_font_tables_decode_three_fonts_with_243_glyphs_each() {
    let data = real_font_fixture();
    let gfx = GfxFile::parse(&data).expect("parse fonts1");
    let fonts = gfx.font_tables().expect("font tables");
    assert_eq!(fonts.len(), 3);
    let names: Vec<_> = fonts.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        ["PrototypeBodyPC", "PrototypeSubtitle", "PrototypeTitlePC"]
    );
    for f in &fonts {
        assert_eq!(f.tag_code, TAG_DEFINE_FONT3);
        assert_eq!(f.glyphs.len(), 243);
        assert_eq!(f.glyphs[0].code, 32);
        assert_eq!(f.glyphs[223].code, 255);
        assert_eq!(f.glyphs[242].code, 8482, "trademark sign");
        let layout = f.layout.expect("layout flag 0x80 is set");
        assert!(layout.ascent > 0);
        assert!(layout.descent > 0);
        // Advances are positive for printable glyphs.
        assert!(f.glyphs[33].advance > 0);
    }
}

#[test]
fn real_glyph_outlines_decode_to_contours() {
    let data = real_font_fixture();
    let gfx = GfxFile::parse(&data).expect("parse fonts1");
    let font = &gfx.font_tables().expect("font tables")[0];
    let idx = font.glyphs.iter().position(|g| g.code == 65).expect("'A'");
    let contours = gfx.glyph_contours(font, idx).expect("decode 'A'");
    assert!(!contours.is_empty(), "'A' must have at least one contour");
    let segs: usize = contours.iter().map(|c| c.segments.len()).sum();
    assert!(segs >= 4, "'A' has multiple edges, got {segs}");
    let bounds = contours.iter().fold(
        (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        |(x0, y0, x1, y1), c| {
            let mut b = (c.start.x, c.start.y, c.start.x, c.start.y);
            for s in &c.segments {
                let p = match s {
                    Segment::Line { to } => *to,
                    Segment::Quad { control, to } => {
                        b.0 = b.0.min(control.x);
                        b.1 = b.1.min(control.y);
                        b.2 = b.2.max(control.x);
                        b.3 = b.3.max(control.y);
                        *to
                    }
                };
                b.0 = b.0.min(p.x);
                b.1 = b.1.min(p.y);
                b.2 = b.2.max(p.x);
                b.3 = b.3.max(p.y);
            }
            (x0.min(b.0), y0.min(b.1), x1.max(b.2), y1.max(b.3))
        },
    );
    assert!(bounds.0 < bounds.2 && bounds.1 < bounds.3, "non-empty bounds");
    assert!(bounds.2 - bounds.0 > 1000, "glyph wider than 1000 twips");

    let space = font.glyphs.iter().position(|g| g.code == 32).expect("space");
    assert!(gfx
        .glyph_contours(font, space)
        .expect("decode space")
        .is_empty());
}

#[test]
fn font_table_corruption_fails_closed() {
    let data = real_font_fixture();
    let gfx = GfxFile::parse(&data).expect("parse fonts1");
    let fonts = gfx.font_tables().expect("font tables");
    // Out-of-range glyph index is an error, not a panic.
    assert_eq!(
        gfx.glyph_contours(&fonts[0], 9999),
        Err(GfxError::GlyphIndexOutOfRange(9999))
    );
}

