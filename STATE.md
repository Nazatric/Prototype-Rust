# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 110 — P1-21/P1-22 device-verified preview art; P1-15 audio verified (2026-12-14)
**Active task:** `P1-23` VIDEO nav flash, then `P1-24` AUDIO meter bars (ADB connected, p123 installed)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-21`: tag 83's `LINESTYLE2` flag word was being read as colour bytes; all
   six shipped `DefineShape4` tags now decode (`skipped_shapes` empty on all 27
   movies) and `tess::stroke_mesh` draws their outlines. Device p123 shows the
   VIDEO page's left/right rails and corner brackets.
2. `P1-22`: `Movie::load_into_placement` emulates
   `mcGammaImageAnchor.Load("protogammaimage.gfx")`; the missing texture turned
   out to live in `art\hud\protogammaimage.p3d.rz` (4th `UI_BANK_MEMBERS`).
   Device p123 shows the shipped Manhattan street preview photo.
3. `P1-15` device-verified by ADB: `audio focus -> 1`, AudioTrack open 48 kHz
   stereo, `Main Nav/Select/Back` + `HighTech Select/Back` named clips logged;
   118-120 fps. Gates: **52** gfx, **171** render, **179 / 1 ignored** android.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired, no row navigation; scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + fill/stroke tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue + menu SFX vocabulary; Android edge implemented, **device test now possible via ADB** |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Active gaps / blockers

* No AVM1: page reveals/labels/values are Rust equivalents (`P1-08`).
* VIDEO page nav flash (`P1-23`) and AUDIO meter bars (`P1-24`) queued from
  device notes; then option rows interactive + persisted (`P1-25` idea).
* Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`); HUD health bar (`P1-14`).
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` 6394 hunks, clippy 20 errors (pre-existing; `P0-05`/`P0-06`).

## Next command

```sh
# reproduce P1-23: from OPTIONS, tap VIDEO once (cursor) then again (open)
# and capture the first ~0.5 s of the page transition, e.g.
adb shell screenrecord --time-limit 3 /sdcard/p123-video.mp4
adb pull /sdcard/p123-video.mp4 /storage/emulated/0/Antigem/rust/catalogs/
grep -E "front-end: 'protovideooption'|page '" /storage/emulated/0/Antigem/prototype-rs.log | tail
```

Then P1-23 (nav flash), P1-24 (AUDIO meters), interactive rows + persistence,
P1-10…P1-13, P1-14, P1-08.
