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

`mcGammaImageAnchor.Load("protogammaimage.gfx")` is emulated by
`Movie::load_into_placement` (§6.3), so the anchor clip now holds the shipped
gradient.  The page root's *other* authored band (depth 13 →
`protovideooption__IA.dds`) stays hidden: it is authored for the ActionScript
row layout (`ProtoList.Initialize`, 32 px pitch, `mVCenterAlign`) that the port
does not emulate, and lands on the ANTI-ALIAS row.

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

### 6.2 `DefineShape4` and stroked art (P1-21)

Six of the shipped menu movies carry one `DefineShape4` (tag 83) each:
`protovideooption` id 3 (85 B), `protocontrolleroptiongamepad` id 3 (85 B),
`protocontrolleroptionkeyboard` id 3 (39 B), `protosaveload` id 7 (39 B),
`protoselectdifficulty` id 7 (39 B), `protolist` id 32 (40 B).  All six failed
`decode_define_shape` (`BadShape`), so `Movie::skipped_shapes` held them and
their placements drew nothing; e.g. the video page's left/right frame rails
(the tall thin band in the preview box) were absent.

Root cause: tag 83 replaces `LINESTYLE` with SWF 8's `LINESTYLE2`.  After the
16-bit width comes a **16-bit flag word** (`StartCapStyle` 2, `JoinStyle` 2,
`HasFillFlag` 1, `NoHScaleFlag` 1, `NoVScaleFlag` 1, `PixelHintingFlag` 1,
`Reserved` 5, `NoClose` 1, `EndCapStyle` 2), then either a nested `FILLSTYLE`
(if `HasFillFlag`) or an RGBA colour.  The port read those two flag bytes as
the colour, so every following style started two bytes early.

Second half of the fix: SWF outlines are *stroked paths*.  `tess::stroke_mesh`
flattens each contour, expands it to a quad as wide as the style, and caps each
joint, and `shape_mesh_with_strokes` concatenates fills + strokes for the
renderer and `character_bounds`.  The six decoded tags produce five 40-twip
`990000ff` rail styles on the video page and one 20-twip style in `protolist`,
all visible in the frame census (`char#3 parts=3` on both video-page rails).

[EVIDENCE: `protovideooption.gfx` @0x379c tag 83 id 3, 85 B — payload
`01 00 05` (scaling strokes, 0 fills, 5 lines) then five
`0028 | 0000 | 990000ff` styles; `protolist.gfx` @0x2d4 tag 83 id 32, 40 B —
`01 00 01` then `0014 | 0000 | 990000ff`]
[EVIDENCE: tests `every_extracted_ui_movie_parses` (all 27 movies, 0 skipped
shapes), `a_stroke_only_shape_draws_its_outline`,
`a_stroke_segment_is_as_wide_as_its_style`,
`the_gamma_anchor_draws_the_loaded_gradient`]

### 6.3 Gamma image anchor (P1-22)

`CustomInitialize02` calls
`mcGammaImageAnchor.Load("protogammaimage.gfx")`.  The placement exists (root
depth 29, character 25) but no tag defines character 25 — the clip is empty
until the ActionScript runs.  `Movie::load_into_placement(name, loaded)` clones
the loaded movie's root timeline under the anchor's own character id, deep
copying every referenced character (sprites, shapes, bitmap images) and
remapping bitmap ids so the clone cannot alias a `link_imports` copy.

The archive path is `art\hud\protogammaimage.gfx` (214 B): root `d1 - char#3`
sprite → `d1 - char#2` shape with a bitmap fill
(`protogammaimage__I1.dds`, 512×256), one 1280×720 band.  `Load("x.gfx")`
resolves beside the page, not at the archive root.  The texture is **not** in
the three `fe_*` banks or the 317-entry shared-image table; it ships in
`art\hud\protogammaimage.p3d.rz` (hash 0xC2CEB6C5, 51,800 B compressed /
65,947 B decompressed, DDS `protogammaimage__I1.dds` 65,664 B), now the 4th
`UI_BANK_MEMBERS` entry so the UI atlas carries it.  Without that bank the
anchor drew the atlas's flat grey placeholder.

[EVIDENCE: `protovideooption.gfx` root frame 0 `d29 mcGammaImageAnchor
char#25`, no `char#25` definition; `art.rcf` hash for
`art\hud\protogammaimage.gfx` 0x2F4D9349, offset 35723264, 214 B;
`art\hud\protogammaimage.p3d.rz` 0xC2CEB6C5, offset 35725312, 51800 B]
[EVIDENCE: device log `mcGammaImageAnchor.Load(protogammaimage.gfx) 1
clip(s) from 214 B`, `19 of 19 external images resolved from the UI atlas`;
first device run showed the flat grey placeholder (texture bank missing),
fixed by the 4th `UI_BANK_MEMBERS` entry]
[EVIDENCE: tests `a_loaded_movie_fills_the_anchor_clip` (prototype-gfx),
`the_option_sub_pages_load_with_the_profile_values` (real art.rcf) and
`the_gamma_anchor_draws_the_loaded_gradient` (triangles grow, +214)]

### 6.4 Row container INTRO is skipped when a page opens (P1-23)

`protovideooption.gfx` / `protoaudiooption.gfx` / `protocontrolleroption.gfx`
place their three nav rows (`mcOptionBtn0` VIDEO, `mcOptionBtn1` AUDIO,
`mcOptionBtn2` CONTROLS) inside one container sprite, `mcOptionButtons`.
Timeline frame 0 and frame 31 are **identical**; frames 1..30 are an authored
stagger that blanks the rows and brings them back.  At 60 fps that is half a
second of nav flicker — retail plays it as a screen-change flourish, but the
port already enters from a settled screen, so it read as "CONTROLS/AUDIO flash
before VIDEO".

[EVIDENCE: `every_extracted_ui_movie_parses` / `subpage_preview -- video`
frame dumps: `reveal 0..31`; renders of frames 0, 4, 8, 16, 24, 31 at
`CROP=80,140,360,360` — frames 4/8/16 differ (rows missing), 0/24/31 byte
identical; 13,480 triangles at frame 4 vs 15,690 at frames 0/16/24/31]

`FrontEnd::page_skip_intro` sets `LoadedPage::skip_reveal`, and
`page_frame` then clamps to the container's last frame, so the first converted
frame already shows the settled nav.  `app::enter_page` calls it right after
`open_page`; offline previews leave it off so the authored intro can still be
inspected (`REVEAL=n`).  Covered by
`entering_a_page_holds_the_settled_nav_instead_of_the_intro_blink` (asserts the
intro really differs first, then that frame 0 == frame 31 once entered).
**Device-verified** on `apk107/prototype-rs-p124.apk`: the screenshot taken
inside the first second after the double tap shows VIDEO/AUDIO/CONTROLS already
settled, with `[VIDEO]` bracketed and the preview photo drawn
(`catalogs/device-video-page-p124` capture); the log shows one page conversion
per entry (`page 'protovideooption' -> screen=Page`).

### 6.5 Slider meter bars (P1-24, corrected by P1-28)

`protoslider` (in `protolist.gfx`) draws its ten-tick meter as shape 30 — a
200×1280 twip bar filled with the bitmap `protolist__I1D.dds` (8×64 DXT5).
The bitmap is not flat black: its **alpha channel** is the compact lit band in
the middle with transparent ends, and its RGB is black.  Sprite 34's three
frames give the bar placement a colour transform `mul = 0` plus
`add = (25,0,0)` (off), `(175,0,0)` (on) and `(255,204,153)` (highlight), so
the overlay shader (`texel * mul + bias`, §6.7) paints the alpha-masked band
in the add colour.

