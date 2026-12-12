# `.rcf` archive format (ATG Core Cement Library)

Status: **working** — header, directory, name hash and RZ payload wrapper are
proven against the user's own archives; 39 unit tests in `prototype-rcf`.

## 1. File header — 60 bytes

| offset | type | field | observed |
|---|---|---|---|
| `0x00` | `[u8;32]` | magic, NUL padded | `"ATG CORE CEMENT LIBRARY"` |
| `0x20` | `u32` | version field | `0x0100_0102` |
| `0x24` | `u32` | `dir_offset` | `60` |
| `0x28` | `u32` | `dir_size_in_bytes` | `entry_count × 12` |
| `0x2c` | `u32` | `sector_size` | `2048` |
| `0x30` | `u32` | `name_table_offset` | points into an all-zero region in every observed archive |
| `0x34` | `u32` | reserved | `0` |
| `0x38` | `u32` | `entry_count` | `2601` in `art.rcf`, `7` in `scripts.rcf` |

[EVIDENCE: game_data/art.rcf @ 0x00, game_data/scripts.rcf @ 0x00]
[EVIDENCE: crates/prototype-rcf/src/lib.rs (header doc + `parse_directory`)]

## 2. Directory entry — 12 bytes each, at `dir_offset`

| offset | type | field |
|---|---|---|
| `+0` | `u32` | `name_hash` |
| `+4` | `u32` | `file_offset` (sector aligned) |
| `+8` | `u32` | `file_size` |

Entries are sorted ascending by hash; the engine binary-searches them.
There is **no name table**, so a member can only be addressed when its full
logical path is known (`art\hud\protodevmenu.gfx`, backslash separators, no
leading backslash).

[EVIDENCE: crates/prototype-rcf/src/lib.rs (`RcfEntry`, `parse_directory`)]
[EVIDENCE: crates/prototype-rcf/src/lib.rs::tests::entries_are_sorted_by_hash]

## 3. Name hash — proven from the DLL

```
h = 0
for each byte b:                 // NUL-terminated C string in the DLL
    c = (i8)b                    // sign-extended
    if c < 0x61 { c += 0x20 }    // lowercase fold
    h = h * 31 + (u32)c          // wrapping
```

Seed is always 0 (the RCF layer pushes 0 before the loop).

[EVIDENCE: prototypeenginef.dll @ 0x10643EDC via x86 disassembly]
[EVIDENCE: crates/prototype-rcf/src/lib.rs:153 `hash_name`]
[EVIDENCE: crates/prototype-rcf/src/lib.rs::tests::hash_name_matches_x360_research_pair
(`art\hud\fonts_latin.gfx` → `0x7863_0CB6`)]

## 4. Payloads

A payload is stored verbatim at `file_offset`, length `file_size`. Two wrappers
occur:

* **RZ** — `"RZ\0\0"`, `u32 0`, `u32 decompressed_size`, `u32 0`, then one
  RFC-1950 zlib stream (`78 da` … Adler-32). Verified on all **2 219** RZ
  members of `art.rcf`; decompressed content is `P3D\xff` or `GFX`.
* Raw — e.g. the 19 uncompressed `DDS ` members of `art.rcf`.

[EVIDENCE: re/…/art.rcf full-corpus RZ walk (PROGRESS block 18) and
crates/prototype-rcf/src/rz.rs]
[EVIDENCE: game_data/art.rcf RZ members 33 B … 16 MB, output ≤ 24.5 MB]

## 5. Verified front-end members (offset/size in the user's `art.rcf`)

| logical path | offset | size |
|---|---|---|
| `art\hud\protomainmenu.gfx` | 36116480 | 16539 |
| `art\hud\protodevmenu.gfx` | 35024896 | 27297 |
| `art\hud\protolist.gfx` | 35975168 | 31812 |
| `art\hud\protohud.gfx` | 35778560 | 142192 |
| `art\hud\protooptions.gfx` | 36231168 | 9414 |
| `art\hud\protooptionsoverlay.gfx` | 36241408 | 2692 |
| `art\hud\protoextras.gfx` | 35710976 | 11339 |
| `art\hud\protosaveload.gfx` | 36669440 | 11127 |
| `art\hud\protocredits.gfx` | 34394112 | 602375 |
| `art\hud\protovideooption.gfx` | 36777984 | 34329 |
| `art\hud\protocontrolleroption.gfx` | 34291712 | 43952 |
| `art\hud\protocontrolleroptiongamepad.gfx` | 34336768 | 4276 |
| `art\hud\protoaudiooption.gfx` | 34222080 | 40767 |
| `art\hud\stdframe.gfx` | 36964352 | 17381 |
| `art\hud\stdoverlay.gfx` | 36982784 | 5296 |
| `art\hud\buttonhint.gfx` | 28037120 | 21417 |
| `art\hud\fonts_latin.gfx` | 33830912 | 150767 |
| `art\hud\gfxfontlib.gfx` | 33982464 | 145122 |
| `art\hud\fe_textbible.p3d.rz` | 33210368 | 304641 |

Two independent corroborations: the sizes agree with the values already
recorded in the crates (`protohud` 142 192 B, `protomainmenu` 16 539 B,
`protodevmenu` 27 297 B).

[EVIDENCE: game_data/art.rcf directory scan with the proven `hash_name`]

## 6. Loose-file precedence — **discrepancy, unresolved**

The current port mounts the archives and gives **RCF members priority** over
loose files with the same logical name; first-mounted archive wins on a hash
hit (`ContentPipeline::load` returns `AssetSource::Rcf`).

[EVIDENCE: crates/prototype-boot/src/lib.rs::tests::archives_take_priority_over_loose_files]
[EVIDENCE: crates/prototype-android/src/boot.rs (dedupe keep-first, archives
before loose; marked `LIKELY`/`UNKNOWN` in its own doc)]

This conflicts with AGENTS.md's statement that loose files override `.rcf`.
**Neither direction has been proven from `prototypeenginef.dll`.** Recorded as
`[UNVERIFIED_HYPOTHESIS]`; verification task `P1-07` in `ROADMAP.json`.
What is proven is that booting works from the archives with the two loose
`*shader*.p3d` files present (`PROGRESS.md` block 73 boot line).
