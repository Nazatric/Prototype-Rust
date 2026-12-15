//! The shipped UI bitmap pipeline: archive P3D text banks → decoded RGBA.
//!
//! ## What the retail data actually looks like (measured)
//!
//! A front-end movie's `DefineExternalImage` tag names its artwork
//! (`protohud__I1.dds`).  The pixels are **not** separate `textures\*.dds`
//! members: they are P3D chunks inside `art.rcf`, in three anonymous
//! "image bank" members:
//!
//! | member | recovered name | images |
//! |---|---|---|
//! | `0x82DE68AA` | `art\hud\fe_ingame.p3d.rz` | 237 |
//! | `0xF733D077` | `art\hud\fe_permanent.p3d.rz` | 109 |
//! | `0x5F64914F` | `art\hud\fe_frontend.p3d.rz` | 19 |
//!
//! Every image is a top-level chunk type `0x00019000` whose payload is
//! `[u8 name_len][name][NUL pad][fields…]` and which nests, somewhere inside,
//! a `0x00019002` chunk laid out as
//!
//! ```text
//! type   u32 = 0x00019002
//! uid    u32
//! size   u32
//! len    u32            -- exact byte length of the DDS that follows
//! dds    [u8; len]      -- a complete DDS file (magic + 128-B header + blocks)
//! ```
//!
//! The DDS header is an NVTT variant (`'NVTT'` sits where `dwSize` normally
//! starts the pixel-format block) but the fields this decoder needs —
//! height@12, width@16, fourcc@84 — are the standard ones, and the payload is
//! exactly the declared `len`, so [`crate::dxt::decode_dds_mips`] validates it
//! byte-exactly.
//!
//! Names a movie references are not always chunk names: 84 of the 360 names
//! the 27 shipped `.gfx` movies use go through `fe_resourcetable.p3d.rz`'s
//! `SharedImageTable` (`protohud__I101.dds` → `protonewpopup__I15.dds`).
//! [`parse_shared_images`] decodes that table and [`build_atlas`] publishes
//! each alias onto its target's rectangle.  Measured: **all 360** names
//! resolve from the four members; none of the shipped front-end art is
//! missing.

use std::collections::HashSet;

use prototype_gfx::{AtlasImage, ImageAtlas};

use crate::dxt;

/// P3D top-level chunk that wraps one named image.
const CHUNK_TYPE_IMAGE: u32 = 0x0001_9000;
/// The nested chunk that carries the DDS.
const CHUNK_TYPE_DDS: u32 = 0x0001_9002;

/// One named DDS borrowed from a decompressed bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankImage<'a> {
    pub name: &'a str,
    /// The complete DDS file, validated by the caller's decoder.
    pub dds: &'a [u8],
}

fn u32le(data: &[u8], at: usize) -> Option<u32> {
    let b = data.get(at..at + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Walk a decompressed image-bank P3D and return every named DDS it holds.
///
/// Fail-closed: a chunk that overruns the file ends the walk; a name that is
/// not ASCII or an image without a well-formed `0x19002` payload is skipped.
pub fn parse_bank(data: &[u8]) -> Vec<BankImage<'_>> {
    let mut out = Vec::new();
    if data.len() < 12 || &data[0..4] != b"P3D\xff" {
        return out;
    }
    let mut at = 12usize;
    while at + 12 <= data.len() {
        let (Some(kind), Some(_uid), Some(size)) =
            (u32le(data, at), u32le(data, at + 4), u32le(data, at + 8))
        else {
            break;
        };
        let end = at.saturating_add(size as usize);
        if (size as usize) < 12 || end > data.len() {
            break;
        }
        if kind == CHUNK_TYPE_IMAGE {
            if let Some(img) = parse_image(&data[at + 12..end]) {
                out.push(img);
            }
        }
        at = end;
    }
    out
}

fn parse_image(payload: &[u8]) -> Option<BankImage<'_>> {
    let name_len = *payload.first()? as usize;
    let name = payload.get(1..1 + name_len)?;
    let nul = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    let name = std::str::from_utf8(&name[..nul]).ok()?;
    if name.is_empty() {
        return None;
    }
    // The DDS chunk's fields are 4-aligned in the retail banks, but the
    // padding before them is not uniformly so across members; search every
    // byte offset and validate the declared length + magic instead.
    let mut at = 1 + name_len;
    while at + 16 <= payload.len() {
        if u32le(payload, at) == Some(CHUNK_TYPE_DDS) {
            let len = u32le(payload, at + 12)? as usize;
            let dds = payload.get(at + 16..at + 16 + len)?;
            if dds.starts_with(b"DDS ") && len == dds.len() {
                return Some(BankImage { name, dds });
            }
        }
        at += 1;
    }
    None
}

