# P1-12b — Shipped `storage.gfx` save picker (Load Game)

**Scope.** `protosaveload.gfx` is the PC load-in-progress base screen; the
interactive list is the shipped `art\hud\storage.gfx` component composited
over it.  This spec records the decoded movies, host data, layout and the
port's simulation of the AVM1 outcome (there is no AVM1 interpreter yet,
`P1-08`).

## 1. Archive members and fixtures

| member | size | sha256 prefix | stage | frames | fps |
|---|---:|---|---|---|---:|
| `art\hud\storage.gfx` | 31 289 B | `1e03db8c…` | 1280×720 | 27 | 60 |
| `art\hud\protosaveload.gfx` | 11 127 B | `07f9cca4…` | 1280×720 | 3 | 60 |
| `art\hud\protolistsaveimages.gfx` | 4 241 B | `8ade66c3…` | 550×400 | 1 | 12 |
| `art\hud\protolist.gfx` | 31 812 B | `04bff45c…` | 1280×720 | — | — |
| `art\hud\stdframe.gfx` | 17 381 B | `4425d97f…` | 1280×720 | — | — |

All five are present in the retail `art.rcf` (hash lookup by full member
name, verified with `gfx_members`).  [EVIDENCE: `art.rcf` directory;
`crates/prototype-p3d/tests/fixtures/{storage,protosaveload,protolistsaveimages,protolist,stdframe}.gfx`;
`prototype-android --example gfx_members /storage/emulated/0/Antigem/art.rcf`]

`storage.gfx` imports: `gfxfontlib.swf` (3 BodyFont), `protolistsaveimages.swf`
(9 `slotImage`), `StdFrame.swf` (48 `protofebuttonhint`), `protolist.swf`
(50 `ProtoList`).  Exports `saveentry` → character #17.  [EVIDENCE:
`storage.gfx` `ImportAssets2`/`ExportAssets` tags; `p136/storage.tree.txt`]

## 2. `storage.gfx` layout (settled root frame 20)

Root frames 9..26 settle with `mcContent` at tx=583.8 ty=336.7 (frames
0..8 are the intro slide at tx=623.8).  [EVIDENCE:
`p136/storage_detail2.txt` (`movie_detail` frames 0..26)]

| root placement | char | frame-20 transform |
|---|---:|---|
| `mcBackdrop` | #20 | (0, −152) sx 640 sy 512 |
| `mcGridBottom` | #27 | (640, 572) |
| `mcGridTop` | #27 | (640, 126) sx −1 sy −1 |
| `mcContentBG` | #47 | (634.6, 354.0) sx 1.098 |
| `mcContent` | #52 | (583.8, 336.7) |

