//! Offline proof of the authored on-screen gamepad over a bright/dark
//! split background, so contrast can be judged without an APK build.
//!
//! ```sh
//! cargo run --release -p prototype-render --example gamepad_preview -- \
//!     /tmp/pad.png 1280 720
//! ```
//!
//! The vertices come from `prototype_render::hud::build_gamepad` — the same
//! list the device uploads — so this is a faithful (CPU-rasterised) view.

use prototype_gfx::Canvas;
use prototype_render::hud::{build_gamepad, gamepad_layout, GamepadState, HudVertex};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "/tmp/pad.png".into());
    let w: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(1280.0);
    let h: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(720.0);
    let visible = args.next().map(|v| v != "0").unwrap_or(true);
    let active = args.next().map(|v| v != "0").unwrap_or(false);

    let mut c = Canvas::new(w as usize, h as usize);
    // Bright left half / dark right half, plus a pale band: the pad has to
    // read on all three (world concrete, night sky, tactical map).
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * w as usize + x) * 4;
            let (r, g, b) = if (x as f32) < w * 0.5 {
                (210, 200, 186)
            } else {
                (22, 24, 28)
            };
            c.rgba[i] = r;
            c.rgba[i + 1] = g;
            c.rgba[i + 2] = b;
            c.rgba[i + 3] = 255;
        }
    }
    let s = GamepadState {
        visible,
        move_active: active,
        move_axis: if active { (0.3, 0.8) } else { (0.0, 0.0) },
        look_active: active,
        look_axis: if active { (-0.6, 0.1) } else { (0.0, 0.0) },
        chip_active: false,
    };
    let verts = build_gamepad(w, h, &s);
    for tri in verts.chunks_exact(3) {
        let mut t = [[0.0f32; 2]; 3];
        let mut col = [0u32; 4];
        for (k, v) in tri.iter().enumerate() {
            t[k] = [
                (v.pos[0] + 1.0) * 0.5 * w,
                (1.0 - v.pos[1]) * 0.5 * h,
            ];
            for i in 0..4 {
                col[i] += (v.color[i] * 255.0) as u32;
            }
        }
        let colour = [
            (col[0] / 3) as u8,
            (col[1] / 3) as u8,
            (col[2] / 3) as u8,
            (col[3] / 3) as u8,
        ];
        c.fill_triangle(t, colour);
    }
    std::fs::write(&out, c.to_png()).expect("write png");
    let l = gamepad_layout(w, h);
    println!(
        "wrote {out} ({w}x{h}), {} vertices, radius {:.0}, move {:?}, look {:?}",
        verts.len(),
        l.radius,
        l.move_centre,
        l.look_centre
    );
}