/// Decode one DDS to RGBA8 at its base mip level, **top row first**.
///
/// The shipped UI banks store their DDS **bottom-up**: the first decoded row
/// is the bottom of the authored image.  GFx bitmap fills address the image
/// with V measured from the same edge the fill matrix's `y = 0` lands on, so
/// every page drawn straight off the decode is mirrored vertically.  The
/// proof is `art\hud\protogammaimage.p3d.rz`: its 512x256 photo decodes with
/// the street at the top (buildings hanging down) while the retail VIDEO
/// page draws the same photo upright, and the mirror clears once the rows
/// are reversed here.
///
/// The flip lives at decode time, not in the fill UVs, because the atlas is
/// also sampled by the HUD and dev screens through the same V convention;
/// glyphs are rasterized separately and never pass through this function.
///
/// [EVIDENCE: `art\hud\protogammaimage.p3d.rz` → `protogammaimage__I1.dds`
/// decodes bottom-up; retail `video option menu.jpg` draws it upright]
pub fn decode(dds: &[u8]) -> Result<(Vec<u8>, u16, u16), String> {
    let levels = dxt::decode_dds_mips(dds).map_err(|e| e.to_string())?;
    let base = levels.first().ok_or("DDS has no levels")?;
    if base.width == 0 || base.height == 0 || base.width > u16::MAX as u32 {
        return Err(format!("unsupported size {}x{}", base.width, base.height));
    }
    let (w, h) = (base.width as usize, base.height as usize);
    let mut rgba = base.rgba.clone();
    flip_rows(&mut rgba, w, h);
    Ok((rgba, base.width as u16, base.height as u16))
}

/// Reverse the row order of an RGBA8 buffer in place.
fn flip_rows(rgba: &mut [u8], width: usize, height: usize) {
    let stride = width * 4;
    if stride == 0 || height < 2 || rgba.len() < stride * height {
        return;
    }
    for y in 0..height / 2 {
        let (top, bottom) = (y * stride, (height - 1 - y) * stride);
        for x in 0..stride {
            rgba.swap(top + x, bottom + x);
        }
    }
}

/// What the bank decode did — the evidence a caller logs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BitmapStats {
    pub banks: usize,
    /// Named DDS images found in the banks.
    pub found: usize,
    /// Images decoded and handed to the atlas.
    pub decoded: usize,
    /// Images that did not fit the atlas.
    pub skipped: usize,
    /// Alias names published onto a target's atlas rectangle.
    pub aliased: usize,
    /// Alias names whose target is not in these banks.
    pub unresolved_aliases: Vec<String>,
    /// Decode failures, as `name: reason`.
    pub failed: Vec<String>,
    /// Decoded RGBA bytes before packing.
    pub rgba_bytes: usize,
}

