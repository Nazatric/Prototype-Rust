//! Offline proof of the retail developer menu: `art\hud\protodevmenu.gfx`
//! with the 14 visible rows ActionScript attaches from the shipped
//! `protoListButton` component, the real mission/location names, the
//! selected row's highlight state and the expanded list's arrows.
//!
//! This is the same `GfxScreen` path the device draws (overlay placements,
//! atlas, labels, forced frames), rasterised on the CPU with atlas sampling
//! so the bitmap row/button art is what the phone shows.
//!
//! ```sh
//! cargo run --release -p prototype-render --example devmenu_preview -- \
//!     /storage/emulated/0/Antigem /tmp/out mission
//! ```
//!
//! Third argument: `mission` (mission list open), `location` (location list
//! open) or `closed` (the initial screen, both lists shut).

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use prototype_gfx::{Canvas, ImageAtlas};
use prototype_render::gfx_ui::GfxScreen;
use prototype_render::hud::HudVertex;
use prototype_render::ui_bitmaps;

const MEMBERS: [&str; 9] = [
    r"art\hud\protodevmenu.gfx",
    r"art\hud\protolist.gfx",
    r"art\hud\stdframe.gfx",
    r"art\hud\fonts_latin.gfx",
    r"art\hud\gfxfontlib.gfx",
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
    r"art\hud\fe_resourcetable.p3d.rz",
];

const STAGE_W: usize = 1280;
const STAGE_H: usize = 720;

/// Geometry measured from the retail screenshots (see
/// `prototype_android::frontend`).
const LIST_X: f32 = 780.3;
const LIST_X_LOCATION: f32 = 812.1;
const LIST_TOP: f32 = 99.3;
const ROW_H: f32 = 35.0;
const ROW_HALF: f32 = 17.5;
const ROWS: usize = 14;
const UP_Y: f32 = 76.8;
const DOWN_Y: f32 = 611.8;

const TEXT_SELECTED: &str = "#ffff99";
const TEXT_NORMAL: &str = "#ffa448";