`mcContent` (sprite #52) children: `mcButton2` #48 (−26, 219.6),
`mcButton1` #48 (−220.3, 219.5 sx 1 sy 0.999), `mcButton3` #48
(350, 219.6), `txtDesc` #49 (−221.9, −220.2), `mcSlotList` #50
(72.9, 6.6), `mcSlotListItemAnchor` #51 (73.3, 7.0).  `char#48` is the
linked `protofebuttonhint`; `char#9` is linked `slotImage`; `char#49` is a
text box [−2,−2..574,164.1] BodyFont h400 colour [255,164,72,255] align 2
centre.  [EVIDENCE: `p136/storage_detail2.txt` sprite 52; `storage.gfx`
`SymbolClass` links]

### AVM1 `ScreenInitialize` control flow

Decoded from the `storage.gfx` DoAction dump (`p136/storage.actions.txt`,
`p136/fn_init01.txt`, `p136/fn_init02.txt`, `p136/fn_initslot.txt`):

* `skipBG == true` hides `mcBackdrop`.
* `useProvidedButtons == true` only runs the external button-ref/alignment
  block (skipped when false).
* `noDialogBox == true` hides `mcContentBG`, sets `mcContent.mcButton1/2/3._y
  = 276`; otherwise `NUM_VISIBLE_SLOTS = 4`.
* `storage.contentOffset` adds `{x,y}` to `mcContent._parent`
  unconditionally.
* `PLATFORM != RAD_PS3_PPU` hides `mcGridTop` / `mcGridBottom`.
* `Initialize01` builds `mSlotInfo` entries
  `{slotIndex, episode, date, time, difficulty, image, saveNumber}`; parses
  a trailing `( N )` via `lastIndexOf("( ")`; splices the trailing
  `NewDataSlot` into the first gap; `mNumUsedSlots` excludes `$NewDataSlot`.
* `Initialize02` sets `isSaveLoad` for `$SelectSaveEntry`/`$SelectLoadEntry`;
  shows `mcContent`; `txtDesc.text = message`; with `noDialogBox` sets
  `txtDesc._y = -272`; calls `InitializeSlotList()`, shows `mcSlotList`;
  assigns `mButton1 = mcContent.mcButton1`, `mButton2 = buttonCount == 2 ?
  mcContent.mcButton3 : mcContent.mcButton2`, `mButton3 =
  mcContent.mcButton3`; hint symbols `$BJU_SYMBOL`/`$BGR_SYMBOL`/
  `$BAT_SYMBOL` with left/right/left alignment; shows only buttons
  `1..=buttonCount`.
* `InitializeSlotList`: `GetDefaultSelection()` selects the matching
  `mSlotInfo`; `mcSlotList.SetUseScrollBar(-319, true, 3, false)`;
  `mcSlotList.Initialize(SCROLLSTYLE_FREE, 'saveentry', mNumSlots,
  NUM_VISIBLE_SLOTS, 97, true, UpdateSlotList, ...)`; `SetSelectedByIndex`.
* `ButtonPressed(buttonIndex)`: records `mLastButtonPressed`,
  `mTransitioning = true`; if `!mcContent._visible` calls `OnClose`, else
  root `gotoAndPlay("OUTRO" + buttonIndex)`.
* `UpdateSlotList`: description = `episode + "\n" + time + "  " + date +
  "\n" + difficulty`; slot index zero-padded below 10; title
  `<p align="center">`.
* `ProtoList.Initialize`: `row._y = spacing/2 + spacing*i` with spacing 97.

[EVIDENCE: `storage.gfx` AVM1 dump `p136/storage.actions.txt`; function
extracts `p136/fn_init01.txt`, `fn_init02.txt`, `fn_initslot.txt`,
`fn_updateslot.txt`, `fn_button.txt`, `fn_onselect.txt`]

### `protosaveload.gfx` configuration for the load picker

`protosaveload.gfx` `Initialize01` sets `storage.noDialogBox = true`,
`storage.skipBG = true`, `storage.useProvidedButtons = false`,
`mcOverlay.startFrame = 'STATIC_INTRO'`, `contentOffset {52,10}`,
`scrollSize = 572`.  [EVIDENCE: `p136/saveload.actions.txt`]

`FUN_10875316` is the save flow (`ShowSelection('$Save',
'$SelectSaveEntry', 2, ...)`, default selection `count-1`, increments count
if < 20); the load flow's default selection is not decoded yet and the port
starts on row 0.  [EVIDENCE: `prototypeenginef.dll` `FUN_10875316` via
`re_notes/load_sm_full.txt`; `[UNVERIFIED_HYPOTHESIS: load flow starts on
the first scanned row]`]

## 3. `saveentry` row (char #17, export `saveentry`)

Three frames, stop 0:

* frame 0 normal: bg char#2 (−8.1,−1.8 sx 0.628 sy 1.845), text #4
  `txtSaveInfo` (−202.9,−41.9) amber `#ffa448` BodyFont 20 letterSpacing 2
  align left box [−2,−2..480,86.8], text #5 `txtSlotIndex` (−303.1,−41.9)
  amber box [−2,−2..92.8,35], bg char#8 (203,−0.2 sx −72 sy 40.481),
  `mcSlotImage` char#9 (203,0 sx 1.102 sy 1.219), corner marks char#12.
* frame 1 highlight: adds red bar char#14 (sprite 14, 11 frames stop 10;
  child char#13 shape7 2×2 `I6` at tx=−275.9 ty=−14.9 sx=270.994 sy=14.709;
  placed (−2.2,0.7) sx 1.105 sy 3.207) and texts #15/#16 `#ffcc99` flags
  0x36.
