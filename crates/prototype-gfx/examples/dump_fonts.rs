//! Print the font tables of a GFX member (temporary instrument).
use prototype_gfx::GfxFile;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("gfx path");
    let data = std::fs::read(&path).unwrap();
    let gfx = GfxFile::parse(&data).unwrap();
    for f in gfx.fonts().unwrap() {
        println!(
            "font {} name {:?} flags {:02x} glyphs {}",
            f.font_id, f.name, f.flags, f.payload_len
        );
    }
    for (font, p) in gfx.font_objects().unwrap() {
        {
            let p: &[u8] = p;
            println!(
                "{} layout {:?} glyphs {}",
                font.name,
                font.layout,
                font.glyphs.len()
            );
            for (i, g) in font.glyphs.iter().enumerate().take(8) {
                let c = font.contours(p, i);
                let n = c.as_ref().map(|v| v.len()).unwrap_or(0);
                let bbox = c.as_ref().ok().and_then(|v| {
                    let mut xs = vec![];
                    let mut ys = vec![];
                    for cc in v {
                        xs.push(cc.start.x);
                        ys.push(cc.start.y);
                        for s in &cc.segments {
                            match s {
                                prototype_gfx::Segment::Line { to } => {
                                    xs.push(to.x);
                                    ys.push(to.y)
                                }
                                prototype_gfx::Segment::Quad { control, to } => {
                                    xs.push(control.x);
                                    ys.push(control.y);
                                    xs.push(to.x);
                                    ys.push(to.y)
                                }
                            }
                        }
                    }
                    Some((*xs.iter().min()?, *xs.iter().max()?, *ys.iter().min()?, *ys.iter().max()?))
                });
                println!(
                    "  glyph {i} code {} advance {} contours {} bbox {:?}",
                    g.code, g.advance, n, bbox
                );
            }
        }
    }
}