[EVIDENCE: `protolist.gfx` `refs_probe` — shape 30 bounds (-100,-640,100,640),
1 bitmap fill `protolist__I1D.dds`; sprite 31 places char#30; sprite 34 frames
0/1/2 place char#31 with `mul=[0,0,0,256]` and `add=[25,0,0,0] / [175,0,0,0] /
[255,204,153,0]` (`meter_probe` example); `protolist__I1D.dds` alpha ramp
lo<32 hi>200; retail `audio menu.jpg` ten compact ticks per MUSIC / SOUND FX /
DIALOGUE row]

**Correction (P1-28):** the P1-24 `bake_slider_meter_fills` pass replaced the
bitmap fill with opaque solid white, which turned every tick into a
full-height red block overflowing its row.  The bake is deleted.  The meter
stays a `Bitmap` fill pointing at `protolist__I1D.dds`, and the rendered tick
vertices keep a non-white UV plus the `25/175/255` red bias (highlight adds
`204/153` in g/b).  Covered by
`the_audio_slider_meters_keep_their_alpha_mask_and_add_tint` (asserts the DDS
alpha ramp, the bitmap fill, no white bake, non-WHITE UVs and the bias
values).  The p124 device screenshot remains valid for visibility but its
blocky tick shape was the bake bug, fixed in p130.

**P1-28b Bug C device verdict (2026-12-18):** p133 briefly shipped a
cumulative all-white override (`frame = if i < num { 2 } else { 0 }`); the
user's frame-by-frame device test rejected it because the sliders looked
wrong.  The shipped AVM1 3-state mapping was restored first in the P1-28b
follow-up commit: `selected = num - 1`; `i < selected` → frame 1 `on` (lit
red `add 175,0,0`), `i == selected` → frame 2 `highlight` (bright cream
`(255,204,153)`), `i > selected` → frame 0 `off` (dark red `add 25,0,0`).
`audio_slider_meters_use_shipped_three_state_tint_at_level_seven` sets SOUND
FX to level 7 and asserts ticks 0..6 lit red (175/256), tick 6 cream
(255,204,153), ticks 7..10 dark red (25/256).

### 6.6 Interactive option rows, DEFAULTS / APPLY (P1-25)

The three bottom hint bars exist on every sub-page and are named
placements, so they are hit targets in the converted frame:
`mcHint1` `$HINT_BACK`, `mcHint2` `$RESTORE_DEFAULTS`, `mcHint3`
`$HINT_APPLY` (all three were already carrying the bible text; p125 gives them
behaviour).  Value rows are named too (`sldGamma`, `sldMusic`, `tglSubs`, …),
so a tap resolves to a row without an AVM1 hit-test.

[EVIDENCE: `subpage_preview`/`GFX_VISIT` frame dumps: `rect d1 sldGamma
[400,333,1019,370]`, `rect d2 mcMeterContainer [807,160,957,197]`; the hints
set by `FrontEnd::setup_subpage` from `HINT_BACK`/`RESTORE_DEFAULTS`/
`HINT_APPLY`]

**State model.** `FrontEnd.profile` is the committed table.  Opening a page
copies it into `LoadedPage.settings` (working copy) and remembers
`LoadedPage.committed`.  A tap edits only the working copy and repaints that
page; the AUDIO rows also write the live gains so the bed/UI SFX audition
immediately (`SetSound` in `protoaudiooption`'s `CustomInitialize02`).

* **BACK** (`mcHint1` on a sub-page) discards the working copy
  (`page_revert`), restoring the committed gains, and pops back to the
  Options overview.
* **RESTORE DEFAULTS** (`mcHint2`) rewrites the working copy with
  `PageSettings::SHIPPED`; it does not commit.
  [UNVERIFIED_HYPOTHESIS: the engine's `db_ResetDefaults` table equals the
  shipped profile values until the defaults are decoded from the DLL]
* **APPLY** (`mcHint3`) commits (`profile = working`), writes the port's
  sidecar, and pops back to Options.  Retail commits straight into
  `Saves/profile.bin` through the GameDB; the port never rewrites the shipped
  save, so overrides live in `<data>/.proto_rust_cache/ui_options.cfg` and are
  layered over `profile.bin` at boot (`PageSettings::load_overrides`).
  [UNVERIFIED_HYPOTHESIS: the sidecar file; only `db_SetInt` is certain]

**APPLY hint visibility (P1-28).**  The shipped `UpdateApplyHint` sets
`mcHint3` to `$HINT_APPLY` and calls
`mcOverlay.SetNavigationHintVisible(2, NeedsApply())`, where `NeedsApply()`
tests the **focused** row's working value against its committed GameDB value
(`GetGameDBValue(i) != GetSelectedValue()`).  A freshly opened pristine AUDIO
page therefore shows only BACK and DEFAULTS (retail `audio menu.jpg`), an
edited focused row reveals APPLY with a hit rectangle, moving focus to a clean
row hides it again, and APPLY/BACK (revert) or editing back to the committed
value hides it.  Implemented in `FrontEnd::update_page_hints` via
`set_placement_alpha("mcHint3", 0/255)`; `FrontEnd::page_revision` is part of
the app page-frame cache key so a hint or edit change is never served a stale
frame.  A tap lands on the row under the finger and focuses it first
(`page_edit_row` calls `page_select` for **every** tapped row, including
`NotEditable` rows such as `tglResolution`); without that, tapping a
non-focused row edited its value while focus/APPLY stayed on the old row.
Covered by `the_apply_hint_follows_the_focused_rows_dirty_state` and
`tapping_a_non_focused_row_focuses_it_and_updates_apply`.

**APPLY-hint nuance.** `UpdateApplyHint` inspects **only the focused row**.
If a page has a dirty row (working copy differs from committed) and focus
moves to a clean or disabled row (for example CONTROLS `tglTargetToggle`),
`mcHint3` shows APPLY hidden even though the page still has uncommitted
edits.  The dirty edit remains in the working copy; focusing the dirty row
again reveals APPLY, and BACK still reverts the working copy.  This matches
retail AVM1 and is intentional (documented, not a bug).

**Row edits.**

* A tap first moves focus to the tapped row (`page_select`), then applies
  the edit; the app also drops its cached page frame on `NotEditable` so the
  focus highlight and hit rects update.
* Toggle rows cycle their own shipped element list
  (`SetSelectedByValue` walks the same array), wrapping at the end; the
  latency toggle therefore maps 0 → 6 because its list is descending.
* Slider rows map the tap's position across the meter strip onto a tick:
  `tick = 1 + floor(fraction × count)`, `value = base + tick`, matching the
  `SetValueInternal` clamp `1..=maxValue` every option slider enables
  (`SetAllowOff(false)`).  The gamma row is the unit slider (`count` 10,
  `base` -1 → values 0..=9); the audio sliders keep the component's 11
  meters (`count` 11, `base` 0).
  [UNVERIFIED_HYPOTHESIS: `protoslider.HandleOnPress`/`FillSlider` are not
  interpreted; press-x → tick is the port's equivalent]
* `tglResolution`, the controller-name row and the key-map button report
  `PageEdit::NotEditable` and log the gap — the resolution list is
  `rm_GetNumAvailableResolutions` and the key-map screen is a separate movie,
  neither wired yet.

[EVIDENCE: `protolist.gfx` constant pool: `HandleOnPress`, `FillSlider`,
`SetValueInternal`, `SetAllowOff`, `SetSelectedByValue`, `GetNumTicks`;
tests `option_slider_taps_edit_the_working_copy_and_back_discards`,
`the_gamma_slider_maps_the_press_position_to_its_tick`,
`option_toggles_cycle_their_shipped_value_list`,
`restore_defaults_then_apply_persists_the_working_copy`]

**Device-verified** on `apk107/prototype-rs-p125.apk` (POCO X7 Pro, 108–120 fps):

* tapping the `VSYNC ENABLED` row flipped its value `ON` → `OFF` in the
  painted column (log `row 'sldGamma'` lines follow the same path);
* tapping the left end of the gamma meter (`mcMeterContainer` stage x 807..957)
  moved the highlight to the first tick (`row 'sldGamma' -> 0`);
* `APPLY` popped back to the Options overview and created
  `/storage/emulated/0/Antigem/.proto_rust_cache/ui_options.cfg`
  (`APPLY committed to …`, 18 keys, gamma 2 / vsync 0 at that moment).

[EVIDENCE: device log 1797268364–1797268371 `front-end: 'protovideooption'
row 'sldGamma' -> …`, `option pages: APPLY committed to
/storage/emulated/0/Antigem/.proto_rust_cache/ui_options.cfg`;
`.proto_rust_cache/ui_options.cfg` listing with `SettingVideoVSyncEnabled=0`,
`SettingVideoGammaCorrection=2`]

**Not yet observed on device:** the sidecar being layered back over
`Saves/profile.bin` at the next boot (`load_overrides` is unit-tested and logs
`APPLY override(s) from …`).  The phone was taken over by the user mid-run, so
the relaunch check is left for the next session.

### 6.7 VIDEO / AUDIO page visual parity (P1-26)

Two defects the retail screenshots caught are fixed here; both were in the
*shipping art*, not the layout.

**1. Every `*__I*.dds` is stored bottom-up.**  `ui_bitmaps::decode` now flips
the decoded rows (`flip_rows`) before packing the atlas, so
`protogammaimage__I1.dds` (the VIDEO page's photo/gamma preview) draws the
right way up.  The DDS header is the NVTT variant (`'NVTT'` where `dwSize`
usually sits, `fourcc` @84 = `DXT5`), dimensions are the standard
`height`@12 / `width`@16, and the payload is exactly the declared length.
Flipping at decode keeps the fill matrix and the UV maths untouched.

[EVIDENCE: `art.rcf` → `art\hud\protogammaimage.p3d.rz` →
`protogammaimage__I1.dds` 512×256; retail `video option menu.jpg` rows
1…256 upward, the pre-fix port drew them 256…1; test
`ui_dds_decode_flips_the_bank_row_order`]

**2. Flash colour transforms are `texel * mul / 256 + add`, and the port
carried only the multiply.**  `HudVertex` now has a second colour term
(`bias`) and the overlay shader is `texel * color + bias`, so the CPU canvas
(`modulate_bias`) and the GPU agree.  The P1-24 mitigation ("draw flat tints off
the atlas's white texel") was wrong for art whose **alpha** carries the
shape: the ◀ ▶ chevrons are `protolist__I17.dds`, an opaque-black 16×8 DXT5
whose alpha channel is the arrow, so a white-texel quad painted a solid red
rectangle.  With the bias in the shader the chevrons keep their mask while
the focus band (a 4×4 black bitmap) still renders as pure `add`.

Band alpha: the shipped slider paints the band **twice** — depth 1 shape
`protolist__I11` at alpha 102 and depth 2 sprite `#32786` → `#32787`
(alpha 154) → shape `#32788` (`protolist__IB`), both
`mul=[0,0,0] add=[200,0,0]`.  Retail shows one pass: every band pixel in
`audio menu.jpg` / `video option menu.jpg` measures r≈80 =
`200 × 102/256`.  A second flat tint of the same colour over the same
rectangle inside one display list is therefore dropped
(`flat_drawn`), which reproduces the retail luminance instead of ≈151.
[UNVERIFIED_HYPOTHESIS: the retail player composites `#32786`'s
PlaceObject3 flags2 (0 on every shipped placement) or clip state in a way
that hides the inner band; the dedupe reproduces its visible result.]

[EVIDENCE: `protoaudiooption.gfx` `sldMusic` frame 1 dump
(`slider_band_probe`): `#32774 a=102 rgb=[0,0,0]+[200,0,0]` and
`#32786 (flags 0x16) → #32787 a=154`; retail band r=80 at 2712×1220 x=1884
and x=1900; tests `the_focus_band_and_the_chevrons_keep_their_alpha_mask`,
`overlay_vertices_carry_the_cxform_bias`]

**3. VIDEO opens on RESOLUTION.**  The page pushes six options with the gamma
slider first, and the list window is `scroll = min(focus, 6 − 5)`.  A retail
screenshot of a freshly opened page shows the band on RESOLUTION with the
five toggles filling the five slots and no gamma row, i.e. selection 1
(`PageId::initial_selection`).  AUDIO still opens on MUSIC (selection 0).
[EVIDENCE: retail `video option menu.jpg` — band y 712…759 px, row glyph
tops 732/786/841/895/949 px; retail `audio menu.jpg` — MUSIC banded with no
scroll; `protovideooption` root sprite #9 owners `sldGamma` (depth 1, local
y −89.3…−48.3) + `tglResolution`(−56.9) `tglAntiAlias`(−25.9) `tglVsync`
(4.1) `tglShadows`(34.1) `tglGraphicQuality`(64.2)]
[UNVERIFIED_HYPOTHESIS: the AVM1 `InitializeOptions` restores a stored
`VideoOptionSelection`; a fresh retail profile lands on 1.]

