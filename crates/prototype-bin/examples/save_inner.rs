//! Dump the decoded retail save inner tables.
//!
//! Usage:
//!   cargo run --release -p prototype-bin --example save_inner -- [dir]
//!
//! Defaults to `/storage/emulated/0/Antigem/Saves`.

use std::path::PathBuf;

use prototype_save::retail::{parse_profile, parse_slot, RetailInner, RetailKind};

fn print_inner(path: &std::path::Path, inner: &RetailInner) {
    println!("== {}", path.display());
    println!(
        "  lead {} pool {} bytes / {} words reserved {} {}",
        inner.header.lead,
        inner.header.pool_bytes,
        inner.header.pool_count,
        inner.header.reserved0,
        inner.header.reserved1
    );
    println!(
        "  entries {} value-bytes {} sorted {}",
        inner.entries.len(),
        inner.value_bytes(),
        inner.keys_sorted
    );
    for (index, entry) in inner.entries.iter().enumerate() {
        let sample = match entry.as_c_str() {
            Some(text) => format!("{text:?}"),
            None => format!("{} bytes", entry.width),
        };
        let name = entry.known_name().unwrap_or("(unresolved)");
        println!(
            "  [{index:3}] key {:016x} {name:44} width {:4} units {:3} flags {} aux {} {sample}",
            entry.key, entry.width, entry.units, entry.flags, entry.aux
        );
    }
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/storage/emulated/0/Antigem/Saves"));

    for (name, kind) in [
        ("slot-A.bin", RetailKind::Slot),
        ("slot-B.bin", RetailKind::Slot),
        ("profile.bin", RetailKind::Profile),
    ] {
        let path = dir.join(name);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                continue;
            }
        };
        let parsed = match kind {
            RetailKind::Slot => parse_slot(&bytes),
            RetailKind::Profile => parse_profile(&bytes),
        };
        match parsed {
            Ok(save) => match save.inner() {
                Ok(inner) => print_inner(&path, &inner),
                Err(e) => eprintln!("{}: {e}", path.display()),
            },
            Err(e) => eprintln!("{}: {e}", path.display()),
        }
    }
}
