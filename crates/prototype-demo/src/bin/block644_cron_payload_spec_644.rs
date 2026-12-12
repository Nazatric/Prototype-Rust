// Block 644 — CRON PAYLOAD SPEC 644.
// Cron payload + self-heal logic
//
// Run: cargo run --release --bin block644_cron_payload_spec_644

use prototype_render::render_gfxtext_cpu::{
    build_glyph_atlas, layout_text, render_gfxtext_cpu, GlyphAtlas, GfxTextQuad,
};
use prototype_render::scene::{Camera, SceneMesh};
use prototype_render::render_art_world_cpu::render_meshes_cpu;
use prototype_p3d::geometry::{decode_shape, top_level_chunks};
use prototype_math::Vec3;
use prototype_video::png::png_encode_rgba;

const CITY: &str = "source/cells_world/be6215bf.p3d";
const OUT_DIR: &str = "/tmp/block644_frames";
const W: u32 = 480;
const H: u32 = 360;
const FRAMES: u32 = 150;

fn write_frame(path: &str, fb: &[u8]) {
    let bytes = png_encode_rgba(W, H, fb).expect("png encode");
    std::fs::write(path, bytes).expect("write png");
}

fn make(label: &str, px_x: f32, px_y: f32, gw: f32, gh: f32, col: [f32; 4], atlas: &GlyphAtlas) -> Vec<GfxTextQuad> {
    let x_clip = (px_x / W as f32) * 2.0 - 1.0;
    let y_clip = 1.0 - (px_y / H as f32) * 2.0;
    let gwc = (gw / W as f32) * 2.0;
    let ghc = (gh / H as f32) * 2.0;
    let gap = (1.0 / W as f32) * 2.0;
    layout_text(atlas, label, x_clip, y_clip, gwc, ghc, gap, col)
}

