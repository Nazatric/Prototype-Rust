# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 112 — P1-25 device-verified: option rows edit + APPLY sidecar (2026-12-14)
**Active task:** `P1-10` Difficulty page (`protoselectdifficulty.gfx`, `mcButton0..5`)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-23`: `mcOptionButtons` frames 1..30 blink the nav rows; frames 0 and 31
   are identical, so `page_skip_intro` holds the settled frame from the first
   converted frame. Device p124: VIDEO opens with no CONTROLS/AUDIO flash.
2. `P1-24`: the `protoslider` meter bar is a flat **black** `protolist__I1D.dds`
   fill whose lit colours come from `mul=0 + add`; baked white so the add is the
   pixel. Device p124: AUDIO meters red with the amber highlight tick.
3. `P1-25`: rows are interactive — slider taps map onto meter ticks, toggles
   cycle their shipped list, BACK discards, RESTORE DEFAULTS repaints
   `SHIPPED`, APPLY commits and writes
   `<data>/.proto_rust_cache/ui_options.cfg` (the retail save is never
   rewritten). Device p125: VSYNC ON->OFF, gamma tick moved, APPLY wrote the
   sidecar and popped back. Gates: **52** gfx, **171** render, **185 / 1
   ignored** android.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired and interactive (P1-25); scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + fill/stroke tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue + menu SFX vocabulary; Android edge implemented, **device test now possible via ADB** |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Active gaps / blockers

* No AVM1: page reveals/labels/values are Rust equivalents (`P1-08`).
* `tglResolution` / controller-name / key-map rows have no edit path (`P1-25` gap).
* Video settings are stored but not applied to rendering (gamma/vsync/AA).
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

Next: `P1-10` Difficulty, then `P1-11` Extras/Credits, `P1-12` SaveLoad, `P1-13`, `P1-14`, `P1-08`.
