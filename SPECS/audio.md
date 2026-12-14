# Audio — archives, RADP, music cues, menu music and UI SFX

Status: **P1-15 implemented, gates green, device verification PENDING**
(`apk107/prototype-rs-p115.apk` is built and signed but the on-phone install
was blocked at the system "Update" prompt — see `ROADMAP.json` P1-15).  Until
the device log below is captured this section is *not* device-verified.
Anything marked `[UNVERIFIED_HYPOTHESIS]` is not decoded fact.

## 1. Containers and codecs (already verified before P1-15)

| Layer | What we decode | Evidence |
| --- | --- | --- |
| `.rcf` archives | ATG Cement directory + member spans; audio lives in `00audio.rcf`, `01audio.rcf` (`audio\english\AudioFile\…`) and the loose `audio\boot_strap.p3d` | `prototype-rcf` `name_table` tests on the committed `audio_00/01_*` fixtures |
| `AudioFile` P3D chunk | name, RADP version (1 = mono, 2 = two interleaved mono streams), sample rate, format tag, payload | `prototype-audio::AudioClipCatalog`, `prototype-p3d` AudioFile parser |
| RADP payload | standard IMA ADPCM, 20-byte blocks (`step, 0, i16 predictor, 16 data`), low nibble first | `prototype-audio::radp` (100.0000 % block continuity over 191 295 real blocks) |
| Session mix format | 48 000 Hz stereo i16, mixer voices resampled from 44.1/32 kHz at spawn | `SESSION_RATE_HZ` in `prototype-engine::gameplay_sounds` |

`[EVIDENCE: audio\boot_strap.p3d — 70 AudioFile clips, every payload decodes,
0 failures; `prototype-bin list-audio` output]`

## 2. Front-end music cue (menu background music)

```
boot_strap.p3d patch  fe_music        class music_player, loop = true, volume = 1
                      └─ filename      e02m02_ambient
front_end cue         (boot_strap)     the attract graph
```

* The app serves it as the **frontend bed**: `MissionSystem::enter_frontend()`
  → `MusicGraph` → shard index → `00audio.rcf`
  `audio\english\AudioFile\e02m02_ambient.p3d` (7 179 157 B, 48 kHz stereo),
  spawned as a tagged looping voice on the `music` bus.
* P1-15 applies the player's MUSIC slider (`SettingAudioMusicVolume`, 0..10,
  shipped value 10) as the bed gain.

`[EVIDENCE: audio\boot_strap.p3d `fe_music` patch body — block 66 census,
`filename = "e02m02_ambient"`, `loop = true`, `volume = 1`]`
`[EVIDENCE: Saves/profile.bin SettingAudioMusicVolume = 10 via
`prototype_save::retail::parse_profile`]`
`[EVIDENCE: device log 1797224655.205 — shard clip e02m02_ambient served from
00audio.rcf; 5743232 frames, tag 1, loop true, vol 1.00]`

## 3. UI navigation SFX (P1-15)

The shipped GFx movies name **two** navigation-sound families and one set of
sound-object events:

| Movie | Installer / patch names | Family |
| --- | --- | --- |
| `protooptions.gfx` | `InstallMainMenuNavSounds` | main menu |
| `protovideooption.gfx`, `protoaudiooption.gfx`, `protocontrolleroption.gfx` | `InstallHighTechNavSounds`, plus inline `snd_PlayPatch("fe_move" / "fe_select")` | high-tech |
| `protodevmenu.gfx`, `protolist.gfx`, `protodebug.gfx` | `snd_PlayPatch`, `SM_MENU_NAV_EDGEHIT` / `SM_MENU_NAV_SUCCESS` / `SM_SLIDER_MOVE` | high-tech |

Events the AVM1 emits (from the bytecode, not from layout guesses):

| AVM1 call | Event |
| --- | --- |
| `managers.sound.PlaySound(managers.sound.SM_MENU_NAV_SUCCESS)` / `snd_PlayPatch("fe_move")` | cursor move |
| `… SM_MENU_SELECT` / `snd_PlayPatch("fe_select")` | confirm |
| `… SM_MENU_BACK` | back / cancel |
| slider `SetValueInternal` → `SM_SLIDER_MOVE` | slider step |

