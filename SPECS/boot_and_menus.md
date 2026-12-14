# Boot sequence and the shipped front-end

Status: **working on device** at Block 107 (Android APK
`apk106/prototype-rs-block106.apk`, 3,154,373 B, md5
`bdf9767f3c12334418cc68f2167e1380`). Block 108 adds the on-demand Options
page (`apk107/prototype-rs-p109.apk`, 3,162,565 B, md5
`00060d7e462c8be2ee975af718962ea6`); its device visual is
`needs_device_test` until the installer round-trip. Remaining Phase 1 gaps
are listed at the end; they are log-only routes, not silent stubs.

## 1. Data root and mount plan

* `PROTOTYPE_DATA_DIR` default on this device: `/storage/emulated/0/Antigem`.
* The app scans the root for `*.rcf` plus loose P3D and builds a deterministic
  mount plan (`prototype-android/src/boot.rs`). Boot was measured with
  **11 archives + 2 loose P3D, world READY**.
* `FrontEnd::load` then opens `art.rcf`, resolves members by the proven RCF
  name hash and loads the text bible from `scripts.rcf`'s Lua mission chunk.

[EVIDENCE: crates/prototype-android/src/boot.rs (`MountPlan`, keep-first dedupe)]
[EVIDENCE: PROGRESS.md block 73 boot line (11 archives, world READY)]
[EVIDENCE: crates/prototype-android/src/frontend.rs:360 `FrontEnd::load`]

## 2. Front-end movies and banks loaded

`MENU_MEMBERS` (logical paths in `art.rcf`): `protomainmenu.gfx`,
`protohud.gfx`, `fonts_latin.gfx`, `gfxfontlib.gfx`, `protocontrols.gfx`,
`stdoverlay.gfx`, `buttonhint.gfx`, `protodevmenu.gfx`, `protolist.gfx`.
UI bitmap banks (`UI_BANK_MEMBERS`): `fe_ingame.p3d.rz`, `fe_permanent.p3d.rz`,
`fe_frontend.p3d.rz`; plus the `fe_textbible.p3d.rz` string table.
Missing members are logged per name; boot continues with what exists.

[EVIDENCE: crates/prototype-android/src/frontend.rs:52 `MENU_MEMBERS`,
:67 `UI_BANK_MEMBERS`, :32 `TEXT_BIBLE_MEMBER`]
[EVIDENCE: game_data/art.rcf member offsets in `SPECS/rcf_format.md` §5]

## 3. Main menu rows and strings

The shipped `protomainmenu.gfx` ships the literal placeholder `Default` in its
six rows; retail ActionScript fills them from `_global.TextBible`. The port
keys them by placement name at any depth:

| placement | bible key | drawn |
|---|---|---|
| `mcBtnNew` | `NEW` | `NEW` / `[NEW]` selected |
| `mcBtnContinue` | `CONTINUE` | `CONTINUE` |
| `mcBtnOptions` | `OPTIONS` | `OPTIONS` |
| `mcBtnExtra` | `EXTRAS` | `EXTRAS` |
| `mcBtnQuit` | `QUIT` | `QUIT` |
| `mcBtnDev` | — | `DEV MENU` (the retail sixth row) |

