//! Which shipped `.gfx` movies exist in `art.rcf`, and what else is in there?
//!
//! ```sh
//! cargo run -p prototype-android --example gfx_members
//! ```
//!
//! The archive has no name table (2,601 entries, name-hash lookup only), so a
//! member is only findable if something states its name.  `prototypeenginef.dll`
//! carries the front-end's own strings, including every movie it pushes
//! (`art\hud\protostart.gfx`, …).  This tool extracts those strings, hashes
//! them the way the DLL's lookup does, and reports which entries the retail
//! `art.rcf` actually contains — the honest census of the front-end's assets.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;

fn main() {
    let root = "/storage/emulated/0/Antigem";
    let dll = std::fs::read(format!("{root}/prototypeenginef.dll")).expect("DLL");
    let mut file = File::open(format!("{root}/art.rcf")).expect("art.rcf");
    let (_header, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    println!("art.rcf: {} entries", entries.len());

    // ASCII runs that end in `.gfx`.
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut run = Vec::new();
    for &b in &dll {
        if (0x20..0x7f).contains(&b) {
            run.push(b);
        } else {
            if run.len() >= 6 {
                let s = String::from_utf8_lossy(&run).into_owned();
                if s.to_ascii_lowercase().ends_with(".gfx") {
                    names.insert(s.rsplit(['\\', '/']).next().unwrap().to_string());
                }
            }
            run.clear();
        }
    }
    println!("{names:?}");

    let prefixes = ["art\\hud\\", "art\\", "art\\ui\\", ""];
    let by_hash: std::collections::HashMap<u32, &prototype_rcf::RcfDirEntry> =
        entries.iter().map(|e| (e.name_hash, e)).collect();
    let (mut found, mut missing) = (0usize, 0usize);
    for name in &names {
        let mut hit = None;
        for p in prefixes {
            let candidate = format!("{p}{name}");
            if let Some(e) = by_hash.get(&prototype_rcf::hash_name(&candidate)) {
                hit = Some((candidate, e));
                break;
            }
        }
        match hit {
            Some((candidate, e)) => {
                found += 1;
                // Payload is RCF-compressed; report the stored size only.
                println!("  FOUND {candidate:40} stored {:>9} B", e.file_size);
            }
            None => {
                missing += 1;
                println!("  ----- {name} (no entry for any prefix)");
            }
        }
    }
    println!("{found} found, {missing} missing, {} candidate name(s)", names.len());

    // How many archive entries are small enough to be movies, and how big is
    // the archive's own directory?  (A cross-check on "are we missing pages".)
    let mut small = 0usize;
    for e in &entries {
        if e.file_size < 2_000_000 {
            small += 1;
        }
    }
    println!("{small} entries under 2 MB");
    let mut f = std::fs::File::open(format!("{root}/art.rcf")).unwrap();
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok();
    println!("art.rcf {} B", buf.len());
}
