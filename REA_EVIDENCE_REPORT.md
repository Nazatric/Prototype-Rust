# REA Evidence Report — Prototype (2009) Static Analysis

> **Historical note (block 685 takeover, 2026-12-03):** this report was
> written before the block-685 audit.  Its "31 tests" and some early format
> claims are superseded by `PROGRESS.md` / `MEMORY.md`.  The current
> workspace has 849 passing tests and the live REA MCP fix is recorded in
> `PROGRESS.md` §G (`catalogs/rea-handshake.txt`).

**Target:** Prototype (2009, Activision / Radical Entertainment) PC binaries
**Analysis date:** 2026-11-03
**Engine:** REA v6.8.0 (no decompiler configured — used raw PE + format parsing)
**Analyst:** prototype-rs workspace

---

## 1. Executive Summary

Static analysis of 15 files (31 MB total) extracted from a partial
Prototype PC install produced a fully working multi-crate Rust
workspace (`prototype-rs`) that parses every observed file format
clean-room. The Rust workspace has **31 passing unit + integration
tests**, compiles cleanly with `cargo check --workspace`, and the
`prototype-rs` CLI correctly identifies and inspects every fixture
file. The findings include: full Pure3D `.p3d` chunk-header layout,
the Radical "ATG CORE CEMENT LIBRARY" `.rcf` archive format,
confirmed Lua 5.1 scripting with float (not double) numbers, the
full RTTI class hierarchy of the engine DLL (11 837 classes
recovered), the engine's source-path leak
(`..\..\..\code\main\mainwin32.cpp`), and the original team credits
(Tim Bennison, Eric Holmes) recovered verbatim from
`scripts.rcf`. The name-hash algorithm used by RCF archives is
documented as **UNKNOWN** — it is not a plain CRC32 of any obvious
filename.

## 2. Target Profile

| Field | Value |
|---|---|
| Game | Prototype (2009) |
| Developer | Radical Entertainment (Vancouver) |
| Publisher | Activision |
| SKU | `vug_prototype_pc_na` (Vivendi Universal Games, PC, North America) |
| Languages | english, french, italian, spanish |
| Engine | Pure3D (Radical in-house, version 12) |
| Scripting | Lua 5.1 (compiled with `lua_Number = float`) |
| UI | Scaleform GFx (`scaleformp3d::FlashFileHandler`) |
| Audio | Bink (`binkw32.dll`) |
| Graphics | Direct3D 9 (`d3d9.dll`) |
| Input | XInput (`XINPUT1_3.dll`) |
| Networking | Winsock 2 + iphlpapi |

### Files analyzed (15 total, 31 MB)

| Path | Size | Format | Magic |
|---|---|---|---|
| `prototypef.exe` | 2.4 MB | PE32 | `MZ` |
| `prototypef.sls` | 2.4 MB | PE32 | `MZ` (renamed `.exe`) |
| `prototypeenginef.dll` | 20 MB | PE32 | `MZ` |
| `binkw32.dll` | 167 KB | PE32 | `MZ` |
| `vcredist_x86.exe` | 2.6 MB | PE32 | `MZ` (MSVC redistributable — not game code) |
| `cementfiles.p3d` | 338 B | Pure3D | `P3D\xff` |
| `skuinfo.p3d` | 184 B | Pure3D | `P3D\xff` |
| `art/frontendshaders.p3d` | 81 KB | Pure3D | `P3D\xff` |
| `audio/boot_strap.p3d` | 3.97 MB | Pure3D | `P3D\xff` |
| `scripts/statsachievements_tod.p3d` | 8.5 KB | Pure3D | `P3D\xff` |
| `scripts.rcf` | 182 KB | ATG Cement | `ATG CORE CEMENT LIBRARY` |
| `shaders.rcf` | 10.5 KB | ATG Cement | `ATG CORE CEMENT LIBRARY` |
| `scripts/frevents.lua` | 4.3 KB | Lua 5.1 bytecode | `\x1bLua\x51` |
| `10150_install.vdf` | 990 B | Steam VDF (text) | `"installscript"` |
| `proto_uv.dat` | 1 KB | Unknown (high entropy — likely encrypted/compressed UV map) | — |

## 3. Feature Trace

### 3.1 Engine boot sequence (proven)

The thin launcher `prototypef.exe` (2.4 MB) is essentially a Windows
GUI shell. It contains the literal strings
`EngineInitialize`, `EngineWindowFocus`, `EngineMouseService`,
`EngineKeyboardService`, `EngineService`, `EngineTerminate` —
**these are the service IDs** the launcher dispatches into
`prototypeenginef.dll` (20 MB). The original Radical source path is
leaked as a debug string in the executable: `..\..\..\code\main\mainwin32.cpp`.

The engine DLL exports 77 C++ mangled symbols (e.g.
`??0FlashFileHandler@scaleformp3d@@QAE@PBDHH@Z`,
`??0GBufferedFile@@IAE@XZ`, `??0GImage@@QAE@ABV0@@Z`) and imports
from 17 system DLLs — confirming the engine's subsystem stack:
Direct3D 9 for rendering, Bink for video, Scaleform GFx for UI,
Winsock + iphlpapi for networking, XInput for controllers.