`mcScreenName.txtBox` = `MAIN MENU` (key `MAIN_MENU`, markup
`<p align=left>`). The selected row is bracketed and amber `#ffae2e`
(unselected rows keep the movie's own colour). A tap is two-stage: select,
then activate. Hits come from the drawn frame (`gfx_ui::hit_button`), and the
menu frame cache is dropped on selection change.

[EVIDENCE: crates/prototype-android/src/frontend.rs:38 `MENU_LABEL_KEYS`,
:479 `rows.push(("Dev", "DEV MENU"))`]
[EVIDENCE: measured on device, PROGRESS.md block 104 (MAIN MENU + [NEW])]
[EVIDENCE: reference screenshots `Prototype Real Game Images/` (amber bracket)]

## 4. Stage geometry on the phone

The interactive GFx stage is a fixed **1280×720** surface, uniformly scaled to
fit and centred (`gfx_ui::fit_stage`): on the 2712×1220 panel
`scale = 1220/720 = 1.6944`, `ox = (2712 − 1280·scale)/2 ≈ 627.5`. Nothing is
stretched.

The ambient Bink movie (`fe_ambientMovie_1.bik`, 1280×720, 1808 frames at
`10 000 000/333 667` fps) uses `covering_stage_rect`: scale to **cover** and
crop the movie's own top/bottom, so the front-end is edge-to-edge with no
pillarbox pillars and no distortion of the shipped UI. It starts at frame 240
(logo gone). On a 16:9 panel the rect is exactly full-screen.

[EVIDENCE: crates/prototype-render/src/gfx_ui.rs (`fit_stage`)]
[EVIDENCE: crates/prototype-android/src/app.rs (`covering_stage_rect`)]
[EVIDENCE: measured on device, PROGRESS.md block 107 (device log:
`ambient movie open — 1280x720 …`, `ambient starts at frame 240`)]

## 5. Gamepad

Gameplay touch input is only the drawn two-stick overlay plus two chips
(pad toggle, pause); a corner tap is inert. Chip/stick hits are
`hud::gamepad_layout` / `gamepad_hit`, radius `min(w,h)*0.13` clamped 70–175 px,
centres `(0.16w, 0.76h)` and `(0.84w, 0.76h)`.

[EVIDENCE: crates/prototype-render/src/hud.rs (`gamepad_layout`, `gamepad_hit`)]
[EVIDENCE: measured on device, PROGRESS.md block 104]

## 6. Options page stack (P1-09, on demand)

`protooptions.gfx` is **not** preloaded. `FrontEnd::open_page(PageId::Options)`
reads the member from `art.rcf` (loose `art/hud/protooptions.gfx` first when
present), parses it, then walks every `ImportAssets2` recursively and fetches
each sibling by archive leaf name, case-insensitively: `protooptionsoverlay`,
`stdoverlay`, `protolist`, `protocontrols`, `stdframe`, `gfxfontlib` and the
`fonts_latin` library. Boot time is unchanged; the page pays its own parse
cost on first open and is cached in `FrontEnd::page`.

The app routes it as `Screen::Page(PageId)`. `app.rs` keeps a single-entry
`page_cache` keyed `(PageId, reveal, overlay, selection, w, h)`; `page_clock`
drives both animations at the page movie's own frame rate:

| element | source | timeline |
|---|---|---|
| rows container `mcOptionButtons` | `protooptions.gfx` char#5 | 32-frame `INTRO`, held at last frame 31 |
| overlay `mcOverlay` | imported `StdOverlay` | `STATIC_INTRO` 61 → `STATIC_INTRO_END` 87 |
| `mcOptionBtn3` | `protooptions.gfx` | hidden by `Initialize01` (never drawn) |

Settled labels (text bible, English): `mcOptionBtn0`=`VIDEO` (`VIDEO`),
`mcOptionBtn1`=`AUDIO` (`AUDIO`), `mcOptionBtn2`=`CONTROLS`
(`PAUSE_CONTROLLER`), `mcScreenName`=`OPTIONS`, `mcHint1`=`BACK`,
`mcHint2`=`CONFIRM`. Selected row uses the movie's own highlight frame
(char#32772, `#ffa448`), unselected char#32770 `#c80000`. Tapping the
`mcHint1` bar (or B / Escape) returns to the main menu; row taps focus and
log the still-missing Video/Audio/Controller subpages.

Hit rectangles are label-aware: `character_bounds_labeled` measures the
drawn override HTML, not the movie's `Default` placeholder, so a row is as
wide as the string the player sees (`CONTROLS` 111 px vs `VIDEO` 61 px at
stage scale). Empty fields fall back to their shipped design-time box so the
hint bars stay tappable before ActionScript fills them.

`Movie::font(face)` resolves an alias and, failing that, the literal face
name: `fonts_latin.gfx` publishes `BodyFont`/`TitleFont`/`SubtitleFont`
while `FONT_ALIASES` maps `BodyFont`→`PrototypeBodyPC` for the main menu.
Without the literal fallback the options rows laid out no glyphs.

[EVIDENCE: crates/prototype-android/src/frontend.rs (`PageId`, `LoadedPage`,
`open_page`, `page_frame`); app.rs (`enter_page`, `page_clock`, `page_cache`)]
[EVIDENCE: test `the_options_page_loads_on_demand_with_imported_rows`
(prototype-android, real art.rcf) and
`the_options_page_draws_its_imported_rows` (prototype-render)]
[EVIDENCE: `cargo run -q -p prototype-render --example options_preview --
/storage/emulated/0/Antigem <out> 31 0` writes the settled 1280×720 page:
`5222 triangles, 8 texts, 13 rects`]
[EVIDENCE: `protooptions.gfx` AVM1 `Initialize01` decoded dump
(`.../usr/tmp/opencode/options-actions.txt`): `mcOptionBtn3._visible=false`,
row labels, hint labels, `mcOverlay.startFrame='STATIC_INTRO'`]
[EVIDENCE: `stdoverlay.gfx` sprite 16 label table: `STATIC_INTRO` 61,
`STATIC_INTRO_END` 87]

### 6.1 Option sub-pages (P1-20)

`PageId::{Video,Audio,Controller}` reuse `open_page`, `LoadedPage` and
`page_cache`, so each page pays its own parse on first open and Back returns
to the cached Options page (`OPTIONS_BACKFROMSUB`).  Members:
`protovideooption.gfx` @ 36777984, `protoaudiooption.gfx` @ 34222080,
`protocontrolleroption.gfx` @ 34291712 — **not** `protocontrols.gfx`, which is
the 1280×768 `protoButton` component library.  Each imports `StdOverlay`,
`protolist`, `protocontrols`, `protostatictransition` and `gfxfontlib`.

Navigation is the page root's `mcOptionButtons` (`$VIDEO`, `$AUDIO`,
`$PAUSE_CONTROLLER`).  The row shown is bracketed and amber
(`[VIDEO]` `#ffa448`, `protoButton.OnHighlight`), the others plain
`#c80000` on the `Disabled` frame.

Top-to-bottom order is VIDEO / AUDIO / CONTROLS, taken from the shipped PC
screen and from `protooptions.actions.txt` (`GotoVideo` on `mcOptionBtn0`),
**not** from the sub-page AS array, which pushes
`[$PAUSE_CONTROLLER,$AUDIO,$VIDEO]` and would put CONTROLS on top.  That
divergence is recorded, and the in-game look wins.

Rows are painted by `PageSettings` (`Saves/profile.bin` via
`prototype-save`; missing/corrupt → shipped defaults + warn) into the overlay's
own instances with path-addressed overrides (`tglShadows.mcOption`,
`sldGamma.mcMeterContainer.mcMeter5`), because every row reuses the same
`mcLabel`/`mcOption`/`mcMeterN` child names.  Video: gamma `UnitSlider`
(10 ticks, base −1, `mcMeter10` hidden), resolution (17-entry hardcoded
fallback table), anti-alias (4x/2x/NONE), Vsync, shadows, quality.  Audio:
music/SFX/dialogue sliders, subtitles, latency (stored 0 → `32ms`).  Controller:
invert X/Y/tank/heli, wheel, target toggle, default controller (no pad →
empty, AS-exact), mouse sensitivity (`SLOW - 8`), keyboard-mapping button.
PS3/Xenon-only rows (`tglTHX`, `tglSpeaker`, `tglBuffer`, `tglMixType`,
`tglRumble`, `btnControllerMap`) and the engine-built `mcList` stay hidden.

`mcGammaImageAnchor.Load("protogammaimage.gfx")` is not evaluated (the member
is a 214 B stub and `Movie` has no cross-movie merge), so the page root's own
gradient band (depth 13 → `protovideooption__IA.dds`) is hidden: it is authored
for the ActionScript row layout (`ProtoList.Initialize`, 32 px pitch,
`mVCenterAlign`) that the port does not emulate, and lands on the ANTI-ALIAS
row.

`Movie::link_with` clones imported characters; a placement whose character the
parser skipped (`DefineShape4`, see `Movie::skipped_shapes`) is now dropped
(`character = 0`) and its reserved id handed back, instead of keeping an id the
next import could redefine — that aliasing drew a 954 px black bar across the
video page.  Ids are reserved before recursing so mutually-referencing sprites
clone once.

[EVIDENCE: `protovideooption.gfx` / `protoaudiooption.gfx` /
`protocontrolleroption.gfx` AVM1 dumps (`.../opencode/p120/*.actions.txt`,
`*.tree.txt`) — label keys, `Setting*` storage keys, element tables, row Y]
[EVIDENCE: `.../opencode/pvs2.png` retail PC VIDEO screen — nav order,
brackets, focused-row red bar]
[EVIDENCE: tests `the_option_sub_pages_load_with_the_profile_values`
(prototype-android, real art.rcf), `an_undecodable_placement_is_dropped_not_given_a_reserved_id`,
`mutually_referencing_sprites_clone_once`, `the_linked_pages_have_no_dangling_placements`
(prototype-gfx), `an_unnamed_placement_is_addressable_by_its_depth`
(prototype-render)]
[EVIDENCE: `cargo run -q -p prototype-android --features winit-app --example
subpage_preview -- <page> <outdir>` — video 15456 tris/19 texts, audio
12792/15, controller 21588/25 at 1280×720]

## 7. Honest gaps (Phase 1, tracked in `ROADMAP.json`)

* **No AVM1 interpreter.** Menu text/selection and the dev-menu highlight are
  applied by Rust equivalents of the movie's own functions. The highlight
  alpha is baked 90/256; the retail sweep is ActionScript. The Options
  overlay/reveal are likewise frame stepping, not bytecode.
* **Option sub-page polish (device observations, 2026-12-14):** opening
  VIDEO briefly paints CONTROLS/AUDIO in the left nav before the reveal
  settles on `[VIDEO]` (`P1-23`), and the AUDIO page's ten-step meter bars
  next to MUSIC / SOUND FX / DIALOGUE are still invisible (`P1-24`).
* **Option sub-pages open but cannot be navigated.** First row is focused;
  moving between rows (`CustomOnSelectItem`) and changing a value
  (`OnApplySetting`) need real AVM1, as does `ProtoList.Initialize`'s row
  layout — that layout is also why the video page's gradient band is hidden
  (§6.1). Extras/SaveLoad/Credits/Difficulty movies exist but are not opened
  yet (`P1-10`…`P1-12`), and `mcHint2`/`mcHint3` (DEFAULTS/APPLY) are painted
  but inert.
* **Retail VIDEO page preview photo is missing:** the page-root sprite's
  shape (`protovideooption.gfx` char#8) decodes with `parts=0`, and the
  `DefineShape4` tags (`protovideooption` id 3, 85 B; `protolist` id 32,
  40 B) still fail `decode_define_shape`. Tracked as `P1-21`.
* **Gamma image anchor not loaded** (`protogammaimage.gfx` is a 214 B stub);
  the gamma value is shown only by the slider's lit meters. Tracked as `P1-22`.
* `%0:BUTTON02` / `%0:BUTTON01` symbol substitution in hint strings is not
  implemented; hints show plain `BACK` / `CONFIRM` text.
* **Continue / Quit / SaveLoad are unimplemented behaviours.**
* `mcHint1..4` share one `DefineEditText` (id 32772), so per-slot hint text
  needs a synthetic field.
* Menu music and UI SFX: the frontend bed (`fe_music`) and the shipped
  Main/HighTech nav families now play through the Android `AudioTrack`
  edge (`SPECS/audio.md`, P1-15); patch-object bindings and audio-focus
  loss handling remain open.
* HUD health-bar scale (design-time ≈1230 px vs retail ≈220 px at 1024) is
  not recovered.
* The frame border with corner dots in the reference screenshots is in none of
  the inspected movies (`protomainmenu`, `stdframe.gfx`, ambient) and was
  deliberately not invented.
