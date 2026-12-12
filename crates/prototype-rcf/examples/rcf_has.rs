//! Test whether named members exist in an RCF archive (name-hash lookup).
//!
//! ```sh
//! cargo run -p prototype-rcf --example rcf_has -- /storage/emulated/0/Antigem/movies.rcf \
//!     'movies\fe_ambientMovie_start.bik' 'movies\fe_ambientMovie_1.bik'
//! ```
//!
//! RCF archives ship with no name table; a member is reachable only if its
//! exact path is known.  This is the cheap "is it in there?" probe used when
//! a decompiled constant names a file.

use std::fs::File;

fn main() {
    let mut args = std::env::args().skip(1);
    let archive = args.next().unwrap_or_default();
    let names: Vec<String> = args.collect();
    let mut file = File::open(&archive).unwrap_or_else(|e| panic!("{archive}: {e}"));
    let (header, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    println!(
        "{archive}: {} entries, dir at {} ({} B)",
        entries.len(),
        header.dir_offset,
        header.dir_size_in_bytes
    );
    for name in &names {
        let want = prototype_rcf::hash_name(name);
        match entries.iter().find(|e| e.name_hash == want) {
            Some(e) => println!(
                "  FOUND {name}  hash 0x{want:08X}  offset {}  size {} B",
                e.file_offset, e.file_size
            ),
            None => println!("  ----- {name}  hash 0x{want:08X} not present"),
        }
    }
}