Measured result on the previews (`catalogs/p126/page-{video,audio}-reveal31.png`,
stage 1280×720): band r=79 vs retail 80, chevrons and meters red, gamma photo
upright, VIDEO rows RESOLUTION…GRAPHIC QUALITY on slots 0…4 at 420.8 + 32·i.

### 6.7 Difficulty page and persistent difficulty (P1-10)

The main menu's `NEW` is retail `GotoNewGame`, which pushes
`PROTO_SELECTDIFFICULTY` (`art\hud\protoselectdifficulty.gfx`).  The movie
imports `protocontrols.swf` (the shared `protoButton`), `gfxfontlib.swf`,
`stdoverlay.swf`, `StdFrame.swf` and `protostatictransition.swf`; the port
resolves those siblings from `art.rcf` on first open (1280×720, 3 root
frames, 9 shapes, 28 sprites, 7 texts, 4 imports).

`Initialize01` hides `mcStatic` and `mcStorageBackdrop` (only used while the
storage save runs) and `mcButton0..5`; `PresentGameTypes` then shows one row
per unlocked game type.  On a shipped fresh profile the three unlocked rows
are `mcButton0` EASY (`GAME_TYPE_EASY`, value 0), `mcButton1` NORMAL
(`GAME_TYPE_NORMAL`, value 1, the default) and `mcButton2` HARD
(`GAME_TYPE_HARD`, value 2, **disabled/dimmed** until a story is complete);
`mcButton3..5` stay invisible.  Only `mcHint1` BACK and `mcHint2` CONFIRM are
live; the imported overlay's `mcHint3`/`mcHint4` have empty labels and are
hidden.

`paint_difficulty` reproduces `protoButton.SetLabel` + `OnHighlight` /
`OnDisable`: focused enabled row = `[DIFFICULTY_n]` frame 1 amber
(`#ffa448`), other enabled rows = plain label frame 0 red (`#c80000`),
disabled row = plain label frame 2 dim.  The selection is two-stage like the
other pages (tap a different enabled row to focus it, tap the focused row to
confirm); HARD taps are rejected by `DIFFICULTY_BUTTONS[].enabled`.
BACK (`mcHint1`) and B/ESC pop straight to the main menu (`ExitScreen`),
because Difficulty is pushed from there and not from the Options stack.

[EVIDENCE: `protoselectdifficulty.gfx` AVM1 dump `catalogs/diff/actions.txt`
(`Initialize01`, `Initialize02`, `WaitForQueryComplete`, `PresentGameTypes`,
`GotoBtn`, `NewGame`, hint labels); `catalogs/diff/difficulty-probe.txt`
(row/widget geometry); `protocontrols.gfx` `protoButton`
(`SetLabel`/`SetEnabled`/`OnHighlight`/`OnDisable`,
`catalogs/diff/protocontrols-actions.txt`); retail ground truth
`Prototype Real Game Images/difficulty select.jpg` (EASY red, [NORMAL] amber,
HARD dim, BACK/CONFIRM)]
[EVIDENCE: settled 1280×720 frame — `mcScreenName` DIFFICULTY
[107.95,168.45,231.65,185.95]; `mcButton0` [123.95,231.1,178.75,245.8],
`mcButton1` [124.05,260.1,227.7,281.25], `mcButton2`
[123.95,295.4,179.2,310.1]; `mcButtons` [123.9,231.15,227.7,406.4];
`mcHint1` [63.15,646.75,110.4,660.75], `mcHint2`
[348.75,646.7,426.45,660.7]; `reveal 0..37` (`mcButtons` 38-frame intro,
frame 3 row 0 alpha 256, frame 6 row 1, frame 9 row 2 — the 3-frame stagger
already seen on the option pages)]

**Persistent difficulty.**  The page opens on the stored difficulty
(`db_GetInt("OLS_Profile_GameDifficulty")` in `WaitForQueryComplete`): value
0 focuses EASY, 1 NORMAL, 2 HARD when enabled, anything else/disabled falls
back to NORMAL.  CONFIRM commits the focused enabled value and calls the
retail `fe_PrepareGame("Normal", value, "e01m01")` + `fe_StartGame`.  Like the
Options APPLY (P1-25), the port never rewrites the shipped
`Saves/profile.bin`: it writes `<art parent>/.proto_rust_cache/ui_difficulty.cfg`
(`OLS_Profile_GameDifficulty=N`) and layers it over the decoded profile at
boot.  [UNVERIFIED_HYPOTHESIS: the sidecar file; only the GameDB key and the
`Proto_Save_Difficulty` save key are certain (`prototype-save`).]

