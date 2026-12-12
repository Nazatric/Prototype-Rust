# PROGRESS.md — prototype-rs (block 685 takeover)

Status date: 2026-12-10 (block 101; the shipped UI artwork is textured on the device).
Canonical detail: `MEMORY.md`.  Raw evidence: `catalogs/`, `/storage/emulated/0/Antigem/prototype-rs.log`.

## Read this first

The repository still contains 345 `prototype-demo` block binaries and the old
`PROGRESS.md` headline claimed "ALEX FULL FINAL / all systems complete".
**That claim was not true.**  Many block demos print hardcoded proof text or
render synthetic geometry; they are decode exercises, not gameplay.  This
file now records only what was measured on the real game data and on the
phone during the block-685 takeover.

What is real today:

- A loader-style Android APK (`com.prototype_rs.app`, ~2.7 MB, **no bundled
  game assets**) that reads `/storage/emulated/0/Antigem/*.rcf` directly.
- A full boot scan of the 11 shipped archives, a real Bink boot movie decoded
  and presented on the device surface, and a live wgpu world pass.
- Real parsers for RCF, P3D, Bink, Scaleform GFX/DefineFont, NIS camera takes,
  Lua 5.1, and the retail save container + inner keyed table (engine UID hash
  proven).  Ghidra 12.2 is installed with the native arm64 decompiler and
  wired into REA.
- **959 host tests pass with 0 failures at block 94** (`cargo test --workspace`,
  `EXIT:0`, 382 suites, `catalogs/workspace-tests-block94.log`; the block-93
  run is `catalogs/workspace-tests-block93.log`).  This
  includes the block-83 skinned-Alex loader, the block-88 animation
  decoder/sampler, the block-89 Y-up NDC regression test, the analog-stick
  movement tests, the block-93 vertex-declaration/corpus tests and the HUD
  geometry tests.  The earlier 898/898 run at block 89 is preserved in
  `catalogs/workspace-tests-block89.log`; the block-686 873/873 rerun is in
  `catalogs/workspace-tests-block686.log`; the block-88 run is
  `catalogs/workspace-tests-block88.log`.  The app-level tests behind the
  `winit-app` feature (including the stick-axis test) are a separate run:
  `cargo test -p prototype-android --features winit-app` → 170 passed,
  0 failed, 1 ignored (`catalogs/android-winit-tests-block89.log`).
  `cargo test --release --workspace --doc --no-fail-fast` also runs clean:
  17 Doc-tests binaries, **0 doctests, 0 failures** (the crates carry no
  runnable doc examples), logged in `catalogs/workspace-doctests.log`.
  The 344 `prototype-demo` block binaries contain no `#[test]` functions, so
  excluding them from the test build loses no coverage (and avoids 344
  release+LTO link steps).  New `prototype-gfx` (15), `prototype-save` (31),
  `hud_layout` (6), bank `UInt32` (1) and two corrected regression tests are
  included.

What is **not** real yet: missions, AI, combat, animation blending/IK,
audio playback, a city at true scale, or anything resembling a playable game.
The menus and HUD **are** now the shipped GFx movies (block 96-99): the real
main menu with real labels, and the real HUD over the live world, at ~58 fps.  Skinned Alex now loads and animates (block 88); since block 93
the real merged city geometry decodes and renders textured around the spawn,
but the visible area is still one streamed neighbourhood, not the whole map.

## Device evidence (POCO X7 Pro, Android 16, arm64-v8a, Mali-G720 MC7)

- Boot: 11 archives found; missing `00cells/01cells/00art/01art/02art`
  (those archives are not in the user's data set).
- Boot completes the 17k-member world scan at ~437 MB PSS in ~47 s
  (streaming rewrite; the earlier whole-archive load was OOM-killed).
- World index: 260 cells, 107,036 placed objects, 11,423 shapes,
  16,158 "other" members.
- Spawns: 104,105 retained object records, 81,040 world-space spawners;
  the demo caps entities at 8,192 (reported, not hidden).
- 96 paired drawables placed by real records; 32 nearest placed-object cubes;
  64 paired drawables selected per frame.
- Boot movie: member `0x17a2ee41` of `movies.rcf`, 1,603,968 B,
  1280x582, 48 frames at 2997/100 fps, 0 audio tracks.  Streamed through the
  RCF span, all 48 frames decoded/presented, then the world scene takes over.
- `probe-surface: presented` is present; `RedrawRequested` fires with
  `ControlFlow::Poll`.
- Post-movie tap produces **zero** new `BootMovieSkipped` lines (guard fixed).
- Fresh accessibility-driven launch at 2026-12-03 15:00: asset folder
  `/storage/emulated/0/Antigem`, 11 archives + 2 loose P3D, world READY,
  boot movie member `0x17a2ee41` 48/48 frames, then the world scene:
  `player frame: eye (0.0,2.0,5.0) target (0.0,1.0,0.0), 1 batch(es)
  selected, 32 cube(s) placed, 64 paired drawable(s)`.  The visible frame
  is the sparse lit close-up, captured as `catalogs/device/world-render.jpg`.
- APK: `dist/prototype-rs.apk`, md5 `b404b8b5a3842aaeb805b788073e060a`.

## A. Launcher / executable reverse engineering (A2)

`prototypef.exe` (2.4 MB) loader fully mapped from real bytes:

- Sets CWD to the exe directory, then derives `prototypeenginef.dll` by
  stripping the last character before `.exe`, appending `engine`, then
  `f.dll` (or `engineToolf.dll` when the command line contains `tool`).
- Resolves `EngineInitialize`, `EngineTerminate`, `EngineService`,
  `EngineKeyboardService`, `EngineMouseService`, `EngineWindowFocus`.
- Parses `windowed=N`, `borderless=N`, `width=N`, `height=N` (space-terminated
  decimal digits after `=`), plus `batchmode`, `exporthelpfile`,
  `exportschema`.
- Window class/title `[PROTOTYPE®]`; styles `0x81080008`, `0x80000000`,
  `0x80008`; single-instance `FindWindowExA`; error MessageBox caption
  `MainWin32`.

A1 partial: the engine DLL carries real MSVC RTTI.  The handoff's class names
are not literal — the actual records are `GameObject@engine`,
`Skeleton@pure3d`, and `Animation@pure3d` (there is no `CAnimTrack`).  Their
type descriptors, complete-object locators, vtables, method RVAs and base
chains were recovered with `pe_rtti.py` + rizin (see
`catalogs/engine-rtti.tsv`):

- `GameObject@engine`: 7 vtable slots, derives
  `MetaLoadObject@content` → `LoadObject@content` → `IRefCount@core`.
- `Skeleton@pure3d`: 5 slots, derives `LoadObject@content` → `IRefCount@core`.
- `Animation@pure3d`: 5 slots, derives `Entity@pure3d` →
  `RefCounted@pure3d` → `IRefCount@core`.

A1 status: the class hierarchy is proven from real MSVC RTTI, and the
runtime field layouts are now recovered from the engine's own
constructors/destructors with Ghidra 12.2.  Class sizes come from the
engine allocators, not guesses:

| class | size | key recovered fields |
|---|---|---|
| `GameObject@engine` | `0x60` | vtable `0x00`, 0x10-byte-element vectors at `0x08`/`0x0C` (object pointer at element `+0x08`), refcount `0x14`, container `0x18`, subobject `0x20`, flags `0x58` (`0xFFFF` initially), byte `0x5A` |
| `Skeleton@pure3d` | `0x60` | vtable `0x00`; per-joint arrays at `0x18`/`0x1C`/`0x20`/`0x24` (vec4), targets `0x30`, 4×4 rest `0x34`, u16 parents `0x40`, u32 state `0x44`, u8 bind-pose flags `0x48`, 8-byte names `0x4C`; optional name table `0x54`; partition count `0x58`; `0x18`-byte partition entries at `0x5C`, each with a joint bitset at `+0x10` |
| `Animation@pure3d` | `0x40` | vtable `0x00`, default rate `0x14` = `30.0f`, count `0x28`, pointer array `0x2C`, fields `0x30`–`0x3C` |

The P3D loader allocates and constructs each runtime object: at
`0x106de133` it reads a parsed joint count, rejects zero, allocates
`0x60` bytes and calls the `Skeleton` constructor; the `Animation`
factory allocates `0x40` bytes before calling its constructor; the
`GameObject` factory allocates `0x60`.  Evidence and full pseudocode:
`catalogs/engine-class-layouts.txt`.

A1 limits: the PE has no usable PDB; `prototypef.sls` is a symbol-line table,
not full debug info.  The chunk-byte → runtime-field mapping is now
traced for the `0x23000` skeleton family: `0x23001` joint = pascal
name + u32 parent + 16 f32 rest + 4×f32×3 aux + u16 state + u32 flags
(118 B after the parent), `0x23002` partition = name + u32 word count +
u32 bitset words, `0x23003` target = name + 3 u32 + bitset.  The
Animation loader's chunk IDs (`0x121401`, `0x121002`, `0x121006`,
`0x121402`, `0x2F00000`) and its `+0x30` curve object / `+0x3C` data
descriptor are mapped, but the key sub-formats are not decoded.  The
four Skeleton aux vectors and the target `+0x18..0x1F` bytes still lack
engine symbol names; Havok struct constants remain unverified.  The
vtable/hierarchy, class sizes and the offsets above are real and
cross-checked between constructors, destructors, loader call sites and
the real Alex/barrier fixtures.

## B. Archives and formats

All members were streamed once (never whole archives in RAM), see `catalogs/`:

| archive | members | kinds |
|---|---:|---|
| movies.rcf | 26 | 19 BIK, 7 P3D |
| art.rcf | 2,601 | 2,219 P3D, 382 other |
| cells.rcf | 520 | 520 P3D |
| scripts.rcf | 7 | 2 LUA, 1 P3D, 4 "EXECUTIVE" |
| shaders.rcf | 1 | 1 P3D |
| 00audio.rcf | 13,486 | 13,486 P3D |
| 01audio.rcf | 1,128 | 1,128 P3D |
| 00woi.rcf | 25 | 13 BIK, 12 P3D |
| 01woi.rcf | 84 | 42 BIK, 42 P3D |
| 02woi.rcf | 70 | 35 BIK, 35 P3D |
| 03woi.rcf | 96 | 48 BIK, 48 P3D |

Bink: `bik-info`, `bik-index`, `bik-frames` work on the real boot movie
(1280x582, 48 frames, 1 keyframe, 1,576-handle table, 240-byte head).  Three
real stills decoded to PNG in `catalogs/boot-frames/`.

B3 audio census (`catalog-audio`, one streaming pass per archive):

| archive | members | AudioFile clips | clip bytes | Cues | Patches | errors |
|---|---:|---:|---:|---:|---:|---:|
| 00audio.rcf | 13,486 | 13,825 | 1,014,434,100 | 53 | 543 | 0 |
| 01audio.rcf | 1,128 | 2,193 | 1,023,485,660 | 0 | 381 | 0 |

`01audio.rcf` initially reported 22 errors: all were `Patch` chunks in
member `b2cf0cb6` whose properties declare a new `UInt32` type.  Added
`TYPE_UINT32` / `BankValue::UInt32` to `prototype-p3d::bank`; `bank-info`
now decodes **22/22** of those `Physics` patches and the archive re-scan
has **0 errors**.

Bink audio is no longer unverified.  `bik-audio` on
`catalogs/bik/0122a0f3.bik` (1280x582, 424 frames, 4 audio tracks) decodes
the full 14.16 s, not just the first five frames: track 0 produced 354
blocks / 679,680 samples per channel (5,437,440 B f32), 98.89% non-zero
samples, RMS per 0.885 s window from 0.0098 to 0.4402 and peaks to 0.9213.
Tracks 1 and 3 were decoded too.  The BIKi header stores audio fields as
arrays (all max sizes, then all rate+flags, then all stream ids); the four
tracks' `0x7000` flags are DCT+stereo+16-bit, so the older `movies.tsv`
`1ch` detail for tracks 1/2 was stale and has been regenerated.

Lua: `0ffd75fa` (70 `AddValidMission` calls) and `34e40dc3` (60
`fre_RegisterEvent`, 1 `fre_RegisterCollectibles`) execute through
`prototype-lua`.

B2 P3D chunk census: `catalogs/art-top-chunks.tsv` rolls up every
top-level type across all 2,219 `art.rcf` P3D members (e.g. Texture
`0x00019000` in 634 members / 4,775 occurrences; state table
`0x00023000` in 321 / 1,786; old shape `0x00010001` in 236 / 915;
modern shape `0x00010000` in 164 / 3,877).  The old “0x23000 Material
vs Skeleton” ambiguity is resolved: the engine RTTI class is
`Skeleton@pure3d`, and the barrier asset’s “Material” is the same chunk
read as a 3-state pose table.  `skin::decode_skeleton` was corrected to
the real header — `[version=1, joint_count, partition_count,
target_count]` — and now decodes the Alex fixture as **67 joints + 13
partitions + 4 targets**, exact cover.  Two real-fixture tests pin the
character view and the art-side state view.

## C. D1 — Scaleform GFx / DefineFont (real)

- Full GFX tag walker plus DefineFont2/3 tables: header/RECT, exact tag walk,
  glyph offsets/codes, advances, layout, and SHAPE outline decoding.
- Corrected this cycle: glyph edge `NumBits` is `UB[4] + 2`, and MoveTo
  deltas are **absolute** coordinates (verified against all 243 real glyphs;
  relative moves throw inner counters outside the glyph).
