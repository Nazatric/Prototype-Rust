//! One-off diagnostic: are the paired drawables near the boot origin?
//!
//! Usage: cargo run --release -p prototype-bin --example pair_probe -- <cells.rcf> [x y z]
//!
//! Streams every member once (retaining objects/shape names), builds the
//! full pairing, and reports how many pairs fall within the per-frame
//! draw radius of the probe point — and whether the app's 4096-pair cap
//! is truncating the near set.  Read-only.

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: pair_probe <cells.rcf> [x y z]");
    let probe: [f32; 3] = [
        args.next().and_then(|v| v.parse().ok()).unwrap_or(-482.88),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(15.03),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(956.96),
    ];
    let data = std::fs::read(&path).expect("read archive");
    let archive = prototype_rcf::RcfArchive::parse(&data).expect("parse archive");
    eprintln!("{}: {} members, probe {:?}", path, archive.entries.len(), probe);

    let opts = prototype_p3d::world::ScanOptions {
        retain_objects: true,
        retain_shape_names: true,
        retain_node_transforms: true,
    };
    let mut index = prototype_p3d::world::WorldIndex::default();
    for entry in &archive.entries {
        let Ok(p3d) = archive.payload_decompressed(entry) else { continue };
        index.entries.push(prototype_p3d::world::scan_world_member_opts(
            entry.name_hash,
            &p3d,
            opts,
        ));
    }
    eprintln!("scanned {} member(s)", index.entries.len());

    let rep = index.pair_drawables(1_000_000);
    eprintln!(
        "pairs: {} (records with drawable {}, unmatched {}, cap {})",
        rep.pairs.len(),
        rep.records_with_drawable,
        rep.unmatched,
        rep.capped
    );

    let dist = |p: &prototype_p3d::world::PairedDrawable| {
        let d = [p.placement.pos[0] - probe[0], p.placement.pos[1] - probe[1], p.placement.pos[2] - probe[2]];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let within_400 = rep.pairs.iter().filter(|p| dist(p) <= 400.0).count();
    let within_4096 = rep.pairs.iter().take(4096).filter(|p| dist(p) <= 400.0).count();
    println!("pairs within 400 m of probe: {within_400} of {}", rep.pairs.len());
    println!("first-4096 pairs within 400 m: {within_4096}");

    let mut sorted: Vec<_> = rep.pairs.iter().collect();
    sorted.sort_by(|a, b| dist(a).total_cmp(&dist(b)));
    println!("--- nearest paired placements ---");
    for p in sorted.iter().take(20) {
        println!(
            "{:8.2} m  {:36} {:32} geom-member {} object-member {} class {}",
            dist(p),
            p.shape,
            p.drawable,
            p.geometry_member,
            p.object_member,
            p.class
        );
    }
}
