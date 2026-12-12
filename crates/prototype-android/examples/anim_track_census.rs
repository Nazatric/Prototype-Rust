//! List every `alex_*` animation track name in the real member (634
//! tracks total) and print the loader's run/idle choice — evidence for
//! the locomotion state machine.
//!
//! Run:
//!   cargo run -q -p prototype-android --features winit-app --example anim_track_census

const ART: &str = "/storage/emulated/0/Antigem/art.rcf";
const ALEX: u32 = 0x0f96ba20;

fn main() {
    let data = std::fs::read(ART).expect("art.rcf");
    let archive = prototype_rcf::RcfArchive::parse(&data).expect("archive parses");
    let entry = archive
        .entries
        .iter()
        .find(|e| e.name_hash == ALEX)
        .expect("alex member present");
    let p3d = archive.payload_decompressed(entry).expect("member decompresses");

    let top = prototype_p3d::geometry::top_level_chunks(&p3d).expect("top chunks");
    let mut loco = Vec::new();
    let mut all = 0usize;
    for c in &top {
        if c.chunk_type != prototype_p3d::anim::CHUNK_TYPE_ANIM_TRACK {
            continue;
        }
        all += 1;
        if let Ok((name, kind)) = prototype_p3d::anim::anim_track_header(&p3d, c.offset, c.size) {
            if name.starts_with("alex_") {
                loco.push((name, kind));
            }
        }
    }
    loco.sort_by(|a, b| a.0.cmp(&b.0));
    println!("{} track(s) total, {} alex_*:", all, loco.len());
    for (name, kind) in &loco {
        println!("  {name}  {:?}", kind);
    }

    // The loader's actual choice (one mesh cap keeps this fast).
    let rep = prototype_android::meshes::load_skinned_character([ART], ALEX, 1);
    println!(
        "loader: run={:?} idle={:?}",
        rep.animation.as_ref().map(|a| (a.name.as_str(), a.frame_count, a.fps)),
        rep.animation_idle.as_ref().map(|a| (a.name.as_str(), a.frame_count, a.fps)),
    );
}