`[EVIDENCE: art\hud\protovideooption.gfx AVM1 — `OnInput` pushes
`managers.sound.SM_MENU_BACK` into `PlaySound`, the activate arm pushes
`SM_MENU_SELECT`; the same movie's list-control bodies push `fe_move` /
`fe_select` into `snd_PlayPatch`]`
`[EVIDENCE: string pools of protooptions / protovideooption /
protoaudiooption / protocontrolleroption / protodevmenu / protolist]`
`[EVIDENCE: re/arefaris/src/code/engine/statics/hudnames.cpp — the
`ui_fe_ht_locked` / `ui_fe_woi_nav` name table next to the other UI names]`

### Clip binding (DESIGN, anchored on proven names)

| Family | Nav | Select | Back | Slider | Tab |
| --- | --- | --- | --- | --- | --- |
| Main | `ui_fe_main_nav` | `ui_fe_main_select` | `ui_fe_main_back` | — | — |
| HighTech | `ui_fe_ht_nav` | `ui_fe_ht_select` | `ui_fe_ht_back` | `ui_fe_ht_slider` | `ui_fe_ht_tab` |

All ten clips are real `boot_strap.p3d` clips (44 100 or 48 000 Hz, mono or
stereo).  The patch-object → clip binding lives in `audio\global.p3d`'s patch
bodies, which are **not** loose on this install and not in the block-63 shard
index, so the per-family clip choice is ours and documented as DESIGN — the
names, the families and the event triggers are proven.

`[UNVERIFIED_HYPOTHESIS]` the exact clip played for `SM_MENU_NAV_EDGEHIT`
(no `edgehit` clip exists in the proven vocabulary; our nav does not wrap, so
no edge-hit event is emitted yet).

### Where the events are emitted (P1-15)

* Main menu: cursor move → Main/Nav; `NEW` / `DEV` / `OPTIONS` activate →
  Main/Select.
* Options overview: row move → Main/Nav; row open → Main/Select; BACK →
  Main/Back.
* VIDEO / AUDIO / CONTROLS sub-pages: nav button activate → HighTech/Select;
  BACK → HighTech/Back.
* Dev menu: arrow/list buttons and row taps → HighTech/Nav or Select; leaving
  the screen → HighTech/Back; Escape uses the page's family.

## 4. Device output edges

| Platform | Edge | Status |
| --- | --- | --- |
| Linux/Windows (PC) | `prototype-audio::cpal_out` (CPAL → ALSA/WASAPI), feature `audio-cpal` | host-tested |
| Android | `prototype-android::audio_track` — framework `AudioTrack`, `STREAM_MUSIC`, `MODE_STREAM`, 48 kHz stereo, 1024-frame blocking writes, audio-focus gain requested/abandoned, opened on resume / released on suspend | built + signed; **needs device test** |

The Android edge drains the **same** `Arc<Mutex<RingSink>>` the per-frame
`AudioOut::tick` fills — one buffer, one writer, one reader (the CPAL shape).
CPAL's Oboe backend needs a CMake build of the vendored Oboe sources, which
this on-device toolchain does not carry, hence the framework route.

`[EXPECTED device log (not yet captured) — `ui audio: Android device edge
open`, `ui audio: audio focus -> 1`, `ui audio: Main Nav → "ui_fe_main_nav"`,
`… HighTech Back → "ui_fe_ht_back"`, `ui audio: AudioTrack released after N
write(s)`]`

## 5. Honest gaps

1. **Audio-focus loss** is not handled: the focus listener is `null` (a Java
   class would have to ship in the APK), so another app taking focus does not
   pause the mix.
2. **`audio\global.p3d` patches** (the `fe_move` / `fe_select` / `SM_*`
   objects' real clip lists) are not decoded — see the DESIGN table above.
3. **Movie audio on Android** still uses the CPAL edge only; the boot/ambient
   Bink audio is silent under `audio_track` (the gameplay ring is the wired
   one).  Wiring a second `AudioTrack` over the movie ring is queued.
4. **Volume application** covers the frontend bed (MUSIC) and the UI SFX
   (SOUND FX); dialogue and in-game music still play at gain 1.0.
5. **Pause-menu music** (`pause_menu_music`, named in
   `hudnames.cpp`) is not wired.
