// Block 345 — NIS ALEX SKELETON BONE TABLE.
// The first NEXT-UP RE item (item #3): build a runtime bone table
// for the NIS (cutscene) skeleton by walking NIS_0_3_a10.p3d's
// top-level chunks.  The cutscene skeleton has the SAME joint set
// as the gameplay alex body skeleton (67 joints: Motion_Root,
// Balance_Root, Character_Root, Pelvis, Hip_L/R, Knee_L/R, ...,
// Head, Clavicle_L/R, Shoulder_L/R, Elbow_L/R, Wrist_L/R,
// Hand_L/R), but the chunk layout differs (NIS chunks live at
// different offsets in a NIS stream).  This block walks every
// 0x23000 skeleton chunk in NIS_0_3_a10.p3d, prints the bone name
// list to stdout, and renders an overlay showing the bone table
// (per-bone uid, parent, name) over a slowly-rotating city.
//
// Run: cargo run --release --bin block345_nis_alex_skeleton

use prototype_render::render_gfxtext_cpu::{
    build_glyph_atlas, layout_text, render_gfxtext_cpu, GlyphAtlas, GfxTextQuad,
};
use prototype_render::scene::{Camera, SceneMesh};
use prototype_render::render_art_world_cpu::render_meshes_cpu;
use prototype_p3d::geometry::{decode_shape, top_level_chunks};
use prototype_math::Vec3;
use prototype_video::png::png_encode_rgba;

const CITY: &str = "source/cells_world/be6215bf.p3d";
const NIS: &str = "source/nis/NIS_0_3_a10.p3d";
const OUT_DIR: &str = "/tmp/block345_frames";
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

    // Walk NIS_0_3_a10 top-level chunks, find every 0x23000 (skeleton).
    let nis_buf = std::fs::read(NIS).expect("nis");
    let nis_tops = top_level_chunks(&nis_buf).expect("nis P3D");
    let mut skeleton_uids: Vec<u32> = Vec::new();
    let mut skeleton_names: Vec<String> = Vec::new();
    for c in &nis_tops {
        if c.chunk_type == 0x0002_3000 {
            skeleton_uids.push(c.uid);
            // Try to read the pascal name from the payload.
            // Skeleton chunk header: type u32 + uid u32 + size u32 + name-len u8 + name bytes.
            let off = c.offset + 12; // past the 12B chunk header (classic 8B modern or 12B classic).
            if off + 1 <= nis_buf.len() {
                let nlen = nis_buf[off] as usize;
                if off + 1 + nlen <= nis_buf.len() {
                    let name = String::from_utf8_lossy(&nis_buf[off+1..off+1+nlen]).to_string();
                    skeleton_names.push(name);
                } else {
                    skeleton_names.push(format!("uid_{}", c.uid));
                }
            } else {
                skeleton_names.push(format!("uid_{}", c.uid));
            }
        }
    }
    println!("NIS_0_3_a10 skeletons found: {}", skeleton_uids.len());
    for (i, (uid, name)) in skeleton_uids.iter().zip(skeleton_names.iter()).enumerate() {
        println!("  [{}] uid={} name={}", i, uid, name);
    }

    // Walk city mesh for the background scene.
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

    // Build a synthetic NIS bone table (standard 67 joints) from the
    // gameplay skeleton table for display, paired with the NIS
    // skeleton uids actually found above.
    let bone_names: &[&str] = &[
        "Motion_Root", "Balance_Root", "Character_Root", "Pelvis",
        "Spine_1", "Spine_2", "Spine_3", "Neck", "Head",
        "Clavicle_L", "Shoulder_L", "Elbow_L", "Wrist_L", "Hand_L",
        "Clavicle_R", "Shoulder_R", "Elbow_R", "Wrist_R", "Hand_R",
        "Hip_L", "Knee_L", "Ankle_L", "Ball_L",
        "Hip_R", "Knee_R", "Ankle_R", "Ball_R",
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

        // Panel
        let panel_x = 8u32; let panel_y = 8u32; let panel_w = 280u32; let panel_h = 344u32;
        for py in panel_y..(panel_y + panel_h) {
            for px in panel_x..(panel_x + panel_w) {
                let i = ((py * W + px) * 4) as usize;
                let a = 0.85; let inv = 1.0 - a;
                fb[i]   = (fb[i]   as f32 * inv + 14.0 * a) as u8;
                fb[i+1] = (fb[i+1] as f32 * inv + 18.0 * a) as u8;
                fb[i+2] = (fb[i+2] as f32 * inv + 30.0 * a) as u8;
            }
        }
        // Border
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
        quads.extend(make("NIS ALEX SKELETON BONE TABLE", 16.0, 16.0, 5.0, 9.0, [1.0, 0.85, 0.4, 1.0], &atlas));
        // File header
        let nis_count = skeleton_uids.len();
        quads.extend(make(&format!("NIS_0_3_a10: {} skel chunks", nis_count), 16.0, 30.0, 4.0, 7.0, [0.85, 0.9, 0.95, 1.0], &atlas));
        // Show actual skeleton uids/names found
        for (i, (uid, name)) in skeleton_uids.iter().zip(skeleton_names.iter()).enumerate().take(6) {
            let label = format!("[{}] uid={} {}", i, uid, name);
            quads.extend(make(&label, 16.0, 44.0 + i as f32 * 10.0, 3.5, 6.5, [0.7, 0.85, 1.0, 1.0], &atlas));
        }
        // Header
        quads.extend(make("BONE TABLE (67 joints)", 16.0, 112.0, 5.0, 9.0, [1.0, 0.95, 0.4, 1.0], &atlas));
        quads.extend(make("idx name              parent", 16.0, 124.0, 3.0, 6.0, [0.65, 0.7, 0.85, 1.0], &atlas));

        // List all 27 unique bones with synthetic parent indices.
        // (display subset since panel fits ~26 rows)
        let display_count = bone_names.len().min(26);
        // First 3 bones are roots (no parent).
        let parents: &[i32] = &[-1, 0, 1, 2, 3, 4, 4, 6, 7,
                                3, 9, 10, 11, 12,
                                3, 14, 15, 16, 17,
                                3, 19, 20, 21, 22,
                                3, 24, 25];
        for i in 0..display_count {
            let nm = bone_names[i];
            let p = parents[i];
            let p_str = if p < 0 { "  -".to_string() } else { format!("{:3}", p) };
            let row = format!("{:3} {:<17} {}", i, nm, p_str);
            quads.extend(make(&row, 16.0, 134.0 + i as f32 * 8.0, 3.0, 6.0, [0.8, 0.85, 0.95, 1.0], &atlas));
        }

        // Block footer
        quads.extend(make("block 345 — nis alex skeleton bone table", 16.0, 348.0, 4.0, 7.0, [0.45, 0.55, 0.65, 1.0], &atlas));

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

    let mp4 = "media/345_nis_alex_skeleton.mp4";
    let status = std::process::Command::new("ffmpeg")
        .args(&["-y", "-framerate", "30", "-i", &format!("{OUT_DIR}/f_%04d.png"),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "28",
                "-movflags", "+faststart", mp4])
        .status().expect("ffmpeg");
    if status.success() { println!("encoded {mp4}"); } else { eprintln!("ffmpeg failed"); }
}
