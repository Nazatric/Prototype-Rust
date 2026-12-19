# Retail boot & startup sequence (P1-33)

Status: implemented + offline-verified; device check on `p134` below.
Sources are the shipped `art.rcf` GFx movies, `movies.rcf` Bink movies,
`prototypeenginef.dll`, `re/arefaris`, and `re/analysis/textbible.tsv`.

## 1. Native boot flow (`FrontEndState`)

* Startup screen table `0x1109ca14` = `art\hud\protolegalscreen.gfx` then the
  22 front-end screens (including `protostart.gfx` @ `0xe185a0`).
* `FrontEndState::Enter` (`0x104dd060`): loads `art/hud/fe_frontend.p3d`,
  `LoadFlashFile(0x1109ca14, 0x72)`, `SetMouseVisible(false,false)`
  (thunk `0x10881220` / `0x108644b0`), `AS_InstallFrontEndFESounds`, sets
  flags BootUpDone `+0x5c`, started `+0x5d`, StartUpFlowActive `+0x5e`.
* `FrontEndState::Update` (`0x104dd530`):
  * `started == 0`: if no ambient playing, not playing a movie and
    `!attractMoviePlayed`, `bootIndex++ -> 0` plays
    `movies/activisionRadicalLogos.bik` via `PlayMovie(..., flag=1)`.
    While a movie plays, `0x1088c370` (controller accept) skips it through
    `StopMovie()` and sets `+0x71 = 1`. When `IsMoviePlaying()` becomes
    false: `bootIndex++ -> 1`, `started = 1`, `AS_AutoForward("START")`
    (`0x10872920` copies the name and invokes the Scaleform hook),
    `Unknown1085FC10(1)`.
  * `started == 1 && !attractMoviePlayed`: syncs the ambient movie
    (`fe_ambientMovie_start.bik` @ `0x1109ca70`, `fe_ambientMovie_1.bik` @
    `0x1109ca74`); if `proto::IsDevSelectStarted()` (`0x1126e46c`) requests
    game state 2.
  * Attract table `movies/attract.bik` (string `0xe18b7b`, logos string
    `0xe18b93`): on completion emits `AS_Event("PFE","AttractMode","Complete")`,
    clears `+0x70/+0x6c`, calls `Unknown1085FC10(1)` and `0x1002a11c`
    (duck MixEvent + resume paths).
* `re/arefaris/src/code/proto/frontendstate.cpp` implements the same
  `PlayAmbientMovie` / `StopAmbientMovie` / `PlayAttractMovie` contract:
  `StopAmbientMovie` stops the movie and emits `AS_Event`; `PlayAttractMovie`
  sets the attract flag and stops the ambient.

[EVIDENCE: prototypeenginef.dll `FrontEndState::Enter` @ `0x104dd060`,
`FrontEndState::Update` @ `0x104dd530`, `0x10872920` `AS_AutoForward`,
`0x1088c370` accept/skip, `0x108644b0`, `0x1126e46c` via rea/ghidra]
[EVIDENCE: re/arefaris/src/code/proto/frontendstate.cpp
`PlayAmbientMovie`/`StopAmbientMovie`/`PlayAttractMovie`]

## 2. Legal screen (`art\hud\protolegalscreen.gfx`)

* Archive member hash `0xB3A404C6`, 11,695 B; 1280x720, 272 frames @ 60 fps,
  13 sprites, 1 text, 7 images, 1 font. Imports `gfxfontlib.swf` BodyFont;
  exports `StdTypeWriter` `#1`, `commonregisters`, `stdcontrol`,
  `prototypewriter` (typing component).
* Root timeline (raw SWF frame counters):
  * f0 `DoAction`: function definitions + `Initialize01`; f1 `Initialize02`;
    f59 `Initialize03`; f73 `Initialize04`; f153 `stop`;
    f154 label `WAIT_FOR_OUTRO`; f254 `mOutroStarted = true` + label
    `OUTRO`; f270 `mcFrame.gotoAndPlay('DATA_OUTRO')` +
    `mcRedLine._visible = false`; f271 `GotoNextScreen()` (`fe_BootUpIsDone`)
    + `stop`.
  * `Initialize04`: `$LEGALTEXTRADICAL` default, Win32 uses
    `$LEGALTEXTRADICAL_WIN32` and shifts `mcText._y -= 18`;
    `mcTypeWriter.Start(mcText.mLegalText, undefined, keyText, 1, 20, 0.0,
    OnTypingComplete, undefined)`; `mLegalText._visible = true`;
    managers `OnNewScreen('protolegalscreen')`; `fe_SetMouseVisibility(false,false)`;
    registers `OnInput`. `OnTypingComplete` -> `gotoAndPlay("WAIT_FOR_OUTRO")`.
  * `OnInput`: ignores input after `mOutroStarted`, else delegates to
    `managers.focus.HandleDefaultInputs` — retail has no legal skip.
