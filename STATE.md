# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 115 — P1-10 device-verified: Difficulty page + persistent difficulty (2026-12-16)
**Active task:** `P1-11` Extras + Credits pages (`protoextras.gfx`, `protocredits.gfx`)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-25`: option rows interactive — slider taps map to meter ticks, toggles
   cycle their shipped list, BACK discards, APPLY writes
   `<data>/.proto_rust_cache/ui_options.cfg`. Device p125 verified; p126 boot
   log confirms `18 APPLY override(s)` reload.
2. `P1-26`: UI bank DDS rows flipped, CXFORM `bias` in `HudVertex`/`HUD_WGSL`,
   duplicate band pass deduped, row pitch 32 + 5-row window, VIDEO opens on
   RESOLUTION, and swapchain prefers gamma-space `Rgba8Unorm` (photo/band
   match retail). Device-verified on `apk107/prototype-rs-p126.apk`.
3. `P1-10`: `NEW` now pushes `protoselectdifficulty.gfx`: EASY / `[NORMAL]` /
   dim HARD, BACK/CONFIRM, two-stage selection, HARD rejected. CONFIRM writes
   `.proto_rust_cache/ui_difficulty.cfg` (`OLS_Profile_GameDifficulty=N`) and
   calls `fe_PrepareGame(Normal, N, e01m01)` → live world. Device p127
   verified (`catalogs/device-p110-*.png`); NORMAL focus restored from the
   sidecar on reopen.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages + Difficulty wired; scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + fill/stroke tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue + menu SFX vocabulary; Android edge implemented |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Gated numbers (last run)

* `prototype-android --features winit-app --lib`: **190 passed / 1 ignored** (191)
* `prototype-render --lib`: **173 passed**
* `prototype-gfx --lib`: **52 passed**

## Active gaps / blockers

* No AVM1: page reveals/labels/values/focus are Rust equivalents (`P1-08`).
* HARD story unlock (`sgm_IsStoryComplete`, `mcButton3..5` + variants) not decoded.
* `tglResolution` / controller-name / key-map rows have no edit path.
* Video settings stored but not applied to rendering (gamma/vsync/AA).
* Extras/Credits/SaveLoad pending (`P1-11`, `P1-12`); HUD health bar too wide
  (`P1-14`); CONTROLS row geometry not measured; in-game HUD shows shipped
  `error` placeholder labels near the touch sticks (observed p127, not yet traced).
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` pre-existing hunks, clippy pre-existing errors (`P0-05`/`P0-06`).

## Next command

```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-11: open art\hud\protoextras.gfx / protocredits.gfx on demand,
# wire EXTRAS from the main menu, then device-verify on a new APK.
```

Then `P1-12` SaveLoad, `P1-13`, `P1-14`, CONTROLS geometry, `P1-08`.
