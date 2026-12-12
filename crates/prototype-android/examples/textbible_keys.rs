//! Print text-bible keys that match a substring — the cheap way to find the
//! bible row a shipped page fills its placeholder from.
//!
//! ```sh
//! cargo run -p prototype-android --example textbible_keys -- title
//! cargo run -p prototype-android --example textbible_keys -- press
//! ```

use std::fs::File;

fn main() {
    let needle = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "title".to_string())
        .to_ascii_uppercase();
    let root = "/storage/emulated/0/Antigem";
    let mut file = File::open(format!("{root}/art.rcf")).expect("art.rcf");
    let bytes = prototype_android::frontend::read_member(&mut file, r"art\hud\fe_textbible.p3d.rz")
        .expect("read member")
        .expect("member present");
    let set = prototype_p3d::textbible::TextBibleSet::parse(&bytes).expect("parse");
    let bible = set.default_language().expect("language");
    println!("language {}, {} keys", bible.language, bible.len());
    let mut hits = 0usize;
    for (key, value) in &bible.entries {
        if key.to_ascii_uppercase().contains(&needle) {
            hits += 1;
            println!("  {key} = {value:?}");
        }
    }
    println!("{hits} key(s) containing {needle:?}");
}