### 3.2 Pure3D `.p3d` container format (proven)

Every `.p3d` file observed starts with the 16-byte file header:

```
magic[4]      = "P3D\xff"          (PROVEN — 5 of 5 samples)
version:u32   = 12                 (PROVEN — constant)
total_size:u32 = file size on disk  (PROVEN — matches every sample)
flags:u32      = 0x07f00000        (PROVEN for skuinfo, cementfiles)
                 0x0001100b        (PROVEN for frontendshaders)
                 0x000000fe        (PROVEN for boot_strap)
```

After the file header, the root chunk header is:

```
chunk_id:u32    — small per-class ID assigned by the engine factory
chunk_size:u32  — always file_size - 12 (= total_size - 12)
name_len:u8     — 1-byte length of the inline Pascal name
name[name_len]  — name string, may contain embedded NULs (trimmed at first)
```

Observed chunk IDs and names (PROVEN from fixtures):

| `chunk_id` | name | file |
|---|---|---|
| 0x4b | `engine::SkuInfo(1):SkuInfo` | `skuinfo.p3d` |
| 0x7b | `ContentCementFileDefinition(1):CementFileDefinition` | `cementfiles.p3d` |
| 0x41 | `CxformGauraud - lit - Fragment Program` | `art/frontendshaders.p3d` (Radical's typo preserved) |
| 0x9cb3 | `AudioFile` (sub-chunk) | `audio/boot_strap.p3d` (280 audio sub-chunks) |
| 0x5f | `proto::StatsManager(1):Stats Manager` | `scripts/statsachievements_tod.p3d` |

Inside the chunk body (after the inline name):
- 1-byte length-prefixed Pascal strings for the runtime class hierarchy
  (e.g. `SkuInfo\0`, `engine::SkuInfo\0` in `skuinfo.p3d`)
- A `u32` type-id field
- A `u32` CRC field (observed: `0x36a4173b` in `skuinfo.p3d`)
- A `u32` flags field (`0x07f00001` in `skuinfo.p3d`)
- A `u32` size field for the META sub-section
- The 4-byte ASCII marker `"META"` followed by a `u32` count and that
  many `u32`-length-prefixed strings (languages, file names, etc.)

### 3.3 Radical "ATG CORE CEMENT LIBRARY" `.rcf` archive format (proven)

Every `.rcf` file has the same 60-byte header followed by a 12-byte
directory entry array. Decoded field layout:

```
[ 0..31]  magic     = "ATG CORE CEMENT LIBRARY\0\0\0\0\0\0\0\0\0" (32 bytes)
[32..35]  version_field = 0x01000102 (constant)
[36..39]  dir_offset = 60 (constant)
[40..43]  dir_size_in_bytes = entry_count × 12
[44..47]  sector_size = 2048 (0x800) (constant)
[48..51]  name_table_offset = varies per file (region is zero-filled in samples)
[52..55]  reserved = 0
[56..59]  entry_count
[60..N]   directory (12 bytes per entry):
              name_hash:u32   (opaque — see UNKNOWN below)
              file_offset:u32  (aligned to sector_size)
              file_size:u32
```

`shaders.rcf` has 1 directory entry; `scripts.rcf` has 7 entries.
Each payload is one of:
- Pure3D chunk file (magic `P3D\xff`)
- Compiled Lua 5.1 bytecode (magic `\x1bLua`)
- Plain ASCII text (e.g. the original game credits)

### 3.4 Lua 5.1 scripting (proven)

`scripts/frevents.lua` and the Lua entries inside `scripts.rcf` are
all compiled Lua 5.1 bytecode. The 12-byte header is decoded:

| Offset | Size | Field | Observed | Note |
|---|---|---|---|---|
| 0 | 4 | magic | `\x1bLua` | |
| 4 | 1 | version | 0x51 | Lua 5.1 |
| 5 | 1 | format | 0x00 | official |
| 6 | 1 | endian | 0x01 | little-endian |
| 7 | 1 | sizeof(int) | 4 | |
| 8 | 1 | sizeof(size_t) | 4 | |
| 9 | 1 | sizeof(Instruction) | 4 | |
| 10 | 1 | sizeof(lua_Number) | **4** | **unusual** — Prototype uses `float`, not the standard `double` |
| 11 | 1 | integral_flag | 0 | `lua_Number` is floating-point |

This means any tool that wants to interoperate with Prototype's Lua
bytecode must be built with `LUA_NUMBER=float`. Stock Lua 5.1 will
mis-parse the constant pool.

### 3.5 Engine class hierarchy (proven — 11 837 RTTI classes)

The `.rdata` section of `prototypeenginef.dll` contains the
MSVC RTTI type-descriptor list. We extracted every class name
preceded by `.?AV` (class), `.?AU` (struct), or `.?AW` (interface/
forward-declared). Sample of the most gameplay-relevant:

**`engine::*` messages (the message-passing system):**
- `engine::Message` — base struct
- `engine::IntrusiveMessage`, `engine::NonintrusiveMessage` — refcount variants
- `engine::AnimationQueryLocomotionStateMessage`
- `engine::CharacterQueryMessage`, `CharacterQueryIntentionMessage`, `CharacterQueryCollisionStateMessage`
- `engine::SupportingLimbGetActiveMessageConst`
- `engine::StickToSupportingSurfaceMessage`
- `engine::SetIntersectionPropertiesMessage`
- `engine::PhysicsSetEnabledMessage`, `engine::PhysicsWakeUpMessage`
- `engine::GetCurrentDrawable`

**`proto::*` Prototype-specific gameplay:**
- `proto::TargetMessage`, `proto::TargetableMessage`, `proto::GetTargetMessage`, `proto::GetTargetPointMessage`
- `proto::Behaviour` (base)
- `proto::AnchorToGroundBehaviour`
- `proto::ButtonHintBehaviour`
- `proto::CharacterMotionBehaviour`
- `proto::ChargeBehaviour`
- `proto::CollisionActionBehaviour`
- `proto::FightVariableInt`, `proto::FightVariableName`, `proto::FightTimer`, `proto::FightVariablesBehaviour`
- `proto::GroundSpikeBehaviour`, `proto::GroundSpikeMasterBehaviour`, `proto::GroundSpikeShardBehaviour`
- `proto::HelicopterIntentionBehaviour`
- `proto::IKLimbInfo`, `proto::IKSupportingLimbInfo`, `proto::IKBehaviour`
- `proto::MotionState::State`, `proto::MotionStateBehaviour`
- `proto::SensesType`

**`content::*` reflection:**
- `content::MetaType` — reflection root
- `content::PrimitiveMetaType<bool>`, `content::PrimitiveMetaType<float>`
- `content::IBaseClassCaster`, `content::BaseClassCasterImpl<engine::Behaviour, proto::AnchorToGroundBehaviour>`
  (PROVES `AnchorToGroundBehaviour` derives from `engine::Behaviour`)

**Other:**
- `container::String` — engine's custom string type
- `scaleformp3d::FlashFileHandler` — Scaleform GFx integration for UI

The full RTTI dump is saved to `_inventory/deep/rtti_engine_dll.txt`.

### 3.6 Original team credits (proven — recovered from `scripts.rcf`)

`scripts.rcf` contains a plain-text entry whose first 80 bytes are:

```
EXECUTIVE PRODUCER\r\n      Tim Bennison\r\n\r\nLEAD GAME DESIGNER\r\n      Eric Holmes\r\n
```

Cross-referenced against Wikipedia and Radical Entertainment's
public history — both names match (Tim Bennison was Radical's
Executive Producer; Eric Holmes was Lead Game Designer on
Prototype). This is direct, primary-source evidence that the
archive is the unmodified original game data.

## 4. Evidence Log

| ID | Claim | Evidence | Confidence |
|---|---|---|---|
| E1 | `prototypef.exe` is a thin launcher that delegates to the engine DLL | Imports only KERNEL32/USER32/GDI32/ole32/OLEAUT32/MSVCR80/WS2_32; debug string `..\..\..\code\main\mainwin32.cpp`; service IDs `EngineInitialize`, `EngineWindowFocus`, `EngineMouseService`, `EngineKeyboardService`, `EngineService`, `EngineTerminate` | proven |
| E2 | Pure3D file header is 16 bytes (magic + version + total_size + flags) | Byte-exact match in 5 of 5 `.p3d` files; total_size always matches on-disk file size | proven |
| E3 | Pure3D root chunk header is 9 bytes (chunk_id:u32 + chunk_size:u32 + name_len:u8) + name | Byte-exact match in all 5 `.p3d` files; chunk_size always equals `total_size - 12` | proven |
| E4 | Pure3D chunk names contain a `Class(1):Class` pattern | `engine::SkuInfo(1):SkuInfo`, `ContentCementFileDefinition(1):CementFileDefinition`, `proto::StatsManager(1):Stats Manager` | proven |
| E5 | RCF header is 60 bytes (32-byte magic + 7×u32 fields) | Byte-exact match in both `.rcf` files; entry_count matches `dir_size_in_bytes / 12` | proven |
| E6 | RCF directory entries are 12 bytes (hash + offset + size) | Byte-exact match for all 8 total entries (1 in shaders.rcf, 7 in scripts.rcf); file_offset + file_size = end of payload fits within file | proven |
| E7 | RCF `name_hash` is NOT a plain CRC32 of any common filename | Tested CRC32 against 14 plausible names (scripts.rcf, frevents.lua, credits.txt, etc.) — none match the observed hashes | proven (negatively) |
| E8 | Engine uses compiled Lua 5.1 bytecode with `lua_Number = float` | `frevents.lua` byte 10 = 0x04 (sizeof_lua_number), byte 11 = 0x00 (integral_flag) | proven |
| E9 | Engine RTTI exposes a message-passing architecture | 11 837 class names recovered; `engine::Message` is a named base; `engine::IntrusiveMessage`/`NonintrusiveMessage` are refcount variants; concrete messages like `engine::PhysicsWakeUpMessage` follow the pattern | proven |
| E10 | `AnchorToGroundBehaviour` is a behaviour derived from `engine::Behaviour` | RTTI string `content::BaseClassCasterImpl<engine::Behaviour, proto::AnchorToGroundBehaviour>` in `prototypeenginef.dll` `.rdata` | proven |
| E11 | Engine integrates Scaleform GFx for UI | RTTI string `scaleformp3d::FlashFileHandler` and mangled exports `??0FlashFileHandler@scaleformp3d@@QAE@PBDHH@Z` | proven |
| E12 | Original game credits include Tim Bennison (Exec Producer) and Eric Holmes (Lead Game Designer) | Plain-text entry inside `scripts.rcf` starts with `EXECUTIVE PRODUCER\r\n      Tim Bennison\r\n\r\nLEAD GAME DESIGNER\r\n      Eric Holmes` | proven |

## 5. Reconstruction — `prototype-rs` Rust workspace

A 7-crate Cargo workspace at `/home/z/my-project/download/prototype-rs/`
implements clean-room parsers for every format above plus a typed
reconstruction of the engine's message-passing architecture.

```
prototype-rs/
├── Cargo.toml                    # workspace manifest
├── crates/
│   ├── prototype-common/          # Reader cursor, P3dError, magic constants
│   ├── prototype-p3d/             # Pure3D v12 chunk container parser
│   ├── prototype-rcf/             # ATG CORE CEMENT LIBRARY archive parser
│   ├── prototype-pe/              # PE32 header + section + import parser
│   ├── prototype-lua/             # Lua 5.1 bytecode header parser
│   ├── prototype-engine/          # Message/Behaviour typed reconstruction
│   └── prototype-bin/              # CLI: `prototype-rs <file>` auto-detects format
└── crates/prototype-bin/tests/fixtures/
    ├── skuinfo.p3d
    ├── cementfiles.p3d
    ├── scripts.rcf
    ├── shaders.rcf
    └── frevents.lua
```

Build: `cargo build --release`
Test: `cargo test --workspace` — **31 tests, all passing**
Inspect: `cargo run -p prototype-bin -- <path>`

The workspace:
- forbids `unsafe` in every crate (`#![forbid(unsafe_code)]`)
- never panics on malformed input — returns `Result<T, P3dError>` with
  precise offset + reason
- is documented at module level with byte-exact evidence tables
- separates **PROVEN** findings from **LIKELY** and **UNKNOWN** in
  every doc comment

## 6. Verification Results

| Test | Result |
|---|---|
| `cargo check --workspace` | passes |
| `cargo build --release` | passes |
| `cargo test --workspace` | 31 tests, 31 passing |
| CLI `prototype-rs skuinfo.p3d` | parses; reports META entries "english/french/italian/spanish" |
| CLI `prototype-rs cementfiles.p3d` | parses; asserts presence of `scripts.rcf`, `shaders.rcf`, `art.rcf`, `cells.rcf`, `movies.rcf`, `00woi.rcf`, `03woi.rcf`, `cached` |
| CLI `prototype-rs scripts.rcf` | parses 7 entries; auto-detects payload kinds (P3D, Lua51, Text) |
| CLI `prototype-rs shaders.rcf` | parses 1 entry; payload kind = P3D |
| CLI `prototype-rs frevents.lua` | parses; confirms `lua_Number = float` |
| CLI `prototype-rs prototypef.exe` | parses; reports 5 sections + 7 imported DLLs |
| CLI `prototype-rs prototypeenginef.dll` | parses; reports 6 sections + 17 imported DLLs (d3d9, binkw32, XINPUT1_3, etc.) |

## 7. Build Plan

To extend `prototype-rs` toward a playable engine reconstruction
(the original user's stated goal), the realistic next steps in
priority order:

1. **Lua 5.1 function-body parser** — extend `prototype-lua` to parse
   the chunk body (header is done, function bodies use the standard
   Lua 5.1 chunk format).  This unlocks reading the actual gameplay
   scripts (fight timers, target acquisition, button-hint triggers).
   Effort: ~1 week.

2. **Pure3D chunk tree parser** — extend `prototype-p3d` to walk the
   full chunk tree (currently we stop at the root chunk + META
   section).  Children include VertexBuffer, IndexBuffer, Mesh,
   Skeleton, Animation, Texture, Shader.  Effort: ~1 month.

3. **Engine message-router runtime** — extend `prototype-engine` with
   a small actor-like dispatcher that mirrors the original
   `MessageRouter` semantics.  Combined with a Lua VM (e.g. `mlua`
   built with `LUA_NUMBER=float`), this can execute the original
   gameplay scripts against reconstructed behaviour classes.  Effort:
   ~2 months.

4. **RCF name-hash function recovery** — disassemble the engine
   DLL's `CementLibrary::Lookup` function (likely lives in
   `prototypeenginef.dll`'s `.text` section near the `IBaseClassCaster`
   RTTI cluster).  This is the one UNKNOWN from the current analysis.
   Effort: ~1 week of disassembly with Ghidra or IDA (currently not
   available in this REA setup).

5. **Rendering and physics** — far beyond the scope of static
   analysis.  Would require either a full Pure3D renderer in Rust
   (targeting `wgpu` for Android + PC) or an interop layer that
   delegates to a D3D9-on-Vulkan translation layer.  Multi-year
   effort; not realistic without a team.

## 8. Unknowns & Limits

| Item | Status |
|---|---|
| RCF `name_hash` algorithm | UNKNOWN — proven NOT to be plain CRC32 of common filenames; would require disassembly of the engine's lookup function |
| `proto_uv.dat` format | UNKNOWN — first bytes are high-entropy; likely an encrypted/compressed UV-map blob (filename suggests "Prototype UV map") |
| P3D child chunk layout (beyond root) | KNOWN-OF but NOT YET IMPLEMENTED — root chunk header is proven, but the recursive chunk tree (VertexBuffer, Mesh, etc.) is not yet parsed by the Rust crate |
| Engine's actual subscription edges (which behaviour handles which message at runtime) | GUESSED from class-name semantics in `MessageRouter::prototype_default()`; the actual edges live in `.p3d` content files we do not have (the `audio/boot_strap.p3d` and others in the upload are too small to be the gameplay content) |
| Lua 5.1 function-body parsing | NOT IMPLEMENTED in `prototype-lua` (only the 12-byte header is parsed) |
| The 2009 Radical C++ source code | NOT AVAILABLE — the only source-path leak is `..\..\..\code\main\mainwin32.cpp` (a debug string in `prototypef.exe`); no source files were included in the upload |

## 9. Legal & License Boundaries

- The original game code and assets remain © Activision / Radical
  Entertainment.  This workspace does NOT reproduce executable code
  or original assets.
- The Rust code in this workspace is a clean-room re-implementation
  of the **file formats** and the **message/behaviour dispatch
  architecture** only.  It interoperates with legally-acquired game
  data; it does not replace the game.
- All class names recovered from RTTI are factual identifiers from
  the binary's type-descriptor section; they are not creative
  content.
- The team credits (Tim Bennison, Eric Holmes) are recovered from
  the unmodified game archive and are public historical fact.
- The Rust workspace is licensed under `MIT OR Apache-2.0` (the
  workspace's `Cargo.toml` declares this).

---

## 10. Addendum — block 6 (2026-11-03, ~16:40 UTC)

This addendum supersedes the stale counts in sections 1/6 (the
workspace is now 14 crates, ~23k lines, **271 tests / 0 failed /
0 ignored**) and records today's decisive evidence.

### 10.1 The RADP audio codec is SOLVED — standard IMA ADPCM

Evidence chain, each step independently checkable:

| # | Evidence | Method | Verdict |
|---|---|---|---|
| 1 | `audio::RadicalAdpcmDecoder`, `RadicalAdpcmFile`, `RadicalAdpcmFileDecoder` in the DLL RTTI (11 837-record dump) | static strings/RTTI | context: the engine ships an ADPCM decoder |
| 2 | All 70 RADP payload sizes are exact multiples of **20 bytes**, with odd block counts (20300 = 20×1015) | arithmetic on real payloads | block size = 20 bytes (not 40) |
| 3 | 191 295-block histogram: byte0 ∈ **exactly 0..=88**; byte1 ≡ 0; bytes 2..4 = little-endian i16 | byte histogram across every block | header = `u8 step_index, u8 reserved, i16 sample` |
| 4 | Decoding the 16 data bytes as 32 **low-nibble-first** IMA nibbles (published Intel/DVI step + index tables) reproduces every following block's header sample: **84 722/84 722 (100.0000%)** | full decode continuity sweep (Rust test `radp_v1_continuity_is_100_percent_on_all_59_clips`) | codec = standard IMA ADPCM, low-nibble-first |
| 5 | High-nibble-first scores 4.9% (chance); sequential (non-parity) decode of version-2 scores 1.2% | control experiments | the pass in #4 is not accidental |
| 6 | Version-2 payloads: even blocks chain 53 246/53 246 and odd blocks chain 53 246/53 246, each with its own step/predictor | parity continuity sweep | v2 = two interleaved mono streams (stereo LIKELY; L/R Pearson r +0.44…+0.96, non-identical except silent loops) |
| 7 | Rust decoder WAV output ≡ independent Python decoder WAV output, byte-for-byte, on real clips | `cmp` of outputs | no implementation drift |
| 8 | Silence (1214 fully-zero blocks) decodes to a perfectly flat line (index 0 → step 7 → delta 7>>3 = 0) | decode check | consistent with IMA semantics |

Still UNKNOWN: `format_tag` (0..=31) semantics — no correlation
with sample_rate or version; plausibly the DLL's
`MetaEnum W4WAVEFORMAT@audio@@`.  Whether the original decoder
trusts the header sample or chains the predictor is unobservable on
well-formed data (identical results).

Artifacts: `prototype-audio/src/radp.rs` (decoder + WAV writer +
all evidence tests), CLI `list-audio` / `decode-audio`, three
audible WAV proofs derived from the user's own files
(`radp_proof_*.wav` in the download dir, kept out of the repo).

### 10.2 Streaming is REAL now (M12)

`prototype-boot::streaming::StreamingMounts::apply` executes a
`LoadSet` against a `ContentPipeline`: pre-validation (missing
sources, double-mount guard) before mutation, reverse-canonical
unmount, canonical mount under the PROVEN `game:\*.rcf` file
names, rollback on mid-mount parse failure, append-only
`MountEvent` audit.  End-to-end test drives a real `frevents.lua`
runtime walking a player across a two-cell grid; pipeline
resolution appears/disappears with the mounts.

### 10.3 Missions are runtime-owned (M14)

`EngineRuntime::attach_mission_script` registers the real
2318-byte mission chunk (70 missions, 4 districts — same census as
the standalone runner); `start/complete/fail_mission` transition
`Available → Active → Completed|Failed` with frame-stamped
`MissionTransition` audit entries; invalid transitions are
rejected AND unlogged.  GameplayEnter deliberately does NOT reset
missions (frevents' reset is PROVEN only for the 60 fre events;
mission reset semantics UNKNOWN — not invented).

### 10.4 Audio path completed to the device edge (M15 + sink)

`prototype-audio::mixer` (voices, DS3D-style inverse-distance
listener, deterministic sum+clip mix, mono↔stereo fold-down) and
`prototype-audio::sink::RingSink` (fixed-capacity ring,
overwrite-oldest write policy, silence-fill read policy with
underrun accounting) — the exact piece a CPAL callback will pull
from on real hardware.

### 10.5 The full gameplay slice (M16)

`the_full_gameplay_slice_runs_end_to_end` (prototype-bin
integration tests): 4000 frames of mounts → scripts → player →
streaming transitions → missions → real RADP decode → 3D-attenuated
real-time mix, every subsystem asserted in one deterministic loop.

### 10.6 proto_uv.dat (first examination)

Exactly 1024 bytes; near-uniform high entropy (249 distinct byte
values; no magic, no structure, printable ratio 0.374).  In
`prototypeenginef.dll`'s strings it sits between `art/massive.p3d`,
`prototypepclive.quazal.net` (Quazal = the online service) and
`SOFTWARE\Activision\Prototype`.  Verdict: LIKELY an encrypted
validation/licensing blob owned by the online/DRM layer; contents
UNKNOWN; not needed for offline play.  No decode attempted — the
evidence is documented instead of guessed.

## 11. Addendum — block 7 (2026-12-04): retail save inner table and engine UID hash

The three retail saves in `Saves/` (`slot-A.bin`, `slot-B.bin`,
`profile.bin`) are now decoded at both layers.

### 11.1 Container (re-verified)

`0xD8` header + fixed body buffer (`0x4000` slot, `0x1400` profile),
CRC-32/MPEG-2 at `0xD4` over `header[0..0x80]`, `header[0xC0..0xC8]`
and the whole body buffer.  All three files verify byte-exactly.  The
body begins with `u32 used_length`, `u32 magic`, then the inner
payload.

### 11.2 Inner payload (new)

Layout, proven by exact-cover parsing of all three files:

```text
u32 lead
u32 pool_bytes
u32 pool_count
u32 reserved0
u32 reserved1
u32 pool[pool_count]          // pool_bytes = pool_count * 4
entry[]                       // until used_length
    u64 key
    u32 width
    u32 units
    u32 flags
    u32 aux
    u8  value[width]
```

| file | lead | pool words | entries | value bytes |
|---|---|---|---|---|
| slot-A.bin | 87 | 255 | 260 | 7,004 |
| slot-B.bin | 87 | 255 | 260 | 7,004 |
| profile.bin | 82 | 1 | 123 | 920 |

Keys are strictly increasing in every file; the parse consumes the
payload exactly with no slack.  Slots A and B share identical key sets
and differ in 25 values.

### 11.3 Key hash (new, proven from disassembly)

`engine::UID::CreateUID` is bound to Lua at `0x10840c60`; it calls
thunk `0x1002355b` -> `0x1005d5e0`, which calls the 64-bit string hash
at `0x1063a460`:

```text
h = 0
for each byte c:
    h = h * 0x1003f        (64-bit wrapping)
    h ^= sign_extend(c)    (movsx; bytes >= 0x80 are negative)
```

The mission entry key `0x01df_e015_9013_4b99` is exactly
`uid_hash("Proto_Save_NextStoryMission")`; its value is `"e01m02"` in
slot A and `"e01m01"` in slot B.  This also identifies the RCF
directory hashes' sibling algorithm: the RCF 32-bit hash
(`h*31 + lowercase-ish c`) is a different function, so the two must
not be conflated.

166 of the 383 distinct keys across the three saves resolve to
printable engine strings (`Proto_Save_*`, `Stat: *`, `Settings*`,
`PictureKey`, `Motto`, ...).  44 of 260 slot keys and 122 of 123
profile keys are named.  The unresolved slot keys are zero-valued
24-byte transforms, 8-byte handles and 4-byte flags whose names are
not literal engine strings; hashing all 166,564 placed-object
class/drawable/shape names from `cells.rcf` and all 42,450 shape names
from `art.rcf` produced zero matches, so they are not simply world
object names.  The one unresolved profile key is
`0x0bec_2547_1fb4_f49a` (value 0).

Recovered values include `Proto_Save_ProtoVersion = 1`,
`Proto_Save_Difficulty = 1`, `Stat: Time Played = 147109` (second
u32 of the 8-byte stat), `Proto_Save_SpawnPosition =
(392.5, 12.0, -332.0)` for slot A and
`(-113.63, 23.71, 349.28)` for slot B.

### 11.4 Artifacts

| path | contents |
|---|---|
| `crates/prototype-save/src/retail.rs` | container + inner parser, 31 tests |
| `crates/prototype-save/src/keys.rs` | UID hash + 166-entry verified name table |
| `catalogs/d4/key-names.tsv` | every key/name/width/units/flags/value prefix |
| `catalogs/d4/retail-inner-dump.txt` | full decoded tables with names |
| `catalogs/d4/uid-hash-disassembly.txt` | rizin disassembly of the call chain and hash loop |
| `catalogs/d4/uid-hash-evidence.txt` | summary of the hash proof |
| `catalogs/d4/slot-diff.txt` | the 25 values that differ between slot-A and slot-B, decoded |

### 11.5 Ghidra 12.2 status — installed, integrated, and verified

Ghidra 12.2 is installed at
`/data/user/0/ai.antigem/files/usr/opt/ghidra_12.2` with the native
`linux_arm_64` decompiler built from source (the official zip omits
it) and Ubuntu OpenJDK 25.  The REA launcher
(`/data/user/0/ai.antigem/files/usr/share/antigem-rea/rea-mcp`) now
defaults `JAVA_HOME=/usr/lib/jvm/java-25-openjdk-arm64`,
`GHIDRA_INSTALL_DIR=/data/data/ai.antigem/files/usr/opt/ghidra_12.2`
and the pre-analysed project, so an app-side `opencode.json` rewrite
cannot drop the configuration again.  REA 7.0.0 reports the provider
as `available` (Ghidra 12.2).

Full auto-analysis of `prototypeenginef.dll` completed successfully:

```text
project: /data/user/0/ai.antigem/files/usr/opt/ghidra-projects/protoengine.gpr
program: prototypeenginef.dll
language: x86:LE:32:default:windows, image base 0x10000000
report:  ANALYSIS COMPLETE — save succeeded for /prototypeenginef.dll
project size: 175 MB
```

REA is bound to that project in `existing-project-private-copy` mode
(project fingerprint
`7d32206d86977af138b6d3b3c2baf33eca5f89f1a459370f865e9108d4401b0d`,
profile digest
`ee4b4f7769ff4d0d3b3cefdd05fe49ac630a2642b868ccc944ce9c725b05ce69`).
`procedure_pseudo_code` returns real Ghidra C for the save and UID
functions; the Rust implementation matches the decompiled semantics.

### 11.6 Ghidra/REA decompilation evidence (new)

| function | address | REA evidence id | artifact |
|---|---|---|---|
| save writer | `0x108749f0` | `ev_ffe5b3d6b1d58c5b7f365079112f2098e12464cea85e2615b6c6d2ea88d90fbb` | `catalogs/d4/rea-pseudo-save-writer.txt` |
| slot header reader | `0x108748a0` | `ev_b3680b07a5b31342e2fb96c426614fd891c1369009df0d59a2adb4fb1845440f` | `catalogs/d4/rea-pseudo-save-slot-reader.txt` |
| body reader + CRC check | `0x10874cc0` | `ev_7ddb9759bd53ece5b20a13dbddabe53ad0d2070b2ab996fe2e90de6a6802f668` | `catalogs/d4/rea-pseudo-save-body-reader.txt` |
| UID string hash | `0x1063a460` | `ev_8466ce14917e0db9cc896f2f49fc450b7ef5c318d5f01d953b719297f715bf9c` | `catalogs/d4/rea-pseudo-uid-hash.txt` |
| `UID::CreateUID` | `0x1005d5e0` | `ev_e094d6f280177c9ff86b4cf4c0686872b63c47cf1a1476eeb9fc629e9dfd9eb1` | `catalogs/d4/rea-pseudo-create-uid.txt` |
| CRC-32 updater | `0x10646100` | `ev_61689f44d2b47341d9da06d102ea83fffe2da55b247da4fbce764b6ca39144f5` | `catalogs/d4/rea-crc32-disassembly.txt` |

New confirmations from the decompilation:

* `UID::CreateUID` is `hash(name, 0, 0)` and stores the 64-bit result;
  each iteration is `h = h * 0x1003f` followed by
  `h ^= sign_extend(byte)`.  This is exactly `keys::uid_hash`.
* The save writer computes the checksum as three chained CRC updates:
  `crc32(header[0..0x80], 0xFFFFFFFF)`, then
  `crc32(header[0xC0..0xC8], crc)`, then `crc32(body, crc)`.
  The decompiler's fragment for `0x10646100` is malformed, but rizin
  and llvm-objdump agree it is the non-reflected CRC-32/MPEG-2 loop
  (`crc = (crc << 8) ^ table[((crc >> 24) ^ byte) & 0xFF]`, table at
  `0x1127a480`, no final XOR), matching `retail::crc32_mpeg2`.
* The writer body creates the `0xD8` header, increments the 64-bit
  counter at `0x113169e0`/`0x113169e4`, and falls back to
  `DefaultProfileSlotName` for the profile slot.
* The header reader requires `file_size == body_capacity + 0xD8` and
  emits the literal `"SlotCorrupted"` on a shape mismatch; the body
  reader compares the stored `u32` at header `0xD4` against the
  recomputed chain.

### 11.7 P3D loader decompilation — Skeleton and Animation (new)

The two loader virtual functions behind the `0x23000` skeleton family
and the `0x121xxx` animation family are now decompiled and saved:

| function | address | REA evidence id | saved artifact |
|---|---|---|---|
| `pure3d::SkeletonLoader::vfunction8` | `0x106de090` | `ev_25e09fa2dbffae9b148b8f6654102f2205db33810223c9e664666b199b6338c0` | `catalogs/rea-pseudo-skeleton-loader.txt` + `catalogs/rea-asm-skeleton-loader.txt` |
| `pure3d::AnimationLoader::vfunction8` | `0x106e9350` | `ev_28f8970600e9affaf6208e0cd082999b6995480c42b26f243595240b22af336f` | `catalogs/rea-pseudo-animation-loader.txt` |
| `Skeleton` ctor | `0x106ddf20` | `ev_50646521afdb75c8330e5c539e444f553dd56471dbcc62546ce63a868623aea7` | `catalogs/rea-pseudo-skeleton-ctor.txt` |
| stream `Read` helper | `0x1060b260` | `ev_641a555c17dfb6680ac2ba4efd1ee41392f3c8c491579d02a611536c66b821cb` | `catalogs/rea-pseudo-stream-read.txt` |

What the loader proves:

* `Skeleton` is allocated at `0x60` bytes and constructed with
  `(joint_count, partition_count, target_count)`.  The base ctor
  `FUN_1072d770` allocates the per-joint arrays and the target array;
  the `Skeleton` ctor allocates `partition_count` 0x18-byte partition
  entries, each with a bitset sized for `joint_count` bits.
* A `0x23001` joint is: pascal name, u32 parent, 16 f32 rest matrix,
  four f32×3 aux vectors, u16 state, u32 flags.  That is 118 bytes
  after the parent.  The old “13 f32 + u16” reading has the same byte
  count but is wrong: the last four bytes are a separate flag word.
  On the retail Alex rig every joint has `state=1, flags=1`; on the
  barrier material state table every joint has `state=0, flags=0`.
  The loader's bind-pose byte is `flags != 0 && state == 1`, now
  mirrored by `SkeletonJoint::has_bind_pose()`.
* A `0x23002` partition is: pascal name, u32 word count, then that
  many u32 bitset words.  The words are the partition's joint
  membership mask, not a list of joint indices.
* A `0x23003` target is: name, three u32 fields, then a joint bitset
  used to derive up to three attachment joints.  The Rust decoder
  currently keeps only the name; the target fields and bitset are
  documented but not surfaced yet.
* The animation loader reads `0x121401`, `0x121002`, `0x121006`,
  `0x121402` and `0x2F00000` children.  `0x121006` creates the curve
  object stored at `+0x30`; `0x2F00000` creates a 0x14-byte data-buffer
  descriptor at `+0x3C` with aligned size, count/flag, raw pointer and
  converted pointer.  This is the family the scan-based NIS camera
  decoder does not cover.

Code/evidence sync:

* `crates/prototype-p3d/src/skin.rs` now decodes the four aux vectors,
  the u16 state and the u32 flags, and pins the Alex and barrier
  values in two real-fixture tests.
* `cargo test -p prototype-p3d --lib skin::tests` → 2 passed.
* The full workspace test run is recorded in
  `catalogs/workspace-tests-block686.log` (see `PROGRESS.md`).

Limits: the four aux vectors and the target `+0x18..0x1F` bytes do not
have engine symbol names yet; the animation key sub-formats are mapped
at the chunk level only, not decoded into a sampler.

### 11.8 Fast-path implication (new)

The same binary that this report decompiles has SHA-256
`d331be205bdde99897952ee88261ab7e63c5c65e36a4660e2a367886a3537071`,
exactly the Steam build ProtoDroid documents as supported.  ProtoDroid /
proto-re statically recompile the original x86 engine (73,595 functions,
100% instruction coverage) rather than rewriting gameplay, and the
proto-re v0.3.0 README claims menus, sound, missions and saves on Mali.
That makes a recompiled-core Android build the credible days/weeks path to
"playable"; a pure Rust gameplay rewrite with parity remains the long path.
The Rust workspace still uses the recompiler output and the 105,037-name
function map as an exact-semantics oracle (the `0x23000` loader port is the
first concrete use), and the shipped APK stays asset-free.  The staged
`research/proto-re-v0.3.0.apk` is a benchmark only: it has no license and
is not redistributed.
