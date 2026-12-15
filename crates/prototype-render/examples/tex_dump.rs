//! Dump one shipped UI bitmap (DDS inside a `.p3d`/`.p3d.rz` bank) to a
//! top-down BMP so its orientation can be eyeballed against the retail
//! screenshots.
//!
//! ```sh
//! cargo run -q -p prototype-render --example tex_dump -- \
//!     "/storage/emulated/0/Antigem/art.rcf" 'art\hud\protogammaimage.p3d.rz' \
//!     protogammaimage__I1 out.bmp
//! ```

use std::io::{Read, Seek, SeekFrom};

fn main() {
    let mut a = std::env::args().skip(1);
    let archive = a.next().expect("archive path");
    let member = a.next().expect("archive member");
    let image = a.next().expect("image name (or * for the first)");
    let out = a.next().expect("out.bmp");

    let mut file = std::fs::File::open(&archive).expect("open archive");
    let (_h, entries) = prototype_rcf::parse_directory(&mut file).expect("directory");
    let want = prototype_rcf::hash_name(&member);
    let entry = entries
        .iter()
        .find(|e| e.name_hash == want)
        .unwrap_or_else(|| panic!("{member} not in {archive}"));
    file.seek(SeekFrom::Start(0)).unwrap();
    let bytes = prototype_rcf::read_member_payload(&mut file, entry).expect("payload");
    println!("member {} B", bytes.len());

    let bank = prototype_render::ui_bitmaps::parse_bank(&bytes);
    println!("{} image(s)", bank.len());
    if image == "list" {
        for b in &bank {
            println!("  {}", b.name);
        }
        return;
    }
    let img = bank
        .iter()
        .find(|b| image == "*" || b.name.eq_ignore_ascii_case(&image))
        .unwrap_or_else(|| panic!("{image} not in bank"));
    if std::env::var_os("HEX").is_some() {
        println!("hex {:02x?}", &img.dds[128..]);
    }
    if std::env::var_os("HDR").is_some() {
        let h = img.dds;
        println!(
            "dds len={} flags={:#x} h={} w={} pitch={} mips={} fourcc={:?} rgb={} a={}",
            h.len(),
            u32::from_le_bytes([h[8], h[9], h[10], h[11]]),
            u32::from_le_bytes([h[12], h[13], h[14], h[15]]),
            u32::from_le_bytes([h[16], h[17], h[18], h[19]]),
            u32::from_le_bytes([h[20], h[21], h[22], h[23]]),
            u32::from_le_bytes([h[24], h[25], h[26], h[27]]),
            &h[84..88],
            u32::from_le_bytes([h[88], h[89], h[90], h[91]]),
            u32::from_le_bytes([h[92], h[93], h[94], h[95]]),
        );
    }
    let (rgba, w, h) = prototype_render::ui_bitmaps::decode(img.dds).expect("decode");
    println!("{}: {w}x{h} ({} B RGBA)", img.name, rgba.len());

    if std::env::var_os("ALPHA").is_some() {
        for y in 0..h {
            let mut line = String::new();
            for x in 0..w {
                let p = &rgba[((y * w + x) * 4) as usize..][..4];
                line.push_str(&format!("{:02x}{:02x}{:02x}{:02x} ", p[0], p[1], p[2], p[3]));
            }
            println!("{line}");
        }
    }
    // Top-down 32-bit BMP (negative height) so row 0 is the top row, exactly
    // the decode order.
    let mut out_bytes = Vec::new();
    let stride = (w as usize) * 4;
    let size = 54 + stride * h as usize;
    out_bytes.extend_from_slice(b"BM");
    out_bytes.extend_from_slice(&(size as u32).to_le_bytes());
    out_bytes.extend_from_slice(&0u32.to_le_bytes());
    out_bytes.extend_from_slice(&54u32.to_le_bytes());
    out_bytes.extend_from_slice(&40u32.to_le_bytes());
    out_bytes.extend_from_slice(&(w as i32).to_le_bytes());
    out_bytes.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out_bytes.extend_from_slice(&1u16.to_le_bytes());
    out_bytes.extend_from_slice(&32u16.to_le_bytes());
    out_bytes.extend_from_slice(&0u32.to_le_bytes());
    let image_size = (stride * h as usize) as u32;
    out_bytes.extend_from_slice(&image_size.to_le_bytes());
    out_bytes.extend_from_slice(&2835u32.to_le_bytes());
    out_bytes.extend_from_slice(&2835u32.to_le_bytes());
    out_bytes.extend_from_slice(&0u32.to_le_bytes());
    out_bytes.extend_from_slice(&0u32.to_le_bytes());
    for px in rgba.chunks_exact(4) {
        out_bytes.push(px[2]);
        out_bytes.push(px[1]);
        out_bytes.push(px[0]);
        out_bytes.push(255);
    }
    std::fs::write(&out, out_bytes).expect("write bmp");
    println!("wrote {out}");
    // Silence the unused Read import on toolchains that warn.
    let _ = std::io::empty().read(&mut []);
}