fn member(
    file: &mut File,
    entries: &[prototype_rcf::RcfDirEntry],
    name: &str,
) -> Option<Vec<u8>> {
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
    let which = args.next().unwrap_or_else(|| "mission".into());
    let tick: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    std::fs::create_dir_all(&out).expect("out dir");

    let mut file = File::open(root.join("art.rcf")).expect("art.rcf");
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    let mut found: HashMap<String, Vec<u8>> = HashMap::new();
    for name in MEMBERS {
        match member(&mut file, &entries, name) {
            Some(b) => {
                found.insert(name.to_string(), b);
            }
            None => eprintln!("missing member: {name}"),
        }
    }

    let bank_names = [
        r"art\hud\fe_ingame.p3d.rz",
        r"art\hud\fe_permanent.p3d.rz",
        r"art\hud\fe_frontend.p3d.rz",
    ];
    let banks: Vec<&[u8]> = bank_names
        .iter()
        .filter_map(|n| found.get(*n).map(|b| b.as_slice()))
        .collect();
    let aliases = found
        .get(r"art\hud\fe_resourcetable.p3d.rz")
        .map(|b| ui_bitmaps::parse_shared_images(b))
        .unwrap_or_default();
    let (atlas, stats) = ui_bitmaps::build_atlas(&banks, &aliases, 4096);
    println!(
        "atlas {}x{}: {} decoded, {} aliased, {} skipped, {} failed",
        atlas.width,
        atlas.height,
        stats.decoded,
        stats.aliased,
        stats.skipped,
        stats.failed.len()
    );

    if std::env::var("DUMP_TEX").is_ok() {
        for name in ["protolist__I4.dds", "protolist__IB.dds", "protolist__I29.dds"] {
            if let Some(e) = atlas.entry(name) {
                let x0 = (e.u0 * atlas.width as f32) as usize;
                let y0 = (e.v0 * atlas.height as f32) as usize;
                print!("{name}: {}x{}", e.width, e.height);
                for dy in 0..e.height.min(4) {
                    for dx in 0..e.width.min(4) {
                        let o = ((y0 + dy as usize) * atlas.width as usize + x0 + dx as usize) * 4;
                        print!(" {:?}", &atlas.rgba[o..o + 4]);
                    }
                    print!(" |");
                }
                println!();
            }
        }
    }
    let library = found
        .get(r"art\hud\fonts_latin.gfx")
        .cloned()
        .expect("fonts_latin.gfx");
    let dev_bytes = found
        .get(r"art\hud\protodevmenu.gfx")
        .cloned()
        .expect("protodevmenu.gfx");

    let sibling = |base: &str| -> Option<Vec<u8>> {
        let base = base.trim_end_matches(".swf").trim_end_matches(".SWF");
        // Archive paths use backslashes, which `Path` does not treat as a
        // separator off Windows.  Take the leaf by hand.
        fn leaf(n: &str) -> &str {
            n.rsplit(|c| c == '\\' || c == '/').next().unwrap_or(n)
        }
        let want = format!(r"art\hud\{base}.gfx");
        found.get(&want).cloned().or_else(|| {
            found
                .iter()
                .find(|(n, _)| {
                    Path::new(leaf(n))
                        .file_stem()
                        .map(|s| s.to_string_lossy().eq_ignore_ascii_case(base))
                        .unwrap_or(false)
                })
                .map(|(_, b)| b.clone())
        })
    };
    let mut screen =
        GfxScreen::load("protodevmenu", &dev_bytes, sibling, &library).expect("load GfxScreen");
    screen.set_atlas(std::sync::Arc::new(atlas.clone()));

    for o in screen.movie.frames.first().map(|f| f.as_slice()).unwrap_or(&[]) {
        println!("root d{} {:?} char#{} color mul={:?} add={:?}", o.depth, o.name, o.character, o.color.mul, o.color.add);
    }
    // `Initialize01`: both lists start hidden.
    screen.hide_placement("mcMissionList");
    screen.hide_placement("mcLocationList");
    if std::env::var("HIDE_FRAME").is_ok() {
        screen.hide_placement("mcFrame");
    }
    if let Ok(v) = std::env::var("HIDE_CHAR") {
        use std::collections::BTreeSet;
        let chars: BTreeSet<u16> = v.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let frame = screen
            .movie
            .frames
            .first()
            .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcFrame")))
            .and_then(|o| screen.movie.sprite_frame_raw(o.character, 0))
            .map(|_| ());
        if frame.is_some() {
            let frame_id = screen
                .movie
                .frames
                .first()
                .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcFrame")))
                .map(|o| o.character)
                .unwrap();
            if let Some(sprite) = screen.movie.sprites.get_mut(&frame_id) {
                for f in &mut sprite.frames { f.retain(|o| !chars.contains(&o.character)); }
                println!("hidden root chars {chars:?} from every mcFrame frame");
            }
        }
    }
    if let Ok(v) = std::env::var("HIDE_PLACE") {
        for n in v.split(',') {
            screen.hide_placement(n.trim());
        }
    }

    let row_character = screen
        .movie
        .frames
        .first()
        .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcBtnMission")))
        .map(|o| o.character)
        .expect("mcBtnMission");
    let arrow_character = screen
        .movie
        .frames
        .first()
        .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcMissionList")))
        .map(|o| o.character)
        .and_then(|list| {
            screen
                .movie
                .sprite_frame_raw(list, 0)
                .and_then(|f| {
                    f.iter()
                        .find(|o| o.name.as_deref() == Some("mcUpArrow"))
                        .map(|o| o.character)
                })
        })
        .expect("mcUpArrow");

    // The retail component fades its highlight in from `_alpha` 0; bake
    // the settled 0.35 the screenshots show on frame 1's bar shape.
    let bar_shapes: Vec<u16> = screen
        .movie
        .sprites
        .get(&row_character)
        .and_then(|s| s.frames.get(1))
        .map(|f| {
            f.iter()
                .filter(|o| screen.movie.shapes.contains_key(&o.character))
                .map(|o| o.character)
                .collect()
        })
        .unwrap_or_default();
    if let Some(f) = screen
        .movie
        .sprites
        .get_mut(&row_character)
        .and_then(|s| s.frames.get_mut(1))
    {
        for o in f.iter_mut() {
            if bar_shapes.contains(&o.character) {
                o.color.mul[3] = 90;
            }
        }
    }
    // The bar is a flat black texture reddened only by the CXFORM ADD;
    // the packed path multiplies texture by colour, so a solid stands in.
    for id in &bar_shapes {
        if let Some(shape) = screen.movie.shapes.get_mut(id) {
            for fill in shape.fills.iter_mut() {
                if matches!(fill.style, prototype_gfx::FillKind::Bitmap { .. }) {
                    fill.style = prototype_gfx::FillKind::Solid([0, 0, 0, 255]);
                }
            }
        }
    }

    // The registry's first 14 names, in registration order.  The shipped
    // script fills both arrays with the same `0..fe_GetNumMissions()`
    // loop; every one of the first 14 missions is in `manhattan`.
    let missions = [
        "Infected_Test",
        "Millitary_Test",
        "MissionPackage_Test",
        "NIS_Test",
        "PropTest_1",
        "PropTest_10",
        "PropTest_2",
        "PropTest_3",
        "PropTest_4",
        "PropTest_5",
        "PropTest_6",
        "PropTest_7",
        "PropTest_8",
        "PropTest_9",
    ];
    let locations = ["manhattan"; 14];

    let (open, names, x, focus) = match which.as_str() {
        "location" => (true, &locations[..], LIST_X_LOCATION, "location"),
        "closed" => (false, &missions[..], LIST_X, "mission"),
        _ => (true, &missions[..], LIST_X, "mission"),
    };

    let focus_mission = focus == "mission";
    screen.set_button_label(
        "mcBtnMission",
        format!(
            "<p align=\"left\"><font color=\"{}\">SELECT MISSION</font></p>",
            if focus_mission { TEXT_SELECTED } else { TEXT_NORMAL }
        ),
    );
    screen.set_button_label(
        "mcBtnLocation",
        format!(
            "<p align=\"left\"><font color=\"{}\">SELECT LOCATION</font></p>",
            if focus_mission { TEXT_NORMAL } else { TEXT_SELECTED }
        ),
    );
    screen.set_sprite_frame("mcBtnMission", if focus_mission { 1 } else { 0 });
    screen.set_sprite_frame("mcBtnLocation", if focus_mission { 0 } else { 1 });

    if let Ok(f) = std::env::var("SWEEP") {
        let sweep = screen
            .movie
            .sprite_frame_raw(row_character, 1)
            .and_then(|f| {
                f.iter().find_map(|o| {
                    screen
                        .movie
                        .sprites
                        .get(&o.character)
                        .filter(|s| s.frames.len() == 11)
                        .map(|_| o.character)
                })
            });
        if let Some(sweep) = sweep {
            screen.set_character_frame(sweep, f.parse().unwrap_or(0));
            println!("sweep #{sweep} -> frame {f}");
        }
    }
    if open {
        for (i, name) in names.iter().take(ROWS).enumerate() {
            let row = format!("devRow{i}");
            let y = LIST_TOP + ROW_HALF + ROW_H * i as f32;
            let selected = i == 0;
            assert!(screen.add_overlay_sprite(
                &row,
                row_character,
                x,
                y,
                1.0,
                if selected { 1 } else { 0 }
            ));
            screen.set_placement_label(
                &row,
                format!(
                    "<p align=\"left\"><font color=\"{}\">{name}</font></p>",
                    if selected { TEXT_SELECTED } else { TEXT_NORMAL }
                ),
            );
        }
        screen.add_overlay_sprite("devUpArrow", arrow_character, x, UP_Y, 1.0, 0);
        // The down chevron is the same shipped character mirrored on Y.
        screen.add_overlay_sprite_scaled(
            "devDownArrow",
            arrow_character,
            x,
            DOWN_Y,
            1.0,
            -1.0,
            0,
        );
    }

    let frame = screen.frame(tick, STAGE_W as f32, STAGE_H as f32);
    let mut canvas = Canvas::new(STAGE_W, STAGE_H);
    // The retail screenshots put the menu over the paused world; a dark red
    // stands in for it so the translucent black highlight bars are visible.
    canvas.clear([64, 6, 6]);
    for tri in frame.verts.chunks_exact(3) {
        draw_triangle(&mut canvas, tri, &atlas);
    }
    let path = out.join(format!("devmenu-{which}-{tick}.png"));
    std::fs::write(&path, canvas.to_png()).expect("write png");
    println!(
        "wrote {}: {} triangles, {} texts, {} rects, {} overlay",
        path.display(),
        frame.triangles,
        frame.texts,
        frame.rects.len(),
        screen.overlay_len()
    );
    let mut rects: Vec<_> = frame.rects.iter().collect();
    rects.sort_by(|a, b| a.0.cmp(b.0));
    for (name, r) in rects {
        println!(
            "  rect {name:<16} {:7.1},{:6.1} .. {:7.1},{:6.1}",
            r[0], r[1], r[2], r[3]
        );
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
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
        - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if area.abs() < 1e-3 {
        return;
    }
    let minx = p.iter()
        .map(|q| q[0])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as i32;
    let maxx = p.iter()
        .map(|q| q[0])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .min(w as f32 - 1.0) as i32;
    let miny = p.iter()
        .map(|q| q[1])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as i32;
    let maxy = p.iter()
        .map(|q| q[1])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .min(h as f32 - 1.0) as i32;
    for y in miny..=maxy {
        for x in minx..=maxx {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((p[1][0] - px) * (p[2][1] - py) - (p[2][0] - px) * (p[1][1] - py))
                / area;
            let w1 = ((p[2][0] - px) * (p[0][1] - py) - (p[0][0] - px) * (p[2][1] - py))
                / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let tu = uv[0][0] * w0 + uv[1][0] * w1 + uv[2][0] * w2;
            let tv = uv[0][1] * w0 + uv[1][1] * w1 + uv[2][1] * w2;
            let tx = (tu * atlas.width as f32) as i32;
            let ty = (tv * atlas.height as f32) as i32;
            let o = ((ty.clamp(0, atlas.height as i32 - 1) * atlas.width as i32
                + tx.clamp(0, atlas.width as i32 - 1))
                * 4) as usize;
            let src = [
                atlas.rgba[o] as f32 / 255.0 * c[0],
                atlas.rgba[o + 1] as f32 / 255.0 * c[1],
                atlas.rgba[o + 2] as f32 / 255.0 * c[2],
                atlas.rgba[o + 3] as f32 / 255.0 * c[3],
            ];
            let d = ((y as usize) * w + x as usize) * 4;
            for k in 0..4 {
                let dst = canvas.rgba[d + k] as f32 / 255.0;
                let v = src[k] + dst * (1.0 - src[3]);
                canvas.rgba[d + k] = (v.clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }
}