**Device-verified** on `apk107/prototype-rs-p127.apk` (POCO X7 Pro,
Mali-G720, 2712×1220):

* tapping NEW opened the page in ~6 ms
  (`protoselectdifficulty decoded on demand (9 shapes, 28 sprites, 7 texts,
  3 rows, reveal 0..37)`) with DIFFICULTY / EASY / [NORMAL] / dim HARD /
  BACK / CONFIRM and no `mcButton3..5` (`catalogs/device-p110-difficulty.png`);
* tapping EASY moved the brackets (`difficulty cursor -> 'EASY'
  (mcButton0)`; `catalogs/device-p110-easy2.png`), a HARD tap logged
  `difficulty row 'HARD' is disabled on this profile`;
* BACK logged `difficulty BACK hint -> main menu`
  (`catalogs/device-p110-back-to-menu.png`);
* CONFIRM logged `fe_PrepareGame(Normal, 0 [EASY], e01m01) + fe_StartGame ->
  game (difficulty sidecar written)`, wrote exactly
  `OLS_Profile_GameDifficulty=0`, and entered the world
  (`catalogs/device-p110-confirm-game.png`); the previous run had written
  `OLS_Profile_GameDifficulty=1` and a rerun restored the NORMAL focus.

**Honest gaps.**  HARD's story-completion unlock (`sgm_IsStoryComplete`) and
the retail `+` game-type variants (`mcButton3..5`) are not decoded; the page
therefore only offers the fresh-profile three.  There is still no AVM1: the
labels, disable state, reveal and focus are Rust equivalents of the movie's
actions, and the storage-save backdrop is never shown.

### 6.8 Extras page (P1-11)

The main menu's `EXTRA` row calls retail `GotoExtras`, pushing
`protoextras.gfx` (`art.rcf` @ 35710976; 1280×720, 3 root frames, 60 fps;
imports `gfxfontlib.swf`, `protocontrols.swf` (`protoButton`) and
`stdoverlay.swf`; exports `CreditLine -> char#6` and the button/hint
components).  Root placements: backdrop sprite #12 at tx=162.3 ty=354.4
sx=1.0 sy=1.125, `mcBtnCredits` #13 at (275.9, 244.2), `mcBtnPromo` #13 at
(275.9, 273.4), `mcOverlay` #14 at (49.0, 17.9).  Preview rects:
`mcBtnCredits` [123.85,232.7,211.95,247.4], `mcBtnPromo`
[124.0,258.75,272.55,279.9], `mcOverlay` [63.05,168.4,1047.55,666.05],
`mcScreenName` [107.9,168.4,193.2,185.9].

`Initialize02` builds the two rows from the text bible keys `$CREDITS`
(fallback `CREDITS`) and `$PROMOCODE` (fallback `CHEAT CODE`), both enabled
on the shipped profile (`AddItem` / `SetOnSelect(GotoCredits /
GotoPromocode)`).  The focused row is bracketed amber and the other stays its
authored red label (frame 1 / frame 0), matching retail
`Prototype Real Game Images/extras.jpg` (frame-index address: `extras.jpg`
2712×1220 amber selection px x 485..633, y 384..420 = our `mcBtnCredits`
scene rect under the device stage mapping `x*1.6944+271.56, y*1.6944` =
[481..631, 394..419]).

Selection persistence: the AVM1 stores `EXTRASMENU_CURSELECTION` in
`gStorage`; the port writes the same key to
`<art parent>/.proto_rust_cache/ui_extras.cfg` on every focus change and on
confirm (`page_select` / `page_confirm_extras`), and restores it in
`FrontEnd::load` / `page_reset`.  Taps are two-stage (focus, then activate).
CREDITS activates `enter_page(PageId::Credits)`; CHEAT CODE is wired through
the confirm path and logs that the shipped promo-code page
(`protopromocode.gfx`) is not implemented (`P1-27`); it never silently
vanishes.  BACK (`mcHint1`) / `Escape` pop to the main menu with
`SM_MENU_BACK`.  Keyboard/internal state: `PageId::Extras`,
`EXTRAS_BUTTONS`, `paint_extras`, `extras_file`/`load_extras_file`/
`save_extras_file`, `parse_extras_sidecar`.

### 6.9 Credits roll (P1-11)