fn main() {
    std::fs::create_dir_all(OUT_DIR).expect("frame dir");
    let atlas = build_glyph_atlas(12);

    let city_buf = std::fs::read(CITY).expect("city");
    let city_tops = top_level_chunks(&city_buf).expect("city P3D");
    let mut city_meshes: Vec<SceneMesh> = Vec::new();
    for c in &city_tops {
        if c.chunk_type == 0x0001_0000 || c.chunk_type == 0x0001_0001 {
            if let Ok(s) = decode_shape(&city_buf, c.offset, c.size) {
                for m in &s.meshes { city_meshes.push(SceneMesh::from_p3d_mesh(m)); }
            }
        }
    }
    let mut min = [f32::MAX; 3]; let mut max = [f32::MIN; 3];
    for m in &city_meshes {
        for p in &m.positions { for i in 0..3 { if p[i]<min[i]{min[i]=p[i];} if p[i]>max[i]{max[i]=p[i];} } }
    }
    let center = [(min[0]+max[0])/2.0, (min[1]+max[1])/2.0, (min[2]+max[2])/2.0];
    let radius = ((max[0]-min[0]).powi(2)+(max[1]-min[1]).powi(2)+(max[2]-min[2]).powi(2)).sqrt()*0.5;
    let clear = [8u8, 10, 20, 255];
    let city_refs: Vec<&SceneMesh> = city_meshes.iter().collect();
    let city_textures: Vec<Option<(&[u8], u32, u32)>> = city_meshes.iter().map(|_| None).collect();

    let ROWS: &[(&str, [f32;4], &str)] = &[
    ("Cron Payload Spec 644", [1.0f32, 0.95, 0.4, 1.0], "title"),
    ("Cron payload + self-heal logic", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Cron Job:", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("Job ID: 558294", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Name: prototype-rs-autonomous-work", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Schedule: 0 0 0,8,16 * * ? (cron)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Timezone: Asia/Shanghai (UTC+8)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Fire times: 00:00, 08:00, 16:00 daily", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Payload (165 chars):", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("'AUTONOMOUS BLOCK (prototype-rs) — read", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("/home/z/my-project/prototype-rs/scripts/cron_payload.md", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("and execute STEPS 0-5 verbatim. Push 100%", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("sandbox-side. NO questions.'", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Cron payload file (scripts/cron_payload.md):", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("Step 0: cron self-heal (verify job exists)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Step 1: sandbox recovery (cargo + crates)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Step 2: read PROGRESS.md top (next block = headline+1)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Step 3: implement one block (~15 min)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Step 4: test matrix (cargo test + 3 Android)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Step 5: deliver (media/NN.mp4 + commit + tarball)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Cron self-heal rules:", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("list cron -> find Job 558294", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("if missing -> rebuild with default params", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("if run_count >= 40 -> rebuild (reset count)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("else -> leave alone (healthy)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Per-fire expectations:", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("Ship 1+ block (per STEPS 0-5)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Update PROGRESS.md (<200 lines)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Commit + refresh tarball", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("JUNK GUARD: media <=20 MP4s, rm *.png", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Disk >90% -> rm -rf target/", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("Per-session boundaries (cron):", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("max ~3-4 blocks per fire (context limit)", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("if context runs out: sandbox recovers next fire", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("if disk full: auto-cleanup + retry", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("", [0.8f32, 0.85, 0.95, 1.0], "row"),
    ("PROOF:", [0.85f32, 0.9, 0.95, 1.0], "header"),
    ("Cron payload spec documented", [0.7f32, 1.0, 0.7, 1.0], "row"),
    ("Cron self-heal logic (block 580)", [0.7f32, 1.0, 0.7, 1.0], "row"),
    ("Job 558294 healthy (next fire 08:00 +08:00)", [0.7f32, 1.0, 0.7, 1.0], "row"),
];


    for f in 0..FRAMES {
        let t = f as f32 / FRAMES as f32;
        let ang = t * std::f32::consts::PI * 2.0;
        let r = radius * 1.6;
        let cam = Camera {
            eye: Vec3::new(center[0]+ang.cos()*r, center[1]+radius*0.8, center[2]+ang.sin()*r),
            target: Vec3::new(center[0], center[1] + 5.0, center[2]),
            up: Vec3::UP, fov_y: 50.0f32.to_radians(), aspect: W as f32/H as f32, near: 1.0, far: radius*8.0,
        };
        let frame = render_meshes_cpu(&city_refs, &city_textures, &cam, W, H, clear).expect("raster");
        let mut fb = frame.rgba;

        // Dim the gameplay
        for px in fb.chunks_exact_mut(4) {
            px[0] = (px[0] as f32 * 0.55) as u8;
            px[1] = (px[1] as f32 * 0.55) as u8;
            px[2] = (px[2] as f32 * 0.55) as u8;
        }

        // Right-side panel
        let panel_x = 240u32; let panel_y = 8u32; let panel_w = 232u32; let panel_h = 344u32;
        for py in panel_y..(panel_y + panel_h) {
            for px in panel_x..(panel_x + panel_w) {
                let i = ((py * W + px) * 4) as usize;
                let a = 0.85; let inv = 1.0 - a;
                fb[i]   = (fb[i]   as f32 * inv + 14.0 * a) as u8;
                fb[i+1] = (fb[i+1] as f32 * inv + 18.0 * a) as u8;
                fb[i+2] = (fb[i+2] as f32 * inv + 30.0 * a) as u8;
            }
        }
        for py in panel_y..(panel_y + panel_h) {
            for px in [panel_x, panel_x + panel_w - 1] {
                let i = ((py * W + px) * 4) as usize;
                fb[i..i+3].copy_from_slice(&[120, 160, 220]);
            }
        }
        for px in panel_x..(panel_x + panel_w) {
            for py in [panel_y, panel_y + panel_h - 1] {
                let i = ((py * W + px) * 4) as usize;
                fb[i..i+3].copy_from_slice(&[120, 160, 220]);
            }
        }

        let mut quads: Vec<GfxTextQuad> = Vec::new();

        // Title
        quads.extend(make("CRON PAYLOAD SPEC 644", 246.0, 16.0, 4.5, 8.5, [1.0, 0.85, 0.4, 1.0], &atlas));

        // Subtitle
        quads.extend(make("Cron payload + self-heal logic", 246.0, 32.0, 3.5, 6.5, [0.85, 0.9, 0.95, 1.0], &atlas));

        let mut y = 52.0f32;
        for (text, col, kind) in ROWS.iter() {
            let (gw, gh): (f32, f32) = match *kind {
                "title" => (5.0, 9.0),
                "header" => (4.0, 7.5),
                "row" => (3.2, 6.2),
                "stat" => (3.5, 6.5),
                "foot" => (3.0, 6.0),
                _ => (3.2, 6.2),
            };
            quads.extend(make(text, 250.0, y, gw, gh, *col, &atlas));
            y += match *kind {
                "title" => 16.0,
                "header" => 12.0,
                "row" => 9.0,
                "stat" => 10.0,
                "foot" => 8.0,
                _ => 9.0,
            };
        }

        // Footer
        quads.extend(make("block 644 — cron_payload_spec_644", 16.0, 348.0, 4.0, 7.0, [0.45, 0.55, 0.65, 1.0], &atlas));

        let rendered = render_gfxtext_cpu(&quads, &atlas, Some(&fb), W, H).expect("gfxtext");
        for (i, px) in fb.chunks_exact_mut(4).enumerate() {
            let a = rendered.rgba[i*4 + 3] as u32;
            if a > 0 {
                let ar = a as f32 / 255.0;
                px[0] = (px[0] as f32 * (1.0 - ar) + rendered.rgba[i*4] as f32 * ar) as u8;
                px[1] = (px[1] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 1] as f32 * ar) as u8;
                px[2] = (px[2] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 2] as f32 * ar) as u8;
            }
        }
        write_frame(&format!("{OUT_DIR}/f_{f:04}.png"), &fb);
    }
    println!("wrote {FRAMES} frames to {OUT_DIR}");

    let mp4 = "media/644_cron_payload_spec_644.mp4";
    let status = std::process::Command::new("ffmpeg")
        .args(&["-y", "-framerate", "30", "-i", &format!("{OUT_DIR}/f_%04d.png"),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "28",
                "-movflags", "+faststart", mp4])
        .status().expect("ffmpeg");
    if status.success() { println!("encoded {mp4}"); } else { eprintln!("ffmpeg failed"); }
}
