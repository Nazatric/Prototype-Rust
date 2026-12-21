# Mission loading screen (`protoloading.gfx`)

Status: **implemented; device test pending (`needs_device_test`)** at
Block 124 (APK `apk107/prototype-rs-p135.apk`).  `Screen::Loading` renders
the shipped movie out of `art.rcf`, types the 64 text-bible loading hints
and holds while the world-boot worker finishes; `NEW -> DIFFICULTY ->
Loading -> Game` is unblocked.

## 1. Shipped asset

* `art.rcf` member `art\hud\protoloading.gfx` (28,622 B fixture
  `crates/prototype-p3d/tests/fixtures/protoloading.gfx`, GFx v8).
* Movie: stage 1280×720, **30 fps**, **6 root frames**, root `stop()` on
  frame **5** (`movie.stop_frame == Some(5)`), background `#666666`.
* Imports resolved from `art.rcf` (`ImportAssets2` BFS):
  `stdframe.gfx` (`stdframe__I5/I9/IC/IE/I13/I15`, black alpha masks),
  `protocontrols.gfx` (`StdTypeWriter`), `fonts_latin.gfx` /
  `gfxfontlib.gfx` (BodyFont, TitleFont).
* 9 atlas images: `stdframe__I5/I9/IC/IE/I13/I15` plus
  `protoloading__I9` (red `[PROTOTYPE]` wordmark 512×128),
  `protoloading__I13` and `protoloading__I16` (64×64 spinner shapes).

[EVIDENCE: fixture `crates/prototype-p3d/tests/fixtures/protoloading.gfx`;
movie parsed by `prototype-gfx::Movie::parse` — stage 1280×720, 30 fps,
6 frames, stop 5; test `loading_screen_decodes_and_runs_the_shipped_typewriter`]

### Root frame 5 placements

| depth | name | character | notes |
|---|---|---|---|
| d1 | `mcFrame` | sprite #8 | backdrop container (59 frames, stop 58) |
| d4 | `mcImageAnchor` | sprite #32771 | anchor |
| d5 (child) | `mcPulsingBg` | sprite #32768 | 411-frame red vignette |
| d20 | `mcLogo` | sprite #18 | 766 frames, stop 765 |
| d25 | `mcLoadIcon` | sprite #26 | alpha 127 |
| d33 | `mTypeGuide` | text #27 | hidden width probe (`textWidth`) |
| d34 | `mcButtonHints` | sprite #29 | hidden by `Initialize01` |
| d38 | `mcHint` | sprite #31 | text #30 field box left = −498 px |
| d40 | `mcTypewriter` | sprite #32 | typewriter controller |

[EVIDENCE: `re/tools/gfx_tree` on `protoloading.gfx` (`protoloading.tree.txt`);
`prototype-render/src/gfx_ui.rs` `GfxScreen::frame(5, w, h)`]

## 2. Color transforms and the red background glow

Flash composites child `CXFORM` then parent:
`((c * mul_child + add_child) * mul_parent + add_parent)`.

* `mcFrame` children:
  * d6 sprite `stdframe__I9.dds`: `mul=[0,0,0,α]`, `add=[255,0,0,0]`;
    alpha 0→1 (≈ frame 5 of `mcFrame`).
  * d8 shape `stdframe__IC.dds`: black alpha mask (`mul=[0,0,0,26]`).
  * d9 sprite `stdframe__IE.dds`: `mul=[0,0,0,0]`, `add=[255,0,0,0]`.
  * d12 sprite (480-frame loop): `mul=[0,0,0,26]`,
    `add=[255,0,0,0]`.
  * d17/d18 shape masks (`stdframe__I13.dds`, α 90); d19
    `stdframe__I15.dds` + solid `#000000FF`.
* `mcPulsingBg` (32768) children d1/d2 shapes (32769, `stdframe__I5`)
  carry `mul=[0,0,0,256]`, `add=[n,0,0,0]`: red add `n` pulses
  (frame 1 n=1, frame 50 n=15, frame 100 n=4, frames 200–410 n≈0).

The red stage glow therefore comes entirely from those additive RGB
overlays over the opaque black masks.  The port advances both nested
timelines (`mcFrame` frame 0..58, `mcPulsingBg` 411-frame loop, 480-frame
d12 loop) and the existing HUD shader `texel * color + bias` composites
them.  Software preview samples at t=10 s vs retail reference
(`Prototype Real Game Images/loading into game.webp`, mapped to 1280×720):
(640,200) 21 vs 23; (200,300) 13 vs 16; (400,500) 19 vs 22; (100,360)
3 vs 9 — same vignette shape and brightness range.

