# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 123 — P1-33 retail boot sequence verified on device (p134)
**Active task:** none started · **Next queued:** `P1-34` mission loading screen
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 wins
1. P1-33 implemented: `boot_sequence.rs` FSM `Legal -> Logos ->
   StartIntro -> {Attract -> StartIntro} -> AutosaveIntro -> AutosaveWait
   -> AutosaveOutro -> Outro -> Done -> Screen::Menu`, GFX screens loaded
   from `art.rcf` (7/7 + 13/13 images, text bible keys, word-wrapped
   legal), Bink logos/attract via `movies.rcf`, ambient mode Start/Loop.
2. Device-verified on p134 (POCO X7 Pro, adb `localhost:36643`):
   Legal rendered (`boot_legal.png`) -> Logos 427f -> StartIntro
   (`boot_warning.png`) -> tap -> autosave WARNING modal -> tap -> Outro
   -> main menu with `fe_ambientMovie_1` loop at frame 240, 89.1 fps.
   Taps were manual; automated adb input injection stays blocked.
3. Gates green: android **213 passed / 1 ignored**, gfx **53**, render
   **173**, save **38**; SPECS `boot_sequence.md` §1–7; ROADMAP P1-33
   `verified`; APK `apk107/prototype-rs-p134.apk`; commit `5a6560d`.
## P1-33 notes / open items
* SPECS `boot_sequence.md` §7 has full p134 device log evidence.
* Boot UI cues currently map to `ui_fe_main_*` clips
  `[UNVERIFIED_HYPOTHESIS]`; retail `snd_EnterFEStartScreen` /
  `snd_ExitFEStartScreen` / `PROTO_PUSHBUTTON_PROMPT` -> P1-31.
* Legal skip on input is a port convenience `[UNVERIFIED_HYPOTHESIS]`
  (keeps touch users untrapped). `%0:BUTTON01/02` glyph substitution and
  `player character` legacy skinned-shape warnings remain.
* ADB device is `localhost:36643`; `adb shell input` fails with
  `SecurityException: INJECT_EVENTS` (no root/Shizuku); `cargo fmt
  --check` has pre-existing hunks.
## Retail audit (SPECS/boot_and_menus.md §6.11, ROADMAP.json)
* Queue order: P1-34 mission loading; P1-30 CREDITS logo/spacing; P1-31
  menu cues; P1-12b picker + touch exit; P1-32 QUIT modal; P1-27 CHEAT CODE;
  P1-14 HUD health bar; P1-17 joystick off minimap.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | legal/logos/start/autosave boot + menu/HUD/dev/gamepad/options device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds + word wrap; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |
## Active gaps / blockers
* No AVM1 (`P1-08`); `%0:BUTTON01/02` glyphs; keyboard-mapping screen behind
  EDIT; CREDITS (`P1-30`); menu cues (`P1-31`); picker (`P1-12b`), QUIT modal
  (`P1-32`), CHEAT CODE (`P1-27`), mission loading (`P1-34`); HUD health
  bar (`P1-14`); touch-stick `error` labels; joystick overlaps minimap
  (`P1-17`); video settings apply; credits typewriter/`LOGO:`/hold-A; HARD
  unlock; 217 save keys; legacy skinned-shape decode warnings.
* Ghidra native decompiler x86-only -> use `re/tools/x86dis.py`; `cargo fmt --check` pre-existing
  hunks; clippy (`P0-05`/`P0-06`); MCP `android_adb_shell` misses Termux PATH.
## Next command
```sh
# Read STATE.md -> ROADMAP.json Phase 1 -> SPECS/boot_and_menus.md §6.11/§7,
# then decode P1-34 mission loading screen (loading.jpg/loading2.jpg,
# save/load + mission-start transitions) into SPECS/ before editing.
cargo test -q -p prototype-android --features winit-app --lib
```
