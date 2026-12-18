# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 121 — P1-28b visual fixes staged + p133 APK built; device check blocked on ADB
**Active task:** `P1-28b` device verification (p133 install/screenshots) · **Next queued:** `P1-30` CREDITS `[PROTOTYPE]™` logo/spacing
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 local wins (P1-28b, tests/previews green)
1. Bug A: `list_window(Video)` top 420.8 -> 423.7; gamma strip bottom
   421.0 clears focus band and RESOLUTION glyph top (~433.9) with >=3 rows;
   pixel test `video_gamma_strip_clears_the_resolution_focus_band_and_label`.
2. Bug B/C/D: LATENCY single non-overlapping 4-glyph run (`32ms`/`96ms`,
   `path_labels_with_prefix` + raster test); cumulative AUDIO meters (ticks
   `0..level` frame 2 `255,204,153`, unfilled frame 0 `25,0,0`; user override
   of AVM1 tip-only mapping) tested at level 7; nav siblings + CREDITS
   `mcBtnPromo` on frame 0 red `#c80000` (~200,0,0) raster-tested vs Options.
3. Gates green: save **38**, android **203 passed / 1 ignored**,
   render **173**, gfx **52**.  APK
   `apk107/prototype-rs-p133.apk` (3,248,581 B,
   md5 `59bd39c6cb0e1f9cacfed514126c2358`, v2/v3 signed), script
   `~/projects/build-apk-p133.sh`; previews `~/projects/p133/new/`.
## P1-28b evidence / decisions
* SPECS `boot_and_menus.md` §6.5 (cumulative override), §6.6 (APPLY nuance:
  dirty page + focus on clean/disabled row hides APPLY because
  `UpdateApplyHint` checks only the focused row), §6.13 (P1-28b details).
* Earlier device-verified wins: P1-29 CONTROLS on p132; P1-28 on p131.
* Device blocker: `android_get_status` -> `shell_access: ADB (not connected)`;
  `android_install_apk` returns "ADB is not connected".  Fix: open
  AntiGem -> Settings -> ADB Connect and connect (pair once, Wireless
  debugging on), then install p133 and capture native 2712x1220 screenshots
  of VIDEO, AUDIO (set SOUND FX to level 7 for 7 bright + 3 dark-red ticks)
  and CREDITS; update §6.13/ROADMAP P1-28b to verified and commit.
* Checked p132 native recording frames (`~/projects/p133/rec13/`): LATENCY
  clean in all sampled frames; older log upload was Dec 17 (not p132).
## Retail audit (SPECS/boot_and_menus.md §6.11, ROADMAP.json)
* `P1-30` CREDITS `[PROTOTYPE]™` logo/spacing; `P1-31` main-menu music/UI SFX
  cues; `P1-12b` interactive `storage.gfx` picker + dim QUIT; `P1-32` QUIT
  modal; `P1-27` CHEAT CODE; `P1-33` boot; `P1-34` mission loading.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | menu/HUD/dev/gamepad/options device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded (217 keys open); loose-vs-rcf unproven (`P1-07`) |
## Active gaps / blockers
* ADB disconnected -> P1-28b device verification pending.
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
# After ADB reconnect:
adb install -r /storage/emulated/0/Antigem/apk107/prototype-rs-p133.apk
# capture VIDEO/AUDIO/CREDITS via android_screenshot; then P1-30 CREDITS:
cargo test -q -p prototype-android --features winit-app --lib
```