[EVIDENCE: `prototype-gfx/src/movie.rs` `ColorTransform` + `compose`;
`re/tools/gfx_sprite_tree` ColorTransform dumps (frames 0, 4, 5, 6, 58);
`prototype-render/src/hud.rs` `HUD_WGSL` (`texel * in.color + in.bias`);
preview raster `/tmp/opencode/p135/loading-10.00.png` vs
`/tmp/opencode/p134/loading_ref.png`]

## 3. `mcLogo` (character #18, 766 frames, stop 765)

* Labels `INTRO` @ frame 0, `OUTRO` @ frame 750; frame 749
  `gotoAndPlay('INTRO')`; placement alpha 255@0, 149@30, 229@100, 0@765.
* Children: sprite #12 (`protoloading__I9.dds` + text #11 `™`), sprite
  #15 alpha-0 text #14 `[PROTOTYPE]`.
* Port: force `mcLogo` frame `frame % 750` (loops INTRO, never shows
  OUTRO while loading).

[EVIDENCE: decoded labels/timeline via `re/tools/gfx_tree`; summary from
`protoloading.tree.txt` frame dumps]

## 4. `mcLoadIcon` (character #26)

* d1 sprite #21: 60-frame spinner (`protoloading__I13.dds` concentric
  quads alpha 50/50/255) — forced `frame % 60`.
* d5 sprite #24: 300-frame loop (`protoloading__I16.dds` alpha 114) —
  forced `frame % 300`.
* d7 text #25: `$LOADING`, BodyFont, height 400, colour `#990000`
  (deep red).  Port writes the text-bible `LOADING` string (centred)
  through `set_text(25, ...)`.

[EVIDENCE: fixture frames; text bible key `LOADING` at
`re/analysis/textbible.tsv:2619`]

## 5. AVM1 behavior

Decoded from `protoloading.gfx` actions (`re/tools/gfx_actions.py`,
`protoloading.actions.txt`):

* `Initialize01`: plays `SM_START_GAME`, calls
  `fe_customFadeFromBlack`, hides `mcHint` / `mcButtonHints`, registers
  `OnUpdate`, `OnEvent`, `OnInput`, `OnInputA`.
* `Initialize03` (root frame 5): calls `ShowNext()`.
* `ShowNext()` (bytecode 3788):
  * `idx = randomNumber(TOTAL_HINT_COUNT) + 1` (1..64), reroll while
    equal to `mPrevHintIndex`; stores `mPrevHintIndex = idx`;
  * key = `$loading_hint_0<idx>` for idx ≥ 10 else
    `$loading_hint_00<idx>`;
  * sets hidden `mTypeGuide.text = key`, reads `mTypeGuide.textWidth`;
  * `mcHint._x = 640 - textWidth/2 - mcHint._width/2`;
  * starts `StdTypeWriter.Start(mcHint.txt, " |", text, 2, 20, 0,
    WaitForNextShow, ...)`.
* `WaitForNextShow()` (3748): sets `mTimeSinceHintFinished = mCurrTime`,
  `mWaitingToShowNextHint = true`.
* `OnUpdate` (2530): `mCurrTime += dt`; when
  `mWaitingToShowNextHint && mCurrTime - mTimeSinceHintFinished >
  DELAY_BETWEEN_HINTS` (4) calls `ShowNext()` and clears the wait flag.
* `OnInput('A')` (3143): calls `fe_loadingFadeToBlack`, sets
  `mExitingScreen = true` (shown once).  Port: tap / Enter / Space calls
  `loading_request_exit()`; it skips to `Game` only if the world boot has
  already landed.
* `ReadyToExitLoadingScreen()` (2950): clears input, fires
  `fe_loadingFadeToBlack` + `fe_customFadeFromBlack` +
  `fe_setIsLoadingSceenActive(false)`, sets `mReadyToExitScreen`.
* `OnExit`: disables loading screen, re-enables subtitles, clears
  handlers.

[EVIDENCE: `re/tools/gfx_actions.py` output
`/tmp/opencode/p134/protoloading.actions.txt` lines 289–317, 3814–3916,
`OnInput`/`ReadyToExitLoadingScreen`; `prototype-android/src/frontend.rs`
`LoadingScreen`]

### `StdTypeWriter` (`protocontrols.gfx`)

