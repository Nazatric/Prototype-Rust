//! AVM1 action-stream census over the shipped GFx movies.
//!
//! ```sh
//! cargo run -p prototype-gfx --example avm1_census -- \
//!     ../prototype-p3d/tests/fixtures
//! ```
//!
//! The front-end pages get their visible text from their own ActionScript
//! (`_global.TextBible.GetString("$KEY")` → `SetMember`), so before a page
//! stack can show real strings the bytecode has to be understood.  This
//! tool measures what is actually in the 27 shipped movies: how many action
//! streams, which opcodes they use, and every `$KEY` their constant pools
//! name.  It is the spec for the interpreter subset, not an interpreter.
//!
//! Names are given only for opcodes that are unambiguous; everything else is
//! printed as `0xNN` on purpose (no invented opcode names).

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;

/// A tag as the SWF/GFX stream stores it (code is 10 bits, length 6 bits +).
struct RawTag {
    code: u16,
    payload: Range<usize>,
}

fn walk_tags(data: &[u8], mut pos: usize) -> Vec<RawTag> {
    let mut out = Vec::new();
    while pos + 2 <= data.len() {
        let word = u16::from_le_bytes([data[pos], data[pos + 1]]);
        let code = word >> 6;
        let mut len = (word & 0x3f) as usize;
        pos += 2;
        if len == 0x3f {
            if pos + 4 > data.len() {
                break;
            }
            len = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]])
                as usize;
            pos += 4;
        }
        let end = pos.saturating_add(len);
        if end > data.len() {
            break;
        }
        out.push(RawTag { code, payload: pos..end });
        pos = end;
        if code == 0 && len == 0 {
            break;
        }
    }
    out
}

/// Collect every action stream: `DoAction` (12), `DoInitAction` (59) and both
/// again inside every `DefineSprite` (39).
fn collect_streams(data: &[u8], tags: &[RawTag], into: &mut Vec<(String, Range<usize>)>) {
    for t in tags {
        match t.code {
            12 => into.push(("DoAction".to_string(), t.payload.clone())),
            59 if t.payload.len() > 2 => {
                into.push(("DoInitAction".to_string(), t.payload.start + 2..t.payload.end))
            }
            39 if t.payload.len() > 4 => {
                // DefineSprite: u16 id, u16 frame count, then a tag stream.
                let inner = walk_tags(data, t.payload.start + 4);
                collect_streams(data, &inner, into);
            }
            _ => {}
        }
    }
}

fn opcode_name(code: u8) -> Option<&'static str> {
    // Only names that are certain for classic AVM1 (SWF 8 action model).
    // Anything else stays hex: an invented opcode name is worse than none.
    Some(match code {
        0x00 => "End",
        0x04 => "NextFrame",
        0x05 => "PrevFrame",
        0x06 => "Play",
        0x07 => "Stop",
        0x0A => "Add",
        0x0B => "Subtract",
        0x0C => "Multiply",
        0x12 => "Not",
        0x17 => "Pop",
        0x1C => "GetVariable",
        0x1D => "SetVariable",
        0x20 => "SetTarget2",
        0x22 => "GetProperty",
        0x23 => "SetProperty",
        0x26 => "Trace",
        0x3A => "Delete",
        0x3B => "Delete2",
        0x3C => "DefineLocal",
        0x3D => "CallFunction",
        0x3E => "Return",
        0x40 => "NewObject",
        0x47 => "Add2",
        0x49 => "Equals2",
        0x4C => "PushDuplicate",
        0x4E => "GetMember",
        0x4F => "SetMember",
        0x52 => "CallMethod",
        0x81 => "GotoFrame",
        0x83 => "GetUrl",
        0x87 => "StoreRegister",
        0x88 => "ConstantPool",
        0x8E => "DefineFunction2",
        0x96 => "Push",
        0x99 => "Jump",
        0x9B => "DefineFunction",
        0x9C => "Else",
        0x9D => "If",
        0x9F => "GotoFrame2",
        _ => return None,
    })
}

