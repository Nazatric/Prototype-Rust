//! Offline proof of the shipped Options page: `art\hud\protooptions.gfx`
//! with its `ImportAssets2` siblings resolved from the same archive, the
//! three live rows the movie labels in `Initialize01`, the selected row's
//! shipped highlight frame and the imported `StdOverlay` held at
//! `STATIC_INTRO_END` (frame 87 of 157).
//!
//! This is the same `GfxScreen` path the device draws (atlas, labels,
//! forced frames, page overlay), rasterised on the CPU so the bitmap row
//! art is what the phone shows.
//!
//! ```sh
//! cargo run --release -p prototype-render --example options_preview -- \
//!     /storage/emulated/0/Antigem /tmp/out 31 0
//! ```

use std::fs::File;
use std::path::PathBuf;

use prototype_gfx::{Canvas, ImageAtlas};
use prototype_render::gfx_ui::GfxScreen;
use prototype_render::hud::HudVertex;
use prototype_render::ui_bitmaps;

const PAGE: &str = r"art\hud\protooptions.gfx";
const SIBLINGS: [&str; 7] = [
    r"art\hud\protooptionsoverlay.gfx",
    r"art\hud\stdoverlay.gfx",
    r"art\hud\protolist.gfx",
    r"art\hud\protocontrols.gfx",
    r"art\hud\stdframe.gfx",
    r"art\hud\gfxfontlib.gfx",
    r"art\hud\fonts_latin.gfx",
];
const BANKS: [&str; 4] = [
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
    r"art\hud\fe_resourcetable.p3d.rz",
];

const STAGE_W: usize = 1280;
const STAGE_H: usize = 720;

/// `StdOverlay` frame `STATIC_INTRO_END`.
const OVERLAY_SETTLED: usize = 87;

/// Text-bible strings (English) the page fills its widgets from.
const ROWS: [(&str, &str); 3] = [
    ("mcOptionBtn0", "VIDEO"),
    ("mcOptionBtn1", "AUDIO"),
    ("mcOptionBtn2", "CONTROLS"),
];

