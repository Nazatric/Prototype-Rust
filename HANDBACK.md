# Block 685 handback — prototype-rs

Date: 2026-12-09 (blocks 96-99).  This is the concise handback; the
canonical detail is `PROGRESS.md` (§Q-R-S-T) and `MEMORY.md`, with raw
evidence in `catalogs/`.

## Block 96-99 headline — the shipped UI, its real labels, and the UE-port review

- **M1 is the game's own UI now.**  `prototype-gfx` decodes the retail GFx
  movies; `gfx_ui` converts a movie frame to NDC triangles through the same
  `HudVertex` pipeline as the touch overlay; `frontend` streams the members
  out of the user's own `art.rcf` by name hash.  `protomainmenu.gfx` stops on
  its own `stop()` at frame 41, which is why the menu holds instead of showing
  the transition overlay.
- **Real labels (block 99).**  `art\hud\fe_textbible.p3d.rz` is decoded
  (`prototype_p3d::textbible`, 4 languages x 3,127 keys,
  `re/analysis/textbible.tsv`).  The six rows read
  `NEW / CONTINUE / OPTIONS / EXTRAS / QUIT / DEV MENU` — the `Default`
  placeholder is gone.  Proof: `catalogs/ui-protomainmenu-frame41.png`.
- **HUD is cheap (block 98).**  Packed once per surface size and uploaded as
  one raw slice: 325,806 vertices, `58.1/57.9/57.8 fps` over 300 frames with
  HUD + world + touch.  `prototype-rs-block98.apk` (versionCode 24 / 0.3.3,
  md5 `e3007b2f60d73f48b16532e99eabc5e0`).
- **Still an artifact:** the HUD mission title (`TitleFont`, 22 px) tessellates
  into thousands of overlapping slivers — measured 11,358 triangles for the
  string `TITLE`, and `TitleFont` `T` decodes as 4 overlapping rings where
  `BodyFont` `T` is 1 ring with 8 points.  The fonts' glyph shape records are
  being split at style changes.  The text is drawn, it is just ragged; that is
  the next UI block.
- **UE 5.9 port reviewed** (4.2 GB of ~28 GB): `re/external/ue-port/ANALYSIS.md`
  plus four survey notes.  It is a from-observation Unreal reimplementation —
  a numeric oracle, not DLL evidence and not usable as shipped UI.  What we
  take now: the label set; M2: MCL2 collision + BC3 normal convention; M3+:
  locomotion/gait/climb numbers and the 6-clip gait budget.

## Block 93 headline — the real city renders, textured

The world draws the **real merged city geometry** from `art.rcf`, not the
UV-less proxy shell.  The fix is a proven vertex-declaration correction:
the `0x16`/`0x17` vertex families carry an 8-byte slot at offset 16, so
their UVs start at 24/32/40, not 16/24.  Decoding went from 19,383 to
**33,071 meshes** and from 251 to **2** errors; the merged
`mergedDrawableRoot` city was previously rejected outright.

- Current APK: `dist/prototype-rs.apk`, 2.8 MB, md5
  `eee6cf2536afa5c0427fcd40d48932cc` (versionCode 18 / 0.2.7), also at
  `/storage/emulated/0/Antigem/prototype-rs-block93i.apk` (93e–93h builds
  kept alongside).
- **The player is visible and animated** (block 93e): the shipped VS treats
  `c0..c3` as the WVP and `c4..c7` as the world matrix, so a transformed
  drawable needs `VP·model` in `c0..c3`; the old upload put plain VP there
  and drew Alex at the skeleton origin ~1000 m away.
- **Locomotion state machine** (93f/g): two real tracks decoded —
  `alex_loco_run_n` and the standing loop `alex_amb_stand` (65 f @ 30 fps) —
  switched by actual displacement/stick magnitude with a 0.22 s per-vertex
  crossfade; steady states skin once (93g recovered 6–10 fps).
- **Visible touch HUD** (93h): authored rings/discs drawn over the world pass
  (alpha blend, no depth) — resting move/look rings and a knob while the stick
  is held.  A launcher-tap handover had left the stick engaged; focus
  loss/occlusion and teardown now clear it (93i).
- Device: 219 world batches, 114 streamed meshes; offscreen frame
  `catalogs/device/gpu-world-frame.png` md5
  `49f909519ba475f3dccd8c0c3f132a47` (93g), 10,934 colours — textured
  street, facades, pavement, park, and Alex standing on the sidewalk; live
  surface matches.  `perf:` **57–61 fps** over 300-frame windows on the
  Mali-G720 MC7 (debug build).  Boot ~70 s (43 s is the
  660 MB world-index decompress).
