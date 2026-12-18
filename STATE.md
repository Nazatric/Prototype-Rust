# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 119 — P1-28 verified on device (p131); next P1-29 CONTROLS
**Active task:** `P1-29` CONTROLS exact retail parity
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 verified wins
1. `P1-28` verified on device 2026-12-18 (p131 installed via adb): VIDEO
   RESOLUTION focused + APPLY hidden; tap ANTI-ALIAS → focused 4x + APPLY
   visible; tap RESOLUTION → focus back + APPLY hidden; AUDIO 9 red + 1 cream
   compact ticks + single `32ms`; log `1797562231.865 row 'tglAntiAlias' -> 2`.
2. `P1-28` p131 code: `page_edit_row` focuses tapped row first for every row
   (including `NotEditable`); `app.rs` drops `page_cache` on `NotEditable`.
   Tests `tapping_a_non_focused_row_focuses_it_and_updates_apply`,
   `subpage_rows_nav_siblings_and_latency_value_render_once`; previews
   `~/projects/p131/{after,dirty}/...`; device shots
   `~/projects/p131/device-p131-{audio,video-dirty}.png`.
3. `P1-12`: `prototype-save::slots` + `protosaveload.gfx` load screen wired
   (load-in-progress, not slot picker); p129.
## P1-28 evidence / decision
* APK `/storage/emulated/0/Antigem/apk107/prototype-rs-p131.apk`
  (3,244,485 B, md5 `bb4c51f744b8913be8ef11814fb40db9`, v2/v3 signed).
* Meter rule reconciled: AVM1 `SetValueInternal` + retail `audio menu.jpg`
  show 9 red ticks + 1 cream highlight (not literal white/red); code kept
  shipped CXFORM; device p131 matches retail.
* Gates: save **38** · android **198 passed / 1 ignored** · render **173** · gfx **52**.
* Device tooling: adb reachable at `/data/data/ai.antigem/files/usr/bin/adb`
  (localhost:33695); `adb shell input` lacks INJECT_EVENTS, use MCP
  `android_tap`/`android_screenshot` (full-res px). App left on VIDEO dirty.
## Retail audit (SPECS/boot_and_menus.md §6.11, ROADMAP.json)
* `P1-29` CONTROLS: `btnKeyMap` first, VIBRATION visible DISABLED, TARGET
  TOGGLE DISABLED, DEFAULT CONTROLLER `Keyboard + Mouse`, MOUSE SENSITIVITY
  `SLOW - 8`, hints BACK/DEFAULTS/EDIT.
* `P1-30` CREDITS `[PROTOTYPE]™` logo/spacing; `P1-31` wrong main-menu
  music/UI SFX cues; `P1-12b` interactive `storage.gfx` picker + dim QUIT;
  `P1-32` QUIT modal; `P1-33` boot sequence; `P1-34` mission loading screen;
  `P1-27` CHEAT CODE.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | menu/HUD/dev/gamepad/options device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |
## Active gaps / blockers
* No AVM1 (`P1-08`); `%0:BUTTON01/02` glyphs; CONTROLS (`P1-29`); CREDITS (`P1-30`); menu cues
  (`P1-31`); picker (`P1-12b`), QUIT modal (`P1-32`), CHEAT CODE (`P1-27`), boot/loading
  (`P1-33`/`P1-34`); HUD health bar (`P1-14`); touch-stick `error` labels; joystick overlaps
  minimap (`P1-17`); video settings apply; credits typewriter/`LOGO:`/hold-A; HARD unlock; 217 save keys.
* Ghidra native decompiler x86-only → use `re/tools/x86dis.py`; `cargo fmt --check` pre-existing
  hunks; clippy (`P0-05`/`P0-06`); MCP `android_adb_shell` misses Termux PATH.
## Next command
```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-29: CONTROLS row order/labels/VIBRATION + BACK/DEFAULTS/EDIT parity.
```