- Added a dependency-free scanline rasterizer (`raster.rs`) with an
  even-odd fill; tests rasterize real `PrototypeBodyPC` 'A', 'o' and space,
  asserting legs, a counter hole, and an empty space.
- Full `art.rcf` inventory (`catalogs/art-gfx.tsv`): 363 GFX members,
  13,748 tags, 18 DefineFont records, **7,707 glyphs, 18,140 contours,
  0 outline errors**.
- Fonts with flags 4 (`PrototypeDigital`, `Arial`) carry 0 glyphs in these
  archives; all observed language codes are 1.  The handoff's "8 languages"
  claim is **not supported** by the shipped data.
- End-to-end text evidence: `render-text` parsed member `18c36006` from
  `art.rcf`, selected `PrototypeBodyPC`, decoded all 13 glyphs of
  `PROTOTYPE 685` (0 missing), rasterized 17,626 covered pixels and wrote
  `catalogs/fonts/prototype-body-text.png` (691x152 RGBA, 420,378 B).
  The PNG was re-decoded with an independent Python zlib/unfilter pass.
- The placed-raster test was corrected: GFX font units are thousands per em,
  so its old `scale = 1.0` clipped the outline.  It now derives a 300 px
  scale from the real contour bounds; the rasterizer itself was unchanged.

## D. D3 — NIS camera takes (real)

- `catalog-nis` on `art.rcf`: 2,219 P3D members, 267 with camera takes,
  779 takes total, 26,796 TRAN keys, 51,475 LOOK keys, all finite.
- One row per take in `catalogs/art-nis.tsv`.
- Full per-key dumps for 7 of the largest takes in `catalogs/nis-takes/`
  (309–439 TRAN keys, 100–440 LOOK keys), with trailing padding trimmed and
  reported.  Example: `21fadd98 'CAM_NisCam_Take 00100'` =
  309 TRAN + 238 LOOK keys.

## E. D4 — retail save container and inner table decoded

`crates/prototype-save` now has two layers:

1. **Retail container decoder** (`src/retail.rs`).  Traced from
   `prototypeenginef.dll`: `fcn.108749f0` writes a fixed `0xD8` header plus a
   fixed body buffer (`0x4000` for slots, `0x1400` for profile);
   `fcn.108748a0` reads the header and requires
   `file_size == body_capacity + 0xD8`; `fcn.10874cc0` reads the body and
   verifies the checksum; `0x10646100` is an MSB-first CRC-32
   (polynomial `0x04C11DB7`, init `0xFFFFFFFF`, no final XOR, i.e.
   CRC-32/MPEG-2) over `header[0..0x80]`, `header[0xC0..0xC8]` and the whole
   body buffer.  The real `slot-A.bin`, `slot-B.bin` and `profile.bin` all
   verify byte-exactly.  Header fields: UTF-16 display name at `0x00`
   (`UNEXPECTED FAMILY( 1 )`, `MEMORY IN DEATH( 2 )`, `PROFILE`), UTF-16
   difficulty at `0x80` (`NORMAL`), `u64` save counter at `0xC0` (6, 33, 2),
   checksum at `0xD4`.  Body: `u32` used length at `0x00`
   (`0x37D4` slots, `0xF40` profile), `u32` magic at `0x04`
   (`0x2A742C13` slot, `0x287DFE05` profile), payload, zero padding.
2. **Rewrite-side `PROTOSAV` format**: versioned header, CRC-32, bit-packed
   flags, v1→v2 migration, fail-closed decode.

The *inner* payload is now decoded structurally and semantically:

* **Structure**: 20-byte preamble (`lead`, `pool_bytes`, `pool_count`,
  `reserved0`, `reserved1`), `pool_count * 4` bytes of pool words, then
  contiguous entries `{u64 key, u32 width, u32 units, u32 flags, u32 aux,
  u8[width] value}` that consume the payload exactly.  Slots: `lead 87`,
  pool 255 words, 260 entries, 7,004 value bytes.  Profile: `lead 82`,
  pool 1 word, 123 entries, 920 value bytes.  Keys are strictly increasing
  in all three files.
* **Key hash**: the engine's `engine::UID::CreateUID` calls the 64-bit
  string hash at `0x1063a460`:
  `h = (h * 0x1003f) XOR sign_extend(byte)`, starting from 0.  The mission
  key `0x01df_e015_9013_4b99` is exactly
  `uid_hash("Proto_Save_NextStoryMission")`; the value is `e01m02` in slot
  A and `e01m01` in slot B.
* **Named keys**: 44 of 260 slot keys and 122 of 123 profile keys resolve
  to printable strings in the engine binary (`Proto_Save_*`, `Stat: *`,
  `Settings*`, `PictureKey`, `Motto`, ...).  The remaining slot keys are
  zero-valued 24-byte transforms, 8-byte handles and 4-byte flags whose
  names are not literal engine strings; hashing 166,564 placed-object
  class/drawable/shape names from `cells.rcf` and 42,450 shape names from
  `art.rcf` produced zero matches, so they are not simply world object
  names either.  The one unresolved profile key is
  `0x0bec_2547_1fb4_f49a` (value 0); both groups are left unnamed rather
  than guessed.  Full tables in `catalogs/d4/key-names.tsv` and
  `catalogs/d4/retail-inner-dump.txt`; disassembly in
  `catalogs/d4/uid-hash-disassembly.txt`; summary in
  `catalogs/d4/uid-hash-evidence.txt`; the 25 slot-A/B value changes are
  in `catalogs/d4/slot-diff.txt`.

The real saves also expose concrete values: `Proto_Save_ProtoVersion = 1`,
`Proto_Save_Difficulty = 1` (slot A), `Proto_Save_SpawnPosition` =
`(392.5, 12.0, -332.0)` (slot A) / `(-113.63, 23.71, 349.28)` (slot B),
`Proto_Save_SpawnFacing` = `(-0.0, -0.0, -1.0)` / `(0, 0, 1)`,
`Stat: Time Played = 147109`, and the two slots differ in 25 values.
`crates/prototype-save/src/keys.rs` implements the hash and a 166-entry
verified name table.

`cargo test -p prototype-save`: 31/31 pass, including real-fixture tests
for all three retail files, the hash/name table, decoded slot values,
inner-table rejection and container corruption/size rejection.

Ghidra 12.2 verification is now complete, not pending.  The full
auto-analysis of `prototypeenginef.dll` finished
(`/data/user/0/ai.antigem/files/usr/opt/ghidra-projects/protoengine.gpr`,
175 MB; project fingerprint `7d32206d…401b0d`), and REA
`procedure_pseudo_code` returns real Ghidra C for the save writer
(`0x108749f0`), header reader (`0x108748a0`), body reader/CRC check
(`0x10874cc0`), UID hash (`0x1063a460`) and `UID::CreateUID`
(`0x1005d5e0`).  The decompilation confirms the Rust semantics:
`CreateUID` calls `hash(name, 0, 0)` with `h = h*0x1003f XOR
sign_extend(byte)`, and the writer chains
`crc32(header[0..0x80], 0xFFFFFFFF) → crc32(header[0xC0..0xC8]) →
crc32(body)`.  `0x10646100` decompiled to a malformed fragment, so its
CRC-32/MPEG-2 loop is pinned by matching rizin/llvm-objdump
disassembly instead.  Artifacts are under `catalogs/d4/rea-pseudo-*.txt`
and `catalogs/d4/rea-crc32-disassembly.txt`; REA launcher defaults keep
the Ghidra/JDK paths even if the app rewrites `opencode.json`.

## F. HUD constants (FEHudMeter, rizin on the engine DLL)

Recovered RTTI/vtable and constants: clamp 0..100, 3.0 px/percent,
300 px bar, 50.0, 0.5, -150.0, flare/centre values; update functions at
`0x104cc2e0` / `0x104cc470`.  Implemented and tested in
`crates/prototype-render/src/hud_layout.rs` (6 tests).  This is layout math,
not a rendered retail HUD.

## G. REA MCP fix (root cause found in the app UI)

Navigating AntiGem → Settings → OpenCode → MCP servers showed the real state:

- `extension_rea` (HTTP `127.0.0.1:8867/mcp?extension=rea`): **Connected**.
- `rea` (local `/data/data/ai.antigem/files/usr/bin/rea-mcp`,
  `REA_MODE=lazy`): **Failed** with
  `Invalid result for tools/list: missing required resultType`.

The installed proxy had been reset to the unpatched 20,423-byte file at
10:39, while the plugin source still had the earlier partial fix.  The
partial fix also only covered three synthesized replies; in `lazy` mode
`tools/list`, `rea_tools`/`rea_tool_info`, and every forwarded REA result
still bypassed it.