- Handback archive: `/storage/emulated/0/Antigem/prototype-rs-block93-handback.tar.gz`
  (61,371,913 B, md5 `f8ae7b4a28f902f9da700b52ab7fc37e`, sha256
  `0b713bd79478ba7d3e27671548fca845bc011d8c2016e657faa3ca9958cac1d0`);
  the untouched original `prototype-rs.tar.gz` keeps md5
  `3b840234d295a764a85b14fdda9acbe2`.  `dist/prototype-rs.apk` inside the
  archive is the 93i build, md5 `eee6cf2536afa5c0427fcd40d48932cc`.
- Host: `prototype-p3d` 90/90, `prototype-render` 148/148,
  `prototype-android --features winit-app` 169 passed / 1 ignored,
  `prototype-refl` 44/44; whole workspace 959 passed / 0 failed
  (`catalogs/workspace-tests-block94.log`).
- The authored world tail (`simple_shaded_fs`/`simple_shaded_vs`) keeps
  every binding and constant row of the translated DLL stage; it replaces
  only the final colour write, adds a planar-UV fallback for UV-less
  meshes (gated per batch by `b2.x`) and a Repeat sampler.

Still missing: animation state machine/blending, IK, cutscene playback,
root motion, shadows, sky/fog, a pinned spawn, and the truck's sub-mesh
container (the 2 remaining decode errors).  UV-less shells without a
material render neutral grey.

## Delivered

