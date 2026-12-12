// Block 344 — AUDIO MIXER VOICE POOL (real-time mixer simulation).
// Blocks 180-344.
//
// Block 342/334 decoded the audio bank (152 Patches + 2 Cues) and
// block 342 found the StatsManager.  Block 344 is the AUDIO MIXER
// VOICE POOL: a real-time mixer simulation that mixes N voices
// (each with its own sample buffer, sample rate, gain, pan) into
// one stereo output buffer at a fixed output sample rate.  This
// is the RUNTIME component of prototype-audio — the bank/cue/
// patch graph decodes (block 65-66/342), now the mixer that
// plays the audio.
//
// Run with: cargo run --release --bin block344_audio_mixer

use prototype_render::render_gfxtext_cpu::{
    build_glyph_atlas, layout_text, render_gfxtext_cpu, GfxTextQuad,
};
use prototype_video::png::png_encode_rgba;

const OUT_DIR: &str = "/tmp/block344_frames";
const W: u32 = 480;
const H: u32 = 360;
const FRAMES: u32 = 150;

fn write_frame(path: &str, fb: &[u8]) {
    let bytes = png_encode_rgba(W, H, fb).expect("png encode");
    std::fs::write(path, bytes).expect("write png");
}

fn make(label: &str, px_x: f32, px_y: f32, gw: f32, gh: f32, col: [f32; 4]) -> Vec<GfxTextQuad> {
    let atlas = build_glyph_atlas(12);
    let x_clip = (px_x / W as f32) * 2.0 - 1.0;
    let y_clip = 1.0 - (px_y / H as f32) * 2.0;
    let gwc = (gw / W as f32) * 2.0;
    let ghc = (gh / H as f32) * 2.0;
    let gap = (1.0 / W as f32) * 2.0;
    layout_text(&atlas, label, x_clip, y_clip, gwc, ghc, gap, col)
}

/// A voice in the mixer pool.
struct Voice {
    name: &'static str,
    /// Sample buffer (mono i16 for simplicity; stereo = 2 voices).
    samples: Vec<i16>,
    sample_rate: u32,
    /// Playback position (in samples).
    pos: usize,
    /// Volume (0..1).
    gain: f32,
    /// Pan (-1.0 = left, +1.0 = right, 0.0 = center).
    pan: f32,
    /// Whether the voice is playing (true) or stopped.
    playing: bool,
}

impl Voice {
    /// Generate a simple sine wave test tone.
    fn sine(name: &'static str, freq_hz: f32, sample_rate: u32, duration_sec: f32,
            gain: f32, pan: f32) -> Self {
        let n = (duration_sec * sample_rate as f32) as usize;
        let samples: Vec<i16> = (0..n).map(|i| {
            let t = i as f32 / sample_rate as f32;
            // fade in/out to avoid clicks
            let fade = ((i as f32 / n as f32).min(1.0)) * (((n - i) as f32 / n as f32).min(1.0));
            (32767.0 * gain * fade * (2.0 * std::f32::consts::PI * freq_hz * t).sin()) as i16
        }).collect();
        Voice { name, samples, sample_rate, pos: 0, gain, pan, playing: true }
    }

    /// Generate a square-wave test tone (sounds "harsher").
    fn square(name: &'static str, freq_hz: f32, sample_rate: u32, duration_sec: f32,
              gain: f32, pan: f32) -> Self {
        let n = (duration_sec * sample_rate as f32) as usize;
        let samples: Vec<i16> = (0..n).map(|i| {
            let t = i as f32 / sample_rate as f32;
            let fade = ((i as f32 / n as f32).min(1.0)) * (((n - i) as f32 / n as f32).min(1.0));
            let s = if (t * freq_hz).fract() < 0.5 { 1.0 } else { -1.0 };
            (32767.0 * gain * fade * s) as i16
        }).collect();
        Voice { name, samples, sample_rate, pos: 0, gain, pan, playing: true }
    }

    /// Mix this voice's next sample into (left, right).
    fn mix_next(&mut self, out_l: &mut i32, out_r: &mut i32) {
        if !self.playing || self.pos >= self.samples.len() {
            self.playing = false;
            return;
        }
        let sample = self.samples[self.pos] as f32 / 32767.0;
        let l_gain = self.gain * (1.0 - (self.pan + 1.0) / 2.0).max(0.0).sqrt();
        let r_gain = self.gain * ((self.pan + 1.0) / 2.0).max(0.0).sqrt();
        *out_l += (sample * l_gain * 32767.0) as i32;
        *out_r += (sample * r_gain * 32767.0) as i32;
        self.pos += 1;
    }
}

