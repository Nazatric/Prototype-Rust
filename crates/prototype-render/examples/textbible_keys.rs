//! List strings from the shipped `art.rcf` text bible whose key or value
//! matches one of the given fragments (case-insensitive).
//!
//! ```sh
//! cargo run --release -p prototype-render --example textbible_keys -- MAIN HINT CONFIRM
//! ```

use std::path::PathBuf;

fn main() {
    let frags: Vec<String> = std::env::args().skip(1).map(|s| s.to_lowercase()).collect();
    let root = PathBuf::from("/storage/emulated/0/Antigem");
    let mut file = std::fs::File::open(root.join("art.rcf")).expect("art.rcf");
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    let want = prototype_rcf::hash_name(r"art\hud\fe_textbible.p3d.rz");
    let entry = entries
        .iter()
        .find(|e| e.name_hash == want)
        .expect("fe_textbible.p3d.rz");
    let data = prototype_rcf::read_member_payload(&mut file, entry).expect("payload");
    let set = prototype_p3d::textbible::TextBibleSet::parse(&data).expect("parse");
    let bible = set.default_language().expect("language");
    let mut n = 0;
    for (k, v) in &bible.entries {
        let hay = format!("{k} {v}").to_lowercase();
        if frags.iter().any(|f| hay.contains(f)) {
            println!("{k} = {v}");
            n += 1;
            if n >= 60 {
                println!("… (truncated)");
                return;
            }
        }
    }
    println!("{n} match(es) of {} keys ({})", bible.len(), bible.language);
}
