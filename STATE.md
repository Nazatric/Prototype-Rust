# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 114 — P1-26 device-verified: option sub-page visuals match retail (2026-12-15)
**Active task:** `P1-10` Difficulty page (`protoselectdifficulty.gfx`, `mcButton0..5`)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-24`: `protoslider` meter bar baked white so `mul=0 + add` paints it
   red; device p124 shows AUDIO meters + amber highlight tick.
2. `P1-25`: rows interactive — slider taps map to meter ticks, toggles cycle
   their shipped list, BACK discards, APPLY writes
   `<data>/.proto_rust_cache/ui_options.cfg`. Device p125 verified; p126 boot
   log confirms `18 APPLY override(s)` reload.
3. `P1-26`: UI bank DDS rows flipped (gamma photo upright), CXFORM `bias`
   in `HudVertex`/`HUD_WGSL` (`texel*color + bias`, chevron alpha mask),
   duplicate band pass deduped, row pitch 32 + 5-row window, VIDEO opens on
   RESOLUTION, and swapchain prefers non-sRGB `Rgba8Unorm` (fixes double
   gamma: photo 134→61 vs retail 58; band 139→72–79 vs retail 80–90).
   Device-verified on `apk107/prototype-rs-p126.apk`.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired, interactive, retail-accurate; scene lacks sky/fog/shadows |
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
cargo run -q -p prototype-gfx --example difficulty_probe
# then implement P1-10 Difficulty page (PageId::Difficulty,
# art\hud\protoselectdifficulty.gfx, EASY/NORMAL enabled + HARD disabled)
cargo test -q -p prototype-android --features winit-app --lib
```

Then `P1-11` Extras/Credits, `P1-12` SaveLoad, `P1-13`, `P1-14`, CONTROLS
geometry, `P1-08`.
