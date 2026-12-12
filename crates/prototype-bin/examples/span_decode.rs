// TEMP DIAGNOSTIC: decode the boot movie through the exact span path
// the Android app uses (MemberSpanReader over the real movies.rcf).
use std::io::{Read, Seek, SeekFrom};

fn main() {
    let path = std::env::args().nth(1).expect("usage: span_decode <movies.rcf>");
    let mut f = std::fs::File::open(&path).expect("open archive");
    let (_h, entries) = prototype_rcf::parse_directory(&mut f).expect("parse dir");
    let e = entries
        .iter()
        .find(|e| e.name_hash == 0x17a2ee41)
        .expect("boot movie member");
    println!(
        "member offset={} size={}",
        e.file_offset, e.file_size
    );
    let mut span =
        prototype_rcf::MemberSpanReader::new(f, e.file_offset as u64, e.file_size as u64)
            .expect("span");
    println!("span window={}", span.member_len());
    // Read the head exactly as BinkPlayer::open does.
    let mut head = [0u8; 4];
    span.read_exact(&mut head).expect("head read");
    println!("magic={:?}", String::from_utf8_lossy(&head));
    span.seek(SeekFrom::Start(0)).unwrap();
    let mut player =
        prototype_video::BinkPlayer::open(span, e.file_size as u64).expect("bink open");
    println!(
        "open ok {}x{} frames={} fps={:?}",
        player.width(),
        player.height(),
        player.frame_count(),
        player.fps()
    );
    for i in 0..3 {
        println!("decoding frame {i} (position {})", player.position());
        let fr = player.next_frame().expect("next_frame");
        println!("  -> {}", fr.is_some());
    }
}