* frame 2: only bg char#2.

[EVIDENCE: `p136/storage_detail2.txt` sprite 17 frames; `storage.gfx` AVM1
`SetImage`/`SetSlotIndex`/`SetSaveInfo`]

## 4. `protolistsaveimages.gfx` thumbnails

550×400, 1 frame, fps 12; export `slotImage` → char#66, 33-frame sprite.
Each frame is a base shape plus constant overlay char#5 (sprite 5 → shape 4
→ bitmap `protolistsaveimages__I3.dds`).  Base bitmap mapping by frame:
0 I1, 1 I6, 2 I8, 3 IA, 4 IC, 5 IE, 6 I10, 7 I12, 8 I1, 9 I14, 10 I16,
11 I18, 12 I1A, 13 I1C, 14 I1E, 15 I20, 16 I22, 17 I24, 18 I26, 19 I28,
20 I2A, 21 I2C, 22 I1, 23 I2E, 24 I30, 25 I32, 26 I34, 27 I36, 28 I38,
29 I3A, 30 I3C, 31 I3E, 32 I40; bounds [−64,−32..64,32].  Frame 0 is the
`[PROTOTYPE]` logo plus the I3 overlay; a slot with icon `n` (1-based)
uses `SetImage(n)` → `gotoAndStop(n)` → zero-based frame `n-1`, invalid
icon → frame 0.  [EVIDENCE: `p136/listsaveimages.tree.txt`;
`storage.gfx` `protosaveentry.SetImage`]

## 5. Host slot data (`prototype-save`)

* `SlotTime { u16 year; u8 month, day, hour, minute; }` at header
  `0xC8..0xCE`; date `"%d/%d/%d"` month/day/year; time `"%d:%.2d %s"`
  12-hour AM/PM (0 → 12 AM, >=12 PM, >12 subtract 12); both empty if
  `hour >= 0x18`.  Verified fixtures: slot-A 2026-10-31 01:06 icon 3;
  slot-B 2026-11-26 15:39 icon 2; profile is not a slot icon.
  [EVIDENCE: `prototypeenginef.dll` `0x108e28a0` ClientMessages
  `GetSelectionDate`/`GetSelectionTime`; `game_data/Saves/slot-A.bin`,
  `slot-B.bin`]
* `0xE0` slot summary record (`FUN_108748a0`): `+0x00` state (0 empty /
  1 valid / 2 corrupt), `+0x04` slot index, `+0x08` name UTF-16 (0x80),
  `+0x88` difficulty UTF-16 (0x40), `+0xC8` counter u64, `+0xD0` SlotTime
  6 bytes, `+0xD8` icon u16 = header `0xD0..0xD2`, `+0xDC` checksum;
  corrupt name `SlotCorrupted`.  Host scan `FUN_10875100` outputs
  valid+corrupt in physical order, skips empty, appends first-free
  `NewDataSlot`.  [EVIDENCE: `re_notes/hdr_read.txt`, `load_sm2.txt`;
  `re/arefaris/src/code/engine/frontend/storagedialog.cpp`]
* `picker_rows_with_labels` yields, for the real `Saves/`: row 0
  `UNEXPECTED FAMILY` #1 `1:06 AM 10/31/2026` `NORMAL` icon 3 (frame 2);
  row 1 `MEMORY IN DEATH` #2 `3:39 PM 11/26/2026` `NORMAL` icon 2
  (frame 1); row 2 `Create new slot` #3 icon 0 (frame 0).  [EVIDENCE:
  `crates/prototype-save/src/slots.rs` + 43 tests]

## 6. Port implementation (P1-12b)

`FrontEnd::open_page(PageId::SaveLoad)`:

1. Loads `protosaveload.gfx` as before; adds `storage.gfx` bytes and its
   imports to the same sibling fetch queue/library/atlas.
2. `paint_saveload` keeps `[CONTINUE]` amber frame 1, NEW/OPTIONS/EXTRAS
   red frame 2; **QUIT is kept visible, labelled `QUIT`, frame 2** (the PC
   AVM1 hides it; dim-QUIT is a deliberate P1-12b UI requirement).
