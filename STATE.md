# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 117 — P1-12 Save/Load slot mapping + `protosaveload.gfx` page (APK p129 built, device check pending)
**Active task:** `P1-13` Continue / Quit behaviour
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 verified wins
1. `P1-10`: `NEW` → `protoselectdifficulty.gfx` (EASY / `[NORMAL]` / dim HARD,
   BACK/CONFIRM, HARD rejected on fresh profile); CONFIRM writes
   `.proto_rust_cache/ui_difficulty.cfg` (`OLS_Profile_GameDifficulty=N`)
   and enters the live world. Device p127.
2. `P1-26`: UI bank DDS rows flipped, CXFORM `bias` in `HudVertex`/HUD_WGSL,
   duplicate band deduped, row pitch 32 + 5-row window, VIDEO opens on
   RESOLUTION, gamma-space `Rgba8Unorm` swapchain preferred. Device p126.
3. `P1-11`: main menu Extra → `protoextras.gfx` (CREDITS / CHEAT CODE,
   two-stage, sidecar `ui_extras.cfg`); CREDITS → `protocredits.gfx` with
   shipped `scripts\credits_english.txt` roll (x=824, pitch 30, 90 px/s, band
   74..640, fade 70, `CreditLine` overlays, OUTRO → Extras). Device p128.

## P1-12 delivered (needs device check on p129)
* `prototype-save::slots`: 20 slots `slot-A.bin..slot-T.bin` + `profile.bin`
  (20), scan/valid/corrupt summary (name/difficulty/counter/mission),
  `newest()` = slot-B counter 33, `first_free_slot()` = C; 7 new tests.
* `PageId::SaveLoad` (`art\hud\protosaveload.gfx`): header `LOAD_GAME`,
  `[CONTINUE]` amber frame 1, NEW/OPTIONS/EXTRAS dim frame 2, QUIT +
  `mcStorageBackdrop` + `mcStatic` + hints hidden (RAD_WIN32), fixed
  selection 1, BACK/Escape → menu, main menu CONTINUE → SaveLoad.
* Offline preview `~/projects/p112/page-saveload-reveal0.png`; SPECS §6.10.
* Device check (ADB disconnected): install `apk107/prototype-rs-p129.apk`,
  main menu CONTINUE → LOAD GAME page with `[CONTINUE]`, tap CONTINUE (logs
  newest slot-B / P1-13 gap), BACK → menu.

## Honest crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | menu/HUD/dev/gamepad device-verified; Options + 3 sub-pages + Difficulty + Extras + Credits + SaveLoad wired; scene lacks sky/fog/shadows |
| gfx | partial | GFX/SWF parse + fill/stroke + label bounds; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache + full Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua 5.1 parse only; profile.bin + slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |

## Gated numbers (last run)
* `prototype-save --lib`: **38 passed**
* `prototype-android --features winit-app --lib`: **195 passed / 1 ignored** (196)
* `prototype-render --lib`: **173 passed**
* `prototype-gfx --lib`: **52 passed**

## Active gaps / blockers
* No AVM1 (`P1-08`); `%0:BUTTON01/02` glyphs missing.
* Continue/Quit pending (`P1-13`); SaveLoad device check pending (p129); HUD
  health bar too wide (`P1-14`); CONTROLS rows unmeasured; touch-stick `error`
  labels (p127); joystick overlaps minimap (`P1-17`); video settings not
  applied; credits typewriter/`LOGO:`/hold-A missing; promo-code page
  (`P1-27`); HARD story unlock; 217 save keys open.
* Ghidra native decompiler x86-only → use `re/tools/x86dis.py`; `cargo fmt
  --check` pre-existing hunks; clippy (`P0-05`/`P0-06`).

## Next command
```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-13: Continue loads newest valid slot into world; Quit exits cleanly.
```
