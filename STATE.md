# STATE — Prototype (2009) Rust + wgpu rewrite (hybrid headless ECS)

**Phase:** 1 — boot, input, main menu, dev menu, menu audio
**Block:** 109 — P1-20 option sub-pages decode and paint (2026-12-14)
**Active task:** `P1-21` — decode the skipped `DefineShape4` tags / video preview photo
**Data:** `/storage/emulated/0/Antigem` · refs `re/arefaris`, `re/pablopenna`, `Always Use this/Prototype UE 5.9`

## Last 3 verified wins

1. `P1-20`: OPTIONS rows open `protovideooption.gfx`, `protoaudiooption.gfx`,
   `protocontrolleroption.gfx` on demand; nav VIDEO/AUDIO/CONTROLS top-to-bottom,
   active row bracketed + amber, rows painted from `Saves/profile.bin` via
   path-addressed overrides, engine-only rows hidden, Back returns to the cached
   Options page (Escape pops too). Device-verified 2026-12-14 on
   `apk107/prototype-rs-p120.apk` (3.1 MB): all three pages, nav highlight,
   values from `profile.bin`, BACK -> OPTIONS -> MAIN MENU.
2. Import-id aliasing fixed: `Movie::link_with` drops placements whose character
   the parser skipped and returns the id to the allocator — that was the 954 px
   black bar over the video page. Mutual sprite references still clone once.
3. Gates: **170** prototype-render, **49** prototype-gfx, **179 / 1 ignored**
   prototype-android `winit-app`; dev menu -> `Infected_Test` still loads the
   3D Manhattan world on device.

## Honest crate audit (19)

| crates | status | note |
|---|---|---|
| prototype-android, -render, -rcf, -engine, -video, -input, -refl, -common, -math, -pe, -bin, -demo | working | device-verified menu/HUD/dev menu/gamepad; Options + 3 sub-pages wired, no row navigation; scene lacks sky/fog/shadows |
| prototype-gfx | partial | real GFX/SWF parse + tessellation + label-aware bounds; **no AVM1 interpreter** |
| prototype-p3d, -stream | partial | geometry/anim/skin + cell scan proven; BC detect/ASTC cache and full Manhattan pending |
| prototype-audio | partial | banks + mission music cue; menu music/UI SFX not wired (`P1-15`) |
| prototype-lua | partial | compiled Lua 5.1 parse; mission execution limited |
| prototype-save, -boot | partial | profile.bin decoded, 217 keys unresolved; loose-vs-rcf precedence unproven (`P1-07`) |

## Active gaps / blockers

* No AVM1: page reveals/labels/values are Rust equivalents (`P1-08`); sub-pages
  cannot move between rows or change a value, `ProtoList.Initialize` row layout
  not emulated. `%0:BUTTON01/02` glyphs not drawn.
* Video preview photo missing (`DefineShape4` skip, `P1-21`), gamma anchor not
  loaded (`P1-22`), page's authored gradient band hidden.
* Extras/Difficulty/Credits/SaveLoad pending (`P1-10`…`P1-12`); HUD health-bar
  scale (`P1-14`).
* Install path is manual (ADB disconnected): ZArchiver -> apk107 -> prototype-rs-p120.apk
  -> Install; Package Installer confirms. PIN only for keyguard prompts.
* Ghidra native decompiler is x86-only here → use `re/tools/x86dis.py`.
* `cargo fmt --check` 6394 hunks, clippy 20 errors (pre-existing; `P0-05`/`P0-06`).

## Next command

```sh
cd /storage/emulated/0/Antigem/rust && bash scripts/health_check.sh
```

Then build the APK, install via Package Installer, walk
`Main Menu → OPTIONS → VIDEO / AUDIO / CONTROLS` (highlight + brackets, values
from `profile.bin`, BACK returns, dev menu + 3D world unaffected), then start
`P1-21`: decode the skipped `DefineShape4` tags (`protovideooption` id 3,
`protolist` id 32).
