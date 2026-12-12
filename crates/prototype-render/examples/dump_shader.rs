//! Debug helper: print the emitted WGSL of a DLL shader stage.
use prototype_render::shader::library::{Stage, PROGRAM_LIBRARY};
use prototype_render::shader::sm30::Sm30Shader;
use prototype_render::shader::wgsl::translate_program_with_plan;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).cloned().unwrap_or_else(|| "bink".to_string());
    let stage = match args.get(2).map(|s| s.as_str()) {
        Some("ps") => Stage::Ps,
        _ => Stage::Vs,
    };
    let dll = std::fs::read("/storage/emulated/0/Antigem/prototypeenginef.dll").unwrap();
    let row = PROGRAM_LIBRARY
        .iter()
        .find(|r| r.name == name && r.stage == stage)
        .expect("row");
    let off = row.blob_offset as usize;
    let mut cur = off + 4;
    let dword = |i: usize| u32::from_le_bytes([dll[i], dll[i + 1], dll[i + 2], dll[i + 3]]);
    loop {
        let t = dword(cur);
        if t == 0x0000_FFFF {
            cur += 4;
            break;
        }
        if t & 0x8000_0000 == 0 && (t & 0xFFFF) == 0xFFFE {
            let cnt = ((t >> 16) & 0xFFFF) as usize;
            cur += 4 + cnt * 4;
        } else if t & 0x8000_0000 == 0 {
            let ln = ((t >> 24) & 0xF) as usize;
            cur += 4 + ln * 4;
        } else {
            cur += 4;
        }
    }
    let blob = &dll[off..cur];
    let sh = Sm30Shader::parse(blob, stage == Stage::Ps).expect("parse");
    let (wgsl, _plan) = translate_program_with_plan(&sh, &format!("{name}_{:?}", stage)).unwrap();
    println!("{wgsl}");
}