`GotoCredits` pushes `protocredits.gfx` (`art.rcf` @ 34394112, 602375 B;
1280×720, 3 root frames, 60 fps; imports `gfxfontlib`, `protocontrols`,
`stdoverlay`, `stdframe`, `protostatictransition`; exports
`CreditLine -> char#15`).  Root placements: `mcBackdrop` #17
(715.1,339.9, sx 80.349 sy 75.520), border rails #19 at x 529/1213,
`mcMovie` #20 (640,360), sidebar sprite #23 (162.3,354.4),
`mcBtnCredits`/`mcBtnPromo` #24 (275.9,244.2 / 275.9,273.4),
`mcProtoLogo` #33 (714.5,338.8), `mcAnchor` #34 (824.0,584.1),
`mcTypewriter` #35 (981.0,308.0), `mcSizeTest` char#15 offscreen
(746.3,779.5), `mcStatic` #36 (695.0,361.9), `mcOverlay` #37 (49.0,17.9).
The `CreditLine` export is `mcTextWrapper` (char#12, tx 0) containing the
text field `typeTxt` (char#11, tx −416.9, ty 1.0, box 623.8×121, font 10,
height 400, amber #ffa472) and a shadow text (char#14, box width 893.5,
tx −417.5).  Sidebar `mcScreenName` preview rect [107.9,168.4,198.5,185.9];
retail `credits.webp` (970×546) "CREDITS" header box stage-equivalent
px x 96..161, y 172..187 matches the header; the bracketed `[CREDITS]` and
dim `CHEAT CODE` rows stay painted at the Extras button positions, and the
credit text column left edge is retail px 310/970 → stage 409.

The roll content is the shipped `scripts\credits_english.txt` read from
`scripts.rcf` (39,686 B, 1,986 CRLF lines), NOT authored art:
`fe_GetCreditLine(i)` + `GetNextCreditLine` split on the literal two-char
`\n`, and `SpawnCreditLine` drops `LOGO:` entries (the logo clip movies are
not shipped/played — honest gap).  `credit_display_rows` keeps leading
spaces (indented names) and blank lines and wraps long legal lines at 56
columns.  Timing constants: `CREDIT_DELTA_PER_SECOND=90` stage px/s,
`CREDIT_LINE_SPACING=30`, `CREDIT_BAND_TOP=74`, `CREDIT_BAND_BOTTOM=640`,
`CREDIT_FADE=70` (alpha ramp at both ends of the band).  Rows spawn from
the bottom (`CREDIT_BAND_BOTTOM + offset − elapsed*90`); the last row
finishing past the band ends the roll (`OUTRO`) and the app pops back to
Extras.

Column calibration: `SpawnCreditLine` uses an initObject `{_x:-320,
_alpha:0}`, but the shipped retail screenshot contradicts a −320 offset:
`CREDIT_TEXT_X` places each `CreditLine` clip at the `mcAnchor` origin
x=824.0; with `typeTxt` tx −416.9 the glyph column lands at stage ≈407 (+2
field inset = 409), matching retail.  An earlier value of
`824−320−416.9=87.1` rendered the roll off-screen left; fixed in
`frontend.rs` with the evidence comment above.  Rendering is synthetic:
`clear_overlay()` + one `add_overlay_sprite("mcCreditLine{i}", char#15,
CREDIT_TEXT_X, y, …)` per visible row, `set_path_label` on
`mcCreditLine{i}.mcTextWrapper.typeTxt` with HTML-escaped text and
`set_path_alpha` for the band fade; the Credits page is excluded from
`page_cache` and advances every frame (`page_credits_advance`).  BACK /
Escape pop to Extras; taps on the non-interactive sidebar rows do nothing
(the movie `SetEnabled(false)`s them).

**Device-verified** on `apk107/prototype-rs-p128.apk` (POCO X7 Pro,
Mali-G720, 2712×1220), observed 2026-12-16: main menu `[EXTRAS]` tap →
Extras page (header `EXTRAS`, `[CREDITS]` bracketed amber, red `CHEAT
CODE`, BACK) → CREDITS tap → `protocredits.gfx` page (sidebar `CREDITS`,
`[CREDITS]`/dim `CHEAT CODE`, framed amber credit column, first row
`EXECUTIVE PRODUCER / Tim Bonnison` at bottom band) → 4 s later the roll
had scrolled to `LEAD PROGRAMMERS / Bryan Brandt …` and `PROGRAMMERS` with
indented names at the retail column/pitch → BACK → Extras → CHEAT CODE
focus + confirm stayed on Extras (P1-27 gap) and wrote
`EXTRASMENU_CURSELECTION=1` to `ui_extras.cfg` → BACK → main menu with
`[EXTRAS]` focused.  (Device screenshots were viewed in-session; ADB
`exec-out screencap` was unavailable at the time, so no
`catalogs/device-p111-*.png` files were captured.)

**Honest gaps.**  No AVM1 (`P1-08`): reveals, labels, focus, disable state
and the scroll are Rust equivalents of the movie's actions.  The typewriter
intro, `LOGO:` movie attachments and hold-A 5× speed are not implemented
(the full roll runs at 90 px/s).  The sidebar selection highlight and
`mcStatic`/`mcProtoLogo` idle behaviours are the movie's own frames.
`protopromocode.gfx` (CHEAT CODE / promo-code entry, success and fail
cards) is not decoded or wired (`P1-27`).

### 6.10 Save/Load slot mapping and `protosaveload.gfx` (P1-12)

**Engine storage configuration.** The platform storage config at
`settings+0x74c` is initialized by the platform singleton vtable method
`+0x20` (`[0x110a0f44]` → object `0x1126eed0`, vtable `0x10e19cb0`, +0x20
`0x100061c7` → `jmp 0x104e3000`):

* `config+0x00 = 0`
* `config+0x04 = 0x14` — **20 save slots**, copied to globals `[0x1131671c]`
  and `[0x113169cc]` (the profile sentinel: index 20)
* `config+0x08 = 0x4000` — slot body capacity
* `config+0x0c = 0x1400` — profile body capacity
* `config+0x10` — UTF-16 product title `[PROTOTYPE]™` (32 wchars)
* `config+0x50` — char[256] save directory: `SHGetFolderPathA(0, CSIDL 5
  = CSIDL_PERSONAL, 0, 0, buf)` then `\Prototype` (or `Player Data` when
  the shell call fails).  The main settings copy reaches global
  `0x11316718` via `FUN_10875e30` (0x94 dwords).

[EVIDENCE: `prototypeenginef.dll` `0x104e3000` disassembly,
`re_notes/platform_m20.txt` lines 352–389; `0x1085f137` call site]

**File naming.** `fcn.108745a0(index)` builds `<dir>\slot-%c.bin` with
`'A' + index` (`0x41 + bl`), except when `index == [0x113169cc]` (20), which
builds `<dir>\profile.bin`; the directory is global `0x11316768`.
`FUN_108750e0` walks `0..[0x1131671c]` reading each header through
`fcn.108748a0`; `FUN_10875100` (`NewDataSlot`) counts valid entries, picks
the first slot index not present among valid rows, and stamps it with the
`NewDataSlot` display name.  [EVIDENCE: `prototypeenginef.dll`
`0x108745a0`, `0x108750e0`, `0x108748a0`; `re_notes/slot_readfn.txt`,
`catalogs/d4/fn_load_sm.txt`; `$.rdata 0x10e74408+` strings
`NewDataSlot`/`SlotCorrupted`/`DefaultDataSlotName`]

**Port implementation (`prototype-save::slots`).** Constants
`SAVE_SLOT_COUNT = 20`, `PROFILE_SLOT_INDEX = 20`,
`slot_filename(0..=19) = "slot-A.bin".."slot-T.bin"`, `slot_filename(20) =
"profile.bin"`, `slot_path`, `MISSION_KEY = 0x01df_e015_9013_4b99`
(`Proto_Save_NextStoryMission`).  `SaveDirectory::scan(dir)` classifies each
of the 21 fixed names as `Empty` / `Valid(SlotInfo)` / `Corrupt(SlotCorrupt)`
(container block-check; missing directory is all empty; unrelated files
ignored), exposes the decoded name/difficulty/counter/mission (inner table;
`inner_error` recorded when the outer container is valid but inner decode
fails), `newest()` (highest counter, ties lower index; profile never a
Continue candidate), and `first_free_slot()` (first `Empty` index; corrupt
files are not silently overwritten).  Verified on the shipped fixtures in
`/storage/emulated/0/Antigem/Saves`: `slot-A.bin` index 0 `UNEXPECTED
FAMILY( 1 )` NORMAL counter 6 mission `e01m02`; `slot-B.bin` index 1
`MEMORY IN DEATH( 2 )` NORMAL counter 33 mission `e01m01` (newest);
`profile.bin` index 20 `PROFILE` counter 2; first free = slot C (index 2).
[EVIDENCE: `crates/prototype-save/src/slots.rs` + 7 tests; game_data
`Saves/slot-A.bin`, `slot-B.bin`, `profile.bin`; `prototypeenginef.dll`
`0x108e28a0` ClientMessages `GetSelectionName`/`GetSelectionDetail`/
`GetSelectionDate` `%d/%d/%d` / `GetSelectionTime` `%d:%.2d %s` AM/PM /
`SetSelection` `[edi+0x34]`; `GetDefaultSelection` ordering is
[UNVERIFIED_HYPOTHESIS: newest = highest save counter].]

**`protosaveload.gfx` is the load-in-progress screen, not the slot picker.**
The picker is `storage.gfx` (AVM1 `re_notes/storage.actions.txt`; retail
`Prototype Real Game Images/save game select.jpg` shows the pause-menu
DIFFICULTY / slot rows / `03 Create new slot` / OK/CANCEL dialog).  The
main-menu CONTINUE path pushes `protosaveload.gfx` (11,127 B, GFx v8,
1280×720, 60 fps, 3 frames; engine screen-path table `0x1109ca14` index 15).
Imports: `gfxfontlib.swf` (BodyFont), `protostatictransition.swf`
(StaticTransition), `protocontrols.swf` (protoButton), `stdoverlay.swf`
(StdOverlay).  Root frame: `mcStorageBackdrop` #10 (698.4,358.1),
solid #6 (691.3,359.7 sx 73.176 sy 71.647), `mcStatic` #11 (715.0,361.9),
sidebar sprite #14 (162.3,354.4, image `protosaveload__IC.dds`),
`protoButton` rows #15 `mcBtnQuit` (275.8,360.6), `mcBtnCredits`
(275.8,331.5), `mcBtnOptions` (275.9,302.5), `mcBtnContinue` (275.9,273.4),
`mcBtnNew` (275.9,244.2), `mcOverlay` #16 (49.0,17.9).

AVM1 `Initialize01`: `mcFrame.setLabel('$LOAD_GAME')`; sets
`storage.noDialogBox=true`, `skipBG=true`, `useProvidedButtons=false`,
`contentOffset={x:52,y:10}`, `scrollSize=572`, `mcOverlay.startFrame =
STATIC_INTRO`; labels `mcBtnNew=$NEW`, `mcBtnContinue=$CONTINUE`,
`mcBtnOptions=$OPTIONS`, `mcBtnCredits=$EXTRAS`; **ActionIf jumps when the
condition is false**, so on `PLATFORM == RAD_WIN32` the `not(PLATFORM ==
RAD_WIN32)` branch jumps to `mcBtnQuit._visible = false` (QUIT hidden, never
labelled/enabled); disables `mcBtnNew`/`mcBtnOptions`/`mcBtnCredits`;
`mcBtnContinue.OnHighlight(0)`; `not(PLATFORM == RAD_PS3_PPU)` true on PC
falls through to hide `mcStorageBackdrop` and `mcStatic`.  No hint labels
are pushed.  `Initialize02` calls `sgm_LoadGame` through
`commonregisters.DoCallBack`, installs `onEnterFrame = WaitForLoadComplete`,
and `mcOverlay.OnInit(0.0)`; `WaitForLoadComplete` reads `sgm_IsActive` /
`sgm_GetLastResult`, plays `mcStatic.gotoAndPlay("OUTRO")` on failure, and
`OutroComplete` calls `managers.screen.PopScreen()`.  `OnExit` removes
`storage.contentOffset`/`storage.scrollSize`, sets `mScreenName =
'protosaveload'` and calls `Initialize01`.
[EVIDENCE: `re_notes/protosaveload.actions.txt`; `protosaveload.gfx` display
tree `p111/ps.txt`; `prototypeenginef.dll` gfx path table `0x1109ca14`]

Port page `PageId::SaveLoad` (`art\hud\protosaveload.gfx` + shipped
`art\hud\storage.gfx` picker composited over it, P1-12b; see
`SPECS/save_picker.md`): hides `mcStatic`, `mcStorageBackdrop` and the
four unpushed hint bars; labels header `LOAD_GAME`; paints CONTINUE
bracketed amber frame 1, NEW/OPTIONS/EXTRAS dim red frame 2 (disabled)
and keeps **QUIT visible dim frame 2** (labelled, a deliberate P1-12b UI
difference from the PC AVM1 hide).  The `storage.gfx` picker hides
`mcBackdrop`/`mcContentBG`/grid/`mcSlotList`/`mcButton2`, applies
`contentOffset {52,10}` and the `noDialogBox` offsets, labels the centred
title `Select entry to load` and bottom hints `OK`/`CANCEL`, and attaches
synthetic `saveentry` rows from `SaveDirectory::scan()` (valid slots,
corrupt slots, trailing `Create new slot`) with thumbnails from
`protolistsaveimages.gfx` and the red selection bar.  Offline preview
`p136/prev_picker/page-saveload-reveal0.png` matches the retail geometry
(title x≈609..790 / y≈82..100, rows at x≈402..1003 pitch 97, OK
x≈411..434, CANCEL x≈921..991).  Main menu CONTINUE opens `SaveLoad`;
row tap selects (second tap = OK), OK/Enter on a valid slot logs
`sgm_LoadGame` + enters `protoloading.gfx` (world-state restore is the
P1-13 gap), CANCEL/Escape/Backspace returns to the main menu, arrow keys
move the cursor.  [EVIDENCE: `crates/prototype-android/src/frontend.rs`
`SAVELOAD_BUTTONS`/`paint_saveload`/`SavePicker`/`paint_saveload_picker`
+ test `the_saveload_page_loads_as_the_shipped_load_screen`; `app.rs`
`activate_saveload_selection`/`Screen::Page(SaveLoad)` handlers;
`examples/subpage_preview.rs saveload`; `SPECS/save_picker.md`]

### 6.11 P1-28 option-page parity: compact AUDIO meters, VIDEO layout, dynamic APPLY, dim left-nav siblings, retail audit

**Status: `verified` on device 2026-12-18 — APK
`apk107/prototype-rs-p131.apk` (3,244,485 B, md5
`bb4c51f744b8913be8ef11814fb40db9`, v2/v3 signed).**  Gates: save **38**,
android **198 passed / 1 ignored**, render **173**, gfx **52**.

**Device verification (POCO X7 Pro, p131 installed over p130 via adb
2026-12-18):** opened OPTIONS → VIDEO: RESOLUTION focused with red band,
all 5 rows intact, APPLY hidden, dim-nav siblings drawn; tapping
ANTI-ALIAS LEVEL focused that row, cycled NONE → 4x, and revealed APPLY
(`mcHint3`); tapping RESOLUTION moved focus back and hid APPLY again.
AUDIO: 9 red + 1 cream compact ticks per slider, single crisp `32ms`
LATENCY value, siblings dim, APPLY hidden.  Log line `1797562231.865
'protovideooption' row 'tglAntiAlias' -> 2`; screenshots
`~/projects/p131/device-p131-{audio,video-dirty}.png`.

**What changed (p130 + p131 tap-focus fix).**
_This section records the p130/p131 state; the P1-28b follow-up (§6.13)
supersedes it for VIDEO window 423.7, cumulative AUDIO ticks (7/3 at level
7), and frame-0 visible-red nav siblings._

* **AUDIO meter ticks compact:** `bake_slider_meter_fills` removed; the ten
  ticks per slider are the DDS alpha mask painted by full CXFORM (`texel *
  mul + bias`, §6.5/§6.7) — 9 red/bias ticks + 1 `(255,204,153)` highlight,
  arrows drawn, red focus band, clean single `32ms` latency value.
* **VIDEO layout:** the gamma gradient strip sits above the 5 rows
  RESOLUTION / ANTI-ALIAS / VSYNC / SHADOWS / GRAPHIC QUALITY with the red
  focus band on RESOLUTION at the 420.8 window top; APPLY hidden while
  pristine.  (P1-28b moved the window top to 423.7 so the strip clears the
  band and label; see §6.13.)  Regression test
  `subpage_rows_nav_siblings_and_latency_value_render_once` checks all five
  rows fit the stage and the phone surface.
* **CONTROLS hints:** BACK + DEFAULTS on a pristine page at p131; P1-29
  restores the retail EDIT hint (§6.12).
* **Left-nav siblings visible on all sub-pages (p131 state, superseded by
  §6.13):** all three `mcOptionBtn0..2` exist in the rendered frame; p131
  used dim frame 2 (`#c80000` → ~50,0,0 on device).  P1-28b switches
  unselected siblings to frame 0 so they render ≈200,0,0 like the Options
  overview.  The test checks each sibling has one hit target inside the
  stage, and the CREDITS sidebar (`mcBtnCredits`/`mcBtnPromo`) is checked
  the same way.
* **Dynamic APPLY:** `page_apply_hint_visible()` follows focused-row
  NeedsApply (§6.6); the rendered frame includes/omits `mcHint3` rect
  accordingly.  p131 fixes the tap-focus defect: `page_edit_row` focuses the
  tapped row before editing (all rows, including `NotEditable`), and
  `app.rs` drops the cached page frame on `NotEditable`.  Covered by
  `tapping_a_non_focused_row_focuses_it_and_updates_apply` (VIDEO opens on
  RESOLUTION, tap ANTI-ALIAS focuses it / cycles value / reveals APPLY, tap
  RESOLUTION moves focus back and hides APPLY) and the existing APPLY test.
* **AUDIO meter colour rule reconciled (2026-12-17):** a user note asked for
  filled ticks `0..level` bright white and unfilled `level..10` dark red
  "matching retail".  The shipped AVM1 and retail screenshot contradict
  that wording: `protoslider.SetValueInternal` maps ticks `< selected` to
  `"on"` (`add 175,0,0` red, or `"off"` for `FillSlider`), tick `== selected`
  to `"highlight"` (`add 255,204,153` cream), and ticks `> selected` to
  `"off"` (`add 25,0,0` dark red); retail `audio menu.jpg` at value 10 shows
  ticks 0..8 red `max≈(175,14,11)` and tick 9 cream `max≈(255,204,157)`; the
  p130 device screenshot matches.  p130/p131 kept that mapping; P1-28b
  (§6.13) later overrode it to cumulative fill (ticks 0..level highlight
  frame 2, unfilled frame 0) per explicit user direction.  The existing
  `the_audio_slider_meters_keep_their_alpha_mask_and_add_tint` test now
  asserts highlight bias and no frame-1 175/256 vertex; the level-7
  cumulative test is `audio_slider_meters_fill_cumulatively_bright_white_then_dark_red`.
* **Previews regenerated** `~/projects/p131/after/page-{video,audio,credits}-reveal*.png`
  plus dirty `~/projects/p131/dirty/page-video-reveal31.png` (`EDIT_ROW=2`
  support added to `subpage_preview`), visually inspected and 2x crops
  checked for RESOLUTION/LATENCY/meter/nav RGB.

**Earlier device evidence (POCO X7 Pro, p130 / 2026-12-17):** fresh p130 run
at 01:46 showed intact VIDEO RESOLUTION, visible dim siblings, crisp single
`32ms`, and 9 red + 1 cream AUDIO ticks; the user's 01:29 screen recording
(low-scale letterboxed) showed the same.  Only APPLY hidden reproduced live:
log `1797491779–1797491792` shows taps on `tglResolution`/`tglAntiAlias`/
`tglShadows`/`tglGraphicQuality`/`tglVsync` with no focus move and no
`mcHint3`; p131 fixed that path and was re-verified on device above.

**Retail parity audit (2026-12-16, `Prototype Real Game Images/`):**

| Area | Retail evidence | Port state / task |
| --- | --- | --- |
| CONTROLS rows & order | `controls menu.jpg`: row 1 `KEYBOARD MAPPING` (focused red band, `btnKeyMap`), then `INVERT X AXIS - ALEX OFF`, `INVERT Y AXIS - ALEX OFF`, `INVERT Y AXIS - ARMOR OFF`, `INVERT Y AXIS - HELI OFF`, `INVERT MOUSE WHEEL - HELI OFF`, `TARGET TOGGLE DISABLED`, `VIBRATION DISABLED` (visible), `DEFAULT CONTROLLER Keyboard + Mouse`, `MOUSE SENSITIVITY SLOW - 8`; bottom hints `BACK` / `DEFAULTS` / `EDIT` | **fixed in P1-29 (§6.12)**, device-verified on p132 |
| CREDITS | `credits.webp`: header `CREDITS` with `[CREDITS]` amber + dim `CHEAT CODE` sibling; left roll column; `[PROTOTYPE]™` logo line and spacing not matched | **P1-30** |
| Main-menu music & UI SFX | `main menu.jpg` shows main menu; port maps `fe_music` to `e02m02_ambient` and binds `ui_fe_*` via DESIGN clip table because `audio\global.p3d` patch bodies are not decoded | cue investigation → **P1-31** |
| Save picker / QUIT | `save game select.jpg` is `storage.gfx` "Select entry to load" list with dim QUIT; `quit.jpg` modal | **P1-12b done** (§6.10, `SPECS/save_picker.md`): shipped `storage.gfx` picker composited over `protosaveload.gfx`, rows from real saves, thumbnails, red bar, OK/CANCEL, dim QUIT; QUIT modal → **P1-32**; world-state restore → **P1-13** |
| Boot / loading | `loading.jpg`, `loading2.jpg`, `game load when opened.png`, `enter starting.jpg` | boot sequence parity **P1-33**, mission loading screen **P1-34** |
| CHEAT CODE | `protoextras` CHEAT CODE row opens promo-code page | still log-only → **P1-27** (queued after picker/QUIT) |

### 6.12 P1-29 CONTROLS retail parity: row order, labels, VIBRATION/DISABLED, EDIT hint, 10-row list

**Status: `verified` on device 2026-12-18 — APK
`apk107/prototype-rs-p132.apk` (3,244,485 B, md5
`f043d8495fe5028af0a63275a17d9d74`, v2/v3 signed).**  Gates: save **38**,
android **199 passed / 1 ignored**, render **173**, gfx **52**.

**What changed.**

* **Rows in `protocontrolleroption.gfx` push order** (§6.5/§6.11 retail
  audit): `CONTROLLER_ROWS` is now 10 rows: `btnKeyMap` (`$VIEW_KEYBOARD_OPTION`
  → `KEYBOARD MAPPING`, focused on open, no value column), `tglInvertX`,
  `tglInvertY`, `tglInvertYTank`, `tglInvertYHeli`, `tglInvertWheelHeli`
  (all `OFF`), `tglTargetToggle` (`TARGET TOGGLE` / `DISABLED`),
  `tglRumble` (`VIBRATION` / `DISABLED`, no longer in
  `CONTROLLER_HIDDEN`), `tglDefaultController` (`DEFAULT CONTROLLER` /
  `Keyboard + Mouse`, text bible `KEYBOARD_MOUSE`), `mcMouseSenSlider`
  (`MOUSE SENSITIVITY` / `SLOW - 8`).  [EVIDENCE: `protocontrolleroption.gfx`
  `CustomInitialize02` `mControllerOptions` push order; `CustomRefreshLabels`
  `tglTargetToggle.SetSupported(SettingsDefaultController >= 2)` false on the
  PC keyboard+mouse profile and `tglRumble.SetSupported(fe_SupportsVibration())`;
  `protolist.gfx` `prototoggle.SetSupported` writes `$DISABLED`; text bible
  `RUMBLE_OPTIONS`=`VIBRATION`, `DISABLED`=`DISABLED`,
  `KEYBOARD_MOUSE`=`Keyboard + Mouse`; retail `Prototype Real Game Images/controls
  menu.jpg`.]
* **`RowValue::Disabled` / `PageEdit::Disabled`:** disabled toggles are
  visible and focusable but taps only move focus and are ignored
  (`prototoggle.HandleInput` returns on `!mSupported`); `app.rs` logs
  `row '<placement>' is DISABLED (input ignored)` and drops the cached frame.
* **Focused `protoListButton` label:** `btnKeyMap` uses the same pale focused
  / amber unfocused row text pair as the other rows (`#ffcc99` focused,
  `#ffa448` unfocused) instead of the old bracketed red `protoButton` style;
  retail shows plain `KEYBOARD MAPPING` on the red band.
  [EVIDENCE: `protolist.gfx` `protoListButton.SetLabel` / `OnHighlight`;
  retail `controls menu.jpg`]
* **`$HINT_EDIT` on `mcHint3`:** `CustomOnFocusItem` sets hint 3 to
  `$HINT_EDIT` and shows it whenever `btnKeyMap` is focused, independent of
  `NeedsApply`; all other rows fall back to the shared `UpdateApplyHint`
  (`$HINT_APPLY` only when the focused row is dirty).  `page_apply_hint_visible`
  now reports APPLY only; `page_hint3_is_edit` / `page_hint3_visible` expose
  the EDIT state.  `app.rs` routes a tap on EDIT to a logged gap
  (`keyboard mapping screen not wired yet (gap)`) and never commits the
  working copy; APPLY taps are gated on visibility.  [EVIDENCE:
  `protocontrolleroption.gfx` `CustomOnFocusItem` lines ~2098-2122, `OnEdit`
  `GoToKeyboardMapping`; text bible `HINT_EDIT`=`EDIT`; retail
  `controls menu.jpg` bottom hints BACK / DEFAULTS / EDIT]
* **10-row CONTROLS list geometry:** `list_window(Controller)` = 145.2 stage
  top + 32-stage-px pitch with all 10 rows visible (`CONTROLLER_ROWS_VISIBLE`),
  matching retail `controls menu.jpg` focus band y 246-297 px → 145.2 stage and
  row pitch 54.25 px = 32.0 stage (§6.11).  `RowLayout` carries `visible_rows`.
* **Tests:** `the_controls_page_matches_retail_row_order_values_and_edit_hint`
  checks all 10 labels/values, VIBRATION visible / btnControllerMap hidden,
  `#ffcc99` focused label, stage bounds + pitch, EDIT/APPLY transitions, and
  disabled-row taps; existing APPLY/label tests updated for the new order and
  focused label colour.
* **Previews:** `~/projects/p132/after/page-controller-reveal31.png`
  (fresh, EDIT visible) and `~/projects/p132/dirty/page-controller-reveal31.png`
  (`SELECT=1 EDIT_ROW=1`, row 2 focused ON + APPLY), visually/pixel checked
  against retail `controls menu.jpg`.

**Device verification (POCO X7 Pro, p132 installed via adb 2026-12-18):**
relaunched fresh and navigated MAIN MENU → OPTIONS → CONTROLS (two taps each):
all 10 rows in retail order, `KEYBOARD MAPPING` focused red band, `DISABLED`
on TARGET TOGGLE and VIBRATION, `Keyboard + Mouse`, `SLOW - 8`, bottom hints
BACK / DEFAULTS / EDIT.  Tapping `INVERT X AXIS - ALEX` logged
`08:39:22.159 'protocontrolleroption' row 'tglInvertX' -> 1`, focused that row
with arrows + `ON`, and swapped EDIT → APPLY; tapping `btnKeyMap` logged
`row 'btnKeyMap' has no edit path yet (gap)` and restored EDIT; tapping
`tglTargetToggle` logged `08:41:48.363 row 'tglTargetToggle' is DISABLED
(input ignored)`; tapping EDIT logged `08:41:39.925 'protocontrolleroption'
EDIT -> keyboard mapping screen not wired yet (gap)`; DEFAULTS logged
`RESTORE DEFAULTS`.  Screenshots
`~/projects/p132/device-p132-controls-fresh.png` and
`~/projects/p132/device-p132-controls-dirty.png`.

### 6.13 P1-28b visual follow-up: VIDEO strip gap, LATENCY single run, AUDIO meters, visible-red nav siblings

**Status: `verified` (device verdict on p133 2026-12-18: A/B/D pass; C
reverted to shipped AVM1 3-state mapping).** APK
`apk107/prototype-rs-p133.apk` (3,248,581 B, md5
`59bd39c6cb0e1f9cacfed514126c2358`, v2/v3 signed), built by
`~/projects/build-apk-p133.sh`.  Gates after revert: save **38**, android
**203 passed / 1 ignored**, render **173**, gfx **52**.

**Fixes.**

* **A — VIDEO gamma strip vs RESOLUTION:** `list_window(PageId::Video)` top
  moved 420.8 → **423.7** stage px.  Retail ground truth
  (`video option menu.jpg`): gamma strip bright rows end 420.2, red focus
  band starts 423.7, RESOLUTION glyph top 431.4 (~3 px gap).  Our strip bottom
  is 421.0; the band top is now 423.7 and label glyph top ~433.9.
  Regression test `video_gamma_strip_clears_the_resolution_focus_band_and_label`
  rasterises the frame and asserts gamma-strip bottom Y < focus-band top Y and
  < RESOLUTION glyph top Y, with at least 3 clear rows between strip and band.
* **B — AUDIO LATENCY value:** the value renders once on
  `mcAudioOverlay.tglLatency.mcOption` (no duplicate/overlapping placement);
  the row label contains no `ms`.  New accessor
  `GfxScreen::path_labels_with_prefix`; regression test
  `audio_latency_value_draws_one_clean_non_overlapping_glyph_run` rasterises
  the focused row and checks `32ms` and `96ms` produce exactly four separated
  glyph clusters inside `mcOption`, no touching clusters, no blobs >18 px.
* **C — AUDIO meters:** the cumulative all-white experiment in p133 was
  rejected on device and reverted to the shipped AVM1 3-state mapping
  (`i < selected` frame 1 lit red 175/256, `i == selected` frame 2 cream
  (255,204,153), `i > selected` frame 0 dark red 25/256) — see §6.5.
  `audio_slider_meters_use_shipped_three_state_tint_at_level_seven` covers
  level 7; `the_audio_slider_meters_keep_their_alpha_mask_and_add_tint` again
  asserts both the 175/256 lit bias and the (255,204,153) highlight.
* **D — unselected left-nav siblings:** `setup_subpage` now uses
  `protoButton` frame 0 (normal) for non-current pages instead of AS
  `SetEnabled(false)` frame 2 (whose CXFORM dims `#c80000` to ~50,0,0); the
  CREDITS branch uses `mcBtnPromo` frame 0 too.  Focused row stays frame 1
  bracketed amber.  Test `subpage_left_nav_siblings_stay_visible_unselected_red`
  rasterises OPTIONS (reference unselected red ≈200,0,0) and VIDEO/AUDIO/
  CONTROLS/CREDITS siblings, asserting visible red glyph pixels comparable to
  the Options overview.

**Device verification (POCO X7 Pro, p133 tested frame-by-frame by user
2026-12-18):** Bug A pass — clean dark gap between gamma bar and RESOLUTION
red focus band, zero clipping; Bug B pass — clean single `32ms`; Bug D pass
— unselected VIDEO/AUDIO/CONTROLS/CHEAT CODE clearly readable red on every
subpage.  Bug C failed — cumulative all-white sliders looked wrong; reverted
to shipped AVM1 3-state mapping (restored in the follow-up commit, p134 will
carry the revert plus P1-33).

## 7. Honest gaps (Phase 1, tracked in `ROADMAP.json`)

* **No AVM1 interpreter.** Menu text/selection and the dev-menu highlight are
  applied by Rust equivalents of the movie's own functions. The highlight
  alpha is baked 90/256; the retail sweep is ActionScript. The Options
  overlay/reveal are likewise frame stepping, not bytecode.
* **Option sub-page polish:** nav flash and invisible meters fixed
  (`P1-23`, `P1-24`); P1-28 removes the meter bake, restores compact DDS-alpha
  ticks, paints VIDEO's 5-row layout + red band, dims left-nav siblings, makes
  APPLY hint follow the focused row's dirty state, and focuses the tapped row
  before editing (§6.5, §6.6, §6.11), device-verified on p131.
  Row navigation, slider/toggle edits and DEFAULTS/APPLY are wired via Rust
  equivalents (no AVM1 `P1-08`); CONTROLS row order/labels/VIBRATION/EDIT
  hint are fixed and device-verified on p132 (§6.12); the key-mapping screen
  behind EDIT is still unwired.  Extras/Credits are wired (§6.8, §6.9); CHEAT CODE promo-code
  page is `P1-27`; the Save/Load page composites the shipped `storage.gfx`
  picker over `protosaveload.gfx` (§6.10, `SPECS/save_picker.md`, P1-12b)
  with dim QUIT, scanned rows, thumbnails, red bar and OK/CANCEL;
  `sgm_LoadGame` world-state restore / Quit modal is `P1-13`/`P1-32`.
* **VIDEO preview photo + frame rails are device-verified** (p123): the box
  shows the shipped Manhattan street photo and the left/right rails (§6.2,
  §6.3).  Device screenshots `catalogs/device-7.png`, log
  `mcGammaImageAnchor.Load(protogammaimage.gfx) 1 clip(s)`.
* `%0:BUTTON02` / `%0:BUTTON01` symbol substitution in hint strings is not
  implemented; hints show plain `BACK` / `CONFIRM` text.
* **Continue / Quit behaviours are unimplemented.** The Save/Load screen
  (`protosaveload.gfx`) and the `slot-A..T.bin` / `profile.bin` mapping are
  wired (§6.10) but the shipped movie is the **load-in-progress** screen; the
  interactive `storage.gfx` "Select entry to load" picker with dim QUIT is
  `P1-12b`, the QUIT confirmation modal is `P1-32`, and `sgm_LoadGame` world
  loading / clean exit remain `P1-13`.
* `mcHint1..4` share one `DefineEditText` (id 32772), so per-slot hint text
  needs a synthetic field.
* Menu music and UI SFX: the frontend bed (`fe_music`) and the shipped
  Main/HighTech nav families play through the Android `AudioTrack` edge
  (`SPECS/audio.md`, P1-15), but the main-menu cue currently plays
  `e02m02_ambient` instead of the retail menu music and the `ui_fe_*` clip
  binding is a DESIGN fallback (`P1-31`); patch-object bindings and
  audio-focus loss handling remain open.
* Missing retail sequence pages: QUIT confirmation modal (`P1-32`), retail
  boot sequence (`P1-33`), mission loading screen (`P1-34`); CREDITS
  `[PROTOTYPE]™` logo/spacing parity (`P1-30`).
* HUD health-bar scale (design-time ≈1230 px vs retail ≈220 px at 1024) is
  not recovered.
* The frame border with corner dots in the reference screenshots is in none of
  the inspected movies (`protomainmenu`, `stdframe.gfx`, ambient) and was
  deliberately not invented.

**4. Device swapchain must be gamma-space (`Rgba8Unorm`), not sRGB.**
Mali offered `[Rgba8UnormSrgb, Rgba8Unorm, Rgba16Float]`; taking
`formats.first()` selected the sRGB target, so every shipped sRGB-encoded
byte was treated as linear and encoded a second time (gamma preview photo
read r=134 where retail reads r=58; the red band read r=139 where retail
reads r=90) and Flash alpha blends ran in linear space.  `choose_surface_format`
now prefers `Bgra8Unorm` / `Rgba8Unorm` (the D3D9 gamma-space model the
shaders and CPU canvas already assume), logging `surface format: Rgba8Unorm`.
[EVIDENCE: device log `surface format: Rgba8Unorm (offered [Rgba8UnormSrgb,
Rgba8Unorm, Rgba16Float])`; device screenshots
`catalogs/device-p126-video.png` / `device-p126-audio.png`: photo r=61 vs
retail 58, gamma strip 73 vs 70, band r≈72–79 vs preview 79 / retail 80–90,
rows RESOLUTION…GRAPHIC QUALITY / MUSIC…LATENCY at the retail slots, upright
photo, red chevrons and meters; test
`surface_format_prefers_gamma_space_unorm_over_srgb` (also observed on
device: boot log `18 APPLY override(s)` from `ui_options.cfg`, confirming the
P1-25 sidecar reload path)]