- Source workspace: this directory (block-685 tarball + this cycle's fixes).
- Signed loader-style APK: `dist/prototype-rs.apk`
  (2,867,653 B, md5 `151bc6acb662ab9fafb5131a1a25b487`,
  sha256 `cb7cb43442934cd953b6e130136519cf075cc3b4dd4279d20137021e8b311243`),
  also copied to `/storage/emulated/0/Antigem/prototype-rs-block89.apk`
  (the block-88 APK remains alongside for comparison).
  It bundles **no game assets**; the installed build prefers the user's
  files in `/storage/emulated/0/Antigem`, then
  `/storage/emulated/0/Prototype Rust`.
  The older top-level `/storage/emulated/0/Antigem/prototype-rs.apk`
  (md5 `56a395bc111aeab99e4b049ab66c794b`) is a **previous build** — install
  the `block685` copy, not that one.
- Host test evidence: `catalogs/workspace-tests-block89.log`
  (898 passed / 0 failed, 1 ignored real-archive test, `EXIT:0`);
  `catalogs/android-winit-tests-block89.log` adds the `winit-app`
  app-level tests (170 passed / 0 failed / 1 ignored).  The earlier
  `catalogs/workspace-tests-block88.log` (895/895) and
  `catalogs/workspace-tests-block686.log` (873/873) are preserved.
- Device evidence: `/storage/emulated/0/Antigem/prototype-rs.log`.
- Handback archive:
  `/storage/emulated/0/Antigem/prototype-rs-block89-handback.tar.gz`
  (distinct from the untouched original `prototype-rs.tar.gz`, md5
  `3b840234d295a764a85b14fdda9acbe2`; excludes `target/` and any Ghidra
  project).  Its exact size/md5/sha256 are recorded **outside** the archive
  in `/storage/emulated/0/Antigem/prototype-rs-block89-handback.md5` (an
  archive cannot contain its own hash).

## Queue status

| item | state | evidence |
|---|---|---|
| A1 engine RTTI / class layout | hierarchy + runtime layouts + Skeleton loader chunk map verified | `catalogs/engine-rtti.tsv`, `catalogs/engine-class-layouts.txt` (class sizes 0x60/0x60/0x40; ctor/dtor/loader offsets; 0x23001/2/3 byte layouts; 0x121xxx animation map) |
| A2 launcher | done | PROGRESS §A |
| B archives / formats | done | per-archive TSVs in `catalogs/` |
| B2 P3D chunk census | done | `catalogs/art-top-chunks.tsv` (2,219 members); 0x23000 resolved as `Skeleton@pure3d`, real Alex fixture 67 joints + 13 partitions + 4 targets |
| B3 audio census | done | `catalogs/00audio-clips.tsv`, `01audio-clips.tsv`; 0 errors |
| Bink video + audio | done (decode) | 48 boot frames; full 14.16 s Bink audio decode |
| C D1 GFX/font | done (host) | 7,707 glyphs, 0 outline errors; `render-text` PNG |
| D3 NIS takes | done | `catalogs/art-nis.tsv`, `catalogs/nis-takes/` |
| D4 save container | container + inner table decoded | 31 tests; real slot-A/B + profile CRC verified; 20-byte preamble + pool + keyed entries; engine UID hash proven; 44/260 slot and 122/123 profile keys named |
| REA MCP | fixed | `catalogs/rea-handshake.txt` |
| CI YAML | valid, not run on GitHub | PROGRESS §H |

## Test result

```
cargo test --workspace
  -> 959 passed, 0 failed, 1 ignored (ignored = real-art.rcf load test,
     run separately and passing), 382 suites
  EXIT:0  (catalogs/workspace-tests-block94.log)
cargo test -p prototype-android --features winit-app
  -> 170 passed, 0 failed, 1 ignored  (catalogs/android-winit-tests-block89.log)
```

The 959 count is block 94: `prototype-p3d` 90, `prototype-render` 148 (the
block-94 UI shell adds 9), `prototype-refl` 44, `prototype-android` 169 with
`winit-app` (1 ignored), plus the other crates.  The earlier 950-run at block
93 and the 898/898 run at block 89 are preserved as
`catalogs/workspace-tests-block93.log` and `...-block89.log`.

Block 88 added 13 animation-decoder tests, a real skeleton+track+source
re-skin test that proves vertices move between frames, and four asset-folder
selection tests.  Block 89 adds the Y-up NDC regression test and two
analog-stick movement tests.  The ignored `real_alex_member_loads_from_art_rcf` passes
when run with `--ignored` against `/storage/emulated/0/Antigem/art.rcf`
(634/634 tracks decode; `alex_loco_run_n` selected; body/head textures
resolve).  The 344 `prototype-demo` block binaries contain no `#[test]`
functions, so they are not test targets.

## What actually runs on the phone

- 11-archive boot scan, 260 cells, 107,036 placed objects, 81,040
  world-space spawners (capped at 8,192), 96 paired world drawables.
- Boot movie `0x17a2ee41` (1280x582, 48 frames) decoded/presented from
  `movies.rcf`, then the wgpu world pass takes over; `RedrawRequested`
  fires under `ControlFlow::Poll`.
- Visible result is a sparse lit close-up near the origin, **not** a city
  and **not** a playable game.  Fresh accessibility-driven launch
  (2026-12-03 15:00) reconfirmed the asset folder
  `/storage/emulated/0/Antigem`, 48/48 boot frames, then the world frame
  (`catalogs/device/world-render.jpg`).

## New this cycle

- Streaming world scan (no whole-archive RAM load); on-device boot no
  longer OOM-kills.
- `ControlFlow::Poll`, movie-skip guard, panic hook, fixed wgpu backends,
  vertex locations, texture strides, index alignment.
- Real GFX text path: `render-text` → `catalogs/fonts/prototype-body-text.png`
  (13/13 glyphs, 17,626 covered pixels, independently PNG-verified).
- Full Bink audio decode (track 0: 354 blocks, 679,680 samples/channel,
  98.89% non-zero); `UInt32` bank property added so all 22 `Physics`
  patches in `01audio` member `b2cf0cb6` decode.
- REA `resultType` fix on every result leaving the proxy; a real
  `tools/call rea_tools` now returns 274 tools with `resultType: complete`.
  OpenCode also requires `ttlMs`/`cacheScope` on `tools/list`, so the proxy
  now fills `ttlMs: 0`, `cacheScope: "private"`.  OpenCode's own MCP page
  shows `rea` **Connected** (`catalogs/device/opencode-rea-connected.jpg`),
  the log records `mcp connected server=rea tools=4`
  (`catalogs/device/opencode-rea-connected.log`), and the agent can call
  `rea_tools` (Android group verified).
- B2 resolved: the 0x23000 “Material” is the `Skeleton@pure3d` class used
  as a 3-state pose table.  `skin::decode_skeleton` now reads the real
  three-count header and decodes the Alex fixture (67 joints + 13
  partitions + 4 targets); two real-fixture tests pin both views.
- A1 advanced with the completed Ghidra project: real runtime layouts
  for `GameObject@engine` (0x60), `Skeleton@pure3d` (0x60) and
  `Animation@pure3d` (0x40), each cross-checked between constructor,
  destructor and the engine's loader allocation site; see
  `catalogs/engine-class-layouts.txt`.
- Skeleton loader decompiled (`0x106de090`): the `0x23001` joint tail is
  `4 x f32x3 aux + u16 state + u32 flags` (118 B after the parent), not
  “13 f32 + u16”.  `0x23002` partitions carry joint bitsets; `0x23003`
  targets carry a joint bitset used to derive attachment joints.  The
  runtime `Skeleton` arrays (`0x18`–`0x4C`), partition table
  (`0x58`/`0x5C`) and target array (`0x30`) are mapped, and
  `prototype-p3d::skin` now decodes aux/state/flags plus
  `has_bind_pose()` (Alex all `state=1, flags=1`; barrier table all
  `0,0`).  Evidence: `catalogs/rea-pseudo-skeleton-loader.txt`,
  `catalogs/rea-asm-skeleton-loader.txt`.
- Animation loader decompiled (`0x106e9350`): `0x121401`/`0x121002`
  records, `0x121006` curve object at `+0x30`, `0x121402` two u32 at
  `+0x20`, and `0x2F00000` 0x14-byte data descriptor at `+0x3C`.
  Evidence: `catalogs/rea-pseudo-animation-loader.txt`.
- **Block 88:** all 634 `0x121000` track names in the Alex member parse
  (`prototype-p3d::anim`); a host probe decodes every one (634/634,
  30,458 groups, 0 failures).  Boot decodes only the selected
  `alex_loco_run_n` track and re-skins its four old-style shapes in place
  every frame, covering `0x121112`/`0x121114` rotations, `0x121119` f16
  translations, `0x121118`/`0x121102` DOF translations and the
  `0x02F00000` opaque pre-group block.  Vertex buffers are updated with
  `queue.write_buffer`; no GPU object is recreated.  Fractional-frame
  sampling SLERPs rotations and lerps translations, so motion stays smooth
  above 30 fps.  Bind pose remains the fallback.
- **Block 89:** the device frame was upside down because
  `Mat4::perspective_rh_zo` negated Y for "Vulkan clip space"; wgpu's NDC
  is Y-up (the movie quad's raw triangle already assumes it).  The sign is
  fixed for perspective and orthographic projections and pinned by
  `perspective_keeps_y_up_in_ndc`.  Host renders of the real re-skinned
  Alex at frames 0/4.5/9 are now upright in a running pose
  (`catalogs/device/alex-follow-frame-*.png`).
- **Block 89 touch controls:** the left 42% of the surface is an analog
  move stick (170 px full deflection, 0.12 dead zone,
  `Player::move_axis_relative` camera-relative movement with facing snap);
  a right-side drag feeds `LookControl`; the two fingers are routed by
  id, so holding the stick does not swallow look deltas.  Keyboard/mouse
  paths are unchanged.  First stick touch logs
  `touch: virtual move stick engaged at …`.
- Asset folder selection now prefers the existing
  `/storage/emulated/0/Antigem` root, then the documented
  `/storage/emulated/0/Prototype Rust`; no temporary build patch is needed
  and the user's originals are never moved.

## Architecture / timeline reassessment

- Skate 3 Rust is a from-scratch rewrite with 2+ years of credited prior
  RE; Horizon Minecraft Android ports an existing Rust engine; proto-re /
  ProtoDroid statically recompile the original engine (73,595 functions,
  100% instruction coverage), not a gameplay rewrite.
- Our `prototypeenginef.dll` SHA-256
  `d331be205bdde99897952ee88261ab7e63c5c65e36a4660e2a367886a3537071`
  exactly matches ProtoDroid's documented supported Steam build.
- Short term (days/weeks): playable native build = recompiled original
  engine behind an asset-free Android loader; proto-re v0.3.0
  (`research/proto-re-v0.3.0.apk`) is a benchmark/reference, not the
  deliverable and not redistributable (no license).
- Long term (months/years): pure Rust gameplay rewrite with parity.  The
  Rust workspace keeps porting subsystems against the recompiler/function
  map as an oracle; it is not claimed playable until device evidence
  exists.

## Honest gaps / next install

- No missions, mission VM, AI, combat, vehicles, animation blending/IK,
  menus/HUD, audio mixer/playback, or city-scale rendering.  Skinned Alex
  loads and animates, but it is one looped locomotion clip, not a gameplay
  animation state machine.
- The APK still draws no text and plays no audio; those need a new install.
- A new install requires one human tap in the Package Installer (ADB is
  disconnected; fingerprint cannot be simulated).
- `asset_folder::default_folder()` prefers `/storage/emulated/0/Antigem`
  (the user's actual data root) and falls back to the documented
  `/storage/emulated/0/Prototype Rust`; no temporary patch is required and
  the originals stay where they are.
- Ghidra 12.2 is installed with the native arm64 decompiler, the full
  `prototypeenginef.dll` auto-analysis completed, and REA
  `procedure_pseudo_code` is verified end-to-end against the save and
  UID functions.  rizin/objdump remain the cross-check for the
  CRC-32/MPEG-2 loop at `0x10646100`, whose Ghidra function boundary is
  malformed.  Evidence: `catalogs/d4/rea-pseudo-*.txt`,
  `catalogs/d4/rea-crc32-disassembly.txt`, and
  `REA_EVIDENCE_REPORT.md` §11.5–11.7.
- A1 remaining limits: the four Skeleton aux vectors and target
  `+0x18..0x1F` bytes have no engine symbol names; the `0x02F00000`
  animation data block is skipped rather than decoded, there is no
  blending/IK, and Havok struct constants remain unverified.
