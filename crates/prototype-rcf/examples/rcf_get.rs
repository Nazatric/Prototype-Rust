//! Extract named members from an RCF archive to files (or list them).
//!
//! ```sh
//! cargo run -p prototype-rcf --example rcf_get -- art.rcf out/ \
//!     '\art\hud\protodevmenu.gfx' '\art\hud\protodebug.gfx'
//! ```
//!
//! RCF ships no name table, so this is the exact-hash lookup the fixtures were
//! extracted with: a member is reachable only when its full path is known.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let archive = args.next().expect("archive path");
    let out_dir = PathBuf::from(args.next().expect("output directory"));
    let names: Vec<String> = args.collect();
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let mut file = File::open(&archive).unwrap_or_else(|e| panic!("{archive}: {e}"));
    let (_header, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    println!("{archive}: {} entries", entries.len());
    let mut missing = 0usize;
    for name in &names {
        let want = prototype_rcf::hash_name(name);
        match entries.iter().find(|e| e.name_hash == want) {
            Some(entry) => {
                let bytes = prototype_rcf::read_member_payload(&mut file, entry)
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                let file_name = name
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(name.as_str())
                    .to_string();
                let path = out_dir.join(&file_name);
                let mut f = File::create(&path).expect("create");
                f.write_all(&bytes).expect("write");
                println!("  {name} -> {} ({} B)", path.display(), bytes.len());
            }
            None => {
                println!("  ----- {name} (0x{want:08X}) not present");
                missing += 1;
            }
        }
    }
    if missing > 0 {
        std::process::exit(1);
    }
}