* `prototypewriter.Update`: `mFrameCounter += 1`; while unfinished and
  `mFrameCounter % mUpdateInterval == 0` (interval 1): advance `mIndex` and
  play `PROTO_LOADING_HINT_TYPE`; at the end set `mIsFinishedTyping` and call
  `mCallback()`. The displayed prefix is `stringExtract(1, mIndex)`.
  `mcTypeWriter` sprite#1: f0 `stop`, f1 label `UpdateTypeWriter`, f2
  `Update();`.
* Timing formula (decoded): text length `len` = 253 (`LEGALTEXTRADICAL_WIN32`)
  or 153 (`LEGALTEXTRADICAL`); `complete = 73 + len`; at elapsed frame `e`:
  `root = e < 153 ? e : e < complete ? 153 : min(154 + (e - complete), 271)`;
  `typed = clamp(e - 73, 0, len)` for `e >= 73`. Total = `73 + len + 118`
  frames: Win32 444 frames = 7.4 s, non-Win32 344 frames = 5.73 s.
* Visual timeline: f0 d1 sprite#13 scale(1.250,1.406) t=(640,360) holding
  `mcPulsingBg` sprite#4 (411f, `protolegalscreen__I2.dds` / I5/I8/IB);
  d21 full-screen gradient; f25 `mcTypeWriter` t=(969.5,319.4); f73 adds
  d23 `mcText` (sprite#26, `mLegalText` text#25 box=(-40,18034,-40,2374),
  colour [255,204,153,255], BodyFont24, align left, html empty) at
  y=532.7 (Win32 `_y -= 18` -> 514.7), d11 alpha153; f153 d11/d21 alpha0,
  mcText alpha255; f254 mcText alpha0; f271 mcText y=609.7.
* Text bible: `LEGALTEXTRADICAL` (153 chars) / `LEGALTEXTRADICAL_WIN32`
  (253 chars, adds the Alienware clause).
* Port: `FrontEnd::open_boot` loads the movie with its imports, shifts
  `mcText` by -18, writes the escaped prefix into field #25 (word-wrapped);
  `BootSequence::legal_paint` reproduces the formula. A touch/key/click
  during Legal skips to Logos as a documented port convenience
  `[UNVERIFIED_HYPOTHESIS]` (retail has no legal skip; added so a touch
  device is never trapped for 7.4 s).

[EVIDENCE: art.rcf `art\hud\protolegalscreen.gfx` hash `0xB3A404C6`
11,695 B, raw timeline + AVM1 dump via re/tools/avm.py]
[EVIDENCE: art.rcf `art\hud\stdframe.gfx` hash `0x6ED103F3` 17,381 B,
`StdTypeWriter` import]
[EVIDENCE: re/analysis/textbible.tsv keys `LEGALTEXTRADICAL`,
`LEGALTEXTRADICAL_WIN32`]

## 3. Boot movie & attract movie (`movies.rcf`)

* `movies\activisionRadicalLogos.bik`: hash `0x58B1E21C`, 21,244,780 B,
  1280x720, 427 frames, 29.97 fps, 14.248 s, 4 audio tracks; played once
  after Legal (`PROTO_LEGAL` frame 271 -> `fe_BootUpIsDone`).
* `movies\attract.bik`: hash `0xC3530B3E`, 95,081,704 B, 1280x576,
  2097 frames; started after 30 s in `protostart`
  (`DELAY_FOR_ATTARCT = 30`); completion or any accept returns to
  `protostart` with the idle clock reset and ambient resumed.
* Port: `App::step_boot` resolves the movie via `find_movie_by_name`
  (`activisionRadicalLogos` / `attract`), opens `MoviePlayerState`, builds
  the GPU texture lazily, and routes `ended`/decode failure through
  `FrontEnd::boot_movie_finished` (never traps on black if the movie is
  missing).

[EVIDENCE: movies.rcf Bink headers via movie.rs probes; prototypeenginef.dll
strings `activisionRadicalLogos.bik` @ `0xe18b93`, `attract.bik` @
`0xe18b7b`; `FrontEndState::Update` @ `0x104dd530`]

## 4. Start / autosave screen (`art\hud\protostart.gfx`)

* Archive member hash `0xC6C19EC3`, 20,147 B; 1280x720, 55 frames @ 64 fps.
  Imports `StdFrame.swf` -> `protofebuttonhint` (char 52),
  `gfxfontlib.swf` -> BodyFont/TitleFont; exports
  `__Packages.commonregisters`; 13 images `protostart__I*.dds`.
