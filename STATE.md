# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 108 — P1-09 shipped Options page loaded on demand (2026-12-13)
**Active task:** `P1-20` — Video / Audio / Controller rows open their shipped pages
**Data:** `/storage/emulated/0/Antigem` (archives) · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `protomainmenu.gfx` OPTIONS now opens `protooptions.gfx` decoded on demand from `art.rcf`: recursive `ImportAssets2` siblings, 32-frame row reveal, `StdOverlay` 61→87, VIDEO/AUDIO/CONTROLS rows, BACK/CONFIRM hints, amber highlight.
2. Hit rects are label-aware (`character_bounds_labeled`) and `Movie::font` falls back to the literal face name, so the imported rows measure and draw the strings the player sees.
3. Gates: **169 passed** (prototype-render) and **178 passed / 1 ignored** (prototype-android `winit-app`), with real-archive tests for the page load and settle.

## Honest crate audit (19)

| crate | status | note |
|---|---|---|
| prototype-android | working | menu/HUD/dev menu/gamepad device-verified; Options page wired, subpages log-only |
| prototype-render | working | wgpu pipelines, GFx/HUD tessellation, BC1/2/3 CPU decoders; no sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + tessellation + label-aware bounds; **no AVM1 interpreter** |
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

* No AVM1: menu/page reveals and hint substitution are Rust equivalents (`P1-08`). `%0:BUTTON01/02` glyphs not drawn.
* Options rows focus/activate but the Video/Audio/Controller pages are log-only (`P1-20`). Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`).
* Device visual of the Options page is `needs_device_test` on `apk107/prototype-rs-p109.apk`; ADB disconnected, install via Package Installer.
* Loose-file precedence contradicts AGENTS.md §3; unproven (`P1-07`).
* Ghidra native decompiler is x86-only on this arm64 host → use `re/tools/x86dis.py`.
* `cargo fmt --check` reports 6394 hunks and clippy 20 errors (pre-existing block 107, one fewer fmt hunk); tracked as `P0-05`/`P0-06`.

## Next command

```sh
cd /storage/emulated/0/Antigem/rust && bash scripts/health_check.sh
```

Then start `P1-20`: open `protovideooption.gfx` / `protoaudiooption.gfx` /
`protocontrols.gfx` through `FrontEnd::open_page`, render settled frames, Back
returns to `protooptions.gfx`.
