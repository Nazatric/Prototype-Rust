//! One-off diagnostic: the app's FULL archive set, pairing census.
//!
//! Usage: cargo run --release -p prototype-bin --example pair_probe_all -- <folder> [x y z]
//!
//! Discovers every top-level `.rcf` in the folder in the app's order
//! (canonical five first — none present in this data set — then
//! alphabetical), streams each member once with the world scan
//! retaining objects/shape names, builds the full pairing, and reports
//! where the pairs fall relative to the probe point.  Read-only.

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("usage: pair_probe_all <folder> [x y z]");
    let probe: [f32; 3] = [
        args.next().and_then(|v| v.parse().ok()).unwrap_or(-482.88),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(15.03),
        args.next().and_then(|v| v.parse().ok()).unwrap_or(956.96),
    ];
    let mut archives: Vec<PathBuf> = std::fs::read_dir(&folder)
        .expect("read folder")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("rcf"))
                    .unwrap_or(false)
        })
        .collect();
    archives.sort();
    eprintln!("{} archive(s), probe {:?}", archives.len(), probe);

    let opts = prototype_p3d::world::ScanOptions {
        retain_objects: true,
        retain_shape_names: true,
        retain_node_transforms: true,
    };
    let mut index = prototype_p3d::world::WorldIndex::default();
    for path in &archives {
        let Ok(file) = std::fs::File::open(path) else { continue };
        let mut file = std::io::BufReader::new(file);
        let Ok((_header, entries)) = prototype_rcf::parse_directory(&mut file) else { continue };
        eprintln!("{}: {} members", path.display(), entries.len());
        for entry in &entries {
            let Ok(p3d) = prototype_rcf::read_member_payload(&mut file, entry) else { continue };
            index.entries.push(prototype_p3d::world::scan_world_member_opts(
                entry.name_hash,
                &p3d,
                opts,
            ));
        }
    }
    eprintln!("scanned {} member(s)", index.entries.len());

    let rep = index.pair_drawables(1_000_000);
    eprintln!(
        "pairs: {} (records with drawable {}, unmatched {}, capped {})",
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
    let binary_within_400 = rep
        .pairs
        .iter()
        .filter(|p| p.variant == prototype_p3d::world::ObjectVariant::Binary && dist(p) <= 400.0)
        .count();
    println!("pairs within 400 m of probe: {within_400} of {}", rep.pairs.len());
    println!("first-4096 pairs within 400 m: {within_4096}");
    println!("binary pairs within 400 m: {binary_within_400}");

    let mut sorted: Vec<_> = rep.pairs.iter().collect();
    sorted.sort_by(|a, b| dist(a).total_cmp(&dist(b)));
    println!("--- nearest paired placements ---");
    for p in sorted.iter().take(15) {
        println!(
            "{:8.2} m  {:36} {:32} {:?} geom-member {} object-member {} class {}",
            dist(p),
            p.shape,
            p.drawable,
            p.variant,
            p.geometry_member,
            p.object_member,
            p.class
        );
    }
}
