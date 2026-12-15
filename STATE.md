# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 113 — P1-26 option sub-page visuals fixed (device check pending)
**Active task:** `P1-10` Difficulty page (`protoselectdifficulty.gfx`, `mcButton0..5`)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-24`: `protoslider` meter bar baked white so `mul=0 + add` paints it
   red; device p124 shows AUDIO meters + amber highlight tick.
2. `P1-25`: rows interactive — slider taps map to meter ticks, toggles cycle
   their shipped list, BACK discards, APPLY writes
   `<data>/.proto_rust_cache/ui_options.cfg`. Device p125 verified.
3. `P1-26` (previews verified, device pending): UI bank DDS decode flips rows
   (gamma photo upright); `HudVertex` carries CXFORM `bias` so the shader is
   `texel*color + bias` and the `protolist__I17` alpha chevrons keep their
   mask; duplicate focus-band pass deduped (band r=79 vs retail 80); row
   pitch 32 + 5-row window; VIDEO opens on RESOLUTION.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired and interactive (P1-25); scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + fill/stroke tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue + menu SFX vocabulary; Android edge implemented |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Active gaps / blockers

* No AVM1: page reveals/labels/values are Rust equivalents (`P1-08`).
* `tglResolution` / controller-name / key-map rows have no edit path.
* Video settings stored but not applied to rendering (gamma/vsync/AA).
* Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`); HUD health
  bar too wide (`P1-14`); CONTROLS row geometry not measured.
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` pre-existing hunks, clippy pre-existing errors (`P0-05`/`P0-06`).

## Next command

```sh
adb install -r /storage/emulated/0/Antigem/apk107/prototype-rs-p126.apk
adb shell am force-stop com.prototype_rs.app
adb shell monkey -p com.prototype_rs.app -c android.intent.category.LAUNCHER 1
# VIDEO: upright photo, RESOLUTION focused, red band + chevrons + meters.
adb exec-out screencap -p > /storage/emulated/0/Antigem/rust/catalogs/device-p126.png
```

Then `P1-10` Difficulty, then `P1-11` Extras/Credits, `P1-12` SaveLoad,
`P1-13`, `P1-14`, CONTROLS geometry, `P1-08`.