Fix: `rea-filter.mjs` now tags **every** result leaving the proxy with
`resultType: "complete"` (synthesized replies and REA's own replies), and the
fast path only re-serializes lines that carry a result.  Patched the
installed copy, the plugin source copy, and both `.bak` copies so a restore
does not reintroduce the bug.  Verified with a real stdio handshake
(`catalogs/rea-handshake.txt`): `initialize` → protocol `2025-11-25`,
`resultType: complete`; lazy `tools/list` → `resultType: complete`,
4 gateway tools; and a real `tools/call rea_tools` → `resultType: complete`
with 9,328 bytes listing **274 REA tools**.  This exercises the forwarded
path, not just the synthesized list.  A second schema gap surfaced after
that: OpenCode's MCP client requires the 2026-07-28 cache hints on every
`tools/list` result (`ttlMs: number`, `cacheScope: "public" | "private"`),
and the lazy gateway list carried neither.  `rea-filter.mjs` now fills
`ttlMs: 0` and `cacheScope: "private"` on every list result (all four
copies).  Verified with a second real stdio probe
(`catalogs/rea-handshake-lazy.jsonl`): lazy `tools/list` returns
`resultType: complete`, `ttlMs: 0`, `cacheScope: "private"`, 4 tools.
**UI confirmation in OpenCode itself** (not Antigravity, which has a
separate config): AntiGem → Settings → OpenCode → MCP servers shows `rea` →
**Connected**, command `/data/data/ai.antigem/files/usr/bin/rea-mcp`
(`catalogs/device/opencode-rea-connected.jpg`), and OpenCode now exposes
the 4 gateway tools to the agent — a real `rea_tools {group: "android"}`
call returned the Android tool group.  OpenCode's own log records
`mcp connected server=rea tools=4` for both working directories
(`catalogs/device/opencode-rea-connected.log`).

## H. CI / release

`.github/workflows/ci.yml` and `release.yml` parse as valid YAML (PyYAML).
CI covers host clippy/tests, three Android `cargo ndk check` targets, an APK
artifact, and a catalog smoke test.  The repo is deliberately not
rustfmt-normalised and the handoff forbids mass reformatting, so the
`cargo fmt --check` gate was removed rather than rewriting ~200 files.
`cargo-apk` metadata was corrected to the 0.10 schema (`package`,
`uses_permission`, `extract_native_libs`) so the CI APK matches the
hand-built manifest.  The workflows have **not** been executed on GitHub; the
local workspace is not a git repository.

## I. Deferred, explicitly

### Queue-ID accounting

| ID | state | exact reason / evidence |
|---|---|---|
| A1 | done (hierarchy + layouts + Skeleton chunk map) | Real RTTI/vtables recovered (`catalogs/engine-rtti.tsv`); Ghidra 12.2 recovered class sizes 0x60/0x60/0x40 and field offsets, cross-checked between constructors, destructors and loader call sites (`catalogs/engine-class-layouts.txt`).  The `0x23000` loader now pins the joint/partition/target byte layouts and the runtime per-joint arrays (`0x18`–`0x4C`), partition bitsets (`0x58`/`0x5C`) and target array (`0x30`); the real Alex and barrier fixtures confirm `state`/`flags` and `has_bind_pose`.  Animation chunk IDs and the `+0x30`/`+0x3C` objects are mapped at the loader level.  Remaining limits: aux-vector/target-tail semantics, animation key sub-formats, Havok constants. |
| A2 | done (launcher) | `prototypef.exe` flags/DLL derivation/window setup mapped.  Full mission/level load order was not traced; it needs a live engine run, not just static bytes. |
| A3 | done (container + decode) | BIK header/index/frame table and Bink video/audio decode work on real members.  No claim of every VP6 edge case; 48/48 boot frames and a 424-frame audio decode are the evidence. |
| B1 | done from local data | The user's archives are already in `/storage/emulated/0/Antigem`; no download was needed. |
| B2 | done (census + ambiguity resolved) | `catalogs/art.tsv` covers all 2,219 P3D members; `catalogs/art-top-chunks.tsv` is the per-type roll-up (0x23000 in 321 members / 1,786 occurrences).  The 0x23000 ambiguity is settled: the engine class is `Skeleton@pure3d` (RTTI), the art-side “Material” is the same chunk read as a 3-state pose table, and `skin::decode_skeleton` now reads the real three-count header (67 joints + 13 partitions + 4 targets on the Alex fixture).  Two real-fixture tests pin both views. |
| B3 | done | `catalogs/00audio-clips.tsv` / `01audio-clips.tsv`: 16,018 clips, 924 patches, 0 errors.  The handoff's "447 cues" is not the shipped count: the archives contain 53 Cue chunks. |
| B4 | done | `catalogs/movies.tsv`: 26 members, 19 BIK, all durations/resolutions/audio tracks. |
| B5 | partial | All 275 WOI members cataloged (`catalogs/0*woi.tsv`); the old 131-node graph was not re-run because its source data/scripts are not in this tarball. |
| C1 | done (YAML) | `ci.yml`/`release.yml` parse; not executed on GitHub because this workspace is not a git repo. |
| C2 | partial | The real wgpu world pass runs on the phone (device log + screenshots); no lavapipe/desktop GPU and no MP4 render was produced. |
| C3 | done | Signed `dist/prototype-rs.apk` (2.8 MB, no assets). |
| C4 | done | On-device boot/movie/world log at `/storage/emulated/0/Antigem/prototype-rs.log`; install taps remain user-side. |
| C5 | deferred | `audio-cpal` needs ALSA headers/device; the Termux host has neither, and the APK's audio ring is not wired. |
| D1 | done (shipped language) | 7,707 glyphs / 18,140 contours, 0 errors; `render-text` PNG.  Only language code 1 exists in the data, so "8 languages" is unsupported. |
| D2 | done | Two real Lua scripts execute (missions/events). |
| D3 | done | 7 full NIS takes dumped (309–439 TRAN, 100–440 LOOK keys). |
| D4 | container + inner table decoded | 31 save tests pass; real slot-A/B + profile header/CRC/body sizes verified; 20-byte preamble + pool + keyed entries; engine UID hash `h = h*0x1003f ^ sign_extend(c)`; 44/260 slot and 122/123 profile keys named; mission key = `uid_hash("Proto_Save_NextStoryMission")`; Ghidra/REA pseudocode confirms the writer/readers and CRC chain. |


- **Install confirmation:** APK updates require a human tap in the Package
  Installer; ADB is not connected and fingerprint cannot be simulated.
- **Gameplay parity:** missions, mission VM runtime, AI, combat, vehicles,
  animation blending/IK, audio mixer/playback, city at true scale, menus/HUD
  rendering — all absent.  Skinned Alex loads and plays one locomotion loop
  (block 88), not a gameplay animation state machine.  The 344 demo blocks do
  not implement parity.
- **Audio playback:** Bink audio decode is proven end-to-end to PCM, but
  the APK still does not feed a Bink track to the device audio ring; the
  world/mission audio mixer remains absent.
- **Retail saves:** the container (0xD8 header, fixed body buffer,
  CRC-32/MPEG-2, name/difficulty/counter) and the inner table (20-byte
  preamble + pool + keyed entries) are verified against `slot-A.bin`,
  `slot-B.bin` and `profile.bin`.  The engine UID hash is proven and 166
  keys are named.  The 216 zero-valued slot keys whose names are not
  literal engine strings (hashing 208k world names gave zero matches), and
  the single profile key `0x0bec_2547_1fb4_f49a`, remain unnamed; value
  semantics beyond the proven fields are still partial.
- **`source/` directory:** absent from the block-685 tarball, so demos that
  reference `source/cells_world/*.p3d` cannot run here.
- **Ghidra:** Ghidra 12.2 fully installed (native arm64 decompiler, JDK 25)
  and verified end-to-end through REA.  The full DLL analysis is complete;
  the save/UID functions decompile to real C.  A1 runtime layouts and the
  `0x23000` loader chunk map are cross-checked, but the aux-vector/target
  tail semantics, animation key sub-formats and Havok constants remain
  open.  `0x10646100` has a bad Ghidra function boundary, so its
  CRC-32/MPEG-2 semantics are pinned by matching rizin/objdump disassembly.
- **Disk:** ~6.6 GB free after the 7.8 GB `/storage/emulated/0/Prototype`
  copy; do not extract all archives.

## J. Next steps (honest order)

1. ~~Verify the workspace test run and record the exact pass count.~~ Done:
   873/873 pass (870 lib + 3 integration); block-686 rerun with
   `EXIT:0` in `catalogs/workspace-tests-block686.log`.
2. ~~Wire the decoded GFX font into an actual text draw.~~ Done on the host
   (`render-text` → PNG).  The APK still draws no text; that needs a new
   install and a HUD/text renderer.
3. Drive the world camera from a real NIS take and capture a screenshot.
4. ~~Cross-check one engine class layout in the DLL to close A1.~~ Done:
   `GameObject@engine` 0x60, `Skeleton@pure3d` 0x60 and
   `Animation@pure3d` 0x40, with ctor/dtor/loader offsets in
   `catalogs/engine-class-layouts.txt`.  The `0x23000` loader chunk map
   (joint/partition/target) is now decoded and mirrored in
   `prototype-p3d::skin`; the remaining A1 limits are aux-vector/target
   tail semantics, animation key sub-formats and Havok constants.
5. Feed a decoded Bink audio track to the Android audio ring and prove
   audible output (needs a new APK install).
6. Only then consider a renderer/feature change that needs another APK
   install.

## K. Fast-path reassessment — recompiled core vs pure Rust (2026-12-04)

The user's timeline question was checked against the four cited projects, not
assumed:

| project | what it actually is | what it proves |
|---|---|---|
| Skate 3 Rust | a from-scratch Rust reimplementation, whose own README credits 2+ years of prior reverse engineering | a clean Rust gameplay rewrite is a multi-year effort even with a team |
| Horizon Minecraft Android | an Android port of an *existing* Rust engine, not a rewrite of a shipped native game | Android hosting is not the hard part; the engine is |
| ProtoDroid | static recompilation of the original x86 `prototypeenginef.dll` into a native ARM64 runtime | the original engine can run on this phone without rewriting gameplay |
| proto-re v0.3.0 | a packaged build of that recompilation; README claims menus, sound, missions and saves on Mali | a playable reference is already achievable in the short term |

Our `prototypeenginef.dll` SHA-256 is
`d331be205bdde99897952ee88261ab7e63c5c65e36a4660e2a367886a3537071`,
which exactly matches ProtoDroid's documented supported Steam build.  That
removes the "wrong binary" risk from the fast path.

**Decision:** treat "playable native build" and "clean Rust gameplay rewrite"
as two different deliverables.

1. **Short term (days/weeks):** the playable path is the recompiled original
   engine, hosted by an Android loader that reads the user's own game files.
   proto-re v0.3.0 is staged only as a reference/benchmark APK
   (`research/proto-re-v0.3.0.apk`); it is not the project deliverable and
   will not be redistributed (no license file).
2. **Rust work continues in parallel:** the recompiler output and the
   105,037-name function map are the exact-semantics oracle.  Rust code ports
   selected subsystems (the `0x23000` skeleton loader is the first) and the
   loader-style APK stays asset-free.
3. **Long term (months/years):** a pure Rust gameplay rewrite with parity is
   still the honest long path; no amount of research changes that.

Immediate next experiment: install the staged proto-re APK by hand, point it
at `/storage/emulated/0/Prototype`, and capture menus/gameplay/logs on this
Mali-G720 device.  That result decides how much of the short-term path is
"package and verify" versus "port the recompiler runtime".


## L. Block 88 — real pose tracks + live re-skinning (2026-12-05)

The Alex member (`0x0f96ba20`) carries **634 top-level `0x121000` tracks**.
All 634 names parse; boot fully decodes the selected player track
only (`alex_loco_run_n`, 60 groups, 19 frames @ 30 fps, `PTRN`) so the
other 633 tracks do not inflate boot time.  A host probe decoding every
track reports `634/634`, 30,458 groups, 0 failures.

**Decoder (`prototype-p3d::anim`).**  The track header, `0x121002` group
list, `0x121001` groups, channel payloads and `0x121110` trailer are parsed
with explicit field layouts (the second prelude word is a logical payload
end, not a unique id).  Decoded channel forms:

| chunk | form | keys |
|---|---|---|
| `0x121112` | CompressedQuaternion2 | 3×i16/32767 |
| `0x121114` | ByteQuaternion | 3×i8/127 |
| `0x121119` | CompressedVector3 | 3×f16 absolute local translation |
| `0x121118` | CompressedVector2 | 2×f16 + mapping + 3 f32 constants |
| `0x121102` | Vector1DOF | 1×f32 + mapping + 3 f32 constants |
| `0x121105`/`0x121104` | float quat / vector3 | 4×f32 / 3×f32 |

`0x02F00000` is a legitimate opaque pre-group block on long radio/cutscene
tracks (e.g. `alex_act_air_strike_radio_001_P`); it is skipped, and the group
list after it still parses.  Real-fixture checks pin the f16 root
translations, the `Spine_1` 2-DOF mapping (`2` = z is constant), and the
`Motion_Root` 1-DOF root motion (`-0.275 → -3.87` over 19 frames).

**Pose sampling.**  `pose_world_matrices` composes parent-first in the
skeleton's row-vector convention (`world_i = local_i × world_parent`), with
trimmed-NUL joint-name matching and sparse-key interpolation.  Fractional
frames interpolate (SLERP for rotations, lerp for translations), so playback
stays smooth above the track's 30 fps.  The in-place variant skips the
1-DOF/2-DOF root-motion channels so the Rust player controller remains the
only world-motion source.

**On-device path.**  At boot the loader retains each `SkinnedMeshEntry`
(skeleton + bind-space source mesh + palette), computes rest-world matrices
once, and stores a `batch → entry` map.  Every frame it samples the looped
track, re-skins positions/normals, packs them with the pipeline's exact
`MeshVertexLayout`, and uploads with `Renderer::update_mesh_vertex_buffer`
(the buffers were already `VERTEX | COPY_DST`).  No GPU object is recreated;
bind pose is the fallback when no track/parts exist.

**Asset folder.**  `asset_folder::default_folder()` now prefers the existing
`/storage/emulated/0/Antigem` game-data root, then the documented
`/storage/emulated/0/Prototype Rust`.  This removes the temporary build-time
patch and never moves/renames the user's archives.

**Honest limits.**  No animation blending, IK target solving, cutscene
camera playback from these tracks, or root-motion-driven controller
displacement yet; `0x02F00000` payload is not decoded.  The `left_arm`
duplicate shape is still skipped to avoid overlap.  A new APK needs one
human install tap (ADB is disconnected).


## M. Block 89 — Y-up NDC fix + real touchscreen controls (2026-12-05)

**The render was upside down.**  The block-88 install proved the asset path
(and logged `alex_loco_run_n`), but the device frame showed only a black
spike.  A host probe with a deliberately asymmetric marker showed why:
`Mat4::perspective_rh_zo` negated Y ("Vulkan clip-space Y is down").  wgpu's
NDC is **Y-up** — the fullscreen movie quad's raw `(-1,-1) … (3,3)` triangle
relies on that — so every world mesh and every character was vertically
mirrored.  The spike was Alex's upside-down leg.  The fix removes the Y
negation in `perspective_rh_zo` and `orthographic_rh_zo`; the new
`perspective_keeps_y_up_in_ndc` test pins it (a point above the view axis
must land at positive NDC y).

Device-free visual proof: the real Alex member re-skinned at frames 0, 4.5
and 9 with the app's exact follow camera now renders upright in a running
pose (`catalogs/device/alex-follow-frame-*.png`).  The marker probe and the
CPU mirror use the same `Camera::view_projection` the GPU uploads, so the
same sign is what the phone renders.

**Touchscreen controls (no keyboard on a phone).**

- The left 42% of the surface is an analog **move stick**: finger-down
  anchors it, travel/170 px gives full deflection, and the axis is
  `(strafe, forward)` with a 0.12 dead zone.
- `Player::move_axis_relative` converts that axis into camera-relative
  movement, clamps the magnitude to unit length (no diagonal speed boost),
  updates Idle/Move and snaps facing to the walk heading.  Two tests pin
  forward/strafe, half deflection, diagonal clamping and the dead zone.
- A right-side drag feeds the existing `LookControl` (pixels → orbit
  yaw/pitch), so stick + look work concurrently.  The two fingers are
  routed by id: a stick move does not swallow the second finger's look
  deltas (the common two-thumb case).
- The old single-pointer-as-mouse `TouchMapper` is no longer in the
  gameplay path; keyboard/mouse desktop paths are unchanged.
- A one-time `touch: virtual move stick engaged at (x,y) of WxH` log line
  marks the first stick touch for device evidence.

**Honest limits.**  This APK has not been installed yet (ADB is
disconnected), so the Y-up fix and the stick are host-verified only.  The
left stick has no on-screen ring/graphic yet, the spawn point can still sit
inside world geometry, and there is no animation state machine (Alex runs
in place even when idle).

## N. Block 93 — the real city decodes and the world is textured (2026-12-07)

**Root cause of the untextured/blank world: a wrong vertex-layout row, not a
material bug.**  A PrimitiveGroup declaration census over the whole corpus
(`crates/prototype-android/examples/decl_census.rs`) proved that the whole
`0x16`/`0x17` vertex-format family carries an **eight-byte slot at offset 16**
(`0x04fc98` + `0x05fc98`), so its UVs start at 24, not 16.  The old table rows
read the colour slot as `uv0`/`uv1`, which made the declaration cross-check
fail closed.  Consequences before the fix:

- `mergedDrawableRootCastShadow` / `...NoShadow` (art.rcf, the merged city)
  were rejected with `decl color slot @16 != table None`.
- Shapes decoded 11,172; meshes 19,383; decode errors 251.
- Only the UV-less collision/proxy shell near the spawn was drawn, so the
  street and buildings rendered as flat white/grey.

**Fix (proven by decl, 913/289/676/416 + 9/453/10,592/134 meshes):**
`0x16001/16011/16012/17011/17012/17013` now carry `uv_offsets 24/32/40` and
`color_offset: Some(16)`; the two previously unknown descs `0x16014`
(three UVs + colour channel) and `0x17001` (no normal) have rows; `0x2021`
gets its colour slot.  Result: shapes **11,421**, decoded meshes **33,071**,
decode errors **251 → 2** (both the same non-world truck mesh whose shape has
sub-meshes but no VertexBuffer/IndexBuffer).  World-space meshes 11,200 →
**24,862**, textured **4,040 → 6,233**, UV-carrying **5,786 → 19,448**.

**Authored world tail (block 92e continuation).**  The translated DLL
fragment stage is replaced at its final colour write only, so every binding
and constant row stays exactly as analysed:
- `simple_shaded_fs`: diffuse sample × `materialDiffuse`, 0.5 alpha test,
  one sun + flat ambient.  A per-batch `b2.x` boolean (written by
  `create_world_mesh_batches`) marks meshes with **no first UV set**; those
  take a planar world-space projection (one repeat per 4 m).
- `simple_shaded_vs` reuses `texcoord1` to carry the world position for that
  projection (the translated value is dead once the tail replaces the colour
  write).
- The material sampler now uses `AddressMode::Repeat` (the planar UVs run far
  outside 0..1; clamping had collapsed them to one edge texel).

**Device evidence (block 93d, versionCode 13 / 0.2.2, md5
`9a5a484ebd6ae3e841460e017aa4b6ba`).**  Installed through the Miyi package
installer and launched on the POCO X7 Pro:
- `player frame: ... 219 batch(es) selected, 32 cube(s), 64 paired drawable(s),
  3 player mesh batch(es)`; one member stream loads 114 world meshes.
- Offscreen 960×432 frame `catalogs/device/gpu-world-frame.png`
  (md5 `efb3aba351a86a5d5afa237e92ea4af8`) has **10,089 distinct colours**
  (block 92f probe: 19) and shows the textured brick street, pavement,
  building facades and park hills, upright.
- Live surface screenshot shows the same scene.
- `perf:` lines: **54.4–62.1 fps** average over 300-frame windows on the
  Mali-G720 MC7 (debug build, vsync-limited most windows).
- Boot is ~70 s: the 660 MB world-index decompress dominates (~43 s); the
  camera-near mesh pass decodes only 2 members (128 meshes, capped).

**What is still missing / honest limits.**  The spawn moved from y 19.23 to
21.45 because the merged shell now decodes and its highest walkable slab is
selected; the frame is plausible but should be pinned.  UV-less shells with
no material render as neutral grey (planar UV × white fallback) — e.g. the
asphalt field left of the brick street in the frame.  There is still no
animation state machine/blending, no IK, no cutscene camera playback, no
root motion, no shadow pass, no sky/fog, and the player model is not visible
in the follow frame.  The 2 remaining shape-decode errors are the truck's
sub-mesh container.  Diagnostic examples `world_tex_coverage`,
`vertex_format_census` and `decl_census` are kept as reproducible evidence.

### Block 93e–g — the player is finally IN the frame, and stands still properly

**Why Alex was invisible in the follow camera (real bug, not a modelling
issue).**  The shipped world vertex stage writes its clip position from
`c0..c3` and uses `c4..c7` (the world matrix) only for the varyings.  The
world batches are already in world space, so they never noticed.  The player
mesh is in local skeleton space and relies on a model matrix — but the
register upload path put the plain view-projection in `c0..c3` and the model
in `c4..c7`, so the player was drawn at its local origin, ~1000 m from the
camera.  `write_view_projection_model_any` now folds the model into the WVP
rows (`VP·model`), which is exactly what the VS consumes.  Result: Alex
renders at the spawn, upright, textured, with a proper third-person follow.

**Locomotion state machine (block 93f).**  The member carries 634 tracks.
The loader now decodes **two** — `alex_loco_run_n` (19 f @ 30 fps) and the
standing loop `alex_amb_stand` (65 f @ 30 fps) — ranked by name and still
reading only names until the two winners are chosen.  The app switches on the
controller's actual displacement/stick magnitude and crossfades the two
vertex poses over 0.22 s; the steady states skin once, only a transition skins
twice (block 93g; the first version always skinned twice and cost 6–10 fps).

Evidence (block 93g, versionCode 16 / 0.2.5, md5
`73ea8138e8e507752ed743fbed595195`):
- boot log: `player idle animation: 'alex_amb_stand' (65 frame(s) @ 30 fps)`;
- offscreen frame `catalogs/device/gpu-world-frame.png` md5
  `49f909519ba475f3dccd8c0c3f132a47` — Alex standing on the brick sidewalk,
  arms down (same frame as 93f, proving the optimiser changed no pixels);
- live surface screenshot matches; holding the left virtual stick moved the
  player to a different block (the camera followed, the run pose played);
- `perf:` **57.4–61.5 fps** over 300-frame windows (debug build).

Still missing: collision (the player can walk through buildings and off
ledges), a visible touch HUD, sky/fog, missions/AI/combat, blending between
more than two loops, IK, root motion, cutscenes.  The truck's sub-mesh
container remains the only decode error.

### Block 93h–i — visible touch HUD, and stale touches can't strand the stick

- **Authored HUD** (`prototype-render/src/hud.rs`): plain NDC triangle-list
  rings (annulus) and discs, built per frame from the live touch state, drawn
  LAST in the world pass with straight-alpha blending and no depth.  The
  resting frame shows a faint move ring (left 19%,74% at the 170 px input
  radius) and a look ring (right 84%,70%); an engaged stick adds its own ring
  plus a knob at `origin + axis·radius`.  This is a customization layer — the
  shipped build has no touch UI.
- **Stuck-touch fix:** a launcher-tap handover delivered a touch-down without
  its up, leaving the stick engaged and the player walking on its own.  Focus
  loss / occlusion now clear the stick and look finger, and a surface teardown
  clears them too.
- Device (block 93i, versionCode 18 / 0.2.7, md5
  `eee6cf2536afa5c0427fcd40d48932cc`): at rest the live surface shows the two
  faint rings, no knob, Alex standing on the sidewalk; `perf:` 55–59 fps.  The
  offscreen probe is unchanged (`49f909519ba475f3dccd8c0c3f132a47`) because
  the HUD is a surface-only overlay.

## O. Honest remaining-effort estimate (2026-12-07, block 93)

This is an estimate, not a measurement.  It exists because the workspace once
claimed "all systems complete" when it was not, and because "how long until it
is Prototype?" deserves a number with its assumptions showing.

**Unit.** One *block* here means one focused feature session, roughly 2–6
hours, producing one verifiable change on the device.  Block 93 was nine such
sub-blocks (93a–93i) across about two focused days — and that pace was only
possible because it was *repairing already-written code* (a wrong vertex-layout
row, a matrix-convention slip), not writing a subsystem from nothing.  Do not
extrapolate it to combat AI.

**What is actually done** (evidence in §L–§N): real P3D city geometry decodes
and renders textured at the spawn; skinned Alex stands and runs with a two-loop
crossfade; analog touch controls and a visible HUD; 950 host tests; the DLL is
fully analysed with Ghidra/REA and every format parser (RCF, P3D, Bink, GFx
fonts, NIS cameras, Lua, save container) works on real data.  That is a solid
*renderer and asset pipeline*, and a *demo*, not a game.

| subsystem | have | missing | blocks | calendar (part-time, phone-only) |
|---|---|---|---|---|
| collision & character physics | one ray-cast ground query | capsule-vs-triangle resolution, step/slope, gravity/fall, ledges, mover push | 5–9 | 1.5–3 wk |
| city streaming at true scale | 1 neighbourhood, 2 members / 128 meshes, no LOD | sector streaming by distance, LOD swap, unloading, frustum/occlusion culling, material batching | 8–14 | 3–5 wk |
| animation system | 2 loops, per-vertex crossfade | full state machine (walk/jump/climb/punch), additive layers, >2-way blend, root motion, foot/hand IK | 8–13 | 3–4 wk |
| camera & cutscenes | follow cam | camera collision, lock-on, NIS playback (data already dumped, D3) | 4–7 | 1.5–2.5 wk |
| combat, enemies, AI | none | attack chains, targeting, grab/throw, enemy archetypes, behaviour trees, spawn/patrol | 35–70 | 3–6 mo |
| missions & progression | 2 Lua scripts execute (D2), save container decoded (D4) | mission VM hooks, objectives, triggers, world events, save/load wiring | 15–30 | 1.5–3 mo |
| HUD, menus, text | GFx font decoded (7,707 glyphs), touch rings | text renderer in APK, menubar/pause/map screens, damage & objective HUD | 8–14 | 3–5 wk |
| audio | 16,018 clips catalogued | Android AAudio/Oboe output, mix graph, positional/3D, music transitions | 6–10 | 2–3 wk |
| rendering parity | sun + flat ambient, planar UV fallback | shadows, sky/fog/weather, particles, decals, water, post | 12–20 | 1–2 mo |
| performance at scale | 57–61 fps in one neighbourhood, debug | release profile, instancing, GPU skinning, culling budget, memory ceiling | 5–9 | 2–3 wk |
| modding & customization | asset-folder override, authored HUD | mod manifest, data-driven tuning tables, script hooks, texture/model replace | 5–8 | 2–3 wk |
| packaging & polish | signed asset-free APK | settings, gamepad, error/asset-missing UX, release signing, CI | 5–8 | 2–3 wk |

**Totals.** ~116–207 blocks.  Serially, that is **≈9–19 months** of part-time
work at the pace this project has actually sustained, or **≈5–8 months** if
the work is full-time with a desktop GPU for iteration.  Split it honestly:

- **Recognisable playable slice** (walk the city with collision, streamed
  blocks, full locomotion, one combat chain vs one enemy type, HUD, audio,
  save/load): **4–7 months** part-time.
- **Story-complete parity** (all missions, enemy variety, cutscenes, menus,
  shadows/sky/fog, mod support): **12–24 months** part-time.
- **Exact-behaviour parity with the shipped engine**: not reachable by
  reimplementation on this timeline.  That is what static recompilation is
  for, and it is the *days/weeks* path already noted in §K.

**Milestone ladder** — the owner's order, seven milestones, each one
independently demonstrable on the phone:

| | milestone | deliverable | status |
|---|---|---|---|
| **M1** | HUD, menus, UI | authored shell: pause menu + settings pages, fps/position line, touch overlay with labels, live toggles, no ghost touches | **done — block 94** |
| **M2** | textures + collision | material/texture coverage over the city, capsule-vs-world collision, no walking through walls or off ledges | next |
| **M3** | animation + camera | full locomotion set, ≥2-way blending, camera collision, NIS camera playback | |
| **M4** | audio | AAudio/Oboe output, positional mix, music transitions | |
| **M5** | combat + enemies | light/heavy/grab chain, targeting, one enemy archetype with a behaviour loop | |
| **M6** | missions + save + mods | Lua objective hooks, save/load, asset-override mods | |
| **M7** | scale + parity polish | sector streaming/LOD at 60 fps, shadows, sky/fog, particles, packaging | |

M1 shipped in one block (94) because the UI is authored geometry over an
existing vertex pipeline — no texture, font file or new pass.  The later
milestones are the ones that carry the multi-week estimate above.

**Assumptions that make this estimate wrong.**  A second person or a desktop
GPU shortens it; discovering that a subsystem is already 80% recoverable from
the DLL (as the vertex layouts were) shortens it; Havok/AI/mission-VM internals
turning out to be hostile shortens the calendar only if we choose to *fake*
them, which breaks parity.  Nothing in this table is prototyped yet, so treat
the block counts as ±50%.

## P. Block 94 — M1, the authored UI shell (2026-12-07)

**Scope.** M1 of the owner's ladder: HUD, menus, UI.  Nothing is a game
asset — the shipped build has no touch UI — so this is a customization layer
built on the pipeline that already existed.

**What was built.**
- `crates/prototype-render/src/ui.rs` (new, 9 tests): the shell model
  (`UiPage`, `UiAction`, `UiModel`), the NDC geometry builder, and hit-testing
  that consumes *the same rectangles it drew* — the layout is recomputed from
  (surface size, model) at tap time, so a stale-rect mismatch is impossible.
- Text: the 5×7 bitmap font in `render_gfxtext_cpu` is now exposed as
  `bitmap_font::rows`; glyph ink is emitted as **merged horizontal runs** (a
  glyph averages ~14 quads, not 35), so a full menu stays under ~20k HUD
  vertices — no texture, sampler, bind group or extra pipeline.
- App wiring (`prototype-android/src/app.rs`): `UiState` (open/page/debug/
  HUD alpha/look speed), the modal freeze (locomotion and look are gated when
  the shell is open, the world keeps animating), and the tap router that
  tests the UI before the stick/look zones.
- Live settings: pause button (always visible), page navigation, HUD opacity
  100/70/40 %, debug line on/off, camera look speed slow/normal/fast
  (`LookControl::pixels_per_radian` 1800/900/600).  Tap outside closes.

**Device evidence (block 94, versionCode 20 / 0.2.9, md5
`bb07591020addb42224b74e97ff5ed2e`).** Installed through the MI file manager
and Package installer, launched, driven **through the accessibility service**
(screenshot → tap → screenshot):
- spawn frame `X -482.9 Y 21.5 Z 957.0` — the exact boot point, i.e. no ghost
  stick;
- `FPS 58   X -482.9  Y 21.5  Z 957.0` line, MOVE/LOOK labels and the pause
  button visible in gameplay;
- tapping the button opened PAUSED with RESUME / TOUCH CONTROLS / GRAPHICS /
  ABOUT; GRAPHICS toggled HUD OPACITY 100→70 % and DEBUG LINE ON→OFF; BACK /
  RESUME returned to gameplay with the debug line gone and the overlay dimmed;
- TOUCH CONTROLS cycled LOOK SPEED NORMAL→FAST; a right-side drag then
  rotated the camera visibly further per pixel;
- a tap outside the panel closed it.

**Bug found and fixed by that run.** The first install produced a *stuck
forward stick*: the package installer's "Open" tap is delivered to the new
window as a DOWN whose UP goes to the installer, so the player had walked
~270 m by the time the first frame was probed (`X -411` instead of `-482`).
`UiState` now has a 900 ms post-resume `touch_grace` that drops those taps
entirely, and the launch test above shows the spawn point unchanged.

**Honest limits.** No text entry, no sliders (all settings cycle), no
persistence across launches, no gamepad remap yet, and the menu does not
pause the animation clock (the world moves behind the panel while the player
is frozen).  Those belong to later M1 polish, not to M2.

## Q. Block 96 — M1 for real: the shipped GFx front-end (2026-12-08)

**Why this section exists.**  §P marked block 94 as M1.  That was wrong: block
94 was an authored shell in the 5x7 bitmap font.  M1 is the game's own UI; this
block decodes it and replaces the shell.

**Delivered.**
- GFx reader (`prototype-gfx`): shape/tag grammar measured against the retail
  loader, `DefineFont2/3` tables, `DefineEditText`, sprite timelines,
  `ImportAssets2`, bitmap-fill inventory, text layout, hole-aware trapezoid
  tessellation, offline canvas renders.  34 tests.
- `prototype-render::gfx_ui`: any `Movie` frame -> NDC triangles through the
  existing `HudVertex` pipeline; sprite recursion, colour transforms, button
  rectangles + finger padding; 4 tests incl. a real-archive HUD decode.
- `prototype-android::frontend`: stream the seven `.gfx` members out of the
  user's own `art.rcf` by name hash, link imports, merge the global font
  library, start on the shipped main menu, `New` -> game, top-right touch
  hotspot reopens it; world input freezes while the menu is up.

**Measured counts.** `protomainmenu.gfx` 201 frames / 67 objects / 7,294 tris
at frame 30 / 11 text fields / 6 `mcBtn*` rows (label-only bounds).  `protohud`
413 objects / 108,602 tris / 16 text fields.  `DEFAULT e8O` at 96 px 1,380
triangles after the control-point fix (was 13,906).

**Not real yet.** Bitmap fills (no external DDS in this install) are a flat
grey placeholder; ActionScript is not executed, so `Default` labels and the
placeholder clock remain; sibling menu pages are decoded but not wired.
These are stated up front because the block-94 lesson was that a summary can
read better than the code.

## R. Block 97 — the menu stopped where the movie says it stops (2026-12-08)

**Symptom on the phone.**  The real menu drew a grey overlay with no rows.

**Cause.**  `protomainmenu.gfx` executes `stop()` from its own `DoAction 0700`
after 41 `ShowFrame`s; frames 42+ are the transition overlay that covers the
rows.  The app played to the last frame instead of honouring the tag, so it
showed the state the retail build never displays.

**Delivered.**  `Movie::stop_frame`, `Sprite::stop`, `timeline_stop`,
`Movie::playhead` and `sprite_frame_at`: `stop()` is read structurally from the
AVM1 action stream (`0x07` top-level), not guessed.  Sprites honour their own
stops (`protoButton` holds frame 0; `stdoverlay` sprite 5 holds 1, sprite 16
stops at 0/60/87/156).  The canvas regression test now renders
`playhead(1e6)` = frame 41 and asserts the six opaque rows.

**Measured.**  Frame 41: 8 display-list objects, six rows fully opaque, 7,274
triangles with the shipped `Default` text.  Frames 42+: rows fade, overlay on.

## S. Block 98 — HUD packing, 25 -> 58 fps, and the APK (2026-12-08)

**Problem.**  Drawing the real HUD every frame cost ~35 fps (25.4 measured):
the 108,602-triangle HUD was re-tessellated and re-uploaded per frame.

**Fix.**  `hud::hud_bytes()` packs the HUD once per surface size and
`update_hud_raw(&[hud, touch])` uploads it as a raw slice; the buffer is only
rebuilt when the surface changes (or when live HUD text is invalidated).
`prototype-render` forbids `unsafe`, so packing is a safe `Vec<u8>` writer
instead of `bytemuck::Pod`.

**Measured on device.**  325,806 vertices for a 2,582x1,220 surface;
`perf: 58.1/57.9/57.8 fps avg over 300 frame(s)`.  The real menu draws over
the live world; tapping `New` logs
`front-end: New -> game (screen=Game, real HUD)` and the HUD shows the health
bar, `Extract Information`, `3/5` ammo and the B hints.

**APK.**  `prototype-rs-block98.apk`, versionCode 24 / 0.3.3, md5
`e3007b2f60d73f48b16532e99eabc5e0`, loader-style, no bundled assets.

## T. Block 99 — the real string table, and the UE 5.9 port review (2026-12-09)

**Text bible.  The labels are not in the movie.**  `protomainmenu.gfx` ships
the literal placeholder `Default` in the one shared `DefineEditText` that all
six rows place.  Retail ActionScript fills them from
`_global.TextBible.GetString("$NEW")`; the movie's AVM1 constant pool names
exactly `$MAIN_MENU`, `$NEW`, `$CONTINUE`, `$OPTIONS`, `$EXTRAS`, `$QUIT` and
the literal `DEV MENU`.  The table those calls read is
`art\hud\fe_textbible.p3d.rz` (member 33,210,368; 304,641 B RZ -> 956,353 B).

Decoded and implemented:

- `prototype_p3d::textbible`: `TextBibleSet::parse` over the four
  `0x18202` holders (english/french/italian/spanish, 3,127 keys each), with
  the nested `0x18201` storage inside the holder payload.  Value
  `i = blob[start[i] .. stop[i]-1]`, trailing NULs trimmed.  Three tests,
  including one that runs against the real `art.rcf` and asserts
  `NEW/CONTINUE/OPTIONS/EXTRAS/QUIT/MAIN_MENU/DIFFICULTY_SELECT`.
- `re/tools/textbible_dump.py` -> `re/analysis/textbible.tsv` (3,127 rows).
- `GfxScreen::set_button_label` + per-placement label inheritance in
  `gfx_ui::draw_list`: the label belongs to the depth-0 `mcBtn*` placement,
  not to the shared text field, which is how six different labels can come
  out of one `DefineEditText`.
- `FrontEnd::load` streams the bible and labels the rows; offline proof
  `catalogs/ui-protomainmenu-frame41.png` now reads
  `NEW / CONTINUE / OPTIONS / EXTRAS / QUIT / DEV MENU`.

The key list also settles M1 scope questions: `PAUSE`, `MAIN_MENU`,
`SAVE/LOAD`, `DIFFICULTY_1..3`, the full options set (`INVERT_X/Y`,
`RUMBLE`, `GAMMA`, `SUBTITLES`, `LANGUAGE`, `MOUSE_SEN_1..20`, ...) and
`LOADING`.  `textbible.tsv` is the source for every remaining menu page.

**Tests measured at this block** (touched crates, `cargo test --lib`):
`prototype-p3d` 93, `prototype-gfx` 36, `prototype-render` 153,
`prototype-android` 135 passed + 1 ignored.  The full-workspace run is still
the block-94 log; it has not been repeated since.

**UE port review.**  `re/external/ue-port/ANALYSIS.md` + four notes
(`source.md` 417 lines, `tools.md` 278, `content.md` 352, `bugreports.md`
250).  Verdict: a from-observation Unreal reimplementation, useful as a
numeric oracle and asset-provenance record, useless as shipped UI (its HUD is
hand-placed `FCanvasTileItem`, not the GFx movies).  Direct M1 contribution:
the label set above.  M2: MCL2 per-triangle collision, BC3 normal
convention, HUD/minimap texture provenance.  M3+: locomotion constants, the
6-clip gait budget, 50/30/21 native climb cycle lengths (the only surviving
original animation datum), combat/shield/city tables.  The drop is 4.2 GB of
~28 GB; §4 of the analysis says what the remainder likely adds (the
`prototype_sandbox` converter + extracted assets) and how it will be folded
in without rewriting the notes.

## U. Block 99 verified on the device (2026-12-10)

The Android automation bridge (ADB, `localhost:41747`) came up, so the block-99
APK was installed and launched instead of waiting for a manual tap.

- APK: `dist/prototype-rs.apk`, 3,011,013 B, md5
  `6a423662e558dc49138652f8943c9c50`; release build finished in 46.38 s.
  Copy handed over as `/storage/emulated/0/Antigem/prototype-rs-block99.apk`.
- Boot log: `ready: 11 archive(s), PC cement set complete`; all seven UI
  members loaded from `/storage/emulated/0/Antigem/art.rcf`;
  `text bible english (3127 keys, 4 languages), 5 menu labels`.
- Screenshot `catalogs/ui-block99-device-menu.png` (1,843,667 B): the shipped
  menu reads `NEW / CONTINUE / OPTIONS / EXTRAS / QUIT / DEV MENU`.
- Tap `NEW` -> log `front-end: New -> game (screen=Game, real HUD)`;
  screenshot `catalogs/ui-block99-device-hud.png` (1,088,383 B) shows the HUD
  texts (`Extract Information`, `3/5`, B hints) over the live world.

**Open, measured.** The HUD's bitmap fills are still the neutral
`[88,94,102,255]` slabs, and a menu panel remains composited over the game
view. The textures are not missing: `art.rcf` carries 142 `protohud__I*.dds`
and 13 `protomainmenu__I*.dds` names. The next M1 item is archive -> DDS ->
textured bitmap fill, which removes both artefacts.

## V. Block 100 — fullscreen, an early menu, and a boot that no longer fights the phone (2026-12-10)

The user-reported startup was, in order: a long black screen, then **a man**
for a few seconds, then the game, with the system gesture handle still on
screen.  All three had the same shape of cause — work the boot did in front
of the first frame — and all three are now fixed and measured on the device.

### Fullscreen (the gesture handle)

`Theme.NoTitleBar.Fullscreen` hides the title/status bar but nothing else, and
winit 0.30 on Android never calls `setSystemUiVisibility` (its
`set_fullscreen` is a documented no-op there).  The window also still
excluded the display cutout: `dumpsys display` reports the punch-hole strip
as `insets=Rect(0,0 - 130,0)` in landscape, so the app's frame was
`[0,0][2582,1220]` of a 2712-wide panel.

- `activity::apply_immersive` (JNI, `jni 0.22`): `setSystemUiVisibility(0x1706)`
  = `HIDE_NAVIGATION | FULLSCREEN | LAYOUT_STABLE |
  LAYOUT_HIDE_NAVIGATION | LAYOUT_FULLSCREEN | IMMERSIVE_STICKY`, run at
  `android_main` start **and on every `resumed`** (sticky mode survives an
  edge swipe only until the next event).
- `res/values/styles.xml` (`@style/PrototypeFullscreen`, parent
  `Theme.NoTitleBar.Fullscreen`) adds
  `android:windowLayoutInDisplayCutoutMode=shortEdges`.
- Device proof: `dumpsys window windows` now reports
  `frame=[0,0][2712,1220]` — the whole panel; screenshots have no gesture
  handle and no black column.

### The "man": the boot movie was the smallest BIK in `movies.rcf`

`find_boot_movie` picked the smallest Bink member, which on the retail
archive is `movies\NIS_1-3b_Macmillan_48fr.bik` (1,603,968 B, 48 frames): a
mission cutscene, not an intro.  Two changes:

- it now prefers the retail logo sting
  `movies\activisionRadicalLogos.bik` (`LOGOS_MOVIE_HASH = 0x58B1E21C`,
  21,244,780 B, 427 frames @ ~30 fps, 2 audio tracks), and only falls back to
  the smallest BIK when that member is absent;
- with the shipped front-end loaded, the boot movie is **not opened at all**:
  the menu is the first screen (M1), and a 14 s logo sting over an
  already-visible menu is not what a launcher-style port should do.  The
  movie path stays for installs without a front-end movie, and the whole
  pipeline (span streaming, YUV, audio ring) is unchanged and still covered
  by its tests.

### The black screen: measured, then removed

Cold boot before this block (same device, `prototype-rs.log`):
front-end ready 0.28 s, `world READY` 10.46 s, world pipeline 15.45 s,
world scan done 60.05 s, first presented frame 64.10 s.

Three measured causes:

1. `collect_program_sources` read **every archive whole** (8.3 GB) to look
   for shader programs, though the shipped programs are one member of
   `shaders.rcf`.  Now only `*shader*` archives are opened.  10.2 s -> **0.25 s**.
2. `collect_meshes_near` scanned all 11 archives (18,044 members); 5.2 GB of
   that was audio/movie/script data that cannot hold world records.  New
   `game_files::world_archives` keeps `cells.rcf` + `art.rcf` in mount order
   (falling back to the full set when it recognises neither name).
3. The world scan itself (decompress + parse, no cross-member state) ran
   serially.  It now runs on up to 4 workers, one resident member per worker,
   results reassembled in directory order so the index, logs and tests are
   bit-identical to the serial walk.  Art+cells serial: 38.5 s; parallel:
   **23.3 s** (5.74 s -> 29.02 s in the log).

And the first frame no longer waits for the world at all: `try_boot` stops
after the renderer, the shipped front-end and its pipelines, then
`boot_world` runs **on the frame after the first menu frame is presented**
(`boot_world_pending`, driven from the end of `RedrawRequested`).  The
renderer is taken/returned around it, so its body is the same code as before.

Measured cold boot after (log timeline): immersive 0.15 s, front-end ready
0.27 s, pipelines 0.59 s, **first presented frame + evidence capture 0.72 s**
(menu, not black), world pipeline 5.74 s, world scan done 29.02 s, mesh
batches 29.79 s, character 35.43 s, world ready ~35.5 s.  Menu music starts
with the front-end (`e02m02_ambient`).  `dumpsys` RSS 523 MB after a
suspend/resume cycle (the old boot peaked at 1.18 GB and was killed once).

### Two side effects found on the device and fixed

- Touches sent while the world boot blocked (29 s at the menu) were delivered
  as a burst afterwards and hit menu rows — one launch entered the game by
  itself.  `boot_world` now ends with the same 600 ms `touch_grace` the
  launcher handover uses.
- The once-per-boot offscreen evidence PNG fired on the first frame, which is
  now the menu, overwriting `gpu-world-frame.png` with a menu shot.  Logging
  and the PNG are split: `logged_first_frame` (menu-tap gate) stays on the
  first frame; `captured_world_frame` writes `gpu-world-frame.png` on the
  first **Game** frame.

### Device evidence

- `catalogs/device/block100-menu-early.png` (2712x1220, 2 s after launch):
  shipped menu, full panel, no system bars.
- `catalogs/device/block100-hud.png`: the real HUD over the world after `NEW`.
- Log: `logcat`-free tee at `/storage/emulated/0/Antigem/prototype-rs.log`.
- APK: `dist/prototype-rs.apk`, 3,031,493 B, md5
  `298596ea8ee4618145bc791972b95464` (`catalogs/block100-build.md5`),
  installed through the ADB bridge, cold start 346 ms to `LaunchState: COLD`.

### Honest limits

- The world scan is still 23.3 s and still blocks the UI thread once the menu
  is up; moving it to a worker that streams results in is the next step, not
  done here.
- A resume re-boots and returns to the menu (pre-existing): game state is not
  preserved across a pause.
- The boot movie still has no in-menu use; with the front-end present it is
  simply off.

## W. Block 101 — the shipped UI is textured (2026-12-10)

Phase 2 of the plan: the GFx movies were drawing colour-only fills.  Every
bitmap they fill with now comes from the game's own P3D texture banks, packed
once into one RGBA atlas and sampled by the same HUD pipeline that draws the
authored touch overlay (`texture * colour`, `uv == WHITE_UV` for solid
geometry).

### Where the pixels are (measured, `art.rcf`)

The movies name their bitmaps with `DefineExternalImage` (`protomainmenu__I1.dds`
…).  Those names live as `0x19000` records inside four `art\hud` P3D members:

| member | hash | size (decompressed) | images |
|---|---|---|---|
| `fe_ingame.p3d.rz` | `0x82DE68AA` | 4,907,523 B | in-game HUD |
| `fe_permanent.p3d.rz` | `0xF733D077` | 1,147,991 B | persistent HUD |
| `fe_frontend.p3d.rz` | `0x5F64914F` | 1,476,433 B | front-end |
| `fe_resourcetable.p3d.rz` | `0x4322B365` | 14,707 B | 317 `SharedImageTable` aliases |

`ui_bitmaps::parse_bank` walks every byte offset for the `0x19002` chunk inside
the `0x19006` wrapper, validates the declared length and the `DDS ` magic, and
decodes the DXT payload with the NVTT-variant header.  Aliases are resolved
before packing (`protonewpopup__I15.dds` for `protohud__I101.dds`, etc.).

### The atlas (measured, `cargo run -p prototype-render --example ui_atlas`)

```
atlas: 4096x3512 (57,540,608 B RGBA), 365 decoded / 365 found, 224 aliased,
       0 skipped, 0 failed, 32,013,120 B intermediate, 1.9-2.3 s (debug build)
unresolved aliases: 93 (leftovers for pages whose art is not in these banks)
movie image names: 360 across 24 of the 27 movies, 0 unresolved
```

That last line is the one that matters and it **supersedes the earlier
"22 protohud / 84 missing" scan**: every bitmap name the shipped movies
reference resolves to a real chunk or an alias of one.  The three movies
without external images are the font library and the two text-only overlays.

Packing is name-keyed (`ImageAtlas::pack`), two-pass shelf, 1-px replicated
border, exact 4-aligned height; `AtlasEntry::uv(x, y)` and
`ImageAtlas::sample(name, x, y)` both take **bitmap-pixel** coordinates (the
fill matrix maps stage pixels -> bitmap pixels via `Matrix::inverse_px`, scale
`0x140000` = 20 << 16).  One `Arc<ImageAtlas>` (57 MB) is shared by the menu,
the HUD and the GPU overlay.

### What it changed on screen

The block-99 menu's big light-grey panel was **not** the movie: it was shape 2
(`protomainmenu__I1.dds`, a red bracket whose interior is alpha-0) drawn as an
opaque white fill.  Textured, the panel disappears and the authentic art shows
— a red bracket with the six red rows over the live world.  First device build
then produced a **white block**: the fill matrix runs past the bitmap, and the
GPU read the atlas's neighbouring image.  `AtlasEntry::uv_clamped` (plus a
test) reproduces Flash's clipped fill by repeating the last texel.

