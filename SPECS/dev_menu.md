# Retail developer menu — `art\hud\protodevmenu.gfx`

Status: **working on device** at Block 107. The screen is the shipped movie, not
a port-authored panel. Movie: offset 35 024 896, size 27 297 B in the user's
`art.rcf`; it contains 13 shapes / 21 sprites / 9 images after `ImportAssets2`
linking.

[EVIDENCE: game_data/art.rcf directory entry, hash `0x532fe2d5`]
[EVIDENCE: crates/prototype-android/src/frontend.rs (dev movie load)]
[EVIDENCE: measured on device, PROGRESS.md blocks 106 and 107]

## 1. Movie structure (verified from the movie itself)

| id | character | role |
|---|---|---|
| 5 | `mcFrame` | static frame/backdrop |
| 6 | `mcBtnMission` / `mcBtnLocation` | imported `protoListButton`, 2 frames (0 normal, 1 highlight) |
| 7 | `mcMissionList` / `mcLocationList` | `protolist` component instances |
| 32799 | `mcUpArrow` / `mcDownArrow` | imported from `protolist.gfx` |

Rows are overlay instances of character 6 at `x = 780.3` (mission) or `812.1`
(location), `y = 116.8 + 35·i`, `i < 14`, frame 1 on the selected row.
Labels are set through the movie's own placements (no invented text fields).

[EVIDENCE: devmovie AVM1 + sprite scan, PROGRESS.md block 106]
[EVIDENCE: crates/prototype-android/src/frontend.rs:147 `DEV_LIST_X`,
:150 `DEV_LIST_X_LOCATION`, :154 `DEV_ROW_HEIGHT`, :160 `DEV_VISIBLE_ROWS`]

## 2. AVM1 flow (decoded — this is the whole screen logic)

The movie's ActionScript was extracted with `re/tools/gfx_actions.py`; the
annotation dump is `/data/user/0/ai.antigem/files/usr/tmp/opencode/devmenu.actions2.txt`.

* `Initialize01` — hides both buttons and both lists, `isListBoxOn=false`,
  calls `fe_StopAmbientMovie`.
* `Initialize02` — fills `MissionNameArray[i] = fe_GetMissionName(i)` and
  `LocationNameArray[i] = fe_GetLocationName(i)` for
  `i < fe_GetNumMissions()`; initialises both lists with
  `(false, 35, 14, count, protoListButton, protolist, SCROLLSTYLE_FREE, 7)`;
  selection 0.
* `SELECT MISSION` / `SELECT LOCATION` → `GotoMissionSelect` /
  `GotoLocationSelect` → `UpdateListBox` (list visible, selection 0,
  `isListBoxOn=true`).
* `OnMissionSelect` starts a game **only for `SL_MISSION`**, through
  `fe_PrepareGameDevSelect(0.0, index)` + `fe_StartGame()`. The location list
  is display-only.
* `B` closes an open list, then exits the screen.
* The list component uses `mOnHighlightCallback` / `OnHighlight` /
  `OnUnhighlight` (its own 2-frame row component).

[EVIDENCE: re/tools/gfx_actions.py dump `devmenu.actions2.txt`
(lines 1259, 1304–1305, 1443, 1702–1737, 2448)]
[EVIDENCE: crates/prototype-android/src/frontend.rs `DevState`, `dev_refresh`]

## 3. Highlight bar

Frame 1's bar is a flat 4×4 black texture; the red comes from the placement
CXFORM `add = +200` and the retail component fades `_alpha` in through
ActionScript. The port has no AVM1, so the loaded movie is adjusted in exactly
two documented ways:

* settled alpha baked to **90/256** — the bar reads ≈`#4e0b05` over the
  ≈`#0c0000` backdrop measured in the reference screenshots, i.e. ≈0.35 of
  +200 red;
* the flat fill becomes an equivalent solid because the packed path modulates
  texture by colour and cannot apply ADD over black.

Nothing else in the movie is modified. The retail sweep/gradient animation
remains unimplemented (`P1-02`).

[EVIDENCE: reference screenshots (`Prototype Real Game Images/`), bar sampled]
[EVIDENCE: crates/prototype-android/src/frontend.rs:522–524
`DEV_HIGHLIGHT_ALPHA: i16 = 90`]

## 4. Geometry (stage pixels, 1280×720)

| element | rect |
|---|---|
| mission row 0 bar | `473.0..1090.9 × 101.8..131.8` |
| row pitch | `35.0` |
| location row 0 bar | `504.8..1122.6` (same width, +31.8 x) |
| `SELECT MISSION` button | `75.4..693.5 × 139.3..169.3` |
| `SELECT LOCATION` button | `182.3..212.3` (y as above) |
| up arrow centre | `y 76.8` |
| down arrow centre | `y 611.8` |

Offline `devmenu_preview` rasterises the states with the real atlas: mission
list 26 992 triangles / 16 texts / 22 rects; location list 26 494; closed
screen 3 808 triangles / 2 texts. Rects match the retail screenshots to
<1.5 px.

[EVIDENCE: crates/prototype-android/src/frontend.rs:136–163 geometry block]
[EVIDENCE: crates/prototype-render/examples/devmenu_preview.rs output,
PROGRESS.md block 106 "Rectangles match the retail screenshots to <1.5 px"]

## 5. Hit-testing (Block 107 fix)

`frontend::dev_hit` considers only the placements this screen acts on:
attached `devRow*` first, then `devUpArrow` / `devDownArrow`, then
`mcBtnMission` / `mcBtnLocation`; everything else returns `None`. This is
required because the button's own `txtLabel`/`mcLabel` is a smaller rect over
the bar, so the generic narrowest-rect helper would route a label tap into
"tap outside".

[EVIDENCE: crates/prototype-android/src/frontend.rs `dev_hit`]
[EVIDENCE: regression test `dev_hit_ignores_the_button_label_and_prefers_rows`]
[EVIDENCE: measured on device, PROGRESS.md block 107 (label tap at (500,260)
→ `Some("mcBtnMission")`)]

## 6. Mission registry

Both lists are filled from the shipped `scripts.rcf` mission chunk: **70
missions** in registration order. First 14: `Infected_Test, Millitary_Test,
MissionPackage_Test, NIS_Test, PropTest_1, PropTest_10, PropTest_2 … PropTest_9`,
all in `manhattan`. This matches reference screenshot 3 row for row.

[EVIDENCE: game_data/scripts.rcf compiled Lua 5.1 mission chunk; structural
selection in crates/prototype-engine/src/missions_load.rs]
[EVIDENCE: reference screenshot 3 (`Prototype Real Game Images/`)]

## 7. Device verification (Block 107 APK)

* main menu → Dev → `SELECT MISSION` tapped on the label text (500,260) →
  `dev tap (500,260) -> Some("mcBtnMission")`, list open;
* 14 rows `Infected_Test … PropTest_9`; location list 14 × `manhattan`;
* row tap selects, second tap starts `PropTest_10` into the live world
  (after the world worker finishes);
* back closes the list, then the screen.

[EVIDENCE: device log `prototype-rs.log`, block 107 run]
[EVIDENCE: PROGRESS.md block 107 "Device verification"]

## 8. Honest limits

* Highlight alpha/sweep are baked, not AVM1 (`P1-02`).
* Location selection is informational in retail; no mission is started from it.
* `fe_GetMissionName`/`fe_GetLocationName` are satisfied by the port's registry,
  not by executing the movie's native calls; the behaviour matches, the call
  mechanism does not.
* During a cold world boot (~46 s) a mission row logs
  `world still loading; stay` instead of entering an empty world.
