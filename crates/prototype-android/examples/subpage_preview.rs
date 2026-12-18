//! Offline proof of the shipped option *sub-pages*: `protovideooption.gfx`,
//! `protoaudiooption.gfx` and `protocontrolleroption.gfx` decoded through the
//! same [`FrontEnd::open_page`] path the device uses (imports resolved from
//! `art.rcf`, profile values from `Saves/profile.bin`, nav row highlighted,
//! console-only overlay widgets hidden), then rasterised on the CPU so the
//! shipped row/overlay bitmaps are what the PNG shows.
//!
//! ```sh
//! cargo run --release -p prototype-android --example subpage_preview -- \
//!     video /tmp/pages
//! ```

use std::path::PathBuf;

use prototype_android::frontend::{FrontEnd, PageId, PAGE_OVERLAY_SETTLED};
use prototype_gfx::{Canvas, ImageAtlas};
use prototype_render::hud::HudVertex;

const STAGE_W: usize = 1280;
const STAGE_H: usize = 720;

fn page_id(name: &str) -> Option<PageId> {
    match name {
        "video" => Some(PageId::Video),
        "audio" => Some(PageId::Audio),
        "controller" => Some(PageId::Controller),
        "options" => Some(PageId::Options),
        "difficulty" => Some(PageId::Difficulty),
        "extras" => Some(PageId::Extras),
        "credits" => Some(PageId::Credits),
        "saveload" => Some(PageId::SaveLoad),
        _ => None,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let which = args.next().unwrap_or_else(|| "video".into());
    let out = PathBuf::from(args.next().unwrap_or_else(|| "/tmp".into()));
    let overlay: usize = std::env::var("OVERLAY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(PAGE_OVERLAY_SETTLED);
    let art = PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
    let page = page_id(&which).unwrap_or_else(|| panic!("unknown page '{which}'"));
    std::fs::create_dir_all(&out).expect("out dir");

    // The credit roll reads `scripts\credits_english.txt` out of
    // `scripts.rcf`, so the preview hands the loader both archives.
    let scripts = PathBuf::from("/storage/emulated/0/Antigem/scripts.rcf");
    let mut archives = vec![art.clone()];
    if scripts.is_file() {
        archives.push(scripts);
    }
    let mut fe = FrontEnd::load(&archives).expect("load front-end");
    fe.open_page(page).expect("open page");
    // Preview dirty/focused states too: `SELECT=2 EDIT_ROW=2` focuses row 2
    // and taps it (the page's normal tap path).
    if let Ok(sel) = std::env::var("SELECT") {
        let sel: usize = sel.trim().parse().unwrap_or(0);
        fe.page_select(sel);
    }
    if let Ok(row) = std::env::var("EDIT_ROW") {
        let row: usize = row.trim().parse().unwrap_or(0);
        let res = fe.page_edit_row(row, None);
        println!("edit row {row}: {res:?}, selection {}", fe.page_selection());
    }
    if page == PageId::Credits {
        // The roll is the shipped `credits_english.txt`; `CREDIT_T` scrubs
        // the playhead so a frame in the middle of the roll can be checked.
        fe.page_credits_start();
        let t: f32 = std::env::var("CREDIT_T")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        fe.page_credits_advance(t);
    }
    let reveal = std::env::var("REVEAL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| fe.page_reveal_frames());
    let frame = fe
        .page_frame(reveal, overlay, STAGE_W as f32, STAGE_H as f32)
        .expect("page frame");

    // `PIXEL=x,y` lists every triangle whose bounding box contains that stage
    // pixel, in draw order — the quick way to find what paints (or covers)
    // something without an image tool.
    if let Some(spec) = std::env::var_os("PIXEL") {
        let spec = spec.to_string_lossy().to_string();
        let (px, py): (f32, f32) = {
            let mut it = spec.split(',');
            (
                it.next().unwrap().trim().parse().unwrap(),
                it.next().unwrap().trim().parse().unwrap(),
            )
        };
        for (i, tri) in frame.verts.chunks_exact(3).enumerate() {
            let inside = {
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                let (mut top, mut bot) = (f32::INFINITY, f32::NEG_INFINITY);
                for v in tri {
                    let x = (v.pos[0] * 0.5 + 0.5) * STAGE_W as f32;
                    let y = (1.0 - (v.pos[1] * 0.5 + 0.5)) * STAGE_H as f32;
                    lo = lo.min(x);
                    hi = hi.max(x);
                    top = top.min(y);
                    bot = bot.max(y);
                }
                px >= lo && px <= hi && py >= top && py <= bot
            };
            if inside {
                println!("tri {i} c={:?} uv={:?}", tri[0].color, tri[0].uv);
            }
        }
    }
    let mut canvas = Canvas::new(STAGE_W, STAGE_H);
    canvas.clear([12, 16, 24]);
    for tri in frame.verts.chunks_exact(3) {
        draw_triangle(&mut canvas, tri, &fe.atlas);
    }
    // `CROP=x0,y0,x1,y1,scale` writes a zoomed crop as well, so a row can be
    // inspected at 2-3x without an image tool on the device.
    if let Ok(crop) = std::env::var("CROP") {
        let n: Vec<usize> = crop.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        if n.len() == 5 {
            let (x0, y0, x1, y1, scale) = (n[0], n[1], n[2].min(STAGE_W), n[3].min(STAGE_H), n[4].max(1));
            let mut zoom = Canvas::new((x1 - x0) * scale, (y1 - y0) * scale);
            for y in 0..zoom.height {
                for x in 0..zoom.width {
                    let px = canvas.pixel(x0 + x / scale, y0 + y / scale);
                    let i = (y * zoom.width + x) * 4;
                    zoom.rgba[i..i + 4].copy_from_slice(&px);
                }
            }
            let cpath = out.join(format!("page-{which}-crop-{x0}-{y0}.png"));
            std::fs::write(&cpath, zoom.to_png()).expect("write crop");
            println!("wrote {}", cpath.display());
        }
    }
    let path = out.join(format!("page-{which}-reveal{reveal}.png"));
    std::fs::write(&path, canvas.to_png()).expect("write png");
    println!(
        "wrote {}: {} triangles, {} texts, {} rects",
        path.display(),
        frame.triangles,
        frame.texts,
        frame.rects.len()
    );
    if std::env::var_os("RECTS").is_some() {
        let mut rects: Vec<_> = frame.rects.iter().collect();
        rects.sort_by(|a, b| a.0.cmp(b.0));
        for (name, r) in rects {
            println!("  rect {name:<16} {r:?}");
        }
    }
    let mut rows: Vec<_> = frame
        .buttons
        .iter()
        .filter(|b| {
            b.placement.starts_with("mcOptionBtn") || b.placement.starts_with("mcButton")
        })
        .collect();
    rows.sort_by(|a, b| a.depth.cmp(&b.depth));
    for b in rows {
        println!("  row {:<16} {:?}", b.placement, b.rect);
    }
}

fn probe_px() -> Option<(i32, i32)> {
    let raw = std::env::var("GFX_PIX").ok()?;
    let mut it = raw.split(',');
    Some((
        it.next()?.trim().parse().ok()?,
        it.next()?.trim().parse().ok()?,
    ))
}

fn draw_triangle(canvas: &mut Canvas, tri: &[HudVertex], atlas: &ImageAtlas) {
    let w = canvas.width;
    let h = canvas.height;
    let mut p = [[0.0f32; 2]; 3];
    let mut uv = [[0.0f32; 2]; 3];
    for (k, v) in tri.iter().enumerate() {
        p[k] = [
            (v.pos[0] * 0.5 + 0.5) * w as f32,
            (1.0 - (v.pos[1] * 0.5 + 0.5)) * h as f32,
        ];
        uv[k] = v.uv;
    }
    let c = tri[0].color;
    // Full CXFORM as the GPU shader computes it: `texel * colour + bias`.
    let bias = tri[0].bias;
    let area =
        (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if area.abs() < 1e-3 {
        return;
    }
    let minx = p
        .iter()
        .map(|q| q[0])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as i32;
    let maxx = p
        .iter()
        .map(|q| q[0])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .min(w as f32 - 1.0) as i32;
    let miny = p
        .iter()
        .map(|q| q[1])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as i32;
    let maxy = p
        .iter()
        .map(|q| q[1])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .min(h as f32 - 1.0) as i32;
    for y in miny..=maxy {
        for x in minx..=maxx {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let w0 = ((p[1][0] - px) * (p[2][1] - py) - (p[2][0] - px) * (p[1][1] - py)) / area;
            let w1 = ((p[2][0] - px) * (p[0][1] - py) - (p[0][0] - px) * (p[2][1] - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let u = uv[0][0] * w0 + uv[1][0] * w1 + uv[2][0] * w2;
            let v = uv[0][1] * w0 + uv[1][1] * w1 + uv[2][1] * w2;
            let tx = (u * atlas.width as f32).clamp(0.0, atlas.width as f32 - 1.0) as usize;
            let ty = (v * atlas.height as f32).clamp(0.0, atlas.height as f32 - 1.0) as usize;
            let o = (ty * atlas.width as usize + tx) * 4;
            let tex = &atlas.rgba[o..o + 4];
            let a = (tex[3] as f32 / 255.0) * c[3] + bias[3];
            if a <= 0.0 {
                continue;
            }
            if let Some((px0, py0)) = probe_px() {
                if x == px0 && y == py0 {
                    eprintln!(
                        "  px({x},{y}) tex={:?} c={:?} a={a:.3}",
                        tex, c
                    );
                }
            }
            let dst = (y as usize * w + x as usize) * 4;
            for k in 0..3 {
                let src = tex[k] as f32 * c[k] + bias[k] * 255.0;
                canvas.rgba[dst + k] =
                    (src * a + canvas.rgba[dst + k] as f32 * (1.0 - a)).clamp(0.0, 255.0) as u8;
            }
            canvas.rgba[dst + 3] = 255;
        }
    }
}