Offline proofs, same decode the GPU uploads (`catalogs/`):

- `ui-hud-textured.png` — 142/142 images, 100 textures, 108,252 triangles,
  16 texts: the long health bar with the portrait at its left end, the six
  power-wheel wedges, the radar with its distressed ring.
- `ui-mainmenu-textured.png` — 13/13 images, 7,274 triangles, 11 texts.
- `ui-start-frame0/30/54.png` — `protostart.gfx`, 13/13 images, 25 textures,
  11,928 triangles.
- `ui-atlas.png` (4096x3512) and `ui-image-*.dds` per-image crops.
- Pixel identity against the retail reference PNGs extracted by the UE tool
  (`Saved/Import/HealthHUD/`): `protohud__IF0` vs `AlexPortraitSource.png`,
  `protohud__I10B` vs `Cap.png`, `protohud__I109` vs `LowerEdge.png`,
  `protohud__I101` vs `Scanlines.png` — mean abs diff 0.029-0.087, max 1,
  no byte off by more than 8.

### Device, measured

- Release-build atlas: **76.9 / 85.9 / 102.7 ms** to decode 365 DDS and pack
  (the 1.9-2.3 s above is the debug example).
- `hud: ui atlas 4096x3512 uploaded (589 images, 0 skipped)`; upload is a
  single write of one 57 MB texture.
