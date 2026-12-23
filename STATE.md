# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)
**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 126 — P1-12b picker + live GitHub progress dashboard (P0-07 verified)
**Active task:** P1-31 menu music / UI beep · **Device check pending:** P1-12, P1-12b
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`
## Last 3 wins
1. P0-07: live progress dashboard at https://nazatric.github.io/Prototype-Rust/
   (`site/` + `scripts/gen_site.py` + `.github/workflows/pages.yml`, auto-deploys on
   push to `main`; old remote history kept at `archive/legacy-main`). Shows 27/83
   verified tasks, task treemap, gates, crate audit, specs, devlog and 6 screenshots.
2. P1-12b: `PageId::SaveLoad` composites shipped `storage.gfx` root
   frame 20 over `protosaveload.gfx`: centred `Select entry to load`,
   `saveentry` rows from `SaveDirectory::scan()` (slot-A / slot-B /
   `Create new slot`), `protolistsaveimages` thumbnails, red selection
   bar, `OK`/`CANCEL` hints, dim labelled QUIT, surface hit rects.
3. `app.rs` routing: row tap selects, second tap / OK / Enter on a valid
   slot logs `sgm_LoadGame` + enters `protoloading.gfx` (P1-13
   world-state gap), CANCEL / Escape / Backspace -> main menu, arrows
   move cursor.  Preview `p136/prev_picker/page-saveload-reveal0.png`
   matches retail geometry (title x≈609..790 y≈82..100, OK x≈411..434,
   CANCEL x≈921..991, rows x≈402..1003 pitch 97).
   Specs: `SPECS/save_picker.md` + `SPECS/boot_and_menus.md` §6.10.
   Gates: save **43**, android **218 pass / 1 ignored**, render **173**, gfx **53**.
## P1-12b notes / honest differences
* Retail `save game select.jpg` is the SAVE flow over DIFFICULTY (dark
  panel + scrollbar); load flow follows PC `noDialogBox=true` (panel and
  `mcSlotList` hidden, overlay rows).  No AVM1 interpreter (`P1-08`).
* Load-flow default selection not decoded; port starts row 0
  `[UNVERIFIED_HYPOTHESIS]`.  Corrupt/New rows log and do nothing on OK.
* APK `apk107/prototype-rs-p136.apk` built; device install/tap pending
  (ADB `localhost:44797` disconnected).
## Open gaps / queue (ROADMAP priorities 2-8)
1. P1-31 main-menu music (`e02m02_ambient` wrong) + audio delay + UI beep.
2. P1-32 QUIT modal (`quit.jpg`); P1-27 CHEAT CODE; P1-30 CREDITS logo.
3. P1-29b OPTIONS polish (clipped `Keyboard +`, RESOLUTION gap, gamma,
   subpage cache); P1-33b boot Logos Bink audio.
4. P1-13 world-state restore from slot container; P1-08 AVM1.
## Retail audit / blockers
* ADB `localhost:44797` down; `adb shell input` fails `INJECT_EVENTS`
  (no root/Shizuku); Ghidra provider unavailable on arm64 (`rea` via
  `node`); no `jq`, no PIL/ImageMagick (`ffmpeg` + Python available).
* `cargo fmt --check` pre-existing hunks; clippy pre-existing
  `prototype-pe` error.  Never modify protected DCIM recordings.
## Crate audit (19)
| crates | status | note |
|---|---|---|
| android, render, rcf, engine, video, input, refl, common, math, pe, bin, demo | working | boot + menu/HUD/dev/gamepad/options/loading/picker; no sky/fog/shadows |
| gfx | partial | parse + fill/stroke + label bounds + word wrap; **no AVM1** |
| p3d, stream | partial | geometry/anim/skin + cells proven; BC/ASTC + Manhattan pending |
| audio, lua, save, boot | partial | banks/menu SFX edge; Lua parse only; slots/picker rows decoded; loose-vs-rcf unproven (`P1-07`) |
## Next command
```sh
# P1-31: read STATE.md -> ROADMAP.json P1-31 -> SPECS/audio.md; one atomic task.
cargo test -q -p prototype-android --features winit-app --lib
# Dashboard refresh after any ROADMAP/SPECS/source change:
python3 scripts/gen_site.py --check && python3 scripts/gen_site.py
```