* Root timeline: f0 defines functions + `Initialize01`; f1 `Initialize02`;
  f3 label `Intro` + `OnIntro`; f16 `stop` (`Movie::stop_frame = Some(16)`);
  f17 label `Darken`; f32 `DarkenComplete(); stop`; f33 label `Outro` +
  `OnOutro`; f38 `GotoNextScreen` + `stop`; f39 label `PS3_Darken`; f54
  `PS3DarkenComplete`.
* `OnIntro`: on Win32 checks `fe_IsGamepadAvailable(-1)`; if available sets
  `mStartString = "$PRESS_BUTTON_TO_START_XENON"`, else keeps
  `$PRESS_BUTTON_TO_START` ("PRESS ENTER"); writes
  `mcTextIntro.mcStart.txtLabel.text = mStartString`; plays
  `snd_EnterFEStartScreen`. Non-Win32 skips the gamepad branch.
* `Initialize01`: registers `OnInput`, PFE `AttractMode` listener and
  `OnUpdate`; `snd_MixEvent(-1,false,"duck","fe_movie")`;
  `mcAutosave._visible = false`; `gStorage.SetData` noDialogBox=false /
  skipBG=true / useProvidedButtons=false; `VISITED_START = true`;
  `fe_SetStartUpFlowActive(true)`; `fe_StopAmbientMovie`;
  `fe_UpdateRichPresence`; managers `OnNewScreen('protostart')`.
  `Initialize02` at root f1 unlocks controllers,
  `fe_SetStorageAvailable(false)`, `ach_Reset`, then
  `fe_PlayAmbientMovie(true)`.
* `OnInput`: returns in attract/exiting; in attract accepts
  `(sID=="A" && controlID < 2) || (sID=="Start" && controlID > 1)` on PC,
  `sID=="Start"` otherwise. In start accepts controller accept; `dev` opt
  key calls `fe_PrepareGame("DevSelect","e01m01") + fe_StartGame`; non-PS3
  does `gotoLabel 'Darken'; play`; Win32 records `SettingsDefaultController`,
  if `fe_GetNumController(false) > 2` shows `$WARNING` /
  `$DEFAULT_CONTROLLER_WARNING` / `$OK` with callback `CheckForLogin`
  (`STAGE_DEFAULT_CONTROLLER_WARNING`) else `CheckForLogin`.
  In `STAGE_AUTOSAVE_WARNING_COMPLETE`: if `mcNextHint._visible &&
  sID=="A"` calls `HideAutoSave()`, else forwards to
  `managers.focus.HandleDefaultInputs`. `AutosaveButtonHintCallback =
  OnInput(null,"A",null)`; `HideAutoSave` hides `mcNextHint` and calls
  `mcAutosave.gotoAndPlay("outro")`.
* `CheckForLogin` -> `ProfileLoad` (`STAGE_PROFILE_LOAD`): Win32 with a
  logged-in profile whose cement definition exists calls
  `InitiateProfileCheck` (`fe_CheckStorageAsync(DefaultProfileIndex)` +
  `WaitForStorageCheck`); storage success -> `fe_SetStorageAvailable(true)`
  + `DisplayAutoSave()`. `DisplayAutoSave` sets `mcAutosave._visible = true`,
  `txtTitle.text = "$WARNING"`, `txtMessage.text = "$AutoSaveWarningWin32"`
  (Win32), then `mcAutosave.gotoAndPlay('INTRO')` (case-insensitive).
* `mcAutosave` sprite#50 (30 frames): f0 `stop`; f1 label `intro`; f2..16
  tween; f17 `_parent.AutoSaveIntroCompleteCallback(); stop`; f18 label
  `outro`; f18..28 tween; f29 `_parent.AutoSaveOutroCompleteCallback();
  stop`. Frame alphas live on placements (f10 alpha85, f12 alpha171, f14
  alpha256). Intro complete callback -> Win32 `LoadProfile` direct path:
  plays `PROTO_PUSHBUTTON_PROMPT`,
  `mcNextHint.Initialize(AutosaveButtonHintCallback,'right',false,
  '$BJU_SYMBOL','$NEXT',5,mcNextHint)`, stage
  `STAGE_AUTOSAVE_WARNING_COMPLETE`. Outro complete -> `ExitScreen` ->
  `gotoLabel 'Outro'; play` (root f33..38) -> `OnOutro` sets
  `mStage = STAGE_EXITING`, writes nonexistent `mcTextOutro...`, plays
  `snd_ExitFEStartScreen`; f38 `GotoNextScreen` asserts `!mInAttractMode`,
  `snd_PlayMusic("music","front_end")`, `PushScreen(PROTO_MAINMENU)`.
