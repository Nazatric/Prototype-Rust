//! Dump the verified retail save container headers.
//!
//! Usage:
//!   cargo run --release -p prototype-bin --example save_header -- [dir]
//!
//! Defaults to `/storage/emulated/0/Antigem/Saves`.

use std::path::PathBuf;

use prototype_save::retail::{parse_profile, parse_slot, RetailSave};

fn print_save(path: &std::path::Path, save: &RetailSave) {
    println!("== {}", path.display());
    println!("  kind        {:?}", save.kind);
    println!("  name        {:?}", save.name);
    println!("  difficulty  {:?}", save.difficulty);
    println!("  counter     {}", save.counter);
    println!("  checksum    {:#010x}", save.checksum);
    println!("  body used   {:#x}", save.body_used());
    println!("  body magic  {:#010x}", save.body_magic());
    println!("  payload     {} bytes", save.payload().len());
    println!("  padding     {} bytes", save.padding().len());
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/storage/emulated/0/Antigem/Saves"));

    for (name, profile) in [
        ("slot-A.bin", false),
        ("slot-B.bin", false),
        ("profile.bin", true),
    ] {
        let path = dir.join(name);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                continue;
            }
        };
        let parsed = if profile {
            parse_profile(&bytes)
        } else {
            parse_slot(&bytes)
        };
        match parsed {
            Ok(save) => print_save(&path, &save),
            Err(e) => eprintln!("{}: {e}", path.display()),
        }
    }
}
