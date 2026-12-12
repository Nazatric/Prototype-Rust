use prototype_rcf::RcfArchive;
use prototype_lua::{Lua51Header, Proto, LuaValue};

fn main() {
    let buf = std::fs::read("/home/z/my-project/upload/scripts.rcf").expect("read");
    let arc = RcfArchive::parse(&buf).expect("parse");
    println!("entries: {}", arc.entries.len());
    for (i, e) in arc.entries.iter().enumerate() {
        let payload = arc.payload_decompressed(e).expect("payload");
        let _magic_str = String::from_utf8_lossy(&payload[..payload.len().min(5)]).to_string();
        println!("[{}] offset={} size={} (decompressed={}) hash={:#010x}",
            i, e.file_offset, e.file_size, payload.len(), e.name_hash);
        if payload.len() > 5 && payload[0] == 0x1b && payload[1] == b'L' && payload[2] == b'u' && payload[3] == b'a' {
            match Lua51Header::parse(&payload) {
                Ok((_hdr, mut r2)) => {
                    match Proto::parse(&mut r2) {
                        Ok(p) => {
                            println!("     Lua 5.1: instr={} constants={} sub-protos={}",
                                p.code.len(), p.constants.len(), p.protos.len());
                            let mut strings = std::collections::BTreeSet::new();
                            collect_strings(&p, &mut strings);
                            let sample: Vec<&String> = strings.iter().take(6).collect();
                            println!("     strings: {:?}", sample);
                        },
                        Err(e) => println!("     Lua parse error: {}", e),
                    }
                }
                Err(e) => println!("     Lua header error: {}", e),
            }
        }
    }
}

fn collect_strings(p: &Proto, out: &mut std::collections::BTreeSet<String>) {
    for c in &p.constants {
        if let LuaValue::Str(s) = c {
            let st = String::from_utf8_lossy(s).to_string();
            if st.chars().all(|c| c.is_ascii_graphic() || c == ' ') && st.len() < 50 {
                out.insert(st);
            }
        }
    }
    for sp in &p.protos { collect_strings(sp, out); }
}