/// Decode every image in `banks` and pack one atlas at most `max_width` wide.
///
/// `aliases` is the retail `SharedImageTable` (`alias, target`): names a movie
/// references that are not chunk names themselves.  They are published onto
/// the target's atlas rectangle after packing, so they share the pixels.
///
/// Deterministic: banks are read in the given order and the first occurrence
/// of a name wins, so the same archives always produce the same atlas.
pub fn build_atlas(
    banks: &[&[u8]],
    aliases: &[(String, String)],
    max_width: u32,
) -> (ImageAtlas, BitmapStats) {
    let mut stats = BitmapStats { banks: banks.len(), ..Default::default() };
    let mut seen: HashSet<String> = HashSet::new();
    let mut images: Vec<AtlasImage> = Vec::new();
    for bank in banks {
        for img in parse_bank(bank) {
            stats.found += 1;
            if !seen.insert(img.name.to_string()) {
                continue;
            }
            match decode(img.dds) {
                Ok((rgba, width, height)) => {
                    stats.decoded += 1;
                    stats.rgba_bytes += rgba.len();
                    images.push(AtlasImage {
                        name: img.name.to_string(),
                        width,
                        height,
                        rgba,
                    });
                }
                Err(e) => stats.failed.push(format!("{}: {e}", img.name)),
            }
        }
    }
    let mut atlas = ImageAtlas::pack(&images, max_width);
    stats.skipped = atlas.skipped.len();
    for (alias, target) in aliases {
        if atlas.alias(alias, target) {
            stats.aliased += 1;
        } else {
            stats.unresolved_aliases.push(alias.clone());
        }
    }
    (atlas, stats)
}

/// Parse the retail `SharedImageTable` P3D (`fe_resourcetable.p3d.rz`).
///
/// Layout (measured, matches the retail `Tools/prepare_health_hud.mjs`):
/// chunk `0x00018200`, payload `[u8 len][name "SharedImageTable"]`, four
/// skipped bytes, `u32 count`, then `count` names (u8-length-prefixed,
/// NUL-padded) = **aliases**, then `count` names = **targets**, index-parallel.
pub fn parse_shared_images(p3d: &[u8]) -> Vec<(String, String)> {
    const CHUNK_TYPE_TABLE: u32 = 0x0001_8200;
    let mut out = Vec::new();
    if p3d.len() < 12 || &p3d[0..4] != b"P3D\xff" {
        return out;
    }
    let mut at = 12usize;
    while at + 12 <= p3d.len() {
        let (Some(kind), Some(size)) = (u32le(p3d, at), u32le(p3d, at + 8)) else {
            break;
        };
        let end = at.saturating_add(size as usize);
        if (size as usize) < 12 || end > p3d.len() {
            break;
        }
        if kind == CHUNK_TYPE_TABLE {
            if let Some(pairs) = parse_shared_payload(&p3d[at + 12..end]) {
                out = pairs;
                break;
            }
        }
        at = end;
    }
    out
}