`Start(obj, cursor, text, updateInterval, curserUpdateInterval, index,
func, obj2)`; `Update()` increments the frame counter, reveals one
character every `updateInterval` frames (15 cps at 30 fps), toggles the
`" |"` / `" "` cursor every `curserUpdateInterval` frames (20 frames),
writes `htmlText`/`text`, and calls `func` when the string is exhausted.

[EVIDENCE: `re/tools/gfx_actions.py` on `protocontrols.gfx`
(`protocontrols.actions.txt`) `StdTypeWriter.Start`/`Update`]

[UNVERIFIED_HYPOTHESIS] the port appends `" |"` when the cursor is visible
and nothing when hidden (retail writes a trailing space) — left-aligned
text makes the two indistinguishable.

## 6. Text bible and `%0:BUTTONxx`

* `art\hud\fe_textbible.p3d.rz` (inside `art.rcf`) supplies `LOADING` and
  all 64 `loading_hint_001..064`.
* Seven Win32 keyboard overrides exist and are preferred over the base
  string: `006, 008, 011, 039, 041, 049, 050`
  (`loading_hint_NNN_WIN32_KEYB`).  Example: #50 base
  `HOLD %0:BUTTON03 to LOSE ALTITUDE...` vs override `SCROLL the MOUSE
  WHEEL to DECREASE ALTITUDE in a HELICOPTER.`
* Hints contain real `\n` bytes; the port escapes HTML and maps `\n` to
  `<br>` (`prototype-gfx` HTML parser supports `<br>`).
* `%0:BUTTONxx` is formatted by `FUN_10883a90` with the
  `gValueFormats` table at `0x111d2d50`; fallback names table
  `0x111d2f30` (VA 0x10e76474…) holds: `WIN32_DPR RIGHT`,
  `WIN32_BJU JUMP`, `WIN32_BGR GRAB`, `WIN32_BAT ATTACK`,
  `WIN32_BSP CONSUME`, `WIN32_DPA QUICK SELECT`, `WIN32_ALE any MOVEMENT
  key`, `WIN32_ARI MOUSE`, `WIN32_BSE WEB`, `WIN32_BST PAUSE`,
  `WIN32_BL1 TARGET`, `WIN32_BR1 SPRINT`, `WIN32_BL2 POWERS`,
  `WIN32_BR2 UNASSIGNED`, `WIN32_DPU UP`, `WIN32_DPD DOWN`,
  `WIN32_DPL LEFT`, `WIN32_BR3 CAMERA RESET`.  Localized text-bible
  `WIN32_*` values match these names (`textbible.tsv:2869-2889`).
* Port token map (`[NAME]` uppercase bracket style):
  01 JUMP, 02 GRAB, 03 ATTACK, 04 CONSUME, 07 MOUSE, 11 POWERS,
  12 TARGET, 13 SPRINT.
* Observed hint usage: `BUTTON12` = TARGET (008/011/039/049/051…),
  `BUTTON03` = ATTACK/throw (039/041_WIN32_KEYB), `BUTTON07` = MOUSE
  (008/011/049), `BUTTON11` = abilities POWERS menu (035/053),
  `BUTTON01` = JUMP (005), `BUTTON02` = GRAB (017/039), `BUTTON04` =
  CONSUME (002/017).

[UNVERIFIED_HYPOTHESIS] the raw 0-based fallback table maps 11→BR1
(SPRINT), 12→BL2 (POWERS), 13→BR2 (UNASSIGNED), contradicting the hint
wording for BUTTON11 (POWERS) and BUTTON12 (TARGET); the port's map
follows the shipped hint sentences.  The exact localized keyboard labels
returned by `FUN_10883a90` for each `BUTTONxx` are not enumerated.

[EVIDENCE: `re/analysis/textbible.tsv` loading_hint rows; PE dump of
`prototypeenginef.dll` RVA of pointer table at `0x111d2f30`; strings at
`0x10e76474`; `prototypeenginef.dll` `gValueFormats` @ `0x111d2d50`]

## 7. Layout vs retail reference