- Menu over the world at 48-60 fps on the 17:01 build, **70-77 fps** on the
  22:31 build; no white panel, no atlas bleed.
- Device PNGs (ADB `screencap`, 2712x1220): `catalogs/device/block101-menu-early.png`
  (menu before the world scan), `block101-menu-world.png` (menu over the live
  world), `block101-hud.png` (the textured `protohud` after `Dev`).  The HUD
  shot shows the long health bar, the real radar city map, the power-wheel
  wedges and its icons — all sampled from the atlas, with the movie's own
  author placeholders (`EP COST`, `Tabula`, `Extract information`) still in
  the text fields, as expected at frame 0.
- **Dev row now enters the world**: the tap handler only accepted `New`, so
  the shipped `mcBtnDev` row did nothing.  Fixed (`New || Dev`).

### The menu is not the whole front-end (structural finding)

`protomainmenu.gfx` at its `stop()` frame 41 is only the red bracket, the six
row sprites and `StdOverlay` (root depths 23, 27-39).  The full-screen red
organic field and the `TITLE` mark belong to **`protostart.gfx`** (55 frames,
`0x2C` 256x256 art, `TITLE`/`SUBTITLE` placeholders filled from the text
bible at runtime).  The shipped boot order is therefore protostart → main
menu, and block 101 proves both decode and draw; wiring the page order is
the next block, not this one.