fn member(file: &mut File, entries: &[prototype_rcf::RcfDirEntry], name: &str) -> Option<Vec<u8>> {
    let want = prototype_rcf::hash_name(name);
    let entry = entries.iter().find(|e| e.name_hash == want)?;
    prototype_rcf::read_member_payload(file, entry).ok()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "/storage/emulated/0/Antigem".into()),
    );
    let out = PathBuf::from(args.next().unwrap_or_else(|| "/tmp".into()));
    let reveal: u16 = args.next().and_then(|a| a.parse().ok()).unwrap_or(31);
    let overlay: usize = std::env::var("OVERLAY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(OVERLAY_SETTLED);
    let selection: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    std::fs::create_dir_all(&out).expect("out dir");

    let mut file = File::open(root.join("art.rcf")).expect("art.rcf");
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");

    let page = member(&mut file, &entries, PAGE).expect("protooptions.gfx");
    let library = member(&mut file, &entries, SIBLINGS[6]).expect("fonts_latin.gfx");
    let mut siblings: Vec<(String, Vec<u8>)> = Vec::new();
    for name in &SIBLINGS[..6] {
        let bytes = member(&mut file, &entries, name).expect(name);
        let leaf = name.rsplit('\\').next().unwrap_or(name);
        let key = leaf.trim_end_matches(".gfx").to_ascii_lowercase();
        siblings.push((key, bytes));
    }

    let banks: Vec<Vec<u8>> = BANKS[..3]
        .iter()
        .map(|n| member(&mut file, &entries, n).expect(n))
        .collect();
    let aliases =
        ui_bitmaps::parse_shared_images(&member(&mut file, &entries, BANKS[3]).expect(BANKS[3]));
    let refs: Vec<&[u8]> = banks.iter().map(|b| b.as_slice()).collect();
    let (atlas, stats) = ui_bitmaps::build_atlas(&refs, &aliases, 4096);
    println!(
        "atlas {}x{}: {} decoded, {} aliased, {} skipped, {} failed",
        atlas.width,
        atlas.height,
        stats.decoded,
        stats.aliased,
        stats.skipped,
        stats.failed.len()
    );

    // Resolve every `ImportAssets2` by archive leaf name, exactly like
    // `FrontEnd::open_page` fetches siblings.
    let sibling = |url: &str| -> Option<Vec<u8>> {
        let base = url.trim_end_matches(".swf").trim_end_matches(".SWF");
        let leaf = base
            .rsplit(|c| c == '\\' || c == '/')
            .next()
            .unwrap_or(base);
        let key = leaf.to_ascii_lowercase();
        siblings
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, b)| b.clone())
    };

    let mut screen =
        GfxScreen::load("protooptions", &page, sibling, &library).expect("load GfxScreen");
    screen.set_atlas(std::sync::Arc::new(atlas.clone()));

    // `Initialize01`: the fourth row is invisible.
    assert!(screen.hide_placement("mcOptionBtn3"));
    screen.set_placement_label("mcScreenName", "<p align=\"left\">OPTIONS</p>");
    screen.set_placement_label("mcHint1", "<p align=\"right\">BACK</p>");
    screen.set_placement_label("mcHint2", "<p align=\"right\">CONFIRM</p>");
    for (i, (placement, text)) in ROWS.iter().enumerate() {
        let colour = if i == selection { "#ffa448" } else { "#c80000" };
        screen.set_placement_label(
            placement,
            format!(
                "<p align=\"left\"><font face=\"BodyFont\" size=\"21\" color=\"{colour}\" \
                 letterSpacing=\"2.000000\" kerning=\"1\">{text}</font></p>"
            ),
        );
        assert!(screen.set_sprite_frame(placement, if i == selection { 1 } else { 0 }));
    }
    // The row container's 32-frame `INTRO` is driven to its settled frame.
    assert!(screen.set_sprite_frame("mcOptionButtons", reveal));

    let root = screen.movie.stop_frame.unwrap_or(0);
    let frame = screen.frame_with_overlay(root, overlay, STAGE_W as f32, STAGE_H as f32);
    let mut canvas = Canvas::new(STAGE_W, STAGE_H);
    // The retail page sits over the paused world; a dark blue stands in so
    // the overlay bars and highlight are visible.
    canvas.clear([12, 16, 24]);
    for tri in frame.verts.chunks_exact(3) {
        draw_triangle(&mut canvas, tri, &atlas);
    }

    let path = out.join(format!("options-reveal{reveal}-sel{selection}.png"));
    std::fs::write(&path, canvas.to_png()).expect("write png");
    println!(
        "wrote {}: {} triangles, {} texts, {} rects",
        path.display(),
        frame.triangles,
        frame.texts,
        frame.rects.len()
    );
    let mut buttons: Vec<_> = frame.buttons.iter().collect();
    buttons.sort_by(|a, b| a.depth.cmp(&b.depth));
    for b in buttons {
        println!("  button {:<16} {:?}", b.placement, b.rect);
    }
}

/// Sample the atlas (solid vertices carry `WHITE_UV`, whose texel is
/// opaque white) and alpha-blend one triangle.  This mirrors the GPU's
/// single textured pipeline.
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
            let a = (tex[3] as f32 / 255.0) * c[3];
            if a <= 0.0 {
                continue;
            }
            let dst = (y as usize * w + x as usize) * 4;
            for k in 0..3 {
                let src = tex[k] as f32 * c[k];
                canvas.rgba[dst + k] =
                    (src * a + canvas.rgba[dst + k] as f32 * (1.0 - a)).clamp(0.0, 255.0) as u8;
            }
            canvas.rgba[dst + 3] = 255;
        }
    }
}