* `mcTextIntro` sprite#6 (131 frames): f24 label `Unhighlight`; f129
  `gotoAndPlay(20)`; f130 `stop` + label `Highlight`; loops 20..129 while
  root holds f16. `mcStart` sprite#5 alpha tween: f0..17 alpha0, f20
  mul alpha51/add[51,41,31], f24 flat cream mul0/add[255,204,153], f25
  blends; text#4 `txtLabel` bounds (-40,5721,-40,567), colour
  [255,164,72], align2, initial "error".
* `mcNextHint` sprite#52 (2 frames, stop f0): f0 `txtLabel` text#32768
  right-aligned colour [140,0,0], f1 text#32769 colour [0,0,0]; root d49
  t=(889,449.5). `mcProfileMsg` text#51/53 t=(282,210.8) both empty.
* `mcAutosave` content: sprite#43 with `txtTitle` text#41
  `<p align="center"><font face="TitleFont" size="32" color="#990000">TITLE</font></p>`;
  `txtMessage` text#42 box(-40,9636,-40,1900) centered BodyFont20
  `#ffa448` MESSAGE.
* Text bible keys: `WARNING` = "WARNING", `AutoSaveWarningWin32` =
  "THIS GAME SAVES/LOADS DATA AUTOMATICALLY AT CERTAIN POINTS. DO NOT EXIT
  THE GAME WHEN THE FOLLOWING ICON IS FLASHING.", `NEXT` = "NEXT",
  `BJU_SYMBOL` = "%0:BUTTON01", `PRESS_BUTTON_TO_START` = "PRESS ENTER",
  `PRESS_BUTTON_TO_START_XENON` = "PRESS START BUTTON". `%0:BUTTON01/02`
  glyph substitution is not implemented yet (hint renders plain `NEXT`).
* Ambient Bink: `movies\fe_ambientMovie_start.bik` hash `0x5F4F0178`,
  13,275,304 B, 612 frames, 20.42 s, silent; `movies\fe_ambientMovie_1.bik`
  hash `0xEC21BDE7`, 58,061,816 B, 1808 frames. Start plays once then loops
  ambient_1 from frame 0; menu loop starts ambient_1 at frame 240 (8.0 s).

[EVIDENCE: art.rcf `art\hud\protostart.gfx` hash `0xC6C19EC3` 20,147 B,
raw timeline + sprite/text dumps via re/tools/avm.py]
[EVIDENCE: art.rcf `art\hud\stdframe.gfx` hash `0x6ED103F3`;
`buttonhint.gfx` no export string; `re/analysis/textbible.tsv` keys above]
[EVIDENCE: movies.rcf Bink headers via movie.rs; `re/arefaris` above]

## 5. Port state machine (`crates/prototype-android/src/boot_sequence.rs`)

`BootStage` = `Legal -> Logos -> StartIntro -> {Attract -> StartIntro}
-> AutosaveIntro -> AutosaveWait -> AutosaveOutro -> Outro -> Done`.

| transition | trigger |
|---|---|
| Legal -> Logos | frame `73 + len + 118` (444 Win32 / 344 other) or port skip |
| Logos -> StartIntro | Bink natural end, accept skip, or missing/decode-failed movie |
| StartIntro -> Attract | idle `> 30 s` (`DELAY_FOR_ATTARCT`) |
| Attract -> StartIntro | Bink natural end/skip; idle clock reset, ambient resumes |
| StartIntro -> AutosaveIntro | accept confirm |
| AutosaveIntro -> AutosaveWait | `mcAutosave` f17 (16 frames @ 64 fps); hint shown |
| AutosaveWait -> AutosaveOutro | accept confirm; hint hidden |
| AutosaveOutro -> Outro | `mcAutosave` f29 (11 frames from f18) |
| Outro -> Done | root f33..38 (5 frames): `GotoNextScreen` |
| Done -> `Screen::Menu` | `App::finish_boot` post-render tail: release movie/GPU/audio, reset clocks, ambient Loop, play menu cue |

* `FrontEnd::open_boot` loads `protolegalscreen.gfx` + `protostart.gfx`
  from `art.rcf`, resolves imports (`stdframe.gfx` -> `buttonhint.gfx`,
  `gfxfontlib.gfx`), applies atlas, hidden placements and text-bible labels.
