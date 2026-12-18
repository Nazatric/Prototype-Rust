# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 122 — P1-28b device verdict: A/B/D pass, Step 1 slider revert
**Active task:** `P1-33` retail boot & startup loading sequence · **Next queued:** `P1-34` mission loading
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 wins
1. P1-28b device verdict on p133 (POCO X7 Pro, user frame-by-frame):
   Bug A VIDEO gap PASS, Bug B single `32ms` PASS, Bug D readable red nav
   siblings PASS, Bug C cumulative meters REJECTED.
2. Step 1 revert: `set_slider_value_in` restored to shipped AVM1 3-state
   mapping (i < selected frame 1 on 175/256; i == selected frame 2 cream
   (255,204,153); i > selected frame 0 off 25/256); level-7 test
   `audio_slider_meters_use_shipped_three_state_tint_at_level_seven`.
3. Gates green after revert: save **38**, android **203 passed / 1 ignored**,
   render **173**, gfx **52**; SPECS §6.5/§6.13 + ROADMAP updated.
## P1-28b evidence / decisions
* SPECS `boot_and_menus.md` §6.5 (restored AVM1 mapping), §6.6 (APPLY
  nuance: focused-row-only UpdateApplyHint hides APPLY when dirty focus moves
  to clean/disabled row), §6.13 (A/B/D device pass, C reverted).
* ADB reconnected at localhost:38989; device install/screenshot available.
* ROADMAP P1-12b note: CONTINUE opens LOAD GAME and traps touch users (no
  BACK/CANCEL, mcHint1 hidden, no Escape); fix with retail storage.gfx picker
  + CANCEL/OK + dim QUIT.
## Retail audit (SPECS/boot_and_menus.md §6.11, ROADMAP.json)
* Queue order: P1-34 mission loading; P1-30 CREDITS logo/spacing; P1-31
  menu cues; P1-12b picker + touch exit; P1-32 QUIT modal; P1-27 CHEAT CODE;
  P1-14 HUD health bar; P1-17 joystick off minimap.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | menu/HUD/dev/gamepad/options device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |
## Active gaps / blockers
* No AVM1 (`P1-08`); `%0:BUTTON01/02` glyphs; keyboard-mapping screen behind
  EDIT; CREDITS (`P1-30`); menu cues (`P1-31`); picker (`P1-12b`), QUIT modal
  (`P1-32`), CHEAT CODE (`P1-27`), boot/loading (`P1-33`/`P1-34`); HUD health
  bar (`P1-14`); touch-stick `error` labels; joystick overlaps minimap
  (`P1-17`); video settings apply; credits typewriter/`LOGO:`/hold-A; HARD
  unlock; 217 save keys.
* Ghidra native decompiler x86-only -> use `re/tools/x86dis.py`; `cargo fmt --check` pre-existing
  hunks; clippy (`P0-05`/`P0-06`); MCP `android_adb_shell` misses Termux PATH.
## Next command
```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-33: decode retail boot state machine into SPECS/boot_sequence.md.
```
