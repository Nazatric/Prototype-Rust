//! Offline proof of the authored DEV MENU (`prototype_render::ui`) exactly as
//! the Android app draws it: the same `build_ui` call, the same vertices, the
//! same hit rectangles, rasterised without a GPU.
//!
//! ```sh
//! cargo run -q --release -p prototype-android --example dev_panel -- /tmp/out
//! ```
//!
//! The shell's geometry is untextured (every vertex samples the atlas's
//! opaque-white texel), so this rasteriser only interpolates vertex colour.
//! It exists to show the page — the device draws the identical vertices.

use std::path::PathBuf;

use prototype_render::hud::HudVertex;
use prototype_render::ui::{build_ui, UiModel, UiPage};

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "/tmp/dev-panel".into()),
    );
    std::fs::create_dir_all(&out).unwrap();
    for (page, name) in [
        (UiPage::Dev, "dev"),
        (UiPage::Root, "root"),
        (UiPage::Graphics, "graphics"),
    ] {
        for (w, h) in [(1280u32, 720u32), (2452, 1220)] {
            let model = UiModel {
                open: true,
                page,
                fps: 60.0,
                pos: [-482.9, 23.5, 962.0],
                show_debug: true,
                hud_alpha: 1.0,
                version: String::from("0.2.9 (block 105)"),
                look_sensitivity: 1,
                dev_hud_all: name == "dev",
            };
            let (verts, layout) = build_ui(w as f32, h as f32, None, false, &model);
            let mut canvas = prototype_gfx::canvas::Canvas::new(w as usize, h as usize);
            canvas.clear([17, 18, 20]);
            rasterise(&verts, &mut canvas);
            let path = out.join(format!("dev-panel-{name}-{w}x{h}.png"));
            std::fs::write(&path, canvas.to_png()).unwrap();
            println!(
                "{name} {w}x{h}: {} verts, {} buttons, panel={:?} -> {}",
                verts.len(),
                layout.buttons.len(),
                layout.panel.map(|p| p.map(|v| v.round())),
                path.display()
            );
        }
    }
}

fn rasterise(verts: &[HudVertex], canvas: &mut prototype_gfx::canvas::Canvas) {
    let (w, h) = (canvas.width as f32, canvas.height as f32);
    for tri in verts.chunks_exact(3) {
        let mut xy = [[0.0f32; 2]; 3];
        let mut rgba = [[0.0f32; 4]; 3];
        for k in 0..3 {
            let v = &tri[k];
            xy[k] = [
                (v.pos[0] * 0.5 + 0.5) * w,
                (1.0 - (v.pos[1] * 0.5 + 0.5)) * h,
            ];
            rgba[k] = v.color;
        }
        let lo = |a: f32, b: f32, c: f32| a.min(b).min(c).floor().max(0.0) as i32;
        let hi = |a: f32, b: f32, c: f32| a.max(b).max(c).ceil().min(w - 1.0) as i32;
        let (x0, x1) = (lo(xy[0][0], xy[1][0], xy[2][0]), hi(xy[0][0], xy[1][0], xy[2][0]));
        let (y0, y1) = (
            lo(xy[0][1], xy[1][1], xy[2][1]),
            hi(xy[0][1], xy[1][1], xy[2][1]).min(h as i32 - 1),
        );
        let d = (xy[1][1] - xy[2][1]) * (xy[0][0] - xy[2][0])
            + (xy[2][0] - xy[1][0]) * (xy[0][1] - xy[2][1]);
        if d.abs() < 1e-9 {
            continue;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let l0 = ((xy[1][1] - xy[2][1]) * (fx - xy[2][0])
                    + (xy[2][0] - xy[1][0]) * (fy - xy[2][1]))
                    / d;
                let l1 = ((xy[2][1] - xy[0][1]) * (fx - xy[2][0])
                    + (xy[0][0] - xy[2][0]) * (fy - xy[2][1]))
                    / d;
                let l2 = 1.0 - l0 - l1;
                if l0 < -0.001 || l1 < -0.001 || l2 < -0.001 {
                    continue;
                }
                // Source-over, in the same painter order the GPU blends.
                let a = (l0 * rgba[0][3] + l1 * rgba[1][3] + l2 * rgba[2][3]).clamp(0.0, 1.0);
                if x >= 0 && y >= 0 && (x as usize) < canvas.width && (y as usize) < canvas.height {
                    let i = (y as usize * canvas.width + x as usize) * 4;
                    for k in 0..3 {
                        let c = l0 * rgba[0][k] + l1 * rgba[1][k] + l2 * rgba[2][k];
                        let dst = canvas.rgba[i + k] as f32;
                        canvas.rgba[i + k] =
                            (c * 255.0 * a + dst * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
                    }
                    canvas.rgba[i + 3] = 255;
                }
            }
        }
    }
}