Retail reference `Prototype Real Game Images/loading into game.webp`
(shows hint #4): 16:9 content letterboxed in 587×440 pixels; mapping
`stage_x = px * 1280/587`, `stage_y = (py − 55) * 720/330`.

* Hint: two left-aligned lines, amber `#ffcc99` BodyFont from text
  field #30; stage x ≈ 170..1108.  Port hint #4 measured
  `textWidth = 940.85 px`, `mcHint._x` offset = +27.575 px, left edge
  = 640 − 498 + 27.575 = **169.6 px** (preview 168..1107).
* `[PROTOTYPE]™` red wordmark lower right (mcLogo).
* Tiny red spinner + deep-red `LOADING` text centred near x = 640,
  y ≈ 643–660.
* Dark-red radial glow centre ≈ rgb(32,0,0), fading to black edges
  (see §2).

[EVIDENCE: reference measurements in
`/tmp/opencode/p135/loading-10.00.png` vs
`/tmp/opencode/p134/loading_ref.png`; hint #4 text `Avoiding damage
allows your REGENERATION to kick in. Find somewhere quiet to restore a
portion of your health.`]

## 8. App flow (`Screen::Loading`)

* `menu.rs`/`app.rs`: `NEW` no longer checks the background world boot.
  First tap selects the row, second tap pushes
  `PageId::Difficulty` (`GotoNewGame` / `PROTO_SELECTDIFFICULTY`).
* `confirm_difficulty`: `page_confirm_difficulty()` persists the focused
  enabled row to `.proto_rust_cache/ui_difficulty.cfg`, logs
  `fe_PrepareGame(Normal, <value>, e01m01) + fe_StartGame`, plays
  `MenuSound::Select` and calls `enter_loading()`.
* `enter_loading()` -> `FrontEnd::open_loading()` decodes
  `protoloading.gfx` + siblings on first use, resets the movie state on
  re-entry; failure falls back to `enter_game()` with a warning.
* Render: `Screen::Loading` advances `loading_advance(clock.elapsed())`,
  tessellates root frame 5 into a cache keyed by the returned hash,
  uploads HUD vertices, clears the surface black (no ambient Bink),
  sets the ambient decoder `Idle`.
* `poll_loading_exit(now)` (after `poll_world_boot()` each frame): waits
  until `world_boot.is_none()`, calls `loading_world_ready()`, then
  requires `up >= LOADING_MIN_SECONDS (0.5 s)` and
  `ready >= LOADING_EXIT_FADE (0.4 s)` before `enter_game()`.  While the
  worker is still running the loading movie stays up and interactive.
* Touch / Enter / Space call `loading_request_exit()`; if the world boot
  has landed (`world_boot.is_none()`) the game screen opens immediately.
* `enter_game()` clears `loading_cache`, `loading_clock`,
  `loading_ready_at` and opens the real HUD (`Screen::Game`).

[EVIDENCE: `prototype-android/src/app.rs` `enter_loading`,
`confirm_difficulty`, `poll_loading_exit`, `Screen::Loading` render branch;
`prototype-android/src/frontend.rs` `Screen::Loading`, `LoadingScreen`,
`open_loading`, `loading_advance`, `loading_frame`,
`loading_request_exit`, `loading_world_ready`]

[UNVERIFIED_HYPOTHESIS] `LOADING_EXIT_FADE = 0.4 s` and
`LOADING_MIN_SECONDS = 0.5 s` are port timings chosen to cover the
`fe_loadingFadeToBlack` / `fe_customFadeFromBlack` swap; the retail fade
duration is not decoded from the DLL.  `loading_rng_seed` replaces
AVM1 `randomNumber` (xorshift32 seeded from the clock).

## 9. Tests / gate

* `frontend::tests::loading_hint_formatting_and_button_tokens` — HTML
  escaping/newlines/cursor, button token resolution and unknown token
  passthrough.
* `frontend::tests::loading_screen_decodes_and_runs_the_shipped_typewriter`
  — movie/imports/atlas decode, `$LOADING`, 64 hints with Win32
  overrides + resolved tokens + newlines, hint #4 width/centering,
  typewriter 15 cps + cursor blink, additive red overlay present,
  nested animation advance, 4 s rotation, exit state machine + reopen
  reset.
* `app::tests::new_game_flow_runs_through_the_loading_screen_into_the_game`
  — Menu -> NEW selection -> Difficulty (NORMAL focused) -> confirm ->
  `Screen::Loading` (protoloading decoded, frame paints, hint typing) ->
  `ReadyToExitLoadingScreen` -> fade -> `Screen::Game`, caches cleared,
  difficulty sidecar restored.
* Gate: `cargo test -q -p prototype-android --features winit-app --lib`
  (see ROADMAP/STATE for counts after this block).

## 10. Device verification checklist (p135)

1. Install `apk107/prototype-rs-p135.apk`; boot through legal/logos/
   `PRESS ENTER`/autosave into MAIN MENU.
2. Tap `NEW` twice as soon as the menu is interactive (world boot still
   running): DIFFICULTY opens immediately (no "world is still loading").
3. Select `NORMAL`, tap: the shipped red-glow loading screen appears with
   the pulsing/vignette background, red `[PROTOTYPE]™` logo lower right,
   spinner + deep-red `LOADING`, and a hint typing at 15 cps left aligned
   with a blinking `|` cursor.
4. Wait for the world boot to land (screen fades into the real HUD); or
   tap/Enter after it lands to skip the fade.  Log lines to check:
   `front-end loading ready: protoloading ...`, `loading screen opened`,
   `ReadyToExitLoadingScreen ...`, `front-end: New -> game`.

## 11. P1-34b — p135 device verdict, ANR mitigation and log rotation

**p135 device verdict (POCO X7 Pro, `2412DPC0AI`).**
* PASS: boot skip -> MAIN MENU -> NEW -> DIFFICULTY -> NORMAL -> shipped
  `protoloading.gfx` (pulsing red vignette, `[PROTOTYPE]` logo, spinning
  biohazard + `LOADING`, typewriter hints, 4 s rotation) -> 3D Manhattan
  in ~35 s.
* FAIL (P1-34b, this section): pressing NEW -> DIFFICULTY -> NORMAL
  *after* the background `world_boot` already finished (~40 s+ on the
  menu) freezes ~0.9 s into `Screen::Loading` and Android raises an ANR.
  Log forensics (`prototype-rs.log` p135 launch): `world boot: worker
  finished` landed at `1797748451.753` and was applied during the boot
  screen (`apply_world_boot` at `8453.082–8453.735`, mission music
  `8453.867`, member stream loaded 15 members / pool 251 by `8454.686`);
  the later `NEW` path logs `loading screen opened ... — world boot
  already ready` `8503.379`, `ReadyToExitLoadingScreen` `8503.414`,
  `New -> game (screen=Game, real HUD)` `8503.880`, then **zero logs**
  until the next app launch.  The working path (world boot finishes
  while Loading is up) continues with `member stream`, `gpu world frame`,
  `hud packed 2130 vertices` within 0.5 s of entering the Game screen.
  Since the member stream was already stable and the `front-end: hud
  packed` log sits after the offscreen readback block, the prime suspect
  is `Renderer::read_frame_rgba` (`queue.submit` + `device.poll(
  PollType::Wait)` on the main thread) executed synchronously in the
  first Game frame.  [UNVERIFIED_HYPOTHESIS: ANR triggered by the
  blocking GPU readback / device poll; staged probe logs added to confirm
  or refute on the next device launch.]
* `CONTINUE` on the menu opens the `LOAD GAME` (`protosaveload.gfx`)
  page as an empty center with `QUIT` hidden and no working
  CANCEL/BACK/OK touch control (touch dead-end) — handled by P1-12b.

**Mitigation (P1-34b).**
* `Renderer::read_frame_rgba` in the first Game frame is now opt-in:
  enabled only when env `PROTOTYPE_CAPTURE_WORLD_FRAME=1` is set; by
  default the frame skips the offscreen readback (`gpu world frame:
  offscreen readback skipped (opt-in via PROTOTYPE_CAPTURE_WORLD_FRAME=1)`)
  while still marking `captured_world_frame = true`.
* One-shot staged first-Game-frame probe (`App.game_frame_probe: u8`,
  reset in `enter_game`) logs so a freeze can be localised to a stage:
  * `game frame: begin ...` (probe 0->1, after dt/perf, before player
    update)
  * `game frame: stream/physics done ...` (1->2, before draw selection)
  * `game frame: draws ready ...` (2->3, before render)
  * `game frame: presenting (hud packed|live) ...` (3->4, before present)
* Log rotation (`crates/prototype-android/src/log_rotate.rs`, host
  compiled): `rotate_log_if_large(path, max_bytes)` renames the previous
  `prototype-rs.log` to `prototype-rs.prev.log` (replacing an older one)
  when it is `>= 4 MiB` (`PROBE_LOG_MAX_BYTES = 4 * 1024 * 1024`), called
  from `activity.rs::init_logging` before the log is opened, preventing
  unbounded growth across launches.  Unit tests
  `log_rotate::tests::rotates_only_when_at_or_over_limit` and
  `missing_log_is_not_an_error`.
* Gates after P1-34b: android **218 passed / 1 ignored**, gfx **53**,
  render **173**, save **38**.