### Honest limits

- The APK built here (3,051,973 B, md5
  `b781037158dbf57da680dcde937164b8`, `catalogs/block101-build.md5`) is
  installed (`pm install -r -d` over ADB, cold start 276 ms,
  `LaunchState: COLD`) and driven to the HUD on the device; the `Dev` row now
  logs `front-end: menu button 'Dev' at (712,1093)` and switches screens.
- The block-100 `catalogs/device/block100-*.png` cited in section V are **not
  on disk** — do not re-cite them.  Block 101's are.
- On this ROM `adb shell input tap` is refused (`INJECT_EVENTS` denied to
  shell), so device taps go through the accessibility automation.  That tap
  path delivers **different coordinates than it is given** (a tap at
  `(560,661)` arrived as `(712,1093)`), so it is only usable by aiming at a
  row and checking the app's hit log, not for pixel-accurate work.
- **ANR**: `boot_world` still blocks the UI thread 25-30 s after the first
  menu frame, and Android raises "Prototype Rust isn't responding" on the
  device.  The tap that follows is swallowed by the 600 ms `touch_grace`
  burst guard.  Moving the scan to a worker is now the top device-side fix.
- Atlas entries are only checked by name; a movie that references an image
  chunk *type* the decoder does not know would land in `stats.failed` (none
  do today across 365).

## X. Block 102 — the menu stays live while the world loads (2026-12-10)

Phase 1 preparation, and the last device-side stall: block 100 put the shipped
menu on screen before the world scan, but the scan still ran on the event-loop
thread.  The menu was visible and **dead** for ~30 s, and Android raised
*"Prototype Rust isn't responding"* whenever a finger arrived.

### Where the 30 s went (measured, cold boot, block 101 APK)

| stage | wall clock | thread |
|---|---|---|
| first menu frame presented | t+0.0 s | UI |
| world pair WGSL → naga | 4.9 s | UI (frozen) |
| archive scan (`cells.rcf` + `art.rcf`) | 18.7 s | UI (frozen) |
| spawn / pair / collision / batch upload | 0.8 s | UI (frozen) |
| `alex.p3d` skinned decode | 4.7 s | UI (frozen) |
| first world frame | t+30.3 s | — |

Nothing in that list needs the window.  The scan, the pairing and the character
decode read files and return plain data; the WGSL parse needs only the
`wgpu::Device`, which is `Send + Sync` (the surface — the one piece that is
not shareable — is the only part of `Renderer` that must stay on the frame
thread).  So:

* `prototype-render`: `Renderer` now holds `Arc<wgpu::Device>` /
  `Arc<wgpu::Queue>` (`device_handle`, `queue_handle`), and
  `create_render_pipeline_with_plans` is split into
  `build_pipeline_modules` (validate + parse; device-only) and
  `create_render_pipeline_from_modules` (layouts + pipeline object).  Same
  order, same error scopes; the old entry point is the two calls in sequence.
* `prototype-android/src/world_boot.rs` (new): spawns one worker that parses the
  world pair, scans the archives, pairs the drawables, decodes the paired
  meshes and the skinned character, and sends one `WorldBootData` back.
* `app.rs`: `boot_world` is now `start_world_boot` (spawn, cheap) +
  `poll_world_boot` (once per frame) + `apply_world_boot` (the GPU half:
  pipeline object, buffers, bind groups, collision, streams).  A worker failure
  applies the EMPTY result — the honest "no world geometry" path — instead of
  hanging.  Teardown drops the job (its result is for the old boot).
* The post-boot `touch_grace` burst guard is gone: nothing queues any more, so
  it could only swallow a real tap at the moment the world appears.  Tapping
  `New`/`Dev` before the world lands now logs *"the world is still loading;
  stay on the menu"* instead of entering a HUD over nothing.

### Device, measured (release, `pm install -r`, `LaunchState: COLD`)

- `world boot: ... started on a worker (menu stays live)` at t+0.9 s.
- The menu held **119.7 / 120.4 / 120.0 / 120.1 / 120.0 / 120.1 / 120.1 / 120.0
  fps** (8 consecutive 300-frame windows) for the whole load — before this
  block the same window was a single 30 s freeze.
- `world boot: worker finished in 29.83 s (shader parse 3.59, scan 21.03,
  pairing 0.32, character 4.88)`.
- Apply (main thread) took **1.77 s**: 2858.424 → 2860.194, ending with
  `mesh batches: 105 world-space mesh(es)`, `collision: 52697 triangle(s)`,
  `member stream: attached over 3121 member(s)`, `player character: 4 skinned
  mesh(es)`.
- First world frame at t+31.6 s; world then 72-78 fps (`perf:` windows).
- Every count matches block 101 exactly (128 meshes capped, 260 cells,
  106,890 placed objects, 4,096 pairs, 96 paired meshes, 3 player batches), so
  the worker decode is the same decode.
- Device PNGs: `catalogs/device/block102-menu-3s.png` (menu at t+3 s, live,
  over the clear colour), `block102-menu-8s.png`, `block102-world-ready.png`
  (game screen after the `Dev` tap; the player and the city are drawn).

### Honest limits

- Wall clock grew 30.3 → 31.6 s: the worker competes with the 120 fps menu for
  CPU (scan 18.7 → 21.0 s).  That is the intended trade — the UI is no longer
  blocked, which is what the phone punishes.
- The 1.77 s apply is still a single main-thread stall (buffer/texture uploads
  for 128 world meshes + 96 paired + 3 player).  Under an ANR threshold but not
  free; chunking it across frames is a later optimisation, measured first.
- The scan itself is unchanged (21 s on this phone).  Speeding it up is a
  separate job from unblocking the UI.
- Tap path unchanged: `adb shell input tap` is still refused (`INJECT_EVENTS`),
  so device taps go through the accessibility automation, whose coordinates
  differ from the ones it is given; only the app's hit log is trustworthy.
