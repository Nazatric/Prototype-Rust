# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 107 baseline + Session 0 process setup (2026-12-13)
**Active task:** `P1-09` — resolve `ImportAssets2` page siblings, render the Options page
**Data:** `/storage/emulated/0/Antigem` (archives) · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. Retail dev menu (`protodevmenu.gfx`) runs on device: 14 rows, 70 missions, label taps open the list, mission rows start the world (PROGRESS 106–107).
2. Front-end is edge-to-edge over the covering ambient while the GFx stage keeps its faithful 16:9 fit (PROGRESS 107).
3. Session 0: git baseline committed, `scripts/health_check.sh` PASS, baselines **177 passed / 1 ignored** (android) and **169 passed** (render, +1 options-page test).

## Honest crate audit (19)

| crate | status | note |
|---|---|---|
| prototype-android | working | front-end/HUD/dev menu/gamepad device-verified; page routes log-only |
| prototype-render | working | wgpu pipelines, GFx/HUD tessellation, BC1/2/3 CPU decoders; no sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + tessellation; **no AVM1 interpreter** |
| prototype-p3d | partial | geometry/anim/skin decode proven; BC feature detect + ASTC cache pending |
| prototype-rcf | working | header/directory/hash/RZ proven on the user's archives |
| prototype-engine | working | mission registry (70) + text bible; save/load gaps |
| prototype-video | working | Bink ambient decode device-verified; cutscene paths Phase 5 |
| prototype-audio | partial | banks + mission music cue; menu music/UI SFX not wired |
| prototype-stream | partial | world boot/cell scan works; full Manhattan streaming Phase 2 |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save | partial | 217 unresolved save keys; slot mapping ambiguous |
| prototype-input | working | gamepad/KB+M routing |
| prototype-refl | working | generated reflection tables |
| prototype-boot | partial | mount plan + reference model; loose-vs-rcf precedence unproven |
| prototype-common | working | shared IO/error/zlib |
| prototype-math | working | math helpers |
| prototype-pe | working | PE32 inspection |
| prototype-bin | working | dev probes/examples |
| prototype-demo | working | demo binaries (not shipped in APK), 3 tests |

## Active gaps / blockers

* No AVM1: dev highlight alpha baked 90/256; page reveals and per-slot hints wait on `P1-08`.
* Options page draws offline (4 imported rows, new test); in-app route still log-only (`P1-09`). Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`).
* Loose-file precedence contradicts AGENTS.md §3; unproven (`P1-07`).
* Ghidra native decompiler is x86-only on this arm64 host → use `re/tools/x86dis.py`.
* ADB disconnected: APK installs go through the Package Installer UI.
* Frame border with corner dots not found in the shipped movies; not invented (`P1-18`).
* `cargo fmt --check` reports 6395 hunks and clippy 20 errors (pre-existing at block 107); tracked as `P0-05`/`P0-06`, not hidden.

## Next command

```sh
cd /storage/emulated/0/Antigem/rust && bash scripts/health_check.sh
```

Then start `P1-09`: enumerate `ImportAssets2` names in `protooptions.gfx` and its
siblings, load them from `art.rcf`, and add the page preview test.
