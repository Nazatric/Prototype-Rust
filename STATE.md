# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 111 — P1-23 nav INTRO skipped; P1-24 slider meter bars baked (2026-12-14)
**Active task:** device-verify `P1-23`/`P1-24` on `apk107/prototype-rs-p124.apk`, then interactive option rows + persistence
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
   118-120 fps.
4. `P1-23`: `mcOptionButtons` frames 1..30 blink the nav rows; frames 0 and 31
   are identical. `page_skip_intro` holds the settled frame from the first
   converted frame (`enter_page` calls it).
5. `P1-24`: the `protoslider` meter bar is a flat **black** `protolist__I1D.dds`
   fill whose lit colours come from the placement's `mul=0 + add`; the fill is
   now baked white in the page movie so the add is the pixel (off/on/highlight).
6. Gates at this commit: **52** gfx, **171** render, **181 / 1 ignored**
   android `winit-app`.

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
* Option must be **interactive**: rows navigate, sliders change, DEFAULTS/APPLY persist to `Saves/profile.bin`.
* Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`); HUD health bar (`P1-14`).
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` 6394 hunks, clippy 20 errors (pre-existing; `P0-05`/`P0-06`).

## Next command

```sh
adb install -r /storage/emulated/0/Antigem/apk107/prototype-rs-p124.apk
adb shell am force-stop com.prototype_rs.app
adb shell monkey -p com.prototype_rs.app -c android.intent.category.LAUNCHER 1
# VIDEO: rows appear immediately (no flash); AUDIO: meters red/amber.
adb exec-out screencap -p > /storage/emulated/0/Antigem/rust/catalogs/device-audio.png
grep -E "slider meter bar|page '" /storage/emulated/0/Antigem/prototype-rs.log | tail
```

Next: interactive option rows + persistence, then `P1-10`…`P1-14`, `P1-08`.
