//! One-off: per-cell placement census from a real RCF archive.
//!
//! Usage: cargo run --release -p prototype-bin --example cell_layout -- <archive.rcf>
//!
//! Streams every member once, aggregates the decoded object counts and
//! placement bbox per `Cell_NN`, and prints the densest cells first.
//! Read-only; the archive is not modified.

use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("usage: cell_layout <archive.rcf>");
    let data = std::fs::read(&path).expect("read archive");
    let archive = prototype_rcf::RcfArchive::parse(&data).expect("parse archive");
    eprintln!("{}: {} members", path, archive.entries.len());

    // cell -> (objects, bbox, members)
    let mut cells: BTreeMap<u32, (u64, [f32; 6], u32)> = BTreeMap::new();
    let mut scanned = 0u32;
    for entry in &archive.entries {
        let Ok(p3d) = archive.payload_decompressed(entry) else {
            continue;
        };
        let e = prototype_p3d::world::scan_world_member(entry.name_hash, &p3d);
        scanned += 1;
        let Some(b) = e.bbox else { continue };
        for &c in &e.cells {
            let slot = cells.entry(c).or_insert((
                0,
                [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN],
                0,
            ));
            slot.0 += e.objects as u64;
            slot.2 += 1;
            for i in 0..3 {
                slot.1[i] = slot.1[i].min(b[i]);
                slot.1[i + 3] = slot.1[i + 3].max(b[i]);
            }
        }
    }

    let mut rows: Vec<_> = cells.into_iter().collect();
    rows.sort_by_key(|(_, (objects, _, _))| std::cmp::Reverse(*objects));
    println!("scanned {scanned} member(s), {} cell(s)", rows.len());
    println!("cell\tobjects\tmembers\tcenter_x\tcenter_y\tcenter_z\txmin\tymin\tzmin\txmax\tymax\tzmax");
    for (cell, (objects, b, members)) in rows.iter().take(25) {
        let cx = (b[0] + b[3]) * 0.5;
        let cy = (b[1] + b[4]) * 0.5;
        let cz = (b[2] + b[5]) * 0.5;
        println!(
            "Cell_{cell:03}\t{objects}\t{members}\t{cx:.2}\t{cy:.2}\t{cz:.2}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:.2}",
            b[0], b[1], b[2], b[3], b[4], b[5]
        );
    }
}