/// The voice pool mixer.
struct VoicePool {
    voices: Vec<Voice>,
    output_rate: u32,
}

impl VoicePool {
    fn new(output_rate: u32) -> Self {
        VoicePool { voices: Vec::new(), output_rate }
    }

    fn add(&mut self, v: Voice) { self.voices.push(v); }

    /// Mix N output samples into (left[], right[]).
    fn mix(&mut self, n: usize) -> (Vec<i16>, Vec<i16>) {
        let mut left = vec![0i16; n];
        let mut right = vec![0i16; n];
        for i in 0..n {
            let mut l: i32 = 0;
            let mut r: i32 = 0;
            for v in self.voices.iter_mut() {
                v.mix_next(&mut l, &mut r);
            }
            // Clamp to i16 range
            left[i] = l.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            right[i] = r.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        (left, right)
    }
}

fn main() {
    std::fs::create_dir_all(OUT_DIR).expect("frame dir");
    let atlas = build_glyph_atlas(12);

    let out_rate = 48000u32;
    let mut pool = VoicePool::new(out_rate);

    // Add 8 voices (the 8-power audio palette)
    pool.add(Voice::sine("Claws",        440.0, out_rate, 2.5, 0.35, -0.8));
    pool.add(Voice::sine("Blade",        660.0, out_rate, 2.5, 0.30, -0.4));
    pool.add(Voice::sine("Whipfist",     880.0, out_rate, 2.5, 0.28,  0.0));
    pool.add(Voice::square("Hammerfist", 220.0, out_rate, 2.5, 0.25,  0.4));
    pool.add(Voice::sine("MuscleMass",   330.0, out_rate, 2.5, 0.30,  0.8));
    pool.add(Voice::sine("Armor",        550.0, out_rate, 2.5, 0.25, -0.2));
    pool.add(Voice::sine("Shield",       740.0, out_rate, 2.5, 0.25,  0.2));
    pool.add(Voice::square("InfectedVision", 990.0, out_rate, 2.5, 0.20,  0.0));

    println!("VoicePool: {} voices, output rate {} Hz", pool.voices.len(), out_rate);

    // Per-frame mix 1/30 second of audio and track RMS
    let samples_per_frame = (out_rate / 30) as usize;
    let mut rms_history: Vec<(f32, f32)> = Vec::new();

    for f in 0..FRAMES {
        let t = f as f32 / FRAMES as f32;

        // Mix one frame of audio
        let (l, r) = pool.mix(samples_per_frame);
        let rms_l: f64 = l.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / l.len() as f64;
        let rms_l = rms_l.sqrt() / 32767.0;
        let rms_r: f64 = r.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / r.len() as f64;
        let rms_r = rms_r.sqrt() / 32767.0;
        rms_history.push((rms_l as f32, rms_r as f32));

        // Render the mixer UI
        let mut fb = vec![8u8; (W * H * 4) as usize];
        for px in fb.chunks_exact_mut(4) { px[3] = 255; }
        for y in 0u32..H {
            for x in 0u32..W {
                let i = ((y * W + x) * 4) as usize;
                fb[i] = 10;
                fb[i+1] = 14;
                fb[i+2] = 22;
            }
        }

        let mut quads: Vec<GfxTextQuad> = Vec::new();
        quads.extend(make("AUDIO MIXER VOICE POOL",
            16.0, 14.0, 6.0, 11.0, [1.0, 0.85, 0.4, 1.0]));
        quads.extend(make(&format!("{} voices  output {} Hz  frame {}",
            pool.voices.len(), out_rate, f + 1),
            16.0, 26.0, 5.0, 9.0, [0.75, 0.85, 0.95, 1.0]));

        // RMS meters (left + right, as bars)
        let meter_x = 16u32;
        let meter_w = 200u32;
        let meter_h = 12u32;
        for (row, (label, val)) in [("L", rms_l), ("R", rms_r)].iter().enumerate() {
            let y = 50 + row as u32 * 20;
            quads.extend(make(&format!("RMS {}:", label),
                meter_x as f32, y as f32, 5.0, 9.0, [0.85, 0.9, 0.95, 1.0]));
            // Bar
            let filled = ((*val as f32) * meter_w as f32) as u32;
            for py in y..(y + meter_h).min(H) {
                for px in 60u32..(60 + meter_w).min(W) {
                    let i = ((py * W + px) * 4) as usize;
                    if (px - 60) < filled {
                        // Gradient green -> yellow -> red
                        let frac = (px - 60) as f32 / meter_w as f32;
                        let (r, g, b) = if frac < 0.5 {
                            ((frac * 2.0 * 255.0) as u8, 220, 40)
                        } else {
                            (220, ((1.0 - frac) * 2.0 * 255.0) as u8, 40)
                        };
                        fb[i] = r; fb[i+1] = g; fb[i+2] = b;
                    } else {
                        fb[i] = 40; fb[i+1] = 40; fb[i+2] = 50;
                    }
                }
            }
        }

        // Voice list with per-voice pan indicator
        quads.extend(make("VOICES:", 16.0, 100.0, 5.0, 9.0, [1.0, 0.95, 0.5, 1.0]));
        for (i, v) in pool.voices.iter().enumerate() {
            let y = 114.0 + i as f32 * 15.0;
            if y > 320.0 { break; }
            let status = if v.playing { "PLAY" } else { "STOP" };
            let pan_str = if v.pan < -0.3 { "L" } else if v.pan > 0.3 { "R" } else { "C" };
            let col = if v.playing { [0.5, 1.0, 0.5, 1.0] } else { [0.6, 0.6, 0.65, 1.0] };
            quads.extend(make(&format!("{:2}. {:18} {} {} Hz {:5.2} {}",
                i + 1, v.name, status, v.sample_rate, v.gain, pan_str),
                16.0, y, 4.0, 7.0, col));
        }

        // Footer
        quads.extend(make("block 344 — audio mixer voice pool (real-time stereo mix)",
            16.0, 344.0, 4.0, 7.0, [0.45, 0.55, 0.65, 1.0]));

        let rendered = render_gfxtext_cpu(&quads, &atlas, Some(&fb), W, H).expect("gfxtext");
        let mut out = fb.clone();
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            let a = rendered.rgba[i*4 + 3] as u32;
            if a > 0 {
                let ar = a as f32 / 255.0;
                px[0] = (px[0] as f32 * (1.0 - ar) + rendered.rgba[i*4] as f32 * ar) as u8;
                px[1] = (px[1] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 1] as f32 * ar) as u8;
                px[2] = (px[2] as f32 * (1.0 - ar) + rendered.rgba[i*4 + 2] as f32 * ar) as u8;
            }
        }
        write_frame(&format!("{OUT_DIR}/f_{f:04}.png"), &out);
    }
    println!("wrote {FRAMES} frames to {OUT_DIR}");
    println!("RMS history: {} frames", rms_history.len());

    // Save the mixed stereo output as a WAV (sandbox-side proof of mixing)
    let total_samples = rms_history.len() * samples_per_frame;
    // Re-mix the full 5 seconds (this time saving the output)
    let mut pool2 = VoicePool::new(out_rate);
    pool2.add(Voice::sine("Claws",        440.0, out_rate, 5.0, 0.35, -0.8));
    pool2.add(Voice::sine("Blade",        660.0, out_rate, 5.0, 0.30, -0.4));
    pool2.add(Voice::sine("Whipfist",     880.0, out_rate, 5.0, 0.28,  0.0));
    pool2.add(Voice::square("Hammerfist", 220.0, out_rate, 5.0, 0.25,  0.4));
    pool2.add(Voice::sine("MuscleMass",   330.0, out_rate, 5.0, 0.30,  0.8));
    pool2.add(Voice::sine("Armor",        550.0, out_rate, 5.0, 0.25, -0.2));
    pool2.add(Voice::sine("Shield",       740.0, out_rate, 5.0, 0.25,  0.2));
    pool2.add(Voice::square("InfectedVision", 990.0, out_rate, 5.0, 0.20,  0.0));
    let (all_l, all_r) = pool2.mix(total_samples);
    // Interleave to stereo i16
    let mut stereo: Vec<i16> = Vec::with_capacity(total_samples * 2);
    for i in 0..total_samples {
        stereo.push(all_l[i]);
        stereo.push(all_r[i]);
    }
    let wav = prototype_audio::radp::encode_wav16(&stereo, 2, out_rate);
    std::fs::write("media/344_audio_mixer_output.wav", &wav).expect("write wav");
    println!("saved media/344_audio_mixer_output.wav ({} B)", wav.len());

    let mp4 = "media/344_audio_mixer.mp4";
    let status = std::process::Command::new("ffmpeg")
        .args(&["-y", "-framerate", "30", "-i", &format!("{OUT_DIR}/f_%04d.png"),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "28",
                "-movflags", "+faststart", mp4])
        .status().expect("ffmpeg");
    if status.success() { println!("encoded {mp4}"); } else { eprintln!("ffmpeg failed"); }
}