/// Decode one action stream: counts opcodes and harvests constant pools.
fn scan_stream(payload: &[u8], ops: &mut BTreeMap<u8, usize>, keys: &mut Vec<String>) {
    let mut i = 0usize;
    while i < payload.len() {
        let code = payload[i];
        i += 1;
        if code == 0 {
            *ops.entry(0).or_default() += 1;
            break;
        }
        *ops.entry(code).or_default() += 1;
        let body: &[u8] = if code >= 0x80 {
            if i + 2 > payload.len() {
                break;
            }
            let len = u16::from_le_bytes([payload[i], payload[i + 1]]) as usize;
            i += 2;
            let end = (i + len).min(payload.len());
            let b = &payload[i..end];
            i = end;
            b
        } else {
            &[]
        };
        if code == 0x88 && body.len() >= 2 {
            // ConstantPool: u16 count, then u8 length + bytes.
            let count = u16::from_le_bytes([body[0], body[1]]) as usize;
            let mut p = 2usize;
            for _ in 0..count {
                if p >= body.len() {
                    break;
                }
                let n = body[p] as usize;
                p += 1;
                let end = (p + n).min(body.len());
                let s = String::from_utf8_lossy(&body[p..end]).into_owned();
                if s.starts_with('$') {
                    keys.push(s);
                }
                p = end;
            }
        }
    }
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "../prototype-p3d/tests/fixtures".to_string()),
    );
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "gfx"))
        .collect();
    files.sort();

    let mut all_ops: BTreeMap<u8, usize> = BTreeMap::new();
    let (mut total_streams, mut total_bytes) = (0usize, 0usize);
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let data = std::fs::read(path).expect("read");
        let tags = walk_tags(&data, {
            // Header: magic(3) + version(1) + len(4) + RECT + rate(2) + count(2).
            let rect_bits = data[8] >> 3;
            let rect_bytes = (5 + 4 * rect_bits as usize).div_ceil(8);
            8 + rect_bytes + 4
        });
        let mut streams: Vec<(String, Range<usize>)> = Vec::new();
        collect_streams(&data, &tags, &mut streams);
        if streams.is_empty() {
            println!("{name}: no action streams");
            continue;
        }
        let mut ops: BTreeMap<u8, usize> = BTreeMap::new();
        let mut keys: Vec<String> = Vec::new();
        let mut bytes = 0usize;
        for (_, r) in &streams {
            bytes += r.len();
            scan_stream(&data[r.clone()], &mut ops, &mut keys);
        }
        total_streams += streams.len();
        total_bytes += bytes;
        for (k, v) in &ops {
            *all_ops.entry(*k).or_default() += v;
        }
        keys.sort();
        keys.dedup();
        let top: Vec<String> = {
            let mut v: Vec<(u8, usize)> = ops.iter().map(|(k, v)| (*k, *v)).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.iter()
                .take(6)
                .map(|(k, n)| match opcode_name(*k) {
                    Some(nm) => format!("{nm}×{n}"),
                    None => format!("0x{k:02X}×{n}"),
                })
                .collect()
        };
        println!(
            "{name}: {} stream(s), {} B, {} op(s); top: {}",
            streams.len(),
            bytes,
            ops.values().sum::<usize>(),
            top.join(" ")
        );
        if !keys.is_empty() {
            println!("    keys: {}", keys.join(" "));
        }
    }
    println!(
        "\nacross {} movie(s): {total_streams} action stream(s), {total_bytes} B",
        files.len()
    );
    let mut top: Vec<(u8, usize)> = all_ops.iter().map(|(k, v)| (*k, *v)).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    let list: Vec<String> = top
        .iter()
        .take(20)
        .map(|(k, n)| match opcode_name(*k) {
            Some(nm) => format!("{nm}(0x{k:02X})×{n}"),
            None => format!("0x{k:02X}×{n}"),
        })
        .collect();
    println!("opcode histogram (top 20): {}", list.join(", "));
    let all: Vec<String> = top
        .iter()
        .map(|(k, n)| match opcode_name(*k) {
            Some(nm) => format!("{nm}(0x{k:02X})={n}"),
            None => format!("0x{k:02X}={n}"),
        })
        .collect();
    println!("opcode histogram (all {}): {}", top.len(), all.join(" "));
}