* `App` owns `Screen::Boot`, `boot_last_tick`, `boot_movie_kind`,
  `pending_boot_done`/`pending_boot_sound`; all presses/taps enter
  `skip_boot_movie` -> `handle_boot_confirm` while on Boot.
* Ambient decoder (`ambient.rs`) gains `AmbientMode::{Idle, Start, Loop}`:
  Idle on Legal/Logos/Attract, Start on `protostart`, Loop on the main
  menu and other front-end screens, Idle in-game.
* Boot UI cues currently map to shipped `ui_fe_main_*` clips
  (`Enter StartIntro/AutosaveWait` Select, `Outro` Back, `GotoNextScreen`
  Select); retail names `snd_EnterFEStartScreen` / `snd_ExitFEStartScreen`
  / `PROTO_PUSHBUTTON_PROMPT` are not yet resolved to bank clips
  `[UNVERIFIED_HYPOTHESIS]` (P1-31 covers menu audio).

## 6. Tests and gates (P1-33)

* `prototype-android --features winit-app --lib`: **213 passed / 1 ignored**
  (baseline 203), including `boot_sequence::tests::*`,
  `frontend::tests::boot_screens_decode_from_the_retail_archive_and_advance`,
  `frontend::tests::boot_skip_and_attract_transitions`,
  `app::tests::boot_sequence_skips_from_legal_to_main_menu`,
  `app::tests::boot_legal_timeline_opens_logos_and_missing_movie_skips`.
* `prototype-gfx`: **53 passed** including
  `legal_notice_wraps_inside_its_field` (word wrap on multiline fields).
* `prototype-render --lib`: **173 passed**; `prototype-save`: **38 passed**.
* Device check `apk107/prototype-rs-p134.apk`: see below.

[EVIDENCE: cargo test outputs above; `frontend.rs`, `app.rs`,
`boot_sequence.rs`, `ambient.rs`, `gfx_ui.rs`, `text.rs`]

## 7. Device verification (p134, 2026-12-19, POCO X7 Pro)

`apk107/prototype-rs-p134.apk` (3.2 MB, v2/v3 signed) installed over p133
with local adb (`localhost:36643`), launched `com.prototype_rs.app`:
`art.rcf` boot load in 3.16 ms (legal 272f @ 60 fps, 253-char Win32
notice, 7/7 images; start 55f @ 64 fps, 13/13 images; imports resolved).

| time | device log / evidence |
|---|---|
| 22:50:54 | `starting at Screen::Boot (Some(Legal))` |
| 22:51:00–02 | legal 272f rendered (`boot_legal.png` screenshot: dark red bg, 3-line Win32 notice), then `Legal -> Logos` |
| 22:51:02 | `movie Logos — member 0x58b1e21c of movies.rcf (21244780 B), 1280x720, 427 frame(s)`; `boot stage movie: GPU side built 1280x720`; playing |
| 22:51:16 | `movie Some(Logos) finished after 427 frame(s)` (14.27 s natural playback) -> `StartIntro`; ambient mode `Start` -> `fe_ambientMovie_start` (612 f) |
| 22:51:16–44 | start screen rendered (`boot_step2.png` / `boot_warning.png`: `[PROTOTYPE]™` bg + `PRESS ENTER`) |
| 22:51:44 | input: `StartIntro -> AutosaveIntro` then `AutosaveIntro -> AutosaveWait` (0.24 s) |
| 22:52:32 | input: `AutosaveWait -> AutosaveOutro` -> `AutosaveOutro -> Outro` (0.14 s) -> `Outro -> Done` (0.09 s) |
| 22:52:32 | `GotoNextScreen -> protomainmenu (ambient loop)`; ambient mode `Loop` -> `fe_ambientMovie_1` 1808 f, `ambient starts at frame 240` |
| 22:52:36–39 | main menu live: `perf: 49.5 fps avg over 300 frame(s)` then `perf: 89.1 fps avg over 300 frame(s)` |

The two confirmations were delivered by real touch input on the device
(log lines `input StartIntro -> AutosaveIntro` / `input AutosaveWait ->
AutosaveOutro`); automated `adb shell input tap` remains blocked by
`SecurityException: INJECT_EVENTS` (no root/Shizuku), so the flow was
confirmed with manual taps. No screenshot of the autosave modal/outro or
main menu was captured during this run (a subsequent capture landed on
system Accessibility settings after the app was backgrounded; the app
was relaunched at 22:54 and replayed Legal -> Logos normally).

[EVIDENCE: `adb -s localhost:36643 logcat -d -s prototype-rs` 2026-12-19
22:50:54–22:52:39; screenshots `boot_legal.png`, `boot_step2.png`,
`boot_warning.png`; APK `apk107/prototype-rs-p134.apk`]