- An untextured white pair of rectangles sits at the radar's lower-left in
  `protohud` frame 0 (seen in `block102-world-ready.png`).  It is the movie's
  own Video/author placeholder, present in block 101 too — not a regression,
  and not decoded yet.

### Phase 1 finding: the page text is ActionScript, not static fields

Before wiring the page stack, `catalogs`' probe (`cargo run -p prototype-render
--example gfx_probe -- <movie>`) was pointed at every candidate page.  The
pages exist and decode, but their VISIBLE text does not:

| movie | frames @ fps | `stop()` | notes (measured) |
|---|---|---|---|
| `protostart.gfx` | 55 @ 64 | 16 (`Intro`), then `Darken` 17, `Outro` 33 | 13 images, text 41 `TITLE` / 42 `MESSAGE` placeholders, `mcAutosave`, `mcNextHint`; AVM1 pool names `$PRESS_BUTTON_TO_START(_XENON)`, `mStartString`, `mcStart`/`txtLabel` (sprite 5 has **no** static EditText — the label is created at runtime) |
| `protooptions.gfx` | 3 @ 60 | 2 | 4 option rows `mcOptionBtn0..3`, `SetLabel`; pool names `$VIDEO`, `$AUDIO`, `$PAUSE_CONTROLLER`, `$OPTIONS`, `$HINT_BACK`, `$HINT_CONFIRM` |
| `protoextras.gfx` | 3 @ 60 | 2 | 6 exports, fields empty |
| `protocredits.gfx` | 3 @ 60 | 2 | 10 texts, 3 images, 8 exports |
| `protoselectdifficulty.gfx` | 3 @ 60 | 2 | placeholder literals `hide me!`, `feButtonHint` |
| `protolegalscreen.gfx` | 272 @ 60 | 153 | `$LEGALTEXTRADICAL`; typewriter (`StdTypeWriter`) |
| `protopopup.gfx` | 2 @ 60 | 1 | 11 images, 3 texts |

So a page stack that just draws these movies shows **empty fields**: the
strings are assigned at runtime by the movies' own AVM1 (`_global.TextBible
.GetString` → `SetMember`/`SetLabel`), and the key→field mapping lives in the
bytecode, not in the constant pool.  Assigning keys to fields by guesswork
would be invention; the honest unlock is a small AVM1 interpreter for the
subset these pages use (`ConstantPool`, `GetVariable/GetMember`, `SetMember`,
`CallFunction`, `GotoFrame/GotoLabel`, `Stop`, `If`).  That is the next block;
protostart is deliberately **not** made the first screen until its start hint
can be produced by the movie's own code instead of a synthesized label.

Tooling added: `crates/prototype-render/examples/gfx_probe.rs` (structure,
stop frame, labels, texts, images, root display lists, named placement search)
and `crates/prototype-android/examples/textbible_keys.rs` (bible key search).

### The AVM1 subset, measured (`crates/prototype-gfx/examples/avm1_census.rs`)

`cargo run -p prototype-gfx --example avm1_census -- \
 crates/prototype-p3d/tests/fixtures` walks every `DoAction` (12),
`DoInitAction` (59) and every `DefineSprite` (39) tag stream in the 27 shipped
movies:

- **694 action streams, 349,797 B, 51 distinct opcodes.**
- 20 opcodes carry nearly all of it: `Push` 22,557, `GetMember` 8,807,
  `Pop` 4,726, `GetVariable` 4,629, `CallMethod` 3,680, `SetMember` 2,400,
  `Not` 2,282, `If` 2,155, `StoreRegister` 1,257, `DefineFunction2` 1,052,
  `Jump` 968, `Equals2` 782, `End` 694, `CallFunction` 522, `Return` 464,
  `Stop` 424, `SetVariable` 385, `DefineLocal` 358, `PushDuplicate` 352,
  `Add2` 346.  Then `Subtract` 322, `Less2` 308, `StrictEquals` 297,
  `DefineFunction` 293, `InitObject` 207, `Increment` 174, `NewObject` 142,
  `ConstantPool` 134, `Greater` 124, `Divide` 115 and single digits after that.
- The tail names only what is certain in classic AVM1; four codes stay hex
  (`0x2B`, `0x2C`, `0x8C`, others) until a page actually needs them.
- Per movie: `protostart.gfx` 14 streams / 11,888 B / 1,835 ops,
  `protomainmenu.gfx` 10 / 8,790 / 1,473, `protohud.gfx` 295 / 42,964 /
  7,887 (the HUD is AVM1-driven too), `protooptions.gfx` 5 / 3,272 / 512.

That is the interpreter's job list, measured rather than guessed: a stack VM
over ~20 opcodes plus the host objects the pools name (`TextBible`,
`gStorage`, `fe_*`, `mWidgets`, `SetLabel`, `mScreenName`).  Nothing in the
census executes anything — it is evidence for the next block, not a claim that
the pages already show their real text.

## XI. Block 103 — the ambient Bink behind the front-end (2026-12-11)

Phase 1's biggest missing layer is not `.gfx` art.  The decompiled engine
(`re/arefaris/src/code/proto/frontendstate.cpp`,
`proto::FrontEndState::PlayAmbientMovie`) plays two Bink movies behind the
Scaleform screens:

```text
movies\fe_ambientMovie_start.bik   13,275,304 B   612 frames @ 29.97   20.4 s, plays once
movies\fe_ambientMovie_1.bik       58,061,816 B  1808 frames @ 29.97   60.3 s, loops
```

Both are in the user's `movies.rcf` (hashes `0x5F4F0178` / `0xEC21BDE7`), and
the decoded loop frame is unmistakably the shipped menu background: the left
code column, the two red gauge columns on the right, the glitch bands and the
silhouette.  The menu's own `.gfx` only contributes one 256×512 bitmap plus
text — blocks 101/102 were drawing text rows over black because this movie was
missing.

### What was built

- `prototype-android/src/ambient.rs` — `AmbientWorker`: one 8 MB-stack thread
  opens `start` once (then `loop` forever) through the existing
  `MoviePlayerState`, publishes the newest RGBA frame under a mutex with a
  generation counter, and pauses (`set_active(false)`) whenever the game screen
  owns the frame.  A missing archive is non-fatal (the old flat background).
- `prototype-render/src/video_quad.rs::VIDEO_QUAD_RECT_WGSL` — a fitted
  variant of the fullscreen movie quad: the texture/sampler stay in group 0
  (the boot/NIS bind groups are untouched), the stage rect rides in a group-1
  `vec4f` uniform.
- `Renderer::render_video_with_hud` — one pass: fitted ambient quad, then the
  GFx/touch vertex buffer.  `render_frame_selected_hud` is unchanged for every
  other screen.
- `app.rs`: fields `ambient` / `ambient_gpu` / `ambient_generation`; spawn in
  `try_boot`; the UI thread polls the generation and uploads only when it moved;
  resize rewrites the rect; `teardown` joins the worker.

The movie is fitted with `gfx_ui::fit_stage` — the same rule as the menu — so
on the 2712×1220 panel it is pillarboxed exactly like the button rows.  A
test pins the correspondence (`ambient_rect_matches_the_stage_fit`).

### Measured on the phone (examples/ambient_probe.rs, release)

| fact | measured |
|---|---|
| loop header | 1280×720, 1808 frames, fps 10000000/333667 = 29.970, **0 audio channels** |
| decode cost | **14.56 ms/frame** busy, 30.1 fps sustainable over 90 frames |
| frame bytes | 3,686,400 B RGBA (uploaded at ≤30 Hz) |

14.6 ms/frame is why the decode is on a worker: it would eat a fifth of a
60 fps frame budget and jitter the UI thread.  The upload is the only UI-side
cost and is skipped when the generation did not move.

### Device, measured (release APK, Package Installer UI)

APK `apk103/prototype-rs-block103.apk`, 3,072,453 B, md5
`a0c8e3e7e7edb375f927fc7918467dd5`.  Evidence (MCP screenshots, saved):

- `rust/catalogs/device/block103-menu-start.jpg` — the start movie's PROTOTYPE
  logo with the six real rows drawn over it.
- `rust/catalogs/device/block103-menu-loop.jpg` — the loop movie (silhouette,
  red bands, code column, gauges) behind the same rows.
- `rust/catalogs/device/block103-game-hud.jpg` — after the world boot, the
  game screen still draws the shipped HUD; the switch menu→game still works.

No fps figure is claimed for this block: ADB shell is disconnected (no Wi-Fi)
and logcat is unreadable without it, so the device numbers above are decode
cost and the probe's throughput, not the presented frame rate.

### What the ambient does NOT explain (measured, `sprite_scan`)

The reference main menu has a thin frame, corner dots, a left bracket with
scale numbers, the `MAIN MENU` header and a `CONFIRM` hint.  The decoded Bink
frame has **none** of them (`catalogs/ambient-frame.png`).  They live in
`protomainmenu.gfx`'s `mcOverlay` (character 5, 157 frames, stopped on frame
0 in the file): horizontal box liners at the full width, four `mcHint1..4`
text sprites and `mcScreenName` → `txtBox` at root (187.6, 176.1).  The root
timeline itself stops at frame 41 and holds — its later frames (42+) add
pulsing backgrounds and the corner pieces, which is why holding at 41 matters.

The overlay's text fields ship empty; retail ActionScript fills them
(`$MAIN_MENU`, hints) and advances the overlay.  So the next block is still the
AVM1 subset (or, until it exists, a page model that sets those fields and
starts the overlay — but the mapping must come from the bytecode, not a guess).
New tool: `crates/prototype-render/examples/sprite_scan.rs` walks one sprite's
own frames and prints objects/text/bitmaps (used for the numbers above).

### Honest limits

- The movie plays under the *main menu* from launch; retail plays the legal
  screen and `protostart` first (`PRESS ENTER`).  That ordering is Phase 1's
  page stack, not this block.
- The worker allocates a 3.7 MB `Vec` per published frame (~110 MB/s of
  short-lived allocations).  It is bounded and measured, but a double buffer
  is the obvious refinement.
- The loop movie is 60.3 s; a long menu session proves the restart path only
  if left open that long, which this block did not do.

## Block 104 — the gamepad, and a menu that names itself

The invisible half-screen touch zones are gone.  Gameplay touch input is now
only the drawn controls (`hud::build_gamepad`), and every other touch is
ignored:

- Two sticks, radius `min(w,h)*0.13` clamped 70–175 px, centres at
  `(0.16w, 0.76h)` and `(0.84w, 0.76h)`.  Each is a dark disc, a black halo,
  an amber rim (`rim_w = max(4, 0.06r)`) and an amber knob; the knob's travel
  stops at the rim.  Contrast was measured against the bright tactical map and
  pale concrete: the opaque halo + scaled rim are what keep the control
  visible there, not the disc alpha.
- Two icon chips top-centre: three bars = pad show/hide, two bars = pause.
  `gamepad_hit` returns `Chip`/`Menu`/`Move`/`Look`; a corner tap is inert.
- The same vertex list is rasterised offline by
  `crates/prototype-render/examples/gamepad_preview.rs`, so contrast is judged
  without an APK (`catalogs/device/block104-gamepad.png`).

The menu now carries the strings retail ActionScript writes:

- `mcScreenName.txtBox` = `MAIN MENU` (bible key `MAIN_MENU`, `<p align=left>`),
  keyed by **placement name at any depth** because `mcScreenName` lives inside
  `mcOverlay` (`gfx_ui::set_placement_label`).  Row labels are keyed the same
  way (`mcBtnNew` → `[NEW]` when selected, `NEW` otherwise).
- The selected row is bracketed **and amber `#ffae2e`**, matching the reference
  `[CONTINUE]` / `[HARD]` screenshots, not the red used by unselected rows.
- A menu tap is two-stage: the first tap moves the cursor, the second activates;
  a single tap can no longer drop into the world.  `menu_cache` is dropped on
  selection so the drawn frame and the hit rectangles cannot disagree.
- The ambient layer starts at frame 240 of `fe_ambientMovie_1.bik` (logo gone,
  code-column/smoky-figure artwork present); `MoviePlayerState::seek_to`
  decodes-and-discards to the frame and re-anchors the playback clock.

**Measured.**  Offline: menu frame 41 + `mcOverlay` 0 at 1280×720 draws the
header, six rows and the amber selection (`block104-menu-amber.png`, 1 bitmap
shape, 11 texts, 4,012 triangles).  Device (release APK
`apk104e/prototype-rs-block104e.apk`, 3,076,549 B, md5
`85ebcfb5b594c67cf0bbccab6bd27ab1`): `MAIN MENU` + `[NEW]` hold on the dark
ambient; first tap selects, second enters the world; the pad is legible over
the tactical map and concrete; the chip hides/shows it; the pause chip returns
to the menu; corner taps do nothing.  Tests: `prototype-render --lib hud` 14,
`prototype-android --lib frontend` 4, all green.  No fps number is claimed:
ADB was disconnected again during this block, so logcat was unreadable.

**Still missing.**  OPTIONS/EXTRAS/QUIT/CONTINUE pages are log-only; the
loading screen is not wired; `CONFIRM` (overlay hint) cannot be set per slot
because `mcHint1..4` share one `DefineEditText` (id 32772).  The frame border
with corner dots is not in `protomainmenu` (frame 41 or `mcOverlay` 0–156), not
in `stdframe.gfx` (renders black) and not in the ambient at frame 240/600, so
its source is unknown and nothing was invented for it.  The in-game HUD still
draws frame 0 of `protohud.gfx`; the retail HUD's ability wheel, event panels
and map overlays are runtime states (the reference gameplay screenshot shows
them hidden), so matching that is HUD state work, not an atlas fix.