fn parse_shared_payload(data: &[u8]) -> Option<Vec<(String, String)>> {
    let name_len = *data.first()? as usize;
    let mut off = 1 + name_len + 4;
    let count = u32le(data, off)? as usize;
    off += 4;
    if count == 0 || count > 100_000 {
        return None;
    }
    let read_name = |off: &mut usize| -> Option<String> {
        let len = *data.get(*off)? as usize;
        let bytes = data.get(*off + 1..*off + 1 + len)?;
        *off += 1 + len;
        let nul = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..nul]).ok().map(str::to_string)
    };
    let mut aliases = Vec::with_capacity(count);
    for _ in 0..count {
        aliases.push(read_name(&mut off)?);
    }
    let mut targets = Vec::with_capacity(count);
    for _ in 0..count {
        targets.push(read_name(&mut off)?);
    }
    Some(aliases.into_iter().zip(targets).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal P3D image bank around one DDS: the exact nesting the
    /// retail members use, so `parse_bank` is pinned to the measured layout.
    fn bank(name: &str, dds: &[u8]) -> Vec<u8> {
        let name_bytes = name.as_bytes();
        // inner 0x19002 chunk: prelude + u32 len + dds
        let inner_size = 12 + 4 + dds.len();
        // image chunk: prelude + name (len byte + bytes + NUL) + filer
        // fields, then the inner chunk at a 4-aligned offset.
        let mut payload = vec![name_bytes.len() as u8];
        payload.extend_from_slice(name_bytes);
        payload.push(0);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
        payload.extend_from_slice(&[0xb0, 0x36, 0x00, 0x00]);
        payload.extend_from_slice(&[0, 0, 0, 0]);
        let inner_at = 12 + payload.len();
        payload.extend_from_slice(&CHUNK_TYPE_DDS.to_le_bytes());
        payload.extend_from_slice(&0x11u32.to_le_bytes());
        payload.extend_from_slice(&(inner_size as u32).to_le_bytes());
        payload.extend_from_slice(&(dds.len() as u32).to_le_bytes());
        payload.extend_from_slice(dds);

        let image_size = 12 + payload.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"P3D\xff");
        out.extend_from_slice(&12u32.to_le_bytes());
        out.extend_from_slice(&((12 + image_size) as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_TYPE_IMAGE.to_le_bytes());
        out.extend_from_slice(&0x41u32.to_le_bytes());
        out.extend_from_slice(&(image_size as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        let _ = inner_at;
        out
    }

    /// A valid 16×16 DXT1 (128 blocks bytes) DDS with the NVTT variant header
    /// the retail banks use.
    fn dds_16() -> Vec<u8> {
        let mut d = Vec::with_capacity(128 + 128);
        d.extend_from_slice(b"DDS ");
        d.extend_from_slice(&124u32.to_le_bytes());
        d.extend_from_slice(&0x0008_1007u32.to_le_bytes());
        d.extend_from_slice(&16u32.to_le_bytes()); // height
        d.extend_from_slice(&16u32.to_le_bytes()); // width
        d.extend_from_slice(&128u32.to_le_bytes()); // linear size
        d.resize(76, 0);
        d.extend_from_slice(b"NVTT");
        d.extend_from_slice(&4u32.to_le_bytes());
        d.extend_from_slice(b"DXT1");
        d.resize(128, 0);
        // 4x4 blocks of a solid white BC1 block: colour0 = white, no indices.
        let block = [0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0];
        for _ in 0..(16 * 16 / 16) {
            d.extend_from_slice(&block);
        }
        d
    }

    #[test]
    fn bank_round_trip_finds_the_named_dds() {
        let data = bank("protohud__I1.dds", &dds_16());
        let found = parse_bank(&data);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "protohud__I1.dds");
        assert_eq!(found[0].dds.len(), 128 + 128);
        assert!(found[0].dds.starts_with(b"DDS "));
    }

    #[test]
    fn atlas_decodes_the_shipped_shape() {
        let data = bank("protohud__I7.dds", &dds_16());
        let (atlas, stats) = build_atlas(&[&data], &[], 256);
        assert_eq!(stats.found, 1);
        assert_eq!(stats.decoded, 1, "{stats:?}");
        assert_eq!(stats.skipped, 0);
        assert_eq!(atlas.len(), 1);
        assert_eq!(atlas.sample("protohud__I7.dds", 3.0, 3.0), Some([255, 255, 255, 255]));
    }

    /// A 4x8 DXT1 whose first 4-row block is white and second is black.
    fn dds_4x8_white_then_black() -> Vec<u8> {
        let mut d = Vec::with_capacity(128 + 16);
        d.extend_from_slice(b"DDS ");
        d.extend_from_slice(&124u32.to_le_bytes());
        d.extend_from_slice(&0x0008_1007u32.to_le_bytes());
        d.extend_from_slice(&8u32.to_le_bytes()); // height
        d.extend_from_slice(&4u32.to_le_bytes()); // width
        d.extend_from_slice(&16u32.to_le_bytes()); // linear size
        d.resize(76, 0);
        d.extend_from_slice(b"NVTT");
        d.extend_from_slice(&4u32.to_le_bytes());
        d.extend_from_slice(b"DXT1");
        d.resize(128, 0);
        d.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        d.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0]);
        d
    }

    /// P1-26: the shipped UI banks are stored bottom-up — the file's first
    /// 4-row band is the authored image's *bottom*.  `decode` hands the
    /// atlas top-first so the GFx fill V (which the movie's own matrix
    /// measures down from the art's top) is upright.
    #[test]
    fn ui_dds_decode_flips_the_bank_row_order() {
        let (rgba, w, h) = decode(&dds_4x8_white_then_black()).expect("decode");
        assert_eq!((w, h), (4, 8));
        let px = |row: usize, col: usize| {
            let at = (row * 4 + col) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
        };
        assert_eq!(px(0, 0), [0, 0, 0, 255], "top band is the black block");
        assert_eq!(
            px(h as usize - 1, 3),
            [255, 255, 255, 255],
            "bottom band is the white block"
        );
    }

    #[test]
    fn garbage_is_rejected_not_guessed() {
        assert!(parse_bank(b"not a p3d").is_empty());
        assert!(decode(&[0u8; 32]).is_err());
        let mut bad = dds_16();
        bad[84..88].copy_from_slice(b"XXXX");
        assert!(decode(&bad).is_err());
    }

    #[test]
    fn shared_table_aliases_share_the_target_rectangle() {
        let data = bank("real__I1.dds", &dds_16());
        let (atlas, stats) = build_atlas(
            &[&data],
            &[("alias__I2.dds".to_string(), "real__I1.dds".to_string())],
            256,
        );
        assert_eq!(stats.aliased, 1, "{stats:?}");
        assert!(stats.unresolved_aliases.is_empty());
        assert_eq!(atlas.sample("alias__I2.dds", 1.0, 1.0), Some([255, 255, 255, 255]));
        assert_eq!(
            atlas.entry("alias__I2.dds"),
            atlas.entry("real__I1.dds")
        );
    }

    /// A synthetic `SharedImageTable`: the exact byte layout the retail
    /// `fe_resourcetable.p3d.rz` uses (u8-length names, NUL padded, then the
    /// two parallel arrays).
    fn shared_table(aliases: &[&str], targets: &[&str]) -> Vec<u8> {
        let mut payload = Vec::new();
        let name = b"SharedImageTable";
        payload.push(name.len() as u8);
        payload.extend_from_slice(name);
        payload.extend_from_slice(&[0, 0, 0, 0]);
        payload.extend_from_slice(&(aliases.len() as u32).to_le_bytes());
        for list in [aliases, targets] {
            for n in list {
                let mut padded = n.as_bytes().to_vec();
                padded.push(0);
                while padded.len() % 4 != 0 {
                    padded.push(0);
                }
                payload.push(padded.len() as u8);
                payload.extend_from_slice(&padded);
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"P3D\xff");
        out.extend_from_slice(&12u32.to_le_bytes());
        out.extend_from_slice(&((12 + 12 + payload.len()) as u32).to_le_bytes());
        out.extend_from_slice(&0x0001_8200u32.to_le_bytes());
        out.extend_from_slice(&0x11u32.to_le_bytes());
        out.extend_from_slice(&((12 + payload.len()) as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn shared_table_layout_is_pinned() {
        let table = shared_table(
            &["protohud__I101.dds", "protocontrols__I1.dds"],
            &["protonewpopup__I15.dds", "storage__I6.dds"],
        );
        let pairs = parse_shared_images(&table);
        assert_eq!(
            pairs,
            vec![
                ("protohud__I101.dds".to_string(), "protonewpopup__I15.dds".to_string()),
                ("protocontrols__I1.dds".to_string(), "storage__I6.dds".to_string()),
            ]
        );
    }
}
