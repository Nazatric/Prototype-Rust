//! One-off diagnostic: do the unresolved retail-save keys hash world names?
//!
//! Usage: cargo run --release -p prototype-bin --example save_name_probe -- <archive.rcf...>
//!
//! Streams every member, retains placed-object class/drawable names and
//! shape names, then tests `uid_hash(name)` against the unresolved keys of
//! `slot-A.bin`, `slot-B.bin` and `profile.bin`.  Read-only.

use std::collections::BTreeSet;

fn unresolved_keys() -> BTreeSet<u64> {
    // The keys that the engine-string table in prototype-save does not name.
    // Regenerate with: cargo run -p prototype-bin --example save_inner
    // and take every line whose name is "(unresolved)".
    let mut keys = BTreeSet::new();
    let dump = std::fs::read_to_string("catalogs/d4/retail-inner-dump.txt")
        .expect("run `cargo run -p prototype-bin --example save_inner > catalogs/d4/retail-inner-dump.txt` first");
    for line in dump.lines() {
        let Some(rest) = line.split("key ").nth(1) else { continue };
        if !line.contains("(unresolved)") {
            continue;
        }
        let Some(hex) = rest.split_whitespace().next() else { continue };
        if let Ok(key) = u64::from_str_radix(hex, 16) {
            keys.insert(key);
        }
    }
    keys
}

fn main() {
    let keys = unresolved_keys();
    eprintln!("{} unresolved keys", keys.len());
    let mut names: BTreeSet<String> = BTreeSet::new();
    for path in std::env::args().skip(1) {
        let data = std::fs::read(&path).expect("read archive");
        let archive = prototype_rcf::RcfArchive::parse(&data).expect("parse archive");
        eprintln!("{}: {} members", path, archive.entries.len());
        let opts = prototype_p3d::world::ScanOptions {
            retain_objects: true,
            retain_shape_names: true,
            retain_node_transforms: false,
        };
        for entry in &archive.entries {
            let Ok(p3d) = archive.payload_decompressed(entry) else { continue };
            let scan = prototype_p3d::world::scan_world_member_opts(entry.name_hash, &p3d, opts);
            for object in &scan.retained_objects {
                names.insert(object.full_name.clone());
                names.insert(object.short_name.clone());
                names.insert(object.class.clone());
                if let Some(drawable) = &object.drawable {
                    names.insert(drawable.clone());
                }
            }
            names.extend(scan.shape_names_all.iter().cloned());
        }
        eprintln!("{} names so far", names.len());
    }
    let mut hits = 0;
    for name in &names {
        let key = prototype_save::keys::uid_hash(name);
        if keys.contains(&key) {
            hits += 1;
            println!("MATCH {key:016x} {name:?}");
        }
    }
    println!("{} names, {hits} hits", names.len());
}