## Block 105 — the dev menu is real, and the HUD shows what retail shows

Status date: 2026-12-11 (block 105).  No APK install is claimed yet in this
section: the build is produced from the tree at `prototype-rs-685`, and the
device lines are filled in only after Package Installer finishes.

### What changed

- **HUD idle preset.**  `frontend::HudPreset::{Idle, All}` and
  `HUD_IDLE_VISIBLE = ["healthHUD", "minimapHUD", "awarenessHUD",
  "perceptionHUD"]`.  `Idle` is applied at load; it hides every root placement
  of `protohud.gfx` except the four the retail gameplay screenshot shows, and
  keeps the minimap `map` sprite hidden (its design-time 683×1364 placement
  needs the mask + feed that do not exist yet).  `All` draws the file as-is
  for inspection.
- **Colour transforms accumulate.**  `movie::ColorTransform::compose` is now
  used by both `gfx_ui::draw_list` and `canvas::draw_list`, so an invisible
  parent (CXFORM alpha 0) hides its children — that is the reason "maps and
  other menu items" used to roam the gameplay frame: the HUD's state art was
  drawn because only the child transform was applied.
- **ClipDepth masks.**  `prototype-gfx/src/clip.rs` (rect Sutherland–Hodgman,
  UV-preserving) + `bounds::character_bounds`, used by both renderers.  A
  `ClipDepth` object is a stencil: it is never painted and its rectangle nests
  with the enclosing one.
- **The authored DEV MENU is drawn on device.**  `prototype_render::ui`'s
  shell was previously only reachable from the demo binaries; the app now
  builds it into the same `HudVertex` buffer as the touch overlay and
  hit-tests the layout it actually drew.  It carries four port tools, each of
  which runs a real code path and logs what it measured:
  `OPEN WORLD TEST` (enters the world through the normal streaming path),
  `HUD SET: IDLE/ALL` (re-applies the preset and forces a HUD repack),
  `CUTSCENE TEST` (cycles the shipped `NIS_Player` patches through
  `App::play_nis`, the same mix/FMV path a mission uses), and
  `LOG GFX MEASUREMENTS` (frame triangles/texts/rects + atlas size + HUD
  vertex count).  It is labelled port tooling because **there is no dev-menu
  movie in `art.rcf`** (measured: no `devmenu.gfx` member; `protomainmenu.gfx`
  carries the literal `DEV MENU` string for its sixth row, as the reference
  screenshot shows).
- **Measured import tables for the shipped pages** (raw parse, before
  linking):
  - `protooptions.gfx` — `local 5 <- OptionButtons from protooptionsoverlay.swf`
    (owns 1 shape, 2 sprites); root `mcOptionButtons` is that import.
  - `protoselectdifficulty.gfx` — `BodyFont`, `StaticTransition`,
    `StdOverlay`, `protoButton` (owns 2 shapes, 11 sprites); `mcButtons`
    (sprite 14) carries `mcButton0..5`.
  - `protoextras.gfx` — `protoButton` (local 13) + `StdOverlay` (14).
  - `protocredits.gfx` — `AlienwareLogo`, `DynamicMovie`, `protoButton`,
    `StdTypeWriter`, `StaticTransition`, `StdOverlay`.
  The single biggest fidelity bug found while measuring: the raw `protohud.gfx`
  draws **100 triangles**, the linked one **93,660** (`buttonhintHUD` alone
  contributes 89,064, `epHUD` 4,496).  Offline HUD proofs must link imports or
  they test a build the game never runs; `canvas`'s HUD test was updated to
  link and now asserts `triangles > 10,000`.

### Measured

- `prototype-gfx` lib: 46 tests green (was 45 + 1 failing raw-HUD test).
- `prototype-render` lib: 167 tests green, including two new ones for the dev
  page (`dev_page_exposes_the_port_tools`,
  `the_root_page_reaches_the_dev_menu`) and one for the shell's
  open-before-first-frame tap (`a_tap_before_the_first_panel_frame_does_not_close_it`).
- `crates/prototype-android/examples/dev_panel.rs` rasterises the identical
  `build_ui` output: DEV page 9,906 verts / 5 buttons / panel
  `[315,109,965,611]` at 1280×720 and `[676,184,1776,1036]` at 2452×1220
  (`ui/dev/dev-panel-dev-*.png`).
- `prototype-android --lib --features winit-app`: 175 passed, 1 ignored.  The
  retail-art test now asserts the idle preset positively (the four visible
  roots have rectangles; `powersHUD`/`epHUD`/`managedPopupHUD`/`map` do not)
  and that `All` draws the state panels' text (>10 fields vs 0).
- APK: `apk105/prototype-rs-block105.apk`, 3,097,029 B, md5
  `7fc06d4b409173406c9b63d77ffc0621`, signed v2/v3, arm64-v8a only.  Install
  is by hand (ZArchiver → Package Installer); `adb devices` was empty and
  `android_install_apk` refuses without ADB, so no device line is claimed here
  yet.

### Still open (honest gaps)

- OPTIONS / EXTRAS / CONTINUE / QUIT still log-only.  Drawing the shipped page
  needs two things this build does not do: resolve a page's `ImportAssets2`
  siblings on demand from `art.rcf` (`protooptionsoverlay.gfx`,
  `protostatictransition.gfx`, …) and run AVM1, because every page stops its
  row container on frame 0 of a 32/38-frame reveal (difficulty's container
  settles at frame 24: 4,250 → 7,886 triangles).
- The dev tools have no on-device proof line yet (install pending).

## Block 106 — the SHIPPED dev menu (`protodevmenu.gfx`), not a shell (2026-12-12)

### What was found

Block 105's claim that "no dev-menu movie exists in `art.rcf`" was wrong.
The retail developer menu is **`art\hud\protodevmenu.gfx`, 27,297 B**, in the
user's own `art.rcf`.  Its AVM1 (`re/tools/gfx_actions.py`, dump at
`/data/user/0/ai.antigem/files/usr/tmp/opencode/devmenu.actions2.txt`) is the
whole flow:

- `Initialize01` hides `mcBtnMission`, `mcBtnLocation`, `mcMissionList`,
  `mcLocationList`, sets `isListBoxOn=false` and calls
  `fe_StopAmbientMovie`.
- `Initialize02` fills `MissionNameArray[i] = fe_GetMissionName(i)` and
  `LocationNameArray[i] = fe_GetLocationName(i)` for
  `i < fe_GetNumMissions()`, initialises both `protolist` instances with
  `(false, 35, 14, count, protoListButton, protolist, SCROLLSTYLE_FREE, 7)`,
  and selects row 0.
- `SELECT MISSION` / `SELECT LOCATION` call `GotoMissionSelect` /
  `GotoLocationSelect` -> `UpdateListBox` (list visible, selection 0,
  `isListBoxOn=true`).
- `OnMissionSelect` starts the game **only for `SL_MISSION`**, through
  `fe_PrepareGameDevSelect(0.0, index)` + `fe_StartGame()`.  The LOCATION
  list is display-only.
- `B` with the list open closes it; `B` with it closed exits the screen.

The visible rows are instances of the imported `protoListButton` component
(the movie's own `mcBtnMission` character, #6, 2 frames: 0 normal, 1
highlight) and the arrows come from `protolist.gfx` (`mcUpArrow`,
`mcDownArrow`, char 32799).  The mission registry comes from the same
`scripts.rcf` mission chunk the engine already runs: **70 missions** in
registration order, first 14
`Infected_Test, Millitary_Test, MissionPackage_Test, NIS_Test, PropTest_1,
PropTest_10, PropTest_2..9`, all in `manhattan` — exactly screenshot 3.

### What was built

- `frontend.rs` loads `protodevmenu.gfx` through the same `GfxScreen` path as
  the main menu (real `ImportAssets2` linking, 13 shapes / 21 sprites / 9
  images), hides both lists per `Initialize01`, reads the row and arrow
  characters from the movie's own placements, and runs `dev_refresh` — the
  hand-applied equivalent of `Initialize02` + `UpdateListBox`: buttons in
  frame 0/1 with `SELECT MISSION` / `SELECT LOCATION`, up to 14 overlay row
  instances at `x = 780.3 / 812.1`, `y = 116.8 + 35·i`, frame 1 on the
  selected row, per-row labels in `#ffa448` (normal) / `#ffff99` (selected),
  and the two arrows.
- `DevState` mirrors the script's `selectedList` / `isListBoxOn` / the two
  list selections and window tops; `dev_toggle_list`, `dev_close_list`,
  `dev_move`, `dev_tap_row`, `dev_top` implement the list's behaviour.
- `app.rs` has `Screen::Dev`: the row/button/arrow rectangles from the drawn
  frame are the hit targets (`gfx_ui::hit_rect`, narrowest placement wins),
  the whole screen is cached under `DevState`, a mission row starts
  `enter_game()` + the mission's music cue, a location row only moves the
  selection, and a tap outside the list closes it then returns to the menu
  (Escape does the same).
- The highlight bar: frame 1's bar shape is a flat 4×4 black texture that
  gets its red only from the placement CXFORM `add = +200` with
  `_alpha` 0, which the retail component's ActionScript fades in.  There is
  no AVM1 here, so the loaded movie is adjusted in two documented ways: the
  settled alpha baked to 90/256 (the ≈#4e0b05 bar over ≈#0c0000 measured in
  the screenshots), and that flat fill becomes an equivalent solid because
  this port's packed path modulates texture by colour and cannot carry ADD
  over black.  Nothing else in the movie is touched.

### Measured

- Offline `devmenu_preview` (frame 0 + 16 overlays) rasterises the three
  states with the real atlas: mission list 26,992 triangles / 16 texts / 22
  rects; location 26,494; closed screen 3,808 triangles / 2 texts.
  Rectangles match the retail screenshots to <1.5 px:
  row0 `473.0..1090.9 × 101.8..131.8`, pitch 35.0, location row0
  `504.8..1122.6`, buttons `75.4..693.5 × 139.3..169.3` and
  `182.3..212.3`, arrows centred `y 76.8 / 611.8`.
- `prototype-android --lib --features winit-app`: **176 passed, 1 ignored**
  (new: `the_retail_dev_menu_draws_the_registry_rows`).
- `prototype-render --lib`: **168 passed** (new:
  `hit_rect_prefers_the_smallest_placement`).
- APK `apk106/prototype-rs-block106.apk`, 3,154,373 B, md5
  `284e2aba77dd0fef48e6a8e3b9727f2c`, signed v2/v3, arm64-v8a.

## Block 107 — dev-menu taps land on the button, and the front-end fills the phone (2026-12-12)

### Two defects found on the device (both measured, both fixed)

1. **`SELECT MISSION` closed the screen.**  The button is an imported
   `protoListButton` sprite, and its text is a *separate named placement*
   (`txtLabel`, mirrored as `mcLabel`: `[433.2,252.5,545.7,277.4]` on the
   2712x1220 surface).  `gfx_ui::hit_rect` returns the narrowest placement,
   so a finger on the visible label returned `txtLabel`, the `Screen::Dev`
   match fell to the "tap outside" arm and left the screen — while a tap on
   the bar beside the text opened the list.  This is exactly what the user
   reported ("when I tap on it the things actually show up").
   `frontend::dev_hit` now considers only the placements the screen acts on
   (attached rows first, then arrows, then `mcBtnMission`/`mcBtnLocation`)
   and returns `None` everywhere else, so the label, the bar and the row
   text are all the same target.  A regression test pins the synthetic
   label over the bar.
2. **Pillarbox pillars on a 2.22:1 panel.**  The 1280x720 GFx stage fits by
   height, leaving 271 px bars either side; the ambient movie was fitted to
   the same rect, so the bars were pure black and the front-end looked
   windowed.  The ambient now uses `covering_stage_rect` (scale to
   *cover*, crop the movie's own top/bottom) while the interactive stage
   keeps `fit_stage`; the background is continuous edge to edge with no
   distortion of the shipped UI.  On a 16:9 panel the rect is exactly
   full-screen; a portrait panel crops the sides instead.

### Device verification (block-107 APK, cold start)

- main menu → Dev row → `SELECT MISSION` tapped **on the label text**
  (500,260) → `dev tap (500,260) -> Some("mcBtnMission")`, list open.
- 14 rows `Infected_Test … PropTest_9`, bars/geometry unchanged; the
  `SELECT LOCATION` list shows 14 × `manhattan` at its +31.8 px offset.
- row tap twice: `dev tap (1255,829) -> Some("devRow11")` (still loading,
  logged `world still loading; stay`), then after the world worker
  finished a tap on `PropTest_10` started the mission — world, HUD and
  gamepad running from the dev screen.
- main menu and dev screen now render edge to edge over the covering
  ambient.

### Measured

- `prototype-android --lib --features winit-app`: **177 passed, 1 ignored**
  (new `dev_hit_ignores_the_button_label_and_prefers_rows`;
  `ambient_rect_covers_the_panel` replaces the old stage-fit test).
- APK `apk106/prototype-rs-block106.apk`, 3,154,373 B, md5
  `bdf9767f3c12334418cc68f2167e1380`, signed v2/v3, arm64-v8a.
- `fitted_stage_rect` deleted: no callers left after the ambient change.

### Honest limits

- The dev bar is still the baked settled highlight (alpha 90/256, solid
  fill substitution); the retail sweep/gradient animation is ActionScript,
  and there is still no AVM1.
- Covering the ambient crops ~13 % of the movie's height on this panel;
  that is background art only, never a hit target.
