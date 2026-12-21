# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 125 — P1-12b shipped `storage.gfx` save picker + P1-34b ANR mitigation
**Active task:** P1-12b `in_progress` · **Next queued:** P1-31 menu music / UI beep
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 wins
1. P1-34: decoded + implemented shipped `protoloading.gfx`
   (`art.rcf`) as `Screen::Loading`: red additive vignette (mcFrame
   d6/d9/d12 + mcPulsingBg), looping mcLogo/spinner, 15 cps
   StdTypeWriter hint + blinking ` |` cursor, 4 s rotation, 64 text-bible
   hints (`_WIN32_KEYB` preferred, `%0:BUTTONxx` resolved), centered
   `mcHint` via `mTypeGuide.textWidth`.
2. NEW is unblocked during background world boot: `NEW -> DIFFICULTY ->
   confirm_difficulty (fe_PrepareGame/fe_StartGame) -> Loading -> (worker
   lands + 0.4 s fade / tap or Enter skip) -> Game`.  Offline preview
   matches retail reference (hint left 169.6 px vs 170; glow samples).
3. P1-34b (p135 device verdict PASS visual/flow; ANR on NEW after
   world_boot done): first-game-frame offscreen readback opt-in
   (`PROTOTYPE_CAPTURE_WORLD_FRAME=1`), 4 staged `game frame:` probe logs,
   `prototype-rs.log` 4 MiB rotation (`log_rotate.rs`, 2 tests). Gates:
   android **218/1**, gfx **53**, render **173**, save **38**.
## P1-12b (in progress): storage.gfx save picker
* Decode `storage.gfx` (`Select entry to load`, slot rows, thumbnails,
  red selection bar, OK/CANCEL hints) over `protosaveload.gfx`; rows from
  `SaveDirectory::scan()`; dim QUIT; CANCEL/B/Esc -> MAIN MENU; OK/double
  tap -> `sgm_LoadGame`/Loading.  Spec: `SPECS/save_picker.md`.
* Reference: `Prototype Real Game Images/save game select.jpg`; fixtures
  `storage.gfx` (31289 B), `protolistsaveimages.gfx` (4241 B),
  `protosaveload.gfx` (11127 B); decoded AVM1
  `p136/storage.actions.txt` (5357 lines) + `p136/storage.tree.txt`.
* Real saves: `Saves/slot-A.bin` (16600 B), `slot-B.bin` `MEMORY IN
  DEATH( 2 )` [NORMAL] counter 33 mission e01m01, `profile.bin`.
## Open gaps / queue (ROADMAP priorities 2-8)
1. P1-31 P1-31 main-menu music (`e02m02_ambient` wrong) + 38-44 s audio delay +
   UI click gain/cues.
3. P1-32 QUIT modal (`quit.jpg`); P1-27 CHEAT CODE; P1-30 CREDITS logo.
4. P1-29b OPTIONS polish: clipped DEFAULT CONTROLLER `Keyboard +`,
   RESOLUTION `gap`, gamma row 0 unreachable, re-decoding sub-pages.
5. P1-33b boot Logos Bink silent (first audio is tap click).
## Retail audit / blockers
* No AVM1 (`P1-08`); `%0:BUTTON` keyboard labels `[UNVERIFIED_HYPOTHESIS]`;
  HUD health bar (`P1-14`); touch-stick `error` labels; joystick overlaps
  minimap (`P1-17`); HARD unlock; 217 save keys; legacy skinned warnings.
* ADB `localhost:44797`; `adb shell input` fails `INJECT_EVENTS` (no
  root/Shizuku); Ghidra provider unavailable on arm64 (`rea` via `node`);
  `cargo fmt --check` pre-existing hunks; clippy pre-existing `prototype-pe`
  error.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | boot + menu/HUD/dev/gamepad/options/loading device-verified; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds + word wrap; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; profile+slot-A/B decoded; loose-vs-rcf unproven (`P1-07`) |
## Next command
```sh
# Read STATE.md -> ROADMAP.json P1-12b -> SPECS/boot_and_menus.md §6.10/§6.11,
# re_notes/storage.actions.txt + storage.gfx before editing; one atomic task.
cargo test -q -p prototype-android --features winit-app --lib
```
