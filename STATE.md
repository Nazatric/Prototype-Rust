# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 110 — P1-15 menu music + UI SFX through an Android `AudioTrack` edge (2026-12-14)
**Active task:** `P1-15` — device verification (APK built, install confirm blocked)
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-20`: OPTIONS rows open `protovideooption.gfx`, `protoaudiooption.gfx`,
   `protocontrolleroption.gfx` on demand; nav, highlight, `profile.bin` values,
   BACK -> OPTIONS -> MAIN MENU. Device-verified on `apk107/prototype-rs-p120.apk`.
2. `P1-15` code: front-end bed gain follows the profile MUSIC slider; the shipped
   `ui_fe_main_*` / `ui_fe_ht_*` nav families play on cursor move / confirm /
   back in the main menu, Options, the three option sub-pages and the dev menu;
   new `prototype-android::audio_track` drains the SAME `AudioOut` ring through a
   framework `AudioTrack` (48 kHz stereo, `STREAM_MUSIC`, audio focus requested /
   abandoned, opened on resume, released on suspend). CPAL/Oboe is not
   buildable in this toolchain (no oboe crate, no cmake).
3. Gates green: **175** prototype-engine (2 new P1-15 tests), **170**
   prototype-render, **49** prototype-gfx, **179 / 1 ignored** prototype-android
   `winit-app`; `cargo check --target aarch64-linux-android` clean.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired, no row navigation; scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue + menu SFX vocabulary; **Android device edge needs the device test**; `audio\global.p3d` patch bindings undecoded |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Active gaps / blockers

* **P1-15 device test blocked:** the Package Installer's confirm dialog
  ("Do you want to update this app?") exposes only `Cancel` to accessibility and
  injected touches on the `Update` button are swallowed, so
  `apk107/prototype-rs-p115.apk` is NOT installed yet; one manual tap is needed.
* No AVM1: page reveals/labels/values are Rust equivalents (`P1-08`).
* Video preview photo missing (`P1-21`), gamma anchor (`P1-22`); VIDEO page nav
  flash (`P1-23`) and AUDIO meter bars (`P1-24`) queued from device notes.
* Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`); HUD health bar (`P1-14`).
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` 6394 hunks, clippy 20 errors (pre-existing; `P0-05`/`P0-06`).

## Next command

```sh
# phone: ZArchiver -> apk107 -> prototype-rs-p115.apk -> Install -> tap Update
cd /storage/emulated/0/Antigem/rust && grep 'ui audio' /storage/emulated/0/Antigem/prototype-rs.log
```

Then walk `MAIN MENU -> OPTIONS -> AUDIO -> BACK -> DEV MENU` and confirm the
log shows `ui audio: Android device edge open`, `audio focus -> 1` and one
`ui audio: <family> <event> -> "ui_fe_*"` line per tap; afterwards pick `P1-21`.
