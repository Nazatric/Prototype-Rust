use prototype_gfx::{raster, GfxFile};

fn main() {
    let path = std::env::args().nth(1).expect("path");
    let data = std::fs::read(path).expect("read");
    let gfx = GfxFile::parse(&data).expect("parse");
    for font in gfx.font_tables().expect("fonts") {
        println!("font {} '{}' glyphs {}", font.font_id, font.name, font.glyphs.len());
        for code in [32u32, 65, 66, 79, 97, 103, 111] {
            if let Some((i, g)) = font.glyphs.iter().enumerate().find(|(_, g)| g.code == code) {
                match gfx.glyph_contours(&font, i) {
                    Ok(cs) => {
                        let segs: usize = cs.iter().map(|c| c.segments.len()).sum();
                        println!("  U+{code:04X} glyph {i} adv {} contours {} segs {}", g.advance, cs.len(), segs);
                        if code == 65 || code == 111 {
                            let bmp = raster::rasterize(&cs, 64, 64);
                            println!("    covered {} bounds {:?}", bmp.covered(), bmp.bounds());
                            for c in &cs {
                                let mut bx = (c.start.x, c.start.y, c.start.x, c.start.y);
                                for s in &c.segments {
                                    let to = match s { prototype_gfx::Segment::Line { to } => *to, prototype_gfx::Segment::Quad { to, .. } => *to };
                                    bx.0 = bx.0.min(to.x); bx.1 = bx.1.min(to.y);
                                    bx.2 = bx.2.max(to.x); bx.3 = bx.3.max(to.y);
                                }
                                println!("      contour start {:?} bbox {:?} segs {}", c.start, bx, c.segments.len());
                            }
                            for y in 28..=36 {
                                println!("    row {y}: {:?}", bmp.runs(y));
                            }
                            let (a,b,cc,d) = bmp.bounds().unwrap();
                            let (cx,cy)=((a+cc)/2,(b+d)/2);
                            println!("    centre ({cx},{cy}) = {}", bmp.get(cx,cy));
                        }
                    }
                    Err(e) => println!("  U+{code:04X} ERROR {e}"),
                }
            }
        }
    }
}