3. Configures `storage.gfx` per `ScreenInitialize`/`Initialize02`:
   hides `mcBackdrop`, `mcContentBG`, `mcGridTop`, `mcGridBottom`,
   `mcSlotList`, `mcSlotListItemAnchor`, `mcButton2`; offsets
   `mcContent` (+52,+10), `mcContent.txtDesc` (0,−51.8),
   `mcContent.mcButton1` (0,+56.5), `mcContent.mcButton3` (0,+56.4);
   labels `mcContent.txtDesc` = centred `$SelectLoadEntry`
   (`Select entry to load`), `mcContent.mcButton1` = left `OK`,
   `mcContent.mcButton3` = right `CANCEL` (BodyFont 20, field colour
   `#8c0000`).  Resulting stage geometry: title glyphs x≈609..790,
   y≈82..100; OK x≈411..434 y≈615..629; CANCEL x≈921..991 y≈615..629
   (retail `save game select.jpg` measures title 610..792 / 82..100,
   OK 415..435 / 614..627, CANCEL 921..989 / 614..627).
4. Builds `SavePicker { screen, rows, top, saveentry }` with
   `rows = scan.picker_rows_with_labels(...)`; synthetic `saveentry`
   overlay sprites `slotRow{i}` at x=709.1, y=159.5+97·i, frame 0 normal
   / 1 highlight, `mcSlotImage` pinned to `row.image_frame()`, text
   fields from `description()` (`<br>` separated, explicit left `<p>`)
   and `index_text()`.
5. `page_frame` composites `storage.gfx` root frame 20 over
   `protosaveload.gfx` and injects surface-space hit rectangles
   `slotRow{i}` (stage x 402..1003, y 111+97i .. 208+97i),
   `saveloadOK` [396,598,500,646] and `saveloadCancel`
   [860,598,1010,646] mapped through `fit_stage((1280,720), w, h)`.
6. Selection starts on row 0 (`[UNVERIFIED_HYPOTHESIS]`); `page_select`
   moves the red bar across rows and scrolls `top` to keep the selection
   in the 4-row window.

`app.rs` routing:

* tap row: select (Nav sound, cache drop); tap the already-selected row
  (double-tap) = OK.
* tap `OK` / Enter / Space: valid row → `sgm_LoadGame` log with slot
  details, Select sound, `enter_loading()` (`protoloading.gfx`, then Game
  when the world boot worker lands; world-state restore from the slot
  container remains the honest **P1-13 gap**).  Corrupt / `Create new
  slot` rows log and do nothing.
* tap `CANCEL`, Escape, Backspace: Back sound → main menu.
* ArrowUp/ArrowDown move the cursor.

## 7. Honest differences / gaps

* **Retail screenshot is the SAVE flow over the pause DIFFICULTY page**
  (`save game select.jpg` shows the dark panel, scrollbar, `Select entry
  to save`, `03 Create new slot` highlighted red).  The main-menu
  CONTINUE flow decoded from `protosaveload.gfx` uses `noDialogBox=true`
  (`mcContentBG` hidden, list replaced by the overlay rows), and the port
  follows the shipped PC AVM1 for the load picker.  The background panel /
  scrollbar are therefore absent in the load picker preview.
* **No AVM1 interpreter**: the port reproduces the outcome of
  `ScreenInitialize`/`Initialize02`/`InitializeSlotList`/`UpdateSlotList`
  and button callbacks directly in Rust; `OUTRO` transitions and the
  `protoButton` hint glyph (`%0:BUTTONxx`) are not executed.
* **P1-13**: loading a slot pushes the loading screen but does not yet
  restore world state/player position from the container.
* `mcSlotList`/scrollbar are hidden; the 4-row window scrolls logically
  with `top` but no scrollbar is drawn.
* Offline preview: `examples/subpage_preview.rs saveload` →
  `page-saveload-reveal0.png` (1280×720, 17 386 triangles, 15 texts,
  22 rects).  [EVIDENCE: preview `p136/prev_picker/`; retail
  `Prototype Real Game Images/save game select.jpg`]
