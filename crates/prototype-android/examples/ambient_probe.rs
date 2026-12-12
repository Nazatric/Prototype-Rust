//! Measure the shipped ambient Bink movie the front-end plays behind the
//! GFx screens (`movies\fe_ambientMovie_1.bik`, named by the decompiled
//! `proto::FrontEndState::PlayAmbientMovie`).
//!
//! ```sh
//! cargo run --release -p prototype-android --example ambient_probe
//! ```
//!
//! Prints the real header (dims/frames/fps/audio), decodes a number of
//! frames through the same `MoviePlayerState` the app uses, and reports the
//! decode cost per frame — the number that decides whether the menu can run
//! a Bink background on this phone at all.  Writes the last decoded frame to
//! `/storage/emulated/0/Antigem/rust/catalogs/ambient-frame.png`.

use std::path::PathBuf;
use std::time::Instant;

use prototype_android::movie::{find_movie_by_name, MoviePlayerState};

fn main() {
    let root = "/storage/emulated/0/Antigem";
    let archives = [PathBuf::from(format!("{root}/movies.rcf"))];
    let want = std::env::args().nth(1).unwrap_or_else(|| "fe_ambientMovie_1".into());
    let Some(movie) = find_movie_by_name(&archives, &want) else {
        panic!("{want}: not found in movies.rcf");
    };
    println!(
        "{want}: member {:#010x} at {} ({} B) in {}",
        movie.member_hash,
        movie.entry.file_offset,
        movie.entry.file_size,
        movie.archive.display()
    );
    let mut state = MoviePlayerState::open(&movie).expect("open");
    let (num, den) = state.fps();
    println!(
        "  {}x{}, {} frame(s), fps {num}/{den} ({:.3}), {} audio channel(s)",
        state.width(),
        state.height(),
        state.frame_count(),
        num as f64 / den as f64,
        state.audio_channels()
    );

    let target = std::env::args()
        .nth(2)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(90);
    let mut busy = std::time::Duration::ZERO;
    let started = Instant::now();
    let mut frames = 0usize;
    while frames < target && !state.is_ended() {
        let t0 = Instant::now();
        let adv = state.advance(Instant::now()).expect("advance");
        busy += t0.elapsed();
        frames += adv.frames_decoded;
        if adv.frames_decoded == 0 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    let wall = started.elapsed();
    println!(
        "  decoded {frames} frame(s): {:.2} ms/frame busy, {:.2} s wall, {:.1} fps sustainable",
        busy.as_secs_f64() * 1000.0 / frames.max(1) as f64,
        wall.as_secs_f64(),
        frames as f64 / wall.as_secs_f64().max(1e-9)
    );

    let rgba = state.rgba();
    println!("  last frame {} B RGBA", rgba.len());
    // Edge analysis: does the Bink frame itself carry the thin red frame and
    // the corner registration dots the retail menu screenshot shows?
    if !rgba.is_empty() {
        let (w, h) = (state.width() as usize, state.height() as usize);
        let lum = |x: usize, y: usize| -> u32 {
            let i = (y * w + x) * 4;
            rgba[i] as u32 + rgba[i + 1] as u32 + rgba[i + 2] as u32
        };
        let mut rows = Vec::new();
        for y in 0..40.min(h) {
            let m = (0..w).map(|x| lum(x, y)).max().unwrap_or(0);
            rows.push((y, m / 3));
        }
        println!("  top rows (y, mean of max RGB): {rows:?}");
        let mut cols = Vec::new();
        for x in 0..50.min(w) {
            let m = (0..h).map(|y| lum(x, y)).max().unwrap_or(0);
            cols.push((x, m / 3));
        }
        println!("  left cols (x, mean of max RGB): {cols:?}");
    }
    if !rgba.is_empty() {
        let png = prototype_video::png::png_encode_rgba(
            state.width(),
            state.height(),
            rgba,
        )
        .expect("encode png");
        let out = std::env::args()
            .nth(3)
            .unwrap_or_else(|| "/storage/emulated/0/Antigem/rust/catalogs/ambient-frame.png".to_string());
        let out = out.as_str();
        std::fs::write(out, png).expect("write png");
        println!("  wrote {out}");
    }
}
