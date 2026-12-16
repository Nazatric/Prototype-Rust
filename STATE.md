# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 118 — P1-28 option sub-page parity (APK p130 built, device check pending)
**Active task:** `P1-29` CONTROLS exact retail parity
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 verified wins
1. `P1-12`: `prototype-save::slots` (20 slots + profile; newest slot-B
   counter 33, first free C) + `protosaveload.gfx` page wired (corrected: it
   is the load-in-progress screen, not the slot picker). p129.
2. `P1-28`: removed `bake_slider_meter_fills`; AUDIO ticks keep
   `protolist__I1D.dds` alpha mask + CXFORM bias (25/175/255, highlight
   204/153); VIDEO gamma strip + 5 rows + red band; all nav siblings
   `mcOptionBtn0..2` drawn (active frame 1 `#ffa448`, siblings frame 2
   `#c80000`); APPLY (`mcHint3`) visible only when the focused row's working
   value differs from committed; `page_revision` in app page-cache key.
3. `P1-26`: upright DDS rows, CXFORM `texel*mul+bias`, flat-tint dedupe, row
   pitch 32 / 5-row window, VIDEO opens on RESOLUTION, gamma-space
   `Rgba8Unorm` swapchain (p126).
## P1-28 delivered (device check pending on p130)
* New tests `the_audio_slider_meters_keep_their_alpha_mask_and_add_tint`,
  `the_apply_hint_follows_the_focused_rows_dirty_state`; previews
  `~/projects/p130/after/page-{audio,video,controller}-reveal31.png`.
* APK `/storage/emulated/0/Antigem/apk107/prototype-rs-p130.apk` (3,244,485 B,
  md5 `a998d10c31a89327033a64ff9e6ac866`, v2/v3 signed). Device check: install
  p130, open AUDIO/VIDEO/CONTROLS — compact meters, clean 32ms, 5 VIDEO rows
  under gamma strip, dim siblings, APPLY only on dirty focused row.
## Retail audit (SPECS/boot_and_menus.md §6.11, ROADMAP.json)
* `P1-29` CONTROLS: `btnKeyMap` first, VIBRATION visible DISABLED, TARGET
  TOGGLE DISABLED, DEFAULT CONTROLLER `Keyboard + Mouse`, MOUSE SENSITIVITY
  `SLOW - 8`, hints BACK/DEFAULTS/EDIT.
* `P1-30` CREDITS `[PROTOTYPE]™` logo/spacing; `P1-31` wrong main-menu
  music/UI SFX cues (`e02m02_ambient`, DESIGN patch bindings); `P1-12b`
  interactive `storage.gfx` picker + dim QUIT; `P1-32` QUIT modal; `P1-33`
  boot sequence; `P1-34` mission loading screen; `P1-27` CHEAT CODE.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | menu/HUD/dev/gamepad/options device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |
## Gates (last run)
* `prototype-save --lib`: **38** · `prototype-android --features winit-app --lib`: **196 passed / 1 ignored** (197)
* `prototype-render --lib`: **173** · `prototype-gfx --lib`: **52**
## Active gaps / blockers
* No AVM1 (`P1-08`); `%0:BUTTON01/02` glyphs; CONTROLS (`P1-29`); CREDITS (`P1-30`); menu cues
  (`P1-31`); picker (`P1-12b`), QUIT modal (`P1-32`), CHEAT CODE (`P1-27`), boot/loading
  (`P1-33`/`P1-34`); HUD health bar (`P1-14`); touch-stick `error` labels; joystick overlaps
  minimap (`P1-17`); video settings apply; credits typewriter/`LOGO:`/hold-A; HARD unlock; 217 save keys.
* ADB disconnected: p130 device check pending. Ghidra native decompiler x86-only → use
  `re/tools/x86dis.py`; `cargo fmt --check` pre-existing hunks; clippy (`P0-05`/`P0-06`).
## Next command
```sh
cargo test -q -p prototype-android --features winit-app --lib
# P1-29: CONTROLS row order/labels/VIBRATION + BACK/DEFAULTS/EDIT parity.
```
