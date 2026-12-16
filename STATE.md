# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 116 — P1-11 device-verified: Extras page + shipped credit roll (2026-12-16)
**Active task:** `P1-12` Save/load slot mapping + `protosaveload.gfx` page
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-10`: `NEW` pushes `protoselectdifficulty.gfx` (EASY / `[NORMAL]` /
   dim HARD, BACK/CONFIRM, two-stage, HARD rejected on fresh profile).
   CONFIRM writes `.proto_rust_cache/ui_difficulty.cfg`
   (`OLS_Profile_GameDifficulty=N`) and enters the live world. Device p127.
2. `P1-26`: UI bank DDS rows flipped, CXFORM `bias` in `HudVertex`/HUD_WGSL,
   duplicate band pass deduped, row pitch 32 + 5-row window, VIDEO opens on
   RESOLUTION, gamma-space `Rgba8Unorm` swapchain preferred (photo/band
   match retail). Device p126.
3. `P1-11`: main menu `Extra` → `protoextras.gfx` (`CREDITS` / `CHEAT CODE`,
   two-stage focus, sidecar `ui_extras.cfg` `EXTRASMENU_CURSELECTION=N`,
   BACK); `CREDITS` → `protocredits.gfx` with the shipped
   `scripts\credits_english.txt` roll at the retail column
   (`CREDIT_TEXT_X=824.0`, pitch 30, 90 px/s, band 74..640, fade 70,
   `CreditLine` overlays, OUTRO → Extras). Device-verified on
   `apk107/prototype-rs-p128.apk`; SPECS §6.8/§6.9; `P1-27` promo-code gap.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages + Difficulty + Extras + Credits wired; scene lacks sky/fog/shadows |
| gfx | partial | real GFX/SWF parse + fill/stroke tessellation + label bounds; **no AVM1 interpreter** |
| p3d, stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; compiled Lua 5.1 parse only; profile.bin decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |

## Gated numbers (last run)

* `prototype-android --features winit-app --lib`: **194 passed / 1 ignored** (195)
* `prototype-render --lib`: **173 passed**
* `prototype-gfx --lib`: **52 passed**

## Active gaps / blockers

* No AVM1: page reveals/labels/values/focus/roll are Rust equivalents
  (`P1-08`); `%0:BUTTON01/02` glyphs missing.
* Credits: typewriter intro, `LOGO:` movie attachments, hold-A 5× speed not
  implemented; `protopromocode.gfx` CHEAT CODE page not decoded (`P1-27`).
* HARD story unlock (`sgm_IsStoryComplete`, `mcButton3..5` + variants) not decoded.
* SaveLoad / Continue / Quit pending (`P1-12`, `P1-13`); HUD health bar too
  wide (`P1-14`); CONTROLS rows unmeasured; shipped `error` labels near touch
  sticks (p127); joystick overlaps HUD minimap (`P1-17`); video settings not
  applied to rendering.
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`; `cargo fmt --check` pre-existing hunks, clippy errors (`P0-05`/`P0-06`).

## Next command

```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-12: decode Save/Load slot mapping + protosaveload.gfx (SaveLoad page),
# then Continue/Quit (P1-13), HUD health bar (P1-14), CONTROLS geometry, AVM1.
```
