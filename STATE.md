# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 120 — P1-29 CONTROLS verified on device (p132); next P1-30 CREDITS
**Active task:** `P1-30` CREDITS retail parity: `[PROTOTYPE]™` logo line and roll spacing
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 verified wins
1. `P1-29` CONTROLS verified on device 2026-12-18 (p132 installed via adb):
   all 10 rows in retail order (`KEYBOARD MAPPING` focused first, five invert
   rows `OFF`, `TARGET TOGGLE`/`VIBRATION` `DISABLED`, `DEFAULT CONTROLLER`
   `Keyboard + Mouse`, `MOUSE SENSITIVITY` `SLOW - 8`), hints `BACK` /
   `DEFAULTS` / `EDIT`; tap `tglInvertX` → row `-> 1` + `APPLY`, tap
   `tglTargetToggle` logged `DISABLED (input ignored)`, tap EDIT logged
   keyboard-mapping gap; screenshots
   `~/projects/p132/device-p132-controls-{fresh,dirty}.png`.
2. `P1-29` code: `CONTROLLER_ROWS` 10 rows in AVM1 push order; `tglRumble`
   unhidden; `RowValue::Disabled`/`PageEdit::Disabled`; `mcHint3` `$HINT_EDIT`
   via `page_hint3_is_edit` / `page_hint3_visible`; `list_window(Controller)`
   145.2 + 32px pitch × 10 visible; `RowValue::DefaultController` reads
   `$KEYBOARD_MOUSE`; focused `btnKeyMap` pale `#ffcc99`; regression test
   `the_controls_page_matches_retail_row_order_values_and_edit_hint`;
   previews `~/projects/p132/{after,dirty}/page-controller-reveal31.png`.
3. `P1-28` VIDEO/AUDIO parity + tap-focus fix device-verified on p131
   (APPLY follows dirty focused row, compact AUDIO meters); p129.
## P1-29 evidence / decision
* APK `/storage/emulated/0/Antigem/apk107/prototype-rs-p132.apk`
  (3,244,485 B, md5 `f043d8495fe5028af0a63275a17d9d74`, v2/v3 signed);
  build script `~/projects/build-apk-p132.sh`.
* Gates: save **38** · android **199 passed / 1 ignored** · render **173** · gfx **52**.
* `mcHint3` EDIT is visible whenever `btnKeyMap` is focused; APPLY only for a
  dirty non-keymap row.  EDIT click logs gap (keyboard-mapping screen not
  wired) and never commits; hidden APPLY is not clickable.
* Device tooling: adb at `/data/data/ai.antigem/files/usr/bin/adb`
  (localhost:33695); `adb shell input` lacks INJECT_EVENTS, use MCP
  `android_tap`/`android_screenshot` (full-res px). App left on CONTROLS
  with focus moved to `TARGET TOGGLE` (disabled), pristine profile.
## Retail audit (SPECS/boot_and_menus.md §6.12, ROADMAP.json)
* `P1-30` CREDITS `[PROTOTYPE]™` logo/spacing; `P1-31` main-menu music/UI SFX
  cues; `P1-12b` interactive `storage.gfx` picker + dim QUIT; `P1-32` QUIT
  modal; `P1-27` CHEAT CODE; `P1-33` boot sequence; `P1-34` mission loading.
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
* Ghidra native decompiler x86-only → use `re/tools/x86dis.py`; `cargo fmt --check` pre-existing
  hunks; clippy (`P0-05`/`P0-06`); MCP `android_adb_shell` misses Termux PATH.
## Next command
```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-30: CREDITS [PROTOTYPE]™ logo line + roll spacing vs credits.webp.
```
