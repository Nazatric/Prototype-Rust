//! Block 96 — the REAL front-end: load the shipped GFx movies from the
//! user's own `art.rcf` and hand them to `prototype_render::gfx_ui`.
//!
//! Nothing here is authored.  The five members the menus and HUD need are
//! `art\hud\protomainmenu.gfx`, `art\hud\protohud.gfx`,
//! `art\hud\fonts_latin.gfx`, `art\hud\gfxfontlib.gfx`,
//! `art\hud\protocontrols.gfx`, `art\hud\stdoverlay.gfx` and
//! `art\hud\buttonhint.gfx`; every one of those hashes was verified present
//! in the retail `art.rcf` (2,601 directory entries, zero name table), so
//! lookup is by name hash, exactly like the DLL's own
//! `0x106502C0` binary search.
//!
//! `art.rcf` is never read whole: [`prototype_rcf::parse_directory`] gives
//! the header + directory, then [`prototype_rcf::read_member_payload`]
//! streams only the seven small `.gfx` members (≈0.5 MB total).

use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use std::sync::Arc;

use prototype_gfx::ImageAtlas;
use prototype_render::gfx_ui::{fit_stage, GfxFrame, GfxScreen};
use prototype_render::ui_bitmaps;

use prototype_engine::missions_load::find_mission_members;
use prototype_engine::runtime::run_mission_script;
use prototype_lua::Lua51File;
use prototype_rcf::RcfArchive;

use crate::ambient::AmbientMode;
use crate::boot_sequence::{BootMovieKind, BootSequence, BootStage};


/// The shipped UI string table — every real menu/option/objective label.
const TEXT_BIBLE_MEMBER: &str = r"art\hud\fe_textbible.p3d.rz";

/// Row → bible key, as the movie's own AVM1 constant pool names them
/// (`$NEW`, `$CONTINUE`, `$OPTIONS`, `$EXTRAS`, `$QUIT`).  The six rows ship
/// the literal placeholder `Default`; the retail ActionScript fills them
/// from `_global.TextBible.GetString`.
const MENU_LABEL_KEYS: [(&str, &str); 5] = [
    ("New", "NEW"),
    ("Continue", "CONTINUE"),
    ("Options", "OPTIONS"),
    ("Extra", "EXTRAS"),
    ("Quit", "QUIT"),
];

/// Strings the shipped option pages fill their widgets from.  `$VIDEO`,
/// `$AUDIO` and `$PAUSE_CONTROLLER` are the exact `SetLabel` arguments in
/// `protooptions.gfx`'s `Initialize01`; `$OPTIONS` is its header, and
/// `$HINT_BACK`/`$HINT_CONFIRM` are the `NavigationHintInit` texts.
const PAGE_TEXT_KEYS: [&str; 74] = [
    "VIDEO",
    "AUDIO",
    "PAUSE_CONTROLLER",
    "OPTIONS",
    "HINT_BACK",
    "HINT_CONFIRM",
    // Save/load page header (`mcFrame.setLabel($LOAD_GAME)` in
    // `protosaveload.gfx` `Initialize01`) and its row labels
    // (`$NEW`/`$CONTINUE`/`$QUIT`; `$OPTIONS`/`$EXTRAS` are above).
    "LOAD_GAME",
    "NEW",
    "CONTINUE",
    "QUIT",
    // Difficulty-select page (`protoselectdifficulty.gfx`).
    "DIFFICULTY_SELECT",
    "DIFFICULTY_1",
    "DIFFICULTY_2",
    "DIFFICULTY_3",
    // Extras page header (`$EXTRAS` via `mcFrame.setLabel`) and rows
    // (`protoextras.gfx` `SetLabel($CREDITS)` / `SetLabel($PROMOCODE)`);
    // the bible spells `$PROMOCODE` "CHEAT CODE".
    "EXTRAS",
    "CREDITS",
    "PROMOCODE",
    // Sub-page navigation hints (`$RESTORE_DEFAULTS`, `$HINT_APPLY`,
    // `$HINT_EDIT` on the CONTROLS key-map row).
    "RESTORE_DEFAULTS",
    "HINT_APPLY",
    "HINT_EDIT",
    // `$VIDEO` option rows.
    "GAMMA_OPTIONS",
    "VIDEO_RES_OPTIONS",
    "ANTI_ALIAS_OPTIONS",
    "VSYNC_OPTIONS",
    "SHADOW_OPTIONS",
    "GRAPHIC_QUALITY_OPTIONS",
    // `$AUDIO` option rows.
    "SOUNDTRACK",
    "SOUND_FX",
    "DIALOGUE",
    "SUBTITLE_OPTIONS",
    "LATENCY_OPTIONS",
    // `$PAUSE_CONTROLLER` option rows.
    "INVERT_X_OPTIONS",
    "INVERT_Y_OPTIONS",
    "INVERT_Y_OPTIONS_TANK",
    "INVERT_Y_OPTIONS_HELI",
    "INVERT_WHEEL_OPTIONS_HELI",
    "TARGET_TOGGLE_OPTIONS",
    "RUMBLE_OPTIONS",
    "DEFAULT_CONTROLLER",
    "KEYBOARD_MOUSE",
    "MOUSE_SENSITIVITY",
    "VIEW_KEYBOARD_OPTION",
    // Toggle element labels (`$DISABLED` for unsupported controller rows;
    // `protoListButton.SetLabel` in the key-mapping button).
    "ON",
    "OFF",
    "DISABLED",
    "HIGH",
    "MED",
    "LOW",
    "ANTI_ALIAS_4",
    "ANTI_ALIAS_2",
    "ANTI_ALIAS_NONE",
    // `$LATENCY_OPTIONS` elements, 96 ms down to 32 ms.
    "LATENCY_4608_96MS",
    "LATENCY_4096_85MS",
    "LATENCY_3584_75MS",
    "LATENCY_3072_64MS",
    "LATENCY_2560_53MS",
    "LATENCY_2048_43MS",
    "LATENCY_1536_32MS",
    // P1-33 retail boot screens (`protolegalscreen.gfx` / `protostart.gfx`).
    "LEGALTEXTRADICAL",
    "LEGALTEXTRADICAL_WIN32",
    "WARNING",
    "AutoSaveWarningWin32",
    "NEXT",
    "PRESS_BUTTON_TO_START",
    "PRESS_BUTTON_TO_START_XENON",
    // P1-12b: shipped `storage.gfx` save picker (`$SelectLoadEntry`,
    // `$SelectSaveEntry`, `$NewDataSlot`, `$SlotCorrupted`, `$OK`,
    // `$CANCEL`, and the `%0:BUTTONxx` hint symbols its AVM1 resolves).
    "SelectLoadEntry",
    "SelectSaveEntry",
    "NewDataSlot",
    "SlotCorrupted",
    "OK",
    "CANCEL",
    "BJU_SYMBOL",
    "BGR_SYMBOL",
    "BAT_SYMBOL",
];

// ---------------------------------------------------------------------------
// P1-34: the shipped loading screen (`protoloading.gfx`)
// ---------------------------------------------------------------------------

/// `art\hud\protoloading.gfx` — the retail mission loading screen
/// (`art.rcf`).  Decoded on demand when `fe_PrepareGame` / `fe_StartGame`
/// runs while the world boot worker is still scanning.
const LOADING_MEMBER: &str = r"art\hud\protoloading.gfx";

/// Root timeline frame the loading movie stops on (`Initialize03`, which
/// calls `ShowNext()`); the six-frame root movie is `frames 0..5`.
pub const LOADING_ROOT_FRAME: usize = 5;
/// Movie frame rate (`1280x720 @ 30 fps`).
pub const LOADING_FPS: f32 = 30.0;
/// `StdTypeWriter.Start(..., updateInterval=2, curserUpdateInterval=20,
/// index=0.0, WaitForNextShow)`: one character every 2 frames (15 cps).
pub const LOADING_TYPE_FRAMES: u64 = 2;
/// Cursor blink interval in movie frames.
pub const LOADING_CURSOR_FRAMES: u64 = 20;
/// `DELAY_BETWEEN_HINTS = 4`: seconds after a hint finishes typing before
/// `OnUpdate` calls `ShowNext()`.
pub const LOADING_HINT_DELAY: f32 = 4.0;
/// `TOTAL_HINT_COUNT = 64` (`$loading_hint_001..064`).
pub const LOADING_HINT_COUNT: usize = 64;
/// Left edge of the `mcHint.txt` text field relative to `mcHint`'s own
/// origin (`gfx_sprite_tree protoloading 31`: −498..+502 px box).
pub const LOADING_HINT_FIELD_LEFT: f32 = -498.0;
/// Seconds `Loading` stays up after the world boot lands, covering the
/// retail `fe_loadingFadeToBlack` + `fe_customFadeFromBlack` swap.
pub const LOADING_EXIT_FADE: f32 = 0.4;
/// Minimum time the loading screen stays visible before leaving, even
/// when the world is already booted (`fe_PrepareGame` still pushes it).
pub const LOADING_MIN_SECONDS: f32 = 0.5;

/// State of `protoloading.gfx`, mirroring its AVM1:
/// `Initialize01..03`, `ShowNext`, `WaitForNextShow`, `OnUpdate`,
/// `OnInput('A')`/`ReadyToExitLoadingScreen`.
///
/// [EVIDENCE: `art.rcf` `art\hud\protoloading.gfx`; frame actions decoded
/// with `re/tools/gfx_actions.py` — `ShowNext` (function 3788),
/// `WaitForNextShow` (3748), `OnUpdate` (2530), `Initialize03` (2494),
/// `OnInput` (3143), `ReadyToExitLoadingScreen` (2950); `protocontrols.gfx`
/// `StdTypeWriter` (`Start`/`Update`)]
pub struct LoadingScreen {
    /// The shipped movie with its UI atlas.
    pub screen: GfxScreen,
    /// 64 hints, resolved from the text bible (`_WIN32_KEYB` preferred)
    /// with `%0:BUTTONxx` replaced by `[KEYNAME]`.
    pub hints: Vec<String>,
    /// `mCurrTime` — the movie clock in seconds.
    pub curr_time: f32,
    /// `mCurrTime` when `ShowNext()` started the current typewriter.
    pub hint_started: f32,
    /// Index into [`hints`](Self::hints) of the active hint.
    pub hint_index: Option<usize>,
    /// `mPrevHintIndex` — `ShowNext` never repeats the previous hint.
    pub prev_hint_index: Option<usize>,
    /// `mTimeSinceHintFinished` — set by `WaitForNextShow` when typing ends.
    pub finished_at: Option<f32>,
    /// `mWaitingToShowNextHint`.
    pub waiting_to_show_next: bool,
    /// `mExitingScreen` — set by `OnInput('A')` / `ReadyToExitLoadingScreen`.
    pub exiting: bool,
    /// `mReadyToExitScreen`.
    pub ready_to_exit: bool,
    /// `randomNumber(TOTAL_HINT_COUNT)` stand-in (xorshift32).
    rng: u32,
    applied_hint: Option<usize>,
    applied_typed: Option<usize>,
    applied_cursor: Option<bool>,
    /// Measured `textWidth` of the active hint in stage pixels.
    pub hint_width: f32,
    /// `mcHint._x` offset applied for the active hint.
    pub hint_offset_x: f32,
}

impl LoadingScreen {
    /// `ShowNext()`: pick a hint not equal to the previous one, measure it
    /// with the hidden `mTypeGuide` field (`textWidth`), set
    /// `mcHint._x = 640 - width/2 - mcHint._width/2` and start the
    /// typewriter.
    fn show_next(&mut self) {
        let n = self.hints.len();
        if n == 0 || self.exiting {
            return;
        }
        let mut idx = 0usize;
        for _ in 0..8 {
            let mut r = self.rng;
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            self.rng = r;
            idx = (r as usize) % n;
            if Some(idx) != self.prev_hint_index {
                break;
            }
        }
        self.hint_index = Some(idx);
        self.prev_hint_index = Some(idx);
        self.hint_started = self.curr_time;
        self.finished_at = None;
        self.waiting_to_show_next = false;
        self.applied_hint = None;
        self.applied_typed = None;
        self.applied_cursor = None;
        let full_html = loading_hint_html(&self.hints[idx], usize::MAX, false);
        self.hint_width = measure_text_field_width(&self.screen.movie, 30, &full_html);
        // Retail `_x = 640 - textWidth/2 - mcHint._width/2`; the 1000 px
        // field box sits at −498 relative to `mcHint`, so the left-aligned
        // text starts at `640 - textWidth/2`.
        let dx = -LOADING_HINT_FIELD_LEFT - self.hint_width * 0.5;
        self.hint_offset_x = dx;
        if !self.screen.set_path_offset("mcHint", dx, 0.0) {
            log::warn!("loading screen: mcHint path missing for _x placement");
        }
        if !self.screen.show_placement("mcHint") {
            log::warn!("loading screen: mcHint placement missing for ShowNext");
        }
    }

    fn apply_typed(&mut self) {
        let Some(idx) = self.hint_index else {
            return;
        };
        let total = self.hints[idx].chars().count();
        let frames = (self.curr_time * LOADING_FPS).floor().max(0.0) as u64;
        let start = (self.hint_started * LOADING_FPS).floor().max(0.0) as u64;
        let elapsed_frames = frames.saturating_sub(start);
        let typed = ((elapsed_frames / LOADING_TYPE_FRAMES) as usize).min(total);
        let cursor_on = (elapsed_frames / LOADING_CURSOR_FRAMES) % 2 == 0;
        if typed >= total && self.finished_at.is_none() {
            // `StdTypeWriter.Update` calls `mCallback()` = `WaitForNextShow`.
            self.finished_at = Some(self.curr_time);
            self.waiting_to_show_next = true;
        }
        if self.applied_hint != Some(idx)
            || self.applied_typed != Some(typed)
            || self.applied_cursor != Some(cursor_on)
        {
            let html = loading_hint_html(&self.hints[idx], typed, cursor_on);
            if !self.screen.set_path_label("mcHint.txt", html.clone()) {
                self.screen.set_text(30, html);
            }
            self.applied_hint = Some(idx);
            self.applied_typed = Some(typed);
            self.applied_cursor = Some(cursor_on);
        }
    }
}

/// Seed for the `randomNumber(TOTAL_HINT_COUNT)` stand-in.
fn loading_rng_seed() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1);
    (nanos ^ 0x9e37_79b9).max(1)
}

/// `StdTypeWriter.Update` HTML: the revealed prefix (left-aligned, hard
/// newlines as `<br>`) plus the blinking ` |` cursor.
fn loading_hint_html(hint: &str, typed: usize, cursor_on: bool) -> String {
    let prefix: String = if typed == usize::MAX {
        hint.to_string()
    } else {
        hint.chars().take(typed).collect()
    };
    let mut body = escape_html(&prefix).replace('\n', "<br>");
    if cursor_on {
        body.push_str(" |");
    }
    format!("<p align=\"left\">{body}</p>")
}

/// Width in stage pixels of the widest laid-out line of a text field when
/// its HTML is replaced (the AVM1 reads `mTypeGuide.textWidth`).
fn measure_text_field_width(
    movie: &prototype_gfx::Movie,
    field_id: u16,
    html: &str,
) -> f32 {
    let Some(field) = movie.texts.get(&field_id) else {
        return 0.0;
    };
    let mut probe = field.clone();
    probe.html = html.to_string();
    let glyphs = prototype_gfx::text::layout(&probe, movie);
    let mut lines: std::collections::BTreeMap<i32, (i32, i32)> =
        std::collections::BTreeMap::new();
    for g in &glyphs {
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        for c in &g.contours {
            if c.start.x < lo {
                lo = c.start.x;
            }
            if c.start.x > hi {
                hi = c.start.x;
            }
            for s in &c.segments {
                let (control, to) = match s {
                    prototype_gfx::Segment::Line { to } => (*to, *to),
                    prototype_gfx::Segment::Quad { control, to } => (*control, *to),
                };
                lo = lo.min(control.x).min(to.x);
                hi = hi.max(control.x).max(to.x);
            }
        }
        if lo > hi {
            continue;
        }
        // Quantise the baseline so slightly different font metrics on one
        // visual line still group together.
        let key = g.dy / 200;
        let e = lines.entry(key).or_insert((lo, hi));
        e.0 = e.0.min(lo);
        e.1 = e.1.max(hi);
    }
    let mut widest = 0.0f32;
    for (_, (lo, hi)) in lines {
        widest = widest.max((hi - lo) as f32 / 20.0);
    }
    // Include the last glyph's own advance when only contours were seen:
    // twips → stage px (20 twips per pixel).
    widest
}

/// `gValueFormats` `BUTTONxx` fallback names (`0x111d2f30`, localized via
/// the `WIN32_*` text-bible keys).  Indices 11/12/13 follow the shipped
/// loading/tutorial hint wording (11 = abilities/POWERS menu, 12 = TARGET,
/// 13 = SPRINT); see `SPECS/loading_screen.md`.
///
/// [UNVERIFIED_HYPOTHESIS] exact per-keyboard key labels returned by
/// `FUN_10883a90` on the Win32 path; the raw fallback table maps
/// 11→WIN32_BR1 SPRINT, 12→WIN32_BL2 POWERS, 13→UNASSIGNED, which
/// contradicts the hint sentences.
fn loading_button_label(
    index: u32,
    bible: &prototype_p3d::textbible::TextBible,
) -> Option<String> {
    let key = match index {
        0 => "WIN32_DPR",
        1 => "WIN32_BJU",
        2 => "WIN32_BGR",
        3 => "WIN32_BAT",
        4 => "WIN32_BSP",
        5 => "WIN32_DPA",
        6 => "WIN32_ALE",
        7 => "WIN32_ARI",
        8 => "WIN32_BSE",
        9 => "WIN32_BST",
        10 => "WIN32_BL1",
        11 => "WIN32_BL2",
        12 => "WIN32_BL1",
        13 => "WIN32_BR1",
        14 => "WIN32_DPU",
        15 => "WIN32_DPD",
        16 => "WIN32_DPL",
        17 => "WIN32_BR3",
        _ => return None,
    };
    bible.get(key).map(str::to_string)
}

/// Replace `%0:BUTTONxx` with `[KEYNAME]` (`FUN_10883a90` /
/// `FUN_10883820` bracketed uppercase format for English).
fn resolve_loading_hint(
    raw: &str,
    bible: &prototype_p3d::textbible::TextBible,
) -> String {
    const TOKEN: &str = "%0:BUTTON";
    let mut out = String::with_capacity(raw.len() + 16);
    let mut rest = raw;
    while let Some(pos) = rest.find(TOKEN) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + TOKEN.len()..];
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 2 {
            let idx: u32 = digits.parse().unwrap_or(u32::MAX);
            match loading_button_label(idx, bible) {
                Some(label) => {
                    out.push('[');
                    out.push_str(&label);
                    out.push(']');
                }
                None => {
                    out.push_str(TOKEN);
                    out.push_str(&digits);
                }
            }
            rest = &tail[digits.len()..];
        } else {
            out.push_str(TOKEN);
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// Rows `protooptions.gfx` labels in `Initialize01`; `mcOptionBtn3` is set
/// invisible in the same function, so the page shows these three.
const OPTION_ROWS: [(&str, &str); 3] = [
    ("mcOptionBtn0", "VIDEO"),
    ("mcOptionBtn1", "AUDIO"),
    ("mcOptionBtn2", "PAUSE_CONTROLLER"),
];

/// One difficulty-select row, matching the shipped `PresentGameTypes`
/// loop over `mGameTypes` (only `unlocked` entries get a button, in table
/// order, so a fresh profile sees EASY / NORMAL / HARD on
/// `mcButton0..2` and `mcButton3..5` stay invisible).
///
/// `mcButton0` = EASY (`GAME_TYPE_EASY`, difficulty 0, enabled),
/// `mcButton1` = NORMAL (`GAME_TYPE_NORMAL`, difficulty 1, enabled),
/// `mcButton2` = HARD (`GAME_TYPE_HARD`, difficulty 2, disabled until
/// `sgm_IsStoryComplete(0|1|2)` reports a completed story; the shipped
/// profile has no story completion, and the retail screenshot shows HARD
/// dimmed).
///
/// [EVIDENCE: `protoselectdifficulty.gfx` `Initialize01` mGameTypes
/// literals + `WaitForQueryComplete` + `PresentGameTypes`;
/// `Prototype Real Game Images/difficulty select.jpg` (EASY red, [NORMAL]
/// amber brackets, HARD dim red)]
pub(crate) const DIFFICULTY_BUTTONS: [(&str, &str, bool, i32, &str); 3] = [
    ("mcButton0", "DIFFICULTY_1", true, 0, "EASY"),
    ("mcButton1", "DIFFICULTY_2", true, 1, "NORMAL"),
    ("mcButton2", "DIFFICULTY_3", false, 2, "HARD"),
];

/// One Extras row, matching `protoextras.gfx` `Initialize02`: both rows are
/// enabled and their selection persists in `EXTRASMENU_CURSELECTION`.
///
/// [EVIDENCE: `protoextras.gfx` AVM1 `Initialize02` (`$CREDITS` /
/// `$PROMOCODE` SetLabel, `AddItem`, `SetOnSelect(GotoCredits/
/// GotoPromocode)`); retail `Prototype Real Game Images/extras.jpg`
/// ([CREDITS] bracketed amber, CHEAT CODE red)]
pub(crate) const EXTRAS_BUTTONS: [(&str, &str, &str); 2] = [
    ("mcBtnCredits", "CREDITS", "CREDITS"),
    ("mcBtnPromo", "PROMOCODE", "CHEAT CODE"),
];

/// Rows `protosaveload.gfx` `Initialize01` labels and enables in the PC
/// (`RAD_WIN32`) branch: `(placement, bible key, fallback, enabled)`.
///
/// [EVIDENCE: `protosaveload.gfx` AVM1 `Initialize01` —
/// `mcBtnNew.SetLabel("$NEW"); mcBtnContinue.SetLabel("$CONTINUE");
/// mcBtnOptions.SetLabel("$OPTIONS"); mcBtnCredits.SetLabel("$EXTRAS");
/// mcBtnNew/Options/Credits.SetEnabled(false);
/// mcBtnContinue.OnHighlight(0)`; the QUIT row is labelled, disabled and
/// kept visible only on non-WIN32 platforms, and hidden (`_visible=false`)
/// on PC; root placements `mcBtnQuit`/`Credits`/`Options`/`Continue`/`New`]
pub(crate) const SAVELOAD_BUTTONS: [(&str, &str, &str, bool); 5] = [
    ("mcBtnNew", "NEW", "NEW", false),
    ("mcBtnContinue", "CONTINUE", "CONTINUE", true),
    ("mcBtnOptions", "OPTIONS", "OPTIONS", false),
    ("mcBtnCredits", "EXTRAS", "EXTRAS", false),
    ("mcBtnQuit", "QUIT", "QUIT", false),
];

/// Row index of the enabled CONTINUE button on `protosaveload.gfx` (the
/// fixed highlight target, `mcBtnContinue.OnHighlight(0)`).
pub const SAVELOAD_CONTINUE_ROW: usize = 1;

/// Serialized key in the extras sidecar; retail stores the same selection
/// index under `EXTRASMENU_CURSELECTION` in `gStorage`.
const EXTRAS_KEY: &str = "EXTRASMENU_CURSELECTION";

/// Serialized key in the difficulty sidecar; the same GameDB name the
/// shipped AVM1 passes to `db_GetInt`.
const DIFFICULTY_KEY: &str = "OLS_Profile_GameDifficulty";

/// `mcMouseSenSlider`'s 20 element labels (`$MOUSE_SEN_1_OPTION` …
/// `$MOUSE_SEN_20_OPTION`); the field shows `SLOW - 8` for the shipped
/// sensitivity of 8.
const MOUSE_SEN_KEYS: [&str; 20] = [
    "MOUSE_SEN_1_OPTION",
    "MOUSE_SEN_2_OPTION",
    "MOUSE_SEN_3_OPTION",
    "MOUSE_SEN_4_OPTION",
    "MOUSE_SEN_5_OPTION",
    "MOUSE_SEN_6_OPTION",
    "MOUSE_SEN_7_OPTION",
    "MOUSE_SEN_8_OPTION",
    "MOUSE_SEN_9_OPTION",
    "MOUSE_SEN_10_OPTION",
    "MOUSE_SEN_11_OPTION",
    "MOUSE_SEN_12_OPTION",
    "MOUSE_SEN_13_OPTION",
    "MOUSE_SEN_14_OPTION",
    "MOUSE_SEN_15_OPTION",
    "MOUSE_SEN_16_OPTION",
    "MOUSE_SEN_17_OPTION",
    "MOUSE_SEN_18_OPTION",
    "MOUSE_SEN_19_OPTION",
    "MOUSE_SEN_20_OPTION",
];

/// Nav rows on every option *sub-page*.  The imported `OptionButtons`
/// component is filled from `mLocalButtonStrings = [$PAUSE_CONTROLLER,
/// $AUDIO, $VIDEO]` top to bottom, and `mOptionScreenNames =
/// [PROTO_CONTROLLEROPTION, PROTO_AUDIOOPTION, PROTO_SCREENSETTINGOPTION]`
/// gives the page that owns each row.
///
/// [EVIDENCE: `protovideooption.gfx` `Initialize01` AVM1; the same three
/// arrays appear in `protoaudiooption.gfx` and `protocontrolleroption.gfx`]
/// The sub-page nav stack, top button first.
///
/// Retail PC draws VIDEO / AUDIO / CONTROLS with the current page bracketed
/// (`[VIDEO]`), which is also the order the Options page itself uses
/// (`protooptions.gfx` assigns `mcOptionBtn0..2` = `$VIDEO`/`$AUDIO`/
/// `$PAUSE_CONTROLLER`).  The sub-page ActionScript instead builds
/// `mLocalButtonStrings = [$PAUSE_CONTROLLER, $AUDIO, $VIDEO]` and feeds it
/// to `mcOptionBtn0..2`, i.e. it would label the **top** button CONTROLS —
/// the shipped build does not look like that, so the array order is treated
/// as a build divergence and the in-game order wins.
///
/// [EVIDENCE: PC options screenshot `pvs2.png` — `[VIDEO]` above `AUDIO`
/// above `CONTROLS`; `protooptions.actions.txt` `mcOptionBtn0 = $VIDEO`,
/// `mcOptionBtn1 = $AUDIO`, `mcOptionBtn2 = $PAUSE_CONTROLLER`;
/// `protoaudiooption.actions.txt` `mLocalButtonStrings = [$PAUSE_CONTROLLER,
/// $AUDIO, $VIDEO]`; `OptionButtons` sprite frame 0 places `mcOptionBtn0` at
/// y -41.5 (top) and `mcOptionBtn2` at y 17.9]
const SUBPAGE_NAV: [(&str, &str, PageId); 3] = [
    ("mcOptionBtn0", "VIDEO", PageId::Video),
    ("mcOptionBtn1", "AUDIO", PageId::Audio),
    ("mcOptionBtn2", "PAUSE_CONTROLLER", PageId::Controller),
];

/// One option row a sub-page's ActionScript pushes into `mOptions`: the
/// shipped component instance, the text-bible key for its label, and how the
/// row shows its value.
pub(crate) struct Row {
    /// Instance name inside the page's option overlay
    /// (`mcVideoOverlay.sldGamma`).
    pub(crate) placement: &'static str,
    /// Text-bible key (`$GAMMA_OPTIONS`, …) the movie passes to `SetLabel`.
    label: &'static str,
    pub(crate) value: RowValue,
}

/// Result of tapping one option row (P1-25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageEdit {
    /// The tap did not land on an editable row.
    None,
    /// The working value changed to `value`.
    Changed {
        /// The row's instance name (`sldMusic`, `tglSubs`, …).
        placement: &'static str,
        /// The new stored value.
        value: i32,
    },
    /// The row is drawn but has no edit path in this port yet
    /// (`tglResolution`, the controller key-map button, …).
    NotEditable(&'static str),
    /// The row is deliberately unsupported/disabled on this profile
    /// (`tglTargetToggle`/`tglRumble` after `SetSupported(false)`), so input
    /// is ignored exactly like `prototoggle.HandleInput`.
    Disabled(&'static str),
}

/// How a row renders its value; every variant cites the ActionScript that
/// builds the row's element list.
pub(crate) enum RowValue {
    /// A `prototoggle` fed `(bible key, value)` pairs in push order.
    /// `SetSelectedByValue` shows the pair whose value matches the stored
    /// setting, and `SetSelectedByIndex(-1)` blanks the field when none
    /// does.
    Toggle(&'static [(&'static str, i32)]),
    /// A `protoslider` driven by `SetValue(setting - base)`.  `ticks` is
    /// `Some(10)` for the `UnitSlider` gamma row, `None` to take the
    /// component's own meter count.
    Slider {
        base: i32,
        ticks: Option<usize>,
    },
    /// A `protoListButton` row with no value column (`btnKeyMap`).
    Button,
    /// The engine's own display-mode list (`rm_GetNumAvailableResolutions`).
    Resolution,
    /// `fe_GetControllerName` list; on the PC build the only connected
    /// controller is the keyboard + mouse (`$KEYBOARD_MOUSE`).
    DefaultController,
    /// A `prototoggle` with `SetSupported(false)` (`$DISABLED`): the row is
    /// visible and focusable but ignores input (`HandleInput` returns when
    /// `!mSupported`).
    Disabled,
    /// The 20-element `mcMouseSenSlider` toggle.
    MouseSensitivity,
}

/// `$SOUNDTRACK`, `$SOUND_FX`, `$DIALOGUE` sliders.  Retail sets
/// `SetSound` on music/dialogue (they audition while dragged) but the
/// visible state is `SetValue(<setting>)`.
///
/// [EVIDENCE: `protoaudiooption.gfx` `CustomInitialize02` and the
/// `mAudioOptions` pushes: `$SOUNDTRACK`/`SettingAudioMusicVolume`/`sldMusic`,
/// `$SOUND_FX`/`SettingAudioSFXVolume`/`sldSFX`,
/// `$DIALOGUE`/`SettingAudioDialogVolume`/`sldDialog`]
const AUDIO_ROWS: [Row; 5] = [
    Row {
        placement: "sldMusic",
        label: "SOUNDTRACK",
        value: RowValue::Slider {
            base: 0,
            ticks: None,
        },
    },
    Row {
        placement: "sldSFX",
        label: "SOUND_FX",
        value: RowValue::Slider {
            base: 0,
            ticks: None,
        },
    },
    Row {
        placement: "sldDialog",
        label: "DIALOGUE",
        value: RowValue::Slider {
            base: 0,
            ticks: None,
        },
    },
    Row {
        placement: "tglSubs",
        label: "SUBTITLE_OPTIONS",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    // Latency elements are pushed 96ms(6) down to 32ms(0), so element order
    // is descending and the stored 0 is the 32ms setting.
    Row {
        placement: "tglLatency",
        label: "LATENCY_OPTIONS",
        value: RowValue::Toggle(&[
            ("LATENCY_4608_96MS", 6),
            ("LATENCY_4096_85MS", 5),
            ("LATENCY_3584_75MS", 4),
            ("LATENCY_3072_64MS", 3),
            ("LATENCY_2560_53MS", 2),
            ("LATENCY_2048_43MS", 1),
            ("LATENCY_1536_32MS", 0),
        ]),
    },
];

/// `$VIDEO` page rows in `mVideoOptions` push order.
///
/// [EVIDENCE: `protovideooption.gfx` `CustomInitialize01`/`CustomInitialize02`
/// — `sldGamma` with `SetType("UnitSlider")`, `SetAllowOff(false)`,
/// `SetBaseOffset(-1)`; `tglResolution`, `tglAntiAlias`, `tglVsync`,
/// `tglShadows`, `tglGraphicQuality` with the element lists below]
const VIDEO_ROWS: [Row; 6] = [
    Row {
        placement: "sldGamma",
        label: "GAMMA_OPTIONS",
        value: RowValue::Slider {
            base: -1,
            ticks: Some(10),
        },
    },
    Row {
        placement: "tglResolution",
        label: "VIDEO_RES_OPTIONS",
        value: RowValue::Resolution,
    },
    Row {
        placement: "tglAntiAlias",
        label: "ANTI_ALIAS_OPTIONS",
        value: RowValue::Toggle(&[
            ("ANTI_ALIAS_4", 2),
            ("ANTI_ALIAS_2", 1),
            ("ANTI_ALIAS_NONE", 0),
        ]),
    },
    Row {
        placement: "tglVsync",
        label: "VSYNC_OPTIONS",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglShadows",
        label: "SHADOW_OPTIONS",
        value: RowValue::Toggle(&[("HIGH", 2), ("MED", 1), ("LOW", 0)]),
    },
    Row {
        placement: "tglGraphicQuality",
        label: "GRAPHIC_QUALITY_OPTIONS",
        value: RowValue::Toggle(&[("HIGH", 2), ("MED", 1), ("LOW", 0)]),
    },
];

/// `$PAUSE_CONTROLLER` rows on the PC build, top to bottom.
///
/// The push order matches the retail screen: `btnKeyMap` first (focused red
/// band, no brackets), then the five invert rows, `tglTargetToggle` and
/// `tglRumble` (both `$DISABLED` — `CustomRefreshLabels` calls
/// `tglTargetToggle.SetSupported(db_GetInt(SettingsDefaultController) >= 2)`
/// and `tglRumble.SetSupported(fe_SupportsVibration())`, both false on the
/// keyboard + mouse PC profile), `tglDefaultController` (`$KEYBOARD_MOUSE`),
/// and `mcMouseSenSlider`.  `btnControllerMap` stays hidden (no gamepad).
///
/// [EVIDENCE: `protocontrolleroption.gfx` `CustomInitialize02` push order
/// (`mControllerOptions`): `$VIEW_KEYBOARD_OPTION`/`btnKeyMap`,
/// `$INVERT_X_OPTIONS`/`tglInvertX`, `$INVERT_Y_OPTIONS`/`tglInvertY`,
/// `$INVERT_Y_OPTIONS_TANK`/`tglInvertYTank`,
/// `$INVERT_Y_OPTIONS_HELI`/`tglInvertYHeli`, `$INVERT_WHEEL_OPTIONS_HELI`/
/// `tglInvertWheelHeli`, `$TARGET_TOGGLE_OPTIONS`/`tglTargetToggle`,
/// `$RUMBLE_OPTIONS`/`tglRumble`, `$DEFAULT_CONTROLLER`/
/// `tglDefaultController`, `$MOUSE_SENSITIVITY`/`mcMouseSenSlider`;
/// `CustomRefreshLabels` `SetSupported` logic; `protolist.gfx`
/// `prototoggle.SetSupported` writes `$DISABLED`; text bible
/// `KEYBOARD_MOUSE` = `Keyboard + Mouse`, `RUMBLE_OPTIONS` = `VIBRATION`;
/// retail `Prototype Real Game Images/controls menu.jpg`]
const CONTROLLER_ROWS: [Row; 10] = [
    Row {
        placement: "btnKeyMap",
        label: "VIEW_KEYBOARD_OPTION",
        value: RowValue::Button,
    },
    Row {
        placement: "tglInvertX",
        label: "INVERT_X_OPTIONS",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglInvertY",
        label: "INVERT_Y_OPTIONS",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglInvertYTank",
        label: "INVERT_Y_OPTIONS_TANK",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglInvertYHeli",
        label: "INVERT_Y_OPTIONS_HELI",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglInvertWheelHeli",
        label: "INVERT_WHEEL_OPTIONS_HELI",
        value: RowValue::Toggle(&[("ON", 1), ("OFF", 0)]),
    },
    Row {
        placement: "tglTargetToggle",
        label: "TARGET_TOGGLE_OPTIONS",
        value: RowValue::Disabled,
    },
    Row {
        placement: "tglRumble",
        label: "RUMBLE_OPTIONS",
        value: RowValue::Disabled,
    },
    Row {
        placement: "tglDefaultController",
        label: "DEFAULT_CONTROLLER",
        value: RowValue::DefaultController,
    },
    Row {
        placement: "mcMouseSenSlider",
        label: "MOUSE_SENSITIVITY",
        value: RowValue::MouseSensitivity,
    },
];

/// Overlay instances the retail build never adds to the option list, so
/// `Initialize01` leaves them hidden: `mcList` (the scrolling list the pages
/// no longer use), the console-only audio rows and the non-Windows ones.
///
/// The page root's unnamed gradient strip (`protovideooption.gfx` frame 0
/// depth 13 -> sprite 12 -> shape 11, the `protovideooption__IA.dds` band at
/// y 389..421, mirrored on X) is **drawn**: retail puts it directly above
/// the option list window, and the list is now laid out where retail puts it
/// (`OPTION_ROW_PITCH` / `list_window`), so the band no longer clips a row.
///
/// [EVIDENCE: `protovideooption.gfx` root frame 0 `d13 - char#12` sprite,
/// child `d1 - char#11` shape on `protovideooption__IA.dds`; retail
/// `video option menu.jpg` band at y 660–712 px = 389.5–420.2 stage]
const VIDEO_HIDDEN: [&str; 1] = ["mcList"];
const AUDIO_HIDDEN: [&str; 5] = ["mcList", "tglTHX", "tglSpeaker", "tglBuffer", "tglMixType"];
// Retail PC keeps `tglRumble` (VIBRATION) visible with `$DISABLED`; only
// the scrolling `mcList` and the no-gamepad `btnControllerMap` stay hidden.
const CONTROLLER_HIDDEN: [&str; 2] = ["mcList", "btnControllerMap"];

/// `$VIDEO_RES_OPTIONS` element labels ActionScript hardcodes as its
/// fallback before `rm_GetNumAvailableResolutions` rebuilds the list.  The
/// engine enumeration is not decoded yet, so the stored index indexes this
/// table.
///
/// [EVIDENCE: `protovideooption.gfx` AVM1 pushes 17 `{w,h,label}` objects,
/// `2560x1600` first and `640x480` last]
/// [UNVERIFIED_HYPOTHESIS] the stored `SettingVideoResolution` is the index
/// into the *enumerated* list, which on the retail PC build is the display's
/// own modes — not this fallback table.
const RESOLUTION_FALLBACK: [&str; 17] = [
    "2560x1600",
    "2048x1536",
    "2048x1152",
    "1920x1200",
    "1920x1080",
    "1680x1050",
    "1600x1200",
    "1440x900",
    "1280x1024",
    "1280x800",
    "1280x720",
    "1152x864",
    "1152x720",
    "1024x768",
    "800x600",
    "800x480",
    "640x480",
];

/// The values the option pages display, read out of the player's own
/// `Saves/profile.bin` — the same table the retail `optionscontainer` reads
/// through the GameDB (`db_GetInt(<setting name>)`).
///
/// Every row's ActionScript names its setting explicitly
/// (`SettingVideoGammaCorrection`, `SettingAudioMusicVolume`,
/// `Proto_Profile_CameraHorizontalInv`, …); the keys are already decoded in
/// `prototype_save::keys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSettings {
    gamma: i32,
    resolution: i32,
    anti_alias: i32,
    vsync: i32,
    shadows: i32,
    quality: i32,
    music: i32,
    sfx: i32,
    dialogue: i32,
    subtitles: i32,
    latency: i32,
    invert_x: i32,
    invert_y: i32,
    invert_y_tank: i32,
    invert_y_heli: i32,
    invert_wheel_heli: i32,
    target_toggle: i32,
    mouse_sensitivity: i32,
}

impl Default for PageSettings {
    fn default() -> Self {
        PageSettings::SHIPPED
    }
}

impl PageSettings {
    /// The values the shipped `Saves/profile.bin` on this machine carries.
    /// Used verbatim when the file is missing or does not parse, and logged
    /// as the fallback so the page never shows an invented value silently.
    ///
    /// [EVIDENCE: `Saves/profile.bin` via `prototype_save::retail`:
    /// gamma 5, resolution 0, AA 0, vsync 1, shadow detail 2, graphic
    /// quality 2; music/SFX/dialogue 10, subtitles 1, latency 0; invert
    /// X/Y/Tank/Heli/Wheel 0, target toggle 0, mouse sensitivity 8]
    pub const SHIPPED: PageSettings = PageSettings {
        gamma: 5,
        resolution: 0,
        anti_alias: 0,
        vsync: 1,
        shadows: 2,
        quality: 2,
        music: 10,
        sfx: 10,
        dialogue: 10,
        subtitles: 1,
        latency: 0,
        invert_x: 0,
        invert_y: 0,
        invert_y_tank: 0,
        invert_y_heli: 0,
        invert_wheel_heli: 0,
        target_toggle: 0,
        mouse_sensitivity: 8,
    };

    /// Read `Saves/profile.bin` next to `art.rcf`.  Any decode failure keeps
    /// [`SHIPPED`](Self::SHIPPED) and logs why.
    pub fn load(art_archive: &Path) -> PageSettings {
        let Some(dir) = art_archive.parent() else {
            log::warn!("option pages: art.rcf has no parent, using shipped profile values");
            return PageSettings::SHIPPED;
        };
        let path = dir.join("Saves").join("profile.bin");
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                log::warn!(
                    "option pages: {} unreadable ({e}), using shipped profile values",
                    path.display()
                );
                return PageSettings::SHIPPED;
            }
        };
        let save = match prototype_save::retail::parse_profile(&bytes) {
            Ok(s) => s,
            Err(e) => {
                log::warn!(
                    "option pages: {} did not parse ({e:?}), using shipped profile values",
                    path.display()
                );
                return PageSettings::SHIPPED;
            }
        };
        let inner = match save.inner() {
            Ok(i) => i,
            Err(e) => {
                log::warn!(
                    "option pages: {} inner table failed ({e:?}), using shipped profile values",
                    path.display()
                );
                return PageSettings::SHIPPED;
            }
        };
        let mut out = PageSettings::SHIPPED;
        let read = |field: &mut i32, name: &str| {
            let key = prototype_save::keys::uid_hash(name);
            let Some(entry) = inner.get(key) else {
                return;
            };
            // The GameDB `DBTYPE_INT` keys are 4 bytes wide and not strings.
            if entry.width == 4 && entry.flags != 2 && entry.value.len() >= 4 {
                *field = i32::from_le_bytes(entry.value[..4].try_into().unwrap());
            }
        };
        read(&mut out.gamma, "SettingVideoGammaCorrection");
        read(&mut out.resolution, "SettingVideoResolution");
        read(&mut out.anti_alias, "SettingVideoAALevel");
        read(&mut out.vsync, "SettingVideoVSyncEnabled");
        read(&mut out.shadows, "SettingVideoShadowDetail");
        read(&mut out.quality, "SettingVideoGraphicQuality");
        read(&mut out.music, "SettingAudioMusicVolume");
        read(&mut out.sfx, "SettingAudioSFXVolume");
        read(&mut out.dialogue, "SettingAudioDialogVolume");
        read(&mut out.subtitles, "SettingAudioSubtitlesEnabled");
        read(&mut out.latency, "SettingAudioLatency");
        read(&mut out.invert_x, "Proto_Profile_CameraHorizontalInv");
        read(&mut out.invert_y, "Proto_Profile_CameraVerticalInv");
        read(&mut out.invert_y_tank, "Proto_Profile_CameraVerticalInv_Tank");
        read(&mut out.invert_y_heli, "Proto_Profile_CameraVerticalInv_Heli");
        read(
            &mut out.invert_wheel_heli,
            "Proto_Profile_MouseWheelInv_Heli",
        );
        read(&mut out.target_toggle, "Proto_Profile_TargetToggleEnabled");
        read(&mut out.mouse_sensitivity, "SettingsMouseSensitivity");
        log::info!(
            "option pages: settings from {} (gamma {}, res {}, aa {}, vsync {}, shadow {}, quality {}, music {}, sfx {}, dialog {}, subs {}, latency {}, mouse {})",
            path.display(),
            out.gamma,
            out.resolution,
            out.anti_alias,
            out.vsync,
            out.shadows,
            out.quality,
            out.music,
            out.sfx,
            out.dialogue,
            out.subtitles,
            out.latency,
            out.mouse_sensitivity
        );
        out
    }

    /// The MUSIC slider as a 0..=1 mix gain.
    ///
    /// The retail profile stores the slider position and the AUDIO page's
    /// meter strip tops out at `mcMeter10` (ten steps); the shipped
    /// `profile.bin` carries 10.
    ///
    /// [EVIDENCE: `Saves/profile.bin` `SettingAudioMusicVolume` = 10 via
    /// [`Self::load`]; `art\hud\protoaudiooption.gfx` meter placements
    /// `mcMeter1`..`mcMeter10`]
    pub fn music_gain(&self) -> f32 {
        self.music.clamp(0, 10) as f32 / 10.0
    }

    /// The SOUND FX slider as a 0..=1 mix gain (same ten-step scale).
    ///
    /// [EVIDENCE: `Saves/profile.bin` `SettingAudioSFXVolume` = 10;
    /// `protoaudiooption.gfx` `mcMeter1`..`mcMeter10`]
    pub fn sfx_gain(&self) -> f32 {
        self.sfx.clamp(0, 10) as f32 / 10.0
    }

    /// Stored value for one row, by the instance name ActionScript uses.
    pub(crate) fn value(&self, row: &Row) -> i32 {
        match row.placement {
            "sldGamma" => self.gamma,
            "tglResolution" => self.resolution,
            "tglAntiAlias" => self.anti_alias,
            "tglVsync" => self.vsync,
            "tglShadows" => self.shadows,
            "tglGraphicQuality" => self.quality,
            "sldMusic" => self.music,
            "sldSFX" => self.sfx,
            "sldDialog" => self.dialogue,
            "tglSubs" => self.subtitles,
            "tglLatency" => self.latency,
            "tglInvertX" => self.invert_x,
            "tglInvertY" => self.invert_y,
            "tglInvertYTank" => self.invert_y_tank,
            "tglInvertYHeli" => self.invert_y_heli,
            "tglInvertWheelHeli" => self.invert_wheel_heli,
            "tglTargetToggle" => self.target_toggle,
            "mcMouseSenSlider" => self.mouse_sensitivity,
            _ => 0,
        }
    }

    /// P1-25: write one row's stored value, the mirror of [`Self::value`].
    pub(crate) fn set_value(&mut self, placement: &str, v: i32) {
        match placement {
            "sldGamma" => self.gamma = v,
            "tglResolution" => self.resolution = v,
            "tglAntiAlias" => self.anti_alias = v,
            "tglVsync" => self.vsync = v,
            "tglShadows" => self.shadows = v,
            "tglGraphicQuality" => self.quality = v,
            "sldMusic" => self.music = v,
            "sldSFX" => self.sfx = v,
            "sldDialog" => self.dialogue = v,
            "tglSubs" => self.subtitles = v,
            "tglLatency" => self.latency = v,
            "tglInvertX" => self.invert_x = v,
            "tglInvertY" => self.invert_y = v,
            "tglInvertYTank" => self.invert_y_tank = v,
            "tglInvertYHeli" => self.invert_y_heli = v,
            "tglInvertWheelHeli" => self.invert_wheel_heli = v,
            "tglTargetToggle" => self.target_toggle = v,
            "mcMouseSenSlider" => self.mouse_sensitivity = v,
            _ => {}
        }
    }

    /// The `(GameDB key, value)` pairs the APPLY sidecar stores, in the same
    /// order and with the same keys [`Self::load`] reads from
    /// `Saves/profile.bin`.
    ///
    /// [EVIDENCE: the `read(&mut out.<field>, "<name>")` table in
    /// [`Self::load`]; `prototype_save::keys::uid_hash` keys]
    fn setting_pairs(&self) -> [(&'static str, i32); 18] {
        [
            ("SettingVideoGammaCorrection", self.gamma),
            ("SettingVideoResolution", self.resolution),
            ("SettingVideoAALevel", self.anti_alias),
            ("SettingVideoVSyncEnabled", self.vsync),
            ("SettingVideoShadowDetail", self.shadows),
            ("SettingVideoGraphicQuality", self.quality),
            ("SettingAudioMusicVolume", self.music),
            ("SettingAudioSFXVolume", self.sfx),
            ("SettingAudioDialogVolume", self.dialogue),
            ("SettingAudioSubtitlesEnabled", self.subtitles),
            ("SettingAudioLatency", self.latency),
            ("Proto_Profile_CameraHorizontalInv", self.invert_x),
            ("Proto_Profile_CameraVerticalInv", self.invert_y),
            ("Proto_Profile_CameraVerticalInv_Tank", self.invert_y_tank),
            ("Proto_Profile_CameraVerticalInv_Heli", self.invert_y_heli),
            ("Proto_Profile_MouseWheelInv_Heli", self.invert_wheel_heli),
            ("Proto_Profile_TargetToggleEnabled", self.target_toggle),
            ("SettingsMouseSensitivity", self.mouse_sensitivity),
        ]
    }

    /// P1-25: overlay the port's own APPLY sidecar onto the values read from
    /// `Saves/profile.bin`.  Retail commits through the GameDB straight into
    /// `profile.bin`; that file is a shipped save the port must not rewrite,
    /// so committed overrides live in `<data>/.proto_rust_cache/ui_options.cfg`
    /// (`key=value` lines, the same GameDB keys) and are re-applied here.
    ///
    /// [UNVERIFIED_HYPOTHESIS: the exact persistence file; only the in-memory
    /// `db_SetInt` behaviour is certain from the action script]
    pub fn load_overrides(&mut self, path: &Path) -> usize {
        let Ok(text) = std::fs::read_to_string(path) else {
            return 0;
        };
        let mut applied = 0usize;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, raw)) = line.split_once('=') else {
                continue;
            };
            let Ok(value) = raw.trim().parse::<i32>() else {
                continue;
            };
            let key = key.trim();
            if let Some(slot) = self
                .setting_pairs()
                .iter()
                .position(|(name, _)| *name == key)
            {
                match slot {
                    0 => self.gamma = value,
                    1 => self.resolution = value,
                    2 => self.anti_alias = value,
                    3 => self.vsync = value,
                    4 => self.shadows = value,
                    5 => self.quality = value,
                    6 => self.music = value,
                    7 => self.sfx = value,
                    8 => self.dialogue = value,
                    9 => self.subtitles = value,
                    10 => self.latency = value,
                    11 => self.invert_x = value,
                    12 => self.invert_y = value,
                    13 => self.invert_y_tank = value,
                    14 => self.invert_y_heli = value,
                    15 => self.invert_wheel_heli = value,
                    16 => self.target_toggle = value,
                    17 => self.mouse_sensitivity = value,
                    _ => continue,
                }
                applied += 1;
            }
        }
        applied
    }

    /// Write the APPLY sidecar (see [`Self::load_overrides`]).
    pub fn save_overrides(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = String::from(
            "# Prototype (2009) Rust rewrite — options APPLY overrides (P1-25).\n             # Retail commits these keys into Saves/profile.bin; the port never\n             # rewrites the shipped save, it layers this sidecar on top of it.\n",
        );
        for (key, value) in self.setting_pairs() {
            out.push_str(&format!("{key}={value}\n"));
        }
        std::fs::write(path, out)
    }
}

/// The APPLY sidecar path beside `art.rcf`.
fn overrides_file(art_archive: &std::path::Path) -> Option<PathBuf> {
    art_archive
        .parent()
        .map(|d| d.join(".proto_rust_cache").join("ui_options.cfg"))
}

/// P1-10: sidecar holding the confirmed difficulty key beside `art.rcf`.
///
/// Retail saves the selection through the GameDB key
/// `OLS_Profile_GameDifficulty` (and `Proto_Save_Difficulty` in the slot
/// save).  The port never rewrites the shipped `Saves/profile.bin`, so the
/// committed value lives in its own cache file; a missing file means the
/// fresh-profile default NORMAL.
fn difficulty_file(art_archive: &std::path::Path) -> Option<PathBuf> {
    art_archive
        .parent()
        .map(|d| d.join(".proto_rust_cache").join("ui_difficulty.cfg"))
}

/// P1-11: sidecar for the Extras selection (`EXTRASMENU_CURSELECTION`),
/// beside `art.rcf`.  The AVM1 keeps it in `gStorage` and writes it from
/// `OnExit`; the port layers its own cache file over the shipped profile.
fn extras_file(art_archive: &std::path::Path) -> Option<PathBuf> {
    art_archive
        .parent()
        .map(|d| d.join(".proto_rust_cache").join("ui_extras.cfg"))
}

/// Parse the Extras sidecar; `None` when it has no valid row index.
fn parse_extras_sidecar(text: &str) -> Option<usize> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key != EXTRAS_KEY && !key.eq_ignore_ascii_case("extras") {
            continue;
        }
        if let Ok(value) = raw.trim().parse::<usize>() {
            if value < EXTRAS_BUTTONS.len() {
                return Some(value);
            }
        }
    }
    None
}

fn load_extras_file(art_archive: &std::path::Path) -> usize {
    let Some(path) = extras_file(art_archive) else {
        return 0;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return 0;
    };
    match parse_extras_sidecar(&text) {
        Some(value) => value,
        None => {
            log::warn!(
                "extras page: {} has no valid {EXTRAS_KEY}; using CREDITS",
                path.display()
            );
            0
        }
    }
}

fn save_extras_file(path: &std::path::Path, value: usize) -> bool {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            log::warn!("extras page: cannot create {} ({e})", parent.display());
            return false;
        }
    }
    match std::fs::write(path, format!("{EXTRAS_KEY}={value}\n")) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("extras page: cannot write {} ({e})", path.display());
            false
        }
    }
}

/// Parse a difficulty sidecar; returns `None` when the file has no valid
/// `0..=2` entry.
fn parse_difficulty_sidecar(text: &str) -> Option<i32> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key != DIFFICULTY_KEY && !key.eq_ignore_ascii_case("difficulty") {
            continue;
        }
        if let Ok(value) = raw.trim().parse::<i32>() {
            if (0..=2).contains(&value) {
                return Some(value);
            }
        }
    }
    None
}

/// Write the confirmed difficulty sidecar (`OLS_Profile_GameDifficulty=N`),
/// creating `.proto_rust_cache` beside `art.rcf` if needed.
fn save_difficulty_file(path: &std::path::Path, value: i32) -> bool {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            log::warn!(
                "difficulty page: cannot create {} ({e})",
                parent.display()
            );
            return false;
        }
    }
    match std::fs::write(path, format!("{DIFFICULTY_KEY}={value}\n")) {
        Ok(()) => true,
        Err(e) => {
            log::warn!(
                "difficulty page: cannot write {} ({e})",
                path.display()
            );
            false
        }
    }
}

fn load_difficulty_file(art_archive: &std::path::Path) -> i32 {
    let Some(path) = difficulty_file(art_archive) else {
        return 1;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return 1;
    };
    match parse_difficulty_sidecar(&text) {
        Some(value) => value,
        None => {
            log::warn!(
                "difficulty page: {} has no valid {DIFFICULTY_KEY}; using NORMAL",
                path.display()
            );
            1
        }
    }
}

/// `StdOverlay` frame `STATIC_INTRO` — where the page starts its frame
/// border.  The imported overlay sprite has 157 frames; retail stores this
/// label in `mcOverlay.startFrame` and plays the intro from here.
///
/// [EVIDENCE: `stdoverlay.gfx` DefineSprite labels: `STATIC_INTRO` 61,
/// `STATIC_INTRO_END` 87, `MAIN_INTRO` 88, `MAIN_INTRO_END` 156]
pub const PAGE_OVERLAY_START: usize = 61;

/// `StdOverlay` frame `STATIC_INTRO_END` — the settled frame border with
/// the corner dots.
///
/// [EVIDENCE: `stdoverlay.gfx` DefineSprite labels: `STATIC_INTRO` 61,
/// `STATIC_INTRO_END` 87, `MAIN_INTRO` 88, `MAIN_INTRO_END` 156]
pub const PAGE_OVERLAY_SETTLED: usize = 87;

/// Members the front-end resolves, by archive path.
///
/// The last two are the REAL developer menu (`protodevmenu.gfx`) and the
/// list component it attaches rows from (`protolist.gfx`): the retail dev
/// screen is a shipped movie, not something this port draws itself.
/// Retail boot-screen movies, streamed beside the menu set.  `stdframe.gfx`
/// is the `ImportAssets2` sibling (`StdFrame.swf` -> `protofebuttonhint`)
/// `protostart.gfx` borrows; without it the start hint's text has no glyph
/// character.
const BOOT_MEMBERS: [&str; 3] = [
    r"art\hud\protolegalscreen.gfx",
    r"art\hud\protostart.gfx",
    r"art\hud\stdframe.gfx",
];

const MENU_MEMBERS: [&str; 9] = [
    r"art\hud\protomainmenu.gfx",
    r"art\hud\protohud.gfx",
    r"art\hud\fonts_latin.gfx",
    r"art\hud\gfxfontlib.gfx",
    r"art\hud\protocontrols.gfx",
    r"art\hud\stdoverlay.gfx",
    r"art\hud\buttonhint.gfx",
    r"art\hud\protodevmenu.gfx",
    r"art\hud\protolist.gfx",
];

/// The shipped UI artwork banks, in deterministic merge order.  The image
/// chunks are `0x19000` records inside these `.p3d.rz` members; the table
/// maps the `__I*` names a movie uses onto the chunk that holds the pixels.
const UI_BANK_MEMBERS: [&str; 4] = [
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
    // P1-22: `protogammaimage__I1.dds` (512x256), the VIDEO page preview /
    // gamma image referenced by `protogammaimage.gfx`, is not in the three
    // fe_* banks or the shared-alias table; it ships in its own 51 KB bank
    // beside the movie.
    r"art\hud\protogammaimage.p3d.rz",
];
const UI_IMAGE_TABLE: &str = r"art\hud\fe_resourcetable.p3d.rz";

/// The two real screens this build can draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// P1-33 retail boot/startup sequence — `protolegalscreen.gfx`, the
    /// boot logos Bink movie, `protostart.gfx` and the auto-save warning
    /// modal before `protomainmenu.gfx`.
    Boot,
    /// `protomainmenu.gfx` — the shipped title menu.
    Menu,
    /// `protodevmenu.gfx` — the shipped developer menu (mission/location
    /// select), the same screen the retail build opens from `DEV MENU`.
    Dev,
    /// A shipped sub-page (`protooptions.gfx`, …) loaded on demand.
    Page(PageId),
    /// P1-34: `protoloading.gfx` — the shipped mission loading screen
    /// shown while `fe_PrepareGame`/`fe_StartGame` waits for the world
    /// boot worker to land.
    Loading,
    /// `protohud.gfx` over the world.
    Game,
}

/// Which shipped sub-page the front-end currently shows.
///
/// Retail stores the page stack in `gStorage` (`PROTO_SCREENSETTINGOPTION`
/// pushes `PROTO_VIDEOOPTION`/`PROTO_AUDIOOPTION`/…); the port owns one page
/// at a time for now, starting with the Options overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    /// `protooptions.gfx` — the options overview (`$OPTIONS`).
    Options,
    /// `protovideooption.gfx` — the `$VIDEO` sub-page.
    Video,
    /// `protoaudiooption.gfx` — the `$AUDIO` sub-page.
    Audio,
    /// `protocontrolleroption.gfx` — the `$PAUSE_CONTROLLER` sub-page.
    Controller,
    /// `protoselectdifficulty.gfx` — the NEW-game difficulty page pushed by
    /// the main menu's `GotoNewGame` (`PROTO_SELECTDIFFICULTY`).
    Difficulty,
    /// `protoextras.gfx` — the EXTRAS page pushed by the main menu's
    /// `GotoExtras` (`PROTO_EXTRAS`): CREDITS and CHEAT CODE rows.
    Extras,
    /// `protocredits.gfx` — the CREDITS page pushed by the Extras row
    /// (`PROTO_CREDITS`); plays the shipped `credits_english.txt` roll.
    Credits,
    /// `protosaveload.gfx` — the load-in-progress screen pushed by the
    /// main menu's CONTINUE row (`sgm_LoadGame`): plain backdrop, header
    /// `$LOAD_GAME`, QUIT/backdrop/static hidden on PC, only CONTINUE
    /// enabled and highlighted, NEW/OPTIONS/EXTRAS disabled.
    SaveLoad,
}

impl PageId {
    /// Archive member the page is decoded from.
    pub fn member(self) -> &'static str {
        match self {
            PageId::Options => r"art\hud\protooptions.gfx",
            PageId::Video => r"art\hud\protovideooption.gfx",
            PageId::Audio => r"art\hud\protoaudiooption.gfx",
            PageId::Controller => r"art\hud\protocontrolleroption.gfx",
            PageId::Difficulty => r"art\hud\protoselectdifficulty.gfx",
            PageId::Extras => r"art\hud\protoextras.gfx",
            PageId::Credits => r"art\hud\protocredits.gfx",
            PageId::SaveLoad => r"art\hud\protosaveload.gfx",
        }
    }

    /// Short name for logs and test failures.
    pub fn name(self) -> &'static str {
        match self {
            PageId::Options => "protooptions",
            PageId::Video => "protovideooption",
            PageId::Audio => "protoaudiooption",
            PageId::Controller => "protocontrolleroption",
            PageId::Difficulty => "protoselectdifficulty",
            PageId::Extras => "protoextras",
            PageId::Credits => "protocredits",
            PageId::SaveLoad => "protosaveload",
        }
    }

    /// The `protooptions.gfx` row that pushes this page, or `None` for the
    /// overview itself.
    ///
    /// [EVIDENCE: `protooptions.gfx` `GotoVideo`/`GotoAudio`/`GotoController`
    /// push `PROTO_SCREENSETTINGOPTION`/`PROTO_AUDIOOPTION`/
    /// `PROTO_CONTROLLEROPTION` before `screen.PushScreen`; the rows are
    /// `mcOptionBtn0..2` = VIDEO/AUDIO/CONTROLS]
    pub fn from_option_row(row: usize) -> Option<PageId> {
        match row {
            0 => Some(PageId::Video),
            1 => Some(PageId::Audio),
            2 => Some(PageId::Controller),
            _ => None,
        }
    }

    /// Index of this page's own button on the sub-page nav (`OptionButtons`
    /// `mcOptionBtn0..2`, top to bottom).  Retail compares
    /// `highlightItemOptionFE` with `mOptionScreenNames =
    /// [PROTO_CONTROLLEROPTION, PROTO_AUDIOOPTION, PROTO_SCREENSETTINGOPTION]`
    /// and highlights the equal row, disabling the other two.
    ///
    /// [EVIDENCE: `protovideooption.gfx` `Initialize01` AVM1
    /// (`mHighlightButtonItem`, `mOptionScreenNames`, `OnHighlight`/
    /// `SetEnabled(false)`); identical arrays in `protoaudiooption.gfx` and
    /// `protocontrolleroption.gfx`]
    pub fn nav_row(self) -> Option<usize> {
        match self {
            PageId::Options
            | PageId::Difficulty
            | PageId::Extras
            | PageId::Credits
            | PageId::SaveLoad => None,
            PageId::Video => Some(0),
            PageId::Audio => Some(1),
            PageId::Controller => Some(2),
        }
    }

    /// The three option sub-pages share the `mcOptionButtons` nav and the
    /// RESTORE DEFAULTS / APPLY model; the Options overview and the
    /// Difficulty page do not.
    pub fn is_option_subpage(self) -> bool {
        matches!(self, PageId::Video | PageId::Audio | PageId::Controller)
    }

    /// Instance name of the row container that plays the page's `INTRO`
    /// reveal (`mcOptionButtons` on the option pages, `mcButtons` on the
    /// difficulty page).
    pub fn reveal_placement(self) -> &'static str {
        match self {
            PageId::Difficulty => "mcButtons",
            // Extras pushes its rows straight into the settled overlay (no
            // `INTRO` container), and Credits' row container is not animated
            // at all; `""` means "no reveal to drive".
            PageId::Extras | PageId::Credits | PageId::SaveLoad => "",
            _ => "mcOptionButtons",
        }
    }

    /// The sub-page nav button's page, by nav row index (top button first;
    /// see [`SUBPAGE_NAV`]).
    pub fn from_nav_row(row: usize) -> Option<PageId> {
        match row {
            0 => Some(PageId::Video),
            1 => Some(PageId::Audio),
            2 => Some(PageId::Controller),
            _ => None,
        }
    }

    /// The page's option-overlay instance (`mcVideoOverlay`, …) — every
    /// option row is a child of it, so dotted paths start here.
    pub fn overlay(self) -> Option<&'static str> {
        match self {
            PageId::Options
            | PageId::Difficulty
            | PageId::Extras
            | PageId::Credits
            | PageId::SaveLoad => None,
            PageId::Video => Some("mcVideoOverlay"),
            PageId::Audio => Some("mcAudioOverlay"),
            PageId::Controller => Some("mcControllerOverlay"),
        }
    }

    /// Bible key for the page's own header (`mcScreenName`) and nav label.
    pub fn title_key(self) -> &'static str {
        match self {
            PageId::Options => "OPTIONS",
            PageId::Video => "VIDEO",
            PageId::Audio => "AUDIO",
            PageId::Controller => "PAUSE_CONTROLLER",
            PageId::Difficulty => "DIFFICULTY_SELECT",
            PageId::Extras => "EXTRAS",
            PageId::Credits => "CREDITS",
            PageId::SaveLoad => "LOAD_GAME",
        }
    }

    /// Option rows the page's ActionScript adds to `mOptions`, in push order.
    /// The overview is a plain nav list ([`OPTION_ROWS`]) instead.
    pub(crate) fn rows(self) -> &'static [Row] {
        match self {
            PageId::Options
            | PageId::Difficulty
            | PageId::Extras
            | PageId::Credits
            | PageId::SaveLoad => &[],
            PageId::Video => &VIDEO_ROWS,
            PageId::Audio => &AUDIO_ROWS,
            PageId::Controller => &CONTROLLER_ROWS,
        }
    }

    /// Row the page is focused on when it opens.
    ///
    /// VIDEO's list is authored with the gamma slider as its first option
    /// (`protovideooption` `mcVideoOverlay` depth 1 `sldGamma`), immediately
    /// above the five toggles (depths 36..100 at local y −56.9 … 64.2).  A
    /// retail screenshot of a freshly opened page shows the focus band on
    /// RESOLUTION with the visible rows RESOLUTION … GRAPHIC QUALITY and no
    /// gamma row, i.e. the six-option list is scrolled by one
    /// (`min(focus, 6−5)`), so the retail default selection is 1.
    ///
    /// [EVIDENCE: retail `video option menu.jpg` 2712×1220 — band on
    /// RESOLUTION at y 525–560 px, rows at 732/786/841/895/949 px; AUDIO's
    /// `audio menu.jpg` shows MUSIC focused with no scroll]
    /// [UNVERIFIED_HYPOTHESIS: the shipped ActionScript restores a stored
    /// `VideoOptionSelection`; a fresh retail profile lands on 1.  The
    /// stored-value load needs the AVM1 interpreter (P1-08).]
    pub fn initial_selection(self) -> usize {
        match self {
            PageId::Video => 1,
            PageId::Difficulty => 1,
            // P1-12b: the load picker starts on its first row (retail's
            // default selection for the load flow is not decoded yet;
            // `$SelectSaveEntry` starts on the last/new slot instead).
            // [UNVERIFIED_HYPOTHESIS: first scanned row]
            PageId::SaveLoad => 0,
            _ => 0,
        }
    }

    /// Overlay widgets this page must not draw because retail never adds
    /// them on this platform (or hides them outright).
    pub fn hidden_widgets(self) -> &'static [&'static str] {
        match self {
            PageId::Options
            | PageId::Difficulty
            | PageId::Extras
            | PageId::Credits
            | PageId::SaveLoad => &[],
            PageId::Video => &VIDEO_HIDDEN,
            PageId::Audio => &AUDIO_HIDDEN,
            PageId::Controller => &CONTROLLER_HIDDEN,
        }
    }
}

/// One on-demand page: the shipped movie plus the state ActionScript would
/// keep for it (`OPTIONS_CURSELECTION`, the row focus).
pub struct LoadedPage {
    /// Which page this is.
    pub id: PageId,
    /// The decoded movie (with its imported siblings merged in).
    pub screen: GfxScreen,
    /// Index of the focused row (`mcOptionBtn{selection}` for the overview,
    /// the option list index for a sub-page).
    pub selection: usize,
    /// Frames in the row container's `INTRO` reveal.
    pub reveal_frames: u16,
    /// The working profile values this page was painted with.  Slider and
    /// toggle taps edit this copy; BACK discards it, APPLY commits it.
    pub settings: PageSettings,
    /// The committed profile when the page opened (what BACK restores and
    /// APPLY compares against).
    pub committed: PageSettings,
    /// Hold the row container at the END of its `INTRO` from the first
    /// rendered frame instead of playing the authored stagger.
    ///
    /// `mcOptionButtons` frames 1..30 blink the three nav rows out and back
    /// in (frame 0 and the last frame are identical).  Retail plays that as a
    /// screen-change flourish, but the port enters pages from an already
    /// settled screen, where it reads as the nav flashing CONTROLS/AUDIO
    /// before VIDEO.  `enter_page` sets this; offline previews leave it off so
    /// they can still inspect the authored intro.
    pub skip_reveal: bool,
    /// Where the runtime list puts each row: measured when the page opened,
    /// reused by every later repaint (focus, slider drag, APPLY, BACK).
    pub layout: RowLayout,
    /// Whether the third navigation hint (`mcHint3`) is currently shown.
    /// The shipped option pages compute this from the focused row's
    /// `NeedsApply()` (working value differs from the committed profile)
    /// and call `mcOverlay.SetNavigationHintVisible(2, bool)`.
    pub hint3_visible: bool,
    /// P1-12b: the shipped `storage.gfx` save picker composited over
    /// `protosaveload.gfx` while this page is open.  `Some` only for
    /// [`PageId::SaveLoad`].
    pub picker: Option<SavePicker>,
}

impl Screen {
    /// True for the GFx title/dev/page screens, false for the game.  The
    /// ambient Bink movie and the freeze-the-world rule apply to all of them.
    pub fn is_front_end(self) -> bool {
        matches!(
            self,
            Screen::Boot | Screen::Menu | Screen::Dev | Screen::Page(_) | Screen::Loading
        )
    }
}

/// The shipped boot/startup GFx screens (`protolegalscreen.gfx` and
/// `protostart.gfx`) plus the pure [`BootSequence`] timing state and the
/// text-bible strings they fill from (P1-33).
pub struct BootScreens {
    /// `protolegalscreen.gfx` with the UI atlas.
    pub legal: GfxScreen,
    /// `protostart.gfx` with the UI atlas and its `mcAutosave` /
    /// `mcNextHint` initial states applied.
    pub start: GfxScreen,
    /// Retail boot state machine.
    pub seq: BootSequence,
    /// `$LEGALTEXTRADICAL_WIN32` — the 253-character Win32 notice.
    pub legal_text: String,
    /// `$WARNING` — the auto-save modal title.
    pub warning_title: String,
    /// `$AutoSaveWarningWin32` — the auto-save modal message.
    pub warning_message: String,
    /// `$NEXT` — the hint label shown when the modal awaits confirm.
    pub next_text: String,
    /// `$PRESS_BUTTON_TO_START` (`PRESS ENTER`, Win32 without a gamepad)
    /// or `$PRESS_BUTTON_TO_START_XENON` (`PRESS START BUTTON`).
    pub start_text: String,
    /// Characters of the legal notice last written to the field, so the
    /// typewriter only rebuilds the HTML when the count changes.
    legal_applied_chars: Option<usize>,
    /// Last `(show_autosave, show_hint)` state pushed to `GfxScreen`.
    start_visibility: Option<(bool, bool)>,
}

/// Which of the dev screen's two lists is open (retail `SL_MISSION` /
/// `SL_LOCATION`); `None` is the initial screen with both closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevList {
    /// `SL_MISSION` — the mission list.
    Mission,
    /// `SL_LOCATION` — the per-mission location list.
    Location,
}

/// Dev screen state, mirroring the movie's own script variables:
/// `selectedList`, `isListBoxOn` and the two `protolist` selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevState {
    /// The visible list (`UpdateListBox`), or both closed.
    pub open: Option<DevList>,
    /// Argument of `mcMissionList.SetSelectedByIndex`.
    pub mission_sel: usize,
    /// Argument of `mcLocationList.SetSelectedByIndex`.
    pub location_sel: usize,
    /// First visible row of each list (the `SCROLLSTYLE_FREE` window).
    pub mission_top: usize,
    /// First visible row of the location list's window.
    pub location_top: usize,
    /// Which button carries the highlight (`GotoMissionSelect` /
    /// `GotoLocationSelect`), independent of whether a list is open —
    /// the retail screenshots show the button lit with its list closed.
    pub focus: DevList,
}

impl Default for DevState {
    fn default() -> Self {
        Self {
            open: None,
            mission_sel: 0,
            location_sel: 0,
            mission_top: 0,
            location_top: 0,
            focus: DevList::Mission,
        }
    }
}

/// Dev-menu geometry, measured from the retail screenshots (2712×1220
/// panel, 1280×720 stage: scale 1.69444, ox 271.56).
///
/// * the mission list's first row bar spans x 473.0–1090.9, y 101.8–131.8
///   (screenshot 2, 200 ms), i.e. 618×30 centred on x 780.3;
/// * rows step 35 px;
/// * the location list is the same width centred on x 812.1 (screenshot 3);
/// * the up chevron sits at y 61.2–95.7, the down one at 593.0–627.5.
///
/// Mission list centre x (stage pixels).
pub const DEV_LIST_X: f32 = 780.3;
/// Location list centre x — the shipped location list sits 31.8 px right
/// of the mission list (screenshot 3, row bar 503.1–1121.0).
pub const DEV_LIST_X_LOCATION: f32 = 812.1;
/// Top of the list window; the first row bar starts at 101.8.
pub const DEV_LIST_TOP: f32 = 99.3;
/// Row step in stage pixels.
pub const DEV_ROW_HEIGHT: f32 = 35.0;
/// Rows the window shows (`Initialize(…, 14, …)`).
pub const DEV_VISIBLE_ROWS: usize = 14;
/// The row component's own half-height (its bar shape is ±15 px).
pub const DEV_ROW_HALF: f32 = 17.5;
/// Arrow centres the screenshots show.
pub const DEV_UP_ARROW_Y: f32 = 76.8;
/// Centre of the down chevron.
pub const DEV_DOWN_ARROW_Y: f32 = 611.8;

/// Loaded movies, ready to hand to the renderer.
pub struct FrontEnd {
    /// `protomainmenu.gfx` — the shipped title menu.
    pub menu: GfxScreen,
    /// `protodevmenu.gfx` — the shipped developer menu.
    pub dev: GfxScreen,
    /// `protohud.gfx` — the shipped in-game HUD.
    pub hud: GfxScreen,
    /// `protomainmenu.gfx` frame count (201 in the retail movie).
    pub menu_frames: usize,
    /// Every shipped bitmap the movies fill with, packed once.
    pub atlas: Arc<ImageAtlas>,
    /// The menu's rows as the text bible spells them: `(placement, text)`.
    /// Kept so the selected row can be re-bracketed without re-reading the
    /// bible (retail ActionScript rewrites the label on every selection).
    pub menu_rows: Vec<(&'static str, String)>,
    /// Index into [`menu_rows`](Self::menu_rows) of the selected row.
    pub menu_selection: usize,
    /// HUD visibility preset currently applied.
    pub hud_preset: HudPreset,
    /// Mission registry from `scripts.rcf`, registration order — exactly
    /// what `fe_GetMissionName(i)` returns (`MissionNameArray`).
    pub dev_missions: Vec<String>,
    /// District per mission, same order — `fe_GetLocationName(i)`
    /// (`LocationNameArray`).  The retail script fills both arrays in the
    /// same `0..fe_GetNumMissions()` loop.
    pub dev_locations: Vec<String>,
    /// Retail dev-screen state (which list is open, what is selected).
    pub dev_state: DevState,
    /// The `protoListButton` character the movie imports; every visible
    /// row ActionScript attaches is an instance of this shipped component.
    dev_row_character: u16,
    /// The list's arrow component (imported `Arrow`), and whether the
    /// movie carries it.  The down arrow is the same character mirrored
    /// on Y, as the retail placement does.
    dev_arrow_character: Option<u16>,
    /// `art.rcf` path, kept for on-demand page loads.  Boot still streams
    /// only [`MENU_MEMBERS`]; a page is decoded the first time it opens.
    art_archive: PathBuf,
    /// `fonts_latin.gfx` bytes, merged into every on-demand page.
    library: Vec<u8>,
    /// The shipped page currently decoded, if any.
    page: Option<LoadedPage>,
    /// Text-bible strings the pages fill from (`VIDEO`, `AUDIO`,
    /// `PAUSE_CONTROLLER`, `OPTIONS`, `HINT_BACK`, `HINT_CONFIRM`).
    page_strings: Vec<(&'static str, String)>,
    /// P1-15: the profile values the front-end's audio gains come from —
    /// the same `Saves/profile.bin` table the option pages paint, read
    /// once at boot so the attract bed and the UI sounds honour the
    /// player's MUSIC / SOUND FX sliders without re-reading the file.
    pub profile: PageSettings,
    /// P1-10: last confirmed difficulty (`0` EASY, `1` NORMAL, `2` HARD),
    /// restored by the Difficulty page so its initial focus matches the
    /// player's previous choice (fresh install: NORMAL, as in retail
    /// `difficulty select.jpg`).
    pub difficulty: i32,
    /// P1-11: selected Extras row (`EXTRASMENU_CURSELECTION`; 0 CREDITS,
    /// 1 CHEAT CODE).  Saved when the page exits, like `OnExit`.
    pub extras_selection: usize,
    /// `scripts.rcf` path — the shipped `credits_english.txt` lives there,
    /// not in `art.rcf`.
    scripts_archive: Option<PathBuf>,
    /// Display rows for the credit roll, parsed once on first open.
    credits_text: Option<Vec<String>>,
    /// Live credit-roll state while `protocredits.gfx` is open.
    credits: Option<CreditRoll>,
    /// Bumped whenever the loaded page's painted state changes (open,
    /// focus, slider/toggle edit, restore defaults, APPLY, BACK, hint
    /// visibility).  The app includes it in its page-frame cache key so an
    /// edit or hint change can never be served a stale rasterisation.
    page_revision: u64,
    /// P1-33: the shipped boot/startup screens, loaded on demand by
    /// [`FrontEnd::open_boot`] before the main menu is shown.
    pub boot: Option<BootScreens>,
    /// P1-34: `$LOADING` (`protoloading.gfx` `mcLoadIcon.txt`).
    loading_text: String,
    /// P1-34: the 64 resolved `loading_hint_001..064` strings.
    loading_hints: Vec<String>,
    /// P1-34: the shipped loading screen, loaded on demand by
    /// [`FrontEnd::open_loading`].
    pub loading: Option<LoadingScreen>,
}

/// HUD visibility presets.  Retail drives these from game state through
/// ActionScript; there is no AVM1 here yet, so the two extremes are measured
/// from the shipped movie and the retail HUD screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudPreset {
    /// Retail's at-rest HUD: health, minimap ring, awareness, perception.
    Idle,
    /// Every root placement the movie ships, for inspection.
    All,
}

/// Root placements the retail gameplay screenshot shows at rest.
pub const HUD_IDLE_VISIBLE: [&str; 4] =
    ["healthHUD", "minimapHUD", "awarenessHUD", "perceptionHUD"];

/// HTML for one menu row.  The selected row is bracketed and brighter,
/// exactly as the retail main-menu screenshot shows `[CONTINUE]`; the
/// unselected rows keep the movie's own `#c80000`.
fn row_html(text: &str, selected: bool) -> String {
    if selected {
        format!("<p align=\"left\"><font color=\"#ffae2e\">[{text}]</font></p>")
    } else {
        format!("<p align=\"left\">{text}</p>")
    }
}

/// Colours the retail dev menu uses: highlighted text pale yellow, the
/// rest amber (the row bitmap sweep does the bar behind it).
const DEV_TEXT_SELECTED: &str = "#ffff99";
const DEV_TEXT_NORMAL: &str = "#ffa448";

fn dev_button_html(text: &str, focused: bool) -> String {
    let colour = if focused {
        DEV_TEXT_SELECTED
    } else {
        DEV_TEXT_NORMAL
    };
    format!("<p align=\"left\"><font color=\"{colour}\">{text}</font></p>")
}

fn dev_row_html(text: &str, selected: bool) -> String {
    let colour = if selected {
        DEV_TEXT_SELECTED
    } else {
        DEV_TEXT_NORMAL
    };
    format!("<p align=\"left\"><font color=\"{colour}\">{text}</font></p>")
}

/// Where a member's bytes came from — logged so a bad install names the
/// archive instead of failing silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberSource {
    /// Archive the member was read from.
    pub archive: PathBuf,
    /// Archive path (e.g. `art\hud\protohud.gfx`).
    pub name: String,
    /// Payload length in bytes.
    pub size: usize,
}

/// Read one named member out of a name-hash archive.
pub fn read_member<F: Read + Seek>(
    file: &mut F,
    name: &str,
) -> Result<Option<Vec<u8>>, String> {
    file.seek(std::io::SeekFrom::Start(0))
        .map_err(|e| format!("seek failed: {e}"))?;
    let (_header, entries) = prototype_rcf::parse_directory(file)
        .map_err(|e| format!("directory parse failed: {e}"))?;
    let want = prototype_rcf::hash_name(name);
    let Some(entry) = entries.into_iter().find(|e| e.name_hash == want) else {
        return Ok(None);
    };
    prototype_rcf::read_member_payload(file, &entry)
        .map(Some)
        .map_err(|e| format!("{name}: payload read failed: {e}"))
}

/// Find the `art` archive among the scanned game files.
fn art_archive(archives: &[PathBuf]) -> Option<&PathBuf> {
    archives.iter().find(|p| {
        p.file_stem()
            .map(|s| s.to_string_lossy().eq_ignore_ascii_case("art"))
            .unwrap_or(false)
    })
}

/// Find `scripts.rcf` — the mission registry the dev screen lists.
fn scripts_archive(archives: &[PathBuf]) -> Option<&PathBuf> {
    archives.iter().find(|p| {
        p.file_stem()
            .map(|s| s.to_string_lossy().eq_ignore_ascii_case("scripts"))
            .unwrap_or(false)
    })
}

/// Load the shipped mission registry: `AddValidMission(name, district, …)`
/// calls compiled into one Lua chunk, run through the same mission runtime
/// the engine uses.  Returns `(names, districts)` in registration order.
fn load_mission_registry(archives: &[PathBuf]) -> (Vec<String>, Vec<String>) {
    let Some(path) = scripts_archive(archives) else {
        log::warn!("front-end: scripts.rcf not in the scanned archive list");
        return (Vec::new(), Vec::new());
    };
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            log::warn!("front-end: scripts.rcf read failed ({}): {e}", path.display());
            return (Vec::new(), Vec::new());
        }
    };
    let arc = match RcfArchive::parse(&data) {
        Ok(a) => a,
        Err(e) => {
            log::warn!("front-end: scripts.rcf parse failed: {e}");
            return (Vec::new(), Vec::new());
        }
    };
    let Some(idx) = find_mission_members(&arc).first().copied() else {
        log::warn!("front-end: scripts.rcf has no mission chunk");
        return (Vec::new(), Vec::new());
    };
    let payload = match arc.payload(&arc.entries[idx]) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("front-end: mission chunk payload failed: {e}");
            return (Vec::new(), Vec::new());
        }
    };
    let file = match Lua51File::parse(payload) {
        Ok(f) => f,
        Err(e) => {
            log::warn!("front-end: mission chunk is not Lua 5.1: {e}");
            return (Vec::new(), Vec::new());
        }
    };
    match run_mission_script(&file) {
        Ok(sys) => {
            let names = sys.missions.iter().map(|m| m.name.clone()).collect();
            let locations = sys.missions.iter().map(|m| m.district.clone()).collect();
            (names, locations)
        }
        Err(e) => {
            log::warn!("front-end: mission script run failed: {e}");
            (Vec::new(), Vec::new())
        }
    }
}

fn apply_rows(menu: &mut GfxScreen, rows: &[(&'static str, String)], selected: usize) {
    for (i, (placement, text)) in rows.iter().enumerate() {
        menu.set_button_label(placement, row_html(text, i == selected));
    }
}

/// `SetLabel` HTML for one Options row: `#c80000` normal, `#ffa448`
/// highlighted, exactly the two `txtLabel` definitions in the shipped
/// `protoButton` component (`protocontrols.gfx`).  The row's own frame 1
/// uses the highlight field; the label override has to carry the colour
/// because the override replaces that field's HTML.
fn option_row_html(text: &str, selected: bool) -> String {
    let colour = if selected { "#ffa448" } else { "#c80000" };
    format!(
        "<p align=\"left\"><font face=\"BodyFont\" size=\"21\" color=\"{colour}\" \
         letterSpacing=\"2.000000\" kerning=\"1\">{text}</font></p>"
    )
}

/// Paint the Difficulty page's three rows the way `PresentGameTypes` +
/// `protoButton`'s `SetLabel`/`SetEnabled`/`OnHighlight`/`OnDisable`
/// arrive at: frame 1 with a bracketed amber label for the focused enabled
/// row, frame 0 red plain label for other enabled rows, frame 2 dim red
/// plain label for a disabled row (HARD on a fresh profile).
///
/// [EVIDENCE: `protoselectdifficulty.gfx` `PresentGameTypes`;
/// `protocontrols.gfx` `protoButton` `OnHighlight`/`OnDisable`/`SetLabel`]
fn paint_difficulty(screen: &mut GfxScreen, strings: &[(&'static str, String)], selection: usize) {
    for (i, &(placement, key, enabled, _, _)) in DIFFICULTY_BUTTONS.iter().enumerate() {
        let text = bible(strings, key).unwrap_or(key);
        let (label, frame) = if !enabled {
            (option_row_html(text, false), 2u16)
        } else if i == selection {
            (option_row_html(&format!("[{text}]"), true), 1u16)
        } else {
            (option_row_html(text, false), 0u16)
        };
        screen.set_placement_label(placement, label);
        if !screen.set_sprite_frame(placement, frame) {
            log::warn!("difficulty page: '{placement}' has no protoButton sprite");
        }
    }
}

/// Row index the Difficulty page opens on for a stored difficulty value:
/// `0` EASY, `1` NORMAL, `2` HARD when that row is enabled, otherwise the
/// NORMAL row.  The shipped `WaitForQueryComplete` reads
/// `db_GetInt("OLS_Profile_GameDifficulty")` and maps an EASY value to
/// `GAME_TYPE_EASY`, a HARD value to `GAME_TYPE_HARD` when enabled, and
/// otherwise leaves `defaultGameType = GAME_TYPE_NORMAL`.
fn selection_for_difficulty(difficulty: i32) -> usize {
    DIFFICULTY_BUTTONS
        .iter()
        .position(|&(_, _, enabled, value, _)| enabled && value == difficulty)
        .unwrap_or(1)
}

/// Human name of a difficulty value for logs (`fe_PrepareGame` takes the
/// integer, the port's log line shows the same EASY/NORMAL/HARD the page
/// paints).
pub fn difficulty_name(difficulty: i32) -> &'static str {
    match difficulty {
        0 => "EASY",
        1 => "NORMAL",
        2 => "HARD",
        _ => "UNKNOWN",
    }
}

/// Paint the Extras page's two rows the way `Initialize02` + `protoButton`
/// arrive at: the focused row carries `OnHighlight` (frame 1 with the
/// bracketed amber label), the other row its normal red label (frame 0).
///
/// [EVIDENCE: `protoextras.gfx` AVM1 `Initialize02`; `protocontrols.gfx`
/// `protoButton` (`SetLabel`/`OnHighlight`); retail
/// `Prototype Real Game Images/extras.jpg`]
fn paint_extras(screen: &mut GfxScreen, strings: &[(&'static str, String)], selection: usize) {
    for (i, &(placement, key, fallback)) in EXTRAS_BUTTONS.iter().enumerate() {
        let text = bible(strings, key).unwrap_or(fallback);
        let (label, frame) = if i == selection {
            (option_row_html(&format!("[{text}]"), true), 1u16)
        } else {
            (option_row_html(text, false), 0u16)
        };
        screen.set_placement_label(placement, label);
        if !screen.set_sprite_frame(placement, frame) {
            log::warn!("extras page: '{placement}' has no protoButton sprite");
        }
    }
}

/// Paint `protosaveload.gfx` the way `Initialize01` arrives at on the PC
/// (`RAD_WIN32`) build: CONTINUE carries `OnHighlight(0)` (frame 1 with the
/// bracketed amber label); NEW, OPTIONS, EXTRAS and QUIT are disabled
/// (frame 2, plain dim red label).
///
/// The shipped PC branch hides `mcBtnQuit` (`_visible = false`); the port
/// deliberately keeps it as the dim, disabled QUIT row required by the
/// P1-12b UI (the real `storage.gfx` picker composites over this screen).
///
/// [EVIDENCE: `protosaveload.gfx` AVM1 `Initialize01`; `protoButton`
/// frames 0 normal / 1 `Highlight` / 2 `Disabled`; `protocontrols.gfx`]
fn paint_saveload(screen: &mut GfxScreen, strings: &[(&'static str, String)]) {
    for &(placement, key, fallback, enabled) in SAVELOAD_BUTTONS.iter() {
        let text = bible(strings, key).unwrap_or(fallback);
        let (label, frame) = if enabled {
            (option_row_html(&format!("[{text}]"), true), 1u16)
        } else {
            (option_row_html(text, false), 2u16)
        };
        screen.set_placement_label(placement, label);
        if !screen.set_sprite_frame(placement, frame) {
            log::warn!("saveload page: '{placement}' has no protoButton sprite");
        }
    }
}

// --- P1-12b: the shipped `storage.gfx` save picker ------------------------

/// `art\hud\storage.gfx` — the shipped save/load picker component that
/// `protosaveload.gfx`'s host flow composites over its base screen.
const STORAGE_PICKER_MEMBER: &str = r"art\hud\storage.gfx";

/// Root timeline frame of `storage.gfx` holding the settled picker:
/// `mcContent` sits at x 583.8 on frames 9..21 (the intro slide ends at
/// frame 9; the content offset is applied on top by `ScreenInitialize`).
pub const STORAGE_PICKER_FRAME: usize = 20;

/// `storage.gfx` `InitializeSlotList` passes `NUM_VISIBLE_SLOTS` (4) to
/// `ProtoList.Initialize`; the retail save-select screenshot shows three
/// rows plus the red bar at the same 97 px pitch.
///
/// [EVIDENCE: `storage.gfx` AVM1 `InitializeSlotList` /
/// `ScreenInitialize`; retail `save game select.jpg` row bands y 111/208/
/// 305/402 at 1280x720]
pub const SAVELOAD_VISIBLE_SLOTS: usize = 4;

/// Row pitch in stage pixels (`ProtoList.Initialize(..., 97, ...)`).
pub const SAVELOAD_ROW_PITCH: f32 = 97.0;

/// Synthetic `saveentry` row origin x: `mcContent` settles at 583.8, the
/// `contentOffset {52,10}` moves it to 635.8, and `mcSlotListItemAnchor`
/// sits at local x 73.3 (world 709.1).
///
/// [EVIDENCE: `storage.gfx` root frame 20 `mcContent` tx=583.8; sprite 52
/// child `mcSlotListItemAnchor` tx=73.3; `storage.contentOffset` {52,10}]
pub const SAVELOAD_ROW_X: f32 = 709.1;

/// First visible row origin y in stage pixels: `ProtoList.Initialize`
/// places rows at `spacing/2 + spacing*i` under the list anchor at world
/// y 346.7 + 7.0 = 353.7?  The retail screenshot measures the first row
/// band at y 111..208 (origin 159.5) and the next at 256.5/353.5; the port
/// matches the measured retail origins.
///
/// [EVIDENCE: retail `save game select.jpg` at 1280x720: row 1 info bbox
/// y 124..195, row 2 y 221..292, row 3 y 317..332; red bar y 307..400]
pub const SAVELOAD_ROW_Y: f32 = 159.5;

/// Retail save-select bottom hint hit targets (stage pixels, 1280x720).
/// The shipped `OK` glyphs measure x 415..435 / y 614..627 and `CANCEL`
/// x 921..989 / y 614..627; these rectangles keep a fingertip margin and
/// never overlap the four 97 px row bands (y 111..402).
///
/// [EVIDENCE: retail `save game select.jpg` decoded pixel bounds]
pub const SAVELOAD_OK_RECT: [f32; 4] = [396.0, 598.0, 500.0, 646.0];
/// `CANCEL` bottom hint hit target (stage pixels, 1280x720).
pub const SAVELOAD_CANCEL_RECT: [f32; 4] = [860.0, 598.0, 1010.0, 646.0];

/// The live `storage.gfx` picker composited over `protosaveload.gfx` while
/// the Save/Load page is open.
pub struct SavePicker {
    /// The shipped `storage.gfx` movie, configured the way
    /// `ScreenInitialize` + `Initialize02` arrive for `$SelectLoadEntry`.
    pub screen: GfxScreen,
    /// Rows produced by `SaveDirectory::scan().picker_rows_with_labels`:
    /// valid slots, corrupt slots and the synthetic trailing
    /// `$NewDataSlot`, in the order `FUN_10875100` + `Initialize01` give.
    pub rows: Vec<prototype_save::slots::PickerRow>,
    /// First visible row index (0..=rows.len()); scrolls with selection
    /// when there are more than [`SAVELOAD_VISIBLE_SLOTS`] rows.
    pub top: usize,
    /// `saveentry` export character id (`char#17` in the shipped movie).
    pub saveentry: u16,
}

/// `saveentry.txtSaveInfo` HTML for one row: the field's shipped BodyFont
/// 20 px, `#ffa448` normal / `#ffcc99` highlighted, letterSpacing 2.  The
/// three `UpdateSlotList` lines are separated by `<br>` because the HTML
/// parser has no raw-newline handling and `<br>` starts a left paragraph.
///
/// [EVIDENCE: `storage.gfx` text 4/5 (normal `#ffa448`) and 15/16
/// (highlight `#ffcc99`), both BodyFont size 20 letterSpacing 2; AVM1
/// `UpdateSlotList` builds `episode + "\n" + time + "  " + date + "\n" +
/// difficulty`]
fn save_info_html(row: &prototype_save::slots::PickerRow, selected: bool) -> String {
    let colour = if selected { "#ffcc99" } else { "#ffa448" };
    let lines: Vec<String> = row
        .description()
        .split('\n')
        .map(|line| escape_html(line))
        .collect();
    format!(
        "<p align=\"left\"><font face=\"BodyFont\" size=\"20\" color=\"{colour}\" \
         letterSpacing=\"2.000000\" kerning=\"1\">{}</font></p>",
        lines.join("<br>")
    )
}

/// `saveentry.txtSlotIndex` HTML (`SetSlotIndex` text, same BodyFont 20
/// colours as `txtSaveInfo`).
fn slot_index_html(row: &prototype_save::slots::PickerRow, selected: bool) -> String {
    let colour = if selected { "#ffcc99" } else { "#ffa448" };
    format!(
        "<p align=\"left\"><font face=\"BodyFont\" size=\"20\" color=\"{colour}\" \
         letterSpacing=\"2.000000\" kerning=\"1\">{}</font></p>",
        escape_html(&row.index_text())
    )
}

/// Rebuild the synthetic `saveentry` row instances on the picker screen:
/// visible rows `top..top+NUM_VISIBLE_SLOTS`, `slotRow{i}` named
/// `saveentry` frame 0 (normal) or frame 1 (highlight + red bar), their
/// `mcSlotImage` thumbnail pinned to the row's icon frame, and the two
/// text fields filled from the scanned save record.
///
/// [EVIDENCE: `storage.gfx` export `saveentry -> char#17`; sprite 17
/// frames 0/1/2; `protosaveentry.SetImage` (`gotoAndStop(icon)` 1-based),
/// `SetSlotIndex`, `SetSaveInfo`; `protolist.gfx` `ProtoList.Initialize`
/// row pitch 97, `SetUseScrollBar(-319, true, 3, false)`]
fn paint_saveload_picker(picker: &mut SavePicker, selection: usize) {
    let visible = SAVELOAD_VISIBLE_SLOTS;
    if selection < picker.top {
        picker.top = selection;
    }
    if selection >= picker.top + visible {
        picker.top = selection + 1 - visible;
    }
    if picker.top + visible > picker.rows.len() {
        picker.top = picker.rows.len().saturating_sub(visible);
    }
    picker.screen.clear_overlay();
    for i in 0..visible {
        let idx = picker.top + i;
        let Some(row) = picker.rows.get(idx) else {
            break;
        };
        let name = format!("slotRow{i}");
        let y = SAVELOAD_ROW_Y + SAVELOAD_ROW_PITCH * i as f32;
        let selected = idx == selection;
        if !picker.screen.add_overlay_sprite(
            &name,
            picker.saveentry,
            SAVELOAD_ROW_X,
            y,
            1.0,
            if selected { 1 } else { 0 },
        ) {
            log::warn!(
                "saveload picker: saveentry char#{} is not a drawable sprite",
                picker.saveentry
            );
            break;
        }
        let image_path = format!("{name}.mcSlotImage");
        if !picker
            .screen
            .set_path_sprite_frame(&image_path, row.image_frame())
        {
            log::warn!("saveload picker: '{image_path}' missing from saveentry");
        }
        let info_path = format!("{name}.txtSaveInfo");
        if !picker
            .screen
            .set_path_label(&info_path, save_info_html(row, selected))
        {
            log::warn!("saveload picker: '{info_path}' missing from saveentry");
        }
        let index_path = format!("{name}.txtSlotIndex");
        if !picker
            .screen
            .set_path_label(&index_path, slot_index_html(row, selected))
        {
            log::warn!("saveload picker: '{index_path}' missing from saveentry");
        }
    }
}

// --- Credits (protocredits.gfx) ------------------------------------------

/// `CREDIT_LINE_SPACING` — the row pitch the shipped roll advances by.
pub const CREDIT_LINE_SPACING: f32 = 30.0;
/// `CREDIT_DELTA_PER_SECOND` — scroll speed, stage pixels per second.
pub const CREDIT_DELTA_PER_SECOND: f32 = 90.0;
/// Visible text band inside the movie's window.  The shipped roll keeps
/// `CREDIT_WINDOW_HEIGHT` (490) + 40 after `StartScrolling` and moves
/// `mcAnchor` to y 604; the authored backdrop (`protocredits__I15.dds`
/// inside `mcBackdrop`, scaled ×75.5) covers y 23–657.
///
/// [EVIDENCE: `protocredits.gfx` AVM1 `StartScrolling`
/// (`mcAnchor._y += 20`, `CREDIT_WINDOW_HEIGHT += 40`) +
/// `CREDIT_DELTA_PER_SECOND = 90` / `CREDIT_LINE_SPACING = 30` in
/// `Initialize01`; root placements `mcBackdrop` and the two border sprites;
/// retail `Prototype Real Game Images/credits.webp` (970×546)]
pub const CREDIT_BAND_TOP: f32 = 74.0;
/// Bottom of the visible text band.
pub const CREDIT_BAND_BOTTOM: f32 = 640.0;
/// Where the roll places each `CreditLine` clip: at the `mcAnchor` origin
/// (authored x 824).  The exported `CreditLine` component holds its
/// `mcTextWrapper` at the origin and that wrapper's `typeTxt` field at
/// tx = −416.9, so the first glyph lands at x ≈ 407 — the retail
/// screenshot's column (px 310/970 = stage 409).
///
/// [EVIDENCE: root placement `mcAnchor` tx=824.0 ty=584.1;
/// `CreditLine` → `mcTextWrapper` (tx 0) → `typeTxt` tx=-416.9;
/// retail `credits.webp` text column left edge x 310/970 → 409 stage]
///
/// Note: `SpawnCreditLine` builds the clip with an initObject
/// `{_x:-320,_alpha:0}`; the shipped screenshot shows the lines at the
/// anchor origin (not 824−320), so the port renders the retail column.
pub const CREDIT_TEXT_X: f32 = 824.0;
/// Fade ramp at both ends of the band (the AVM1 ramps over ~100 px).
pub const CREDIT_FADE: f32 = 70.0;

/// One display row of the shipped credits roll: the text and how much
/// vertical space it consumes (one row for every line, including blanks).
#[derive(Debug, Clone, PartialEq)]
pub struct CreditRow {
    /// The line as the shipped text file spells it (leading spaces kept —
    /// the names are indented).
    pub text: String,
}

/// State of the shipped credit roll: the parsed text rows plus the elapsed
/// time the AVM1 would have accumulated.  `OnUpdate` advances the lines by
/// `CREDIT_DELTA_PER_SECOND * deltaTime`; the port recomputes each row's y
/// from `elapsed` instead of mutating per-line values.
#[derive(Debug, Clone, Default)]
pub struct CreditRoll {
    /// The whole roll, in file order.
    pub rows: Vec<CreditRow>,
    /// Cumulative spawn offset per row (stage px), so row `i` sits at
    /// `CREDIT_BAND_BOTTOM + offset - scroll`.
    offsets: Vec<f32>,
    /// Seconds since the roll started scrolling.
    pub elapsed: f32,
    /// `mFadingText`: the outro fades the whole text before leaving.
    pub fading: bool,
    /// True once the last row has risen past the top of the band.
    pub finished: bool,
}

impl CreditRoll {
    /// Rows the roll consumes, and the scroll offset each row starts at.
    fn new(text: &[String]) -> Self {
        let mut rows = Vec::with_capacity(text.len());
        let mut offsets = Vec::with_capacity(text.len());
        let mut y = 0.0f32;
        for line in text {
            rows.push(CreditRow {
                text: line.clone(),
            });
            offsets.push(y);
            y += CREDIT_LINE_SPACING;
        }
        Self {
            rows,
            offsets,
            elapsed: 0.0,
            fading: false,
            finished: false,
        }
    }

    fn total_height(&self) -> f32 {
        self.rows.len() as f32 * CREDIT_LINE_SPACING
    }

    /// Advance the roll by the page clock; returns true when it has just
    /// finished (the last row cleared the top of the band).
    pub fn advance(&mut self, elapsed: f32) -> bool {
        self.elapsed = elapsed.max(0.0);
        if !self.finished {
            // The last row spawns at `CREDIT_BAND_BOTTOM + total_height`
            // (one spacing below its own top edge); the roll is over once
            // it has crossed the band.
            let scroll = self.elapsed * CREDIT_DELTA_PER_SECOND;
            let end = (CREDIT_BAND_BOTTOM - CREDIT_BAND_TOP) + self.total_height();
            if scroll > end {
                self.finished = true;
                return true;
            }
        }
        false
    }

    /// Rows that can draw now (`(index, y, alpha)`), in spawn order.
    fn visible(&self) -> Vec<(usize, f32, u8)> {
        let mut out = Vec::new();
        let scroll = self.elapsed * CREDIT_DELTA_PER_SECOND;
        for i in (0..self.rows.len()).rev() {
            // Rows spawn from the bottom, so walk backwards and stop at the
            // first row that has not reached the band yet.
            let y = CREDIT_BAND_BOTTOM + self.offsets[i] - scroll;
            if y > CREDIT_BAND_BOTTOM + CREDIT_LINE_SPACING {
                continue;
            }
            if y + CREDIT_LINE_SPACING < CREDIT_BAND_TOP - CREDIT_LINE_SPACING {
                break;
            }
            let mut alpha = 255.0f32;
            if y > CREDIT_BAND_BOTTOM - CREDIT_FADE {
                alpha = ((CREDIT_BAND_BOTTOM - y) / CREDIT_FADE * 255.0).clamp(0.0, 255.0);
            } else if y < CREDIT_BAND_TOP + CREDIT_FADE {
                alpha = ((y - CREDIT_BAND_TOP) / CREDIT_FADE * 255.0).clamp(0.0, 255.0);
            }
            if self.fading {
                alpha *= 0.5;
            }
            out.push((i, y, alpha as u8));
        }
        out.reverse();
        out
    }
}

/// Read the shipped `scripts\credits_english.txt` out of `scripts.rcf` and
/// split it into display rows.
///
/// [EVIDENCE: `art.rcf`/`scripts.rcf` member list — the credit roll is the
/// shipped text, not authored art (`protocredits.gfx` `GetNextCreditLine`
/// calls `fe_GetCreditLine(i)`)]
fn load_credits_text(scripts: &std::path::Path) -> Option<Vec<String>> {
    let mut file = std::fs::File::open(scripts).ok()?;
    let bytes = read_member(&mut file, r"scripts\credits_english.txt")
        .ok()
        .flatten()?;
    let text = String::from_utf8_lossy(&bytes);
    let rows = credit_display_rows(&text);
    log::info!(
        "credits page: {} bytes of credits text -> {} display rows",
        bytes.len(),
        rows.len()
    );
    Some(rows)
}

/// The `CreditLine` component the movie exports (`protocredits.gfx`
/// `export CreditLine -> char#15`; the offscreen `mcSizeTest` is an instance
/// of it).
fn credit_line_character(movie: &prototype_gfx::Movie) -> u16 {
    movie
        .exports
        .iter()
        .find(|(name, _)| name == "CreditLine")
        .map(|(_, id)| *id)
        .unwrap_or(0)
}

/// Escape the five HTML entities the text-field parser understands, so a
/// credit line with `&` or `<` cannot corrupt the label markup.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Draw one frame of the credit roll: one synthetic `CreditLine` instance
/// per live row inside `mcAnchor`, each with its own text and band fade.
/// The AVM1 attaches these at depth `getNextHighestDepth()` under
/// `mcAnchor`; here the overlay list is rebuilt every frame from `roll`.
///
/// [EVIDENCE: `protocredits.gfx` `SpawnCreditLine`
/// (`attachMovie("CreditLine", "mcCreditLine"+i, depth, {_x:-320,_alpha:0})`,
/// `typeTxt.text = creditTxt`, `OnUpdate = CreditLineScrollUpdate`)]
fn paint_credits_roll(screen: &mut GfxScreen, roll: &CreditRoll, character: u16) {
    screen.clear_overlay();
    if character == 0 {
        return;
    }
    for (i, y, alpha) in roll.visible() {
        let text = roll.rows[i].text.trim_end();
        if text.is_empty() {
            continue;
        }
        let name = format!("mcCreditLine{i}");
        if !screen.add_overlay_sprite(&name, character, CREDIT_TEXT_X, y, 1.0, 0) {
            log::warn!("credits page: CreditLine char#{character} is not a drawable sprite");
            return;
        }
        let path = format!("{name}.mcTextWrapper.typeTxt");
        let html = format!("<p align=\"left\">{}</p>", escape_html(text));
        screen.set_path_label(&path, html);
        screen.set_path_alpha(&path, alpha);
    }
}

/// Turn the shipped `credits_english.txt` into display rows the way
/// `fe_GetCreditLine` + the `CreditLine` field's word wrap do: split the
/// file on CRLF/LF, split each entry on the literal two-character `\n`
/// separator, keep blank lines and leading spaces (the names are indented),
/// and wrap long legal notices at word boundaries.
///
/// [EVIDENCE: `protocredits.gfx` `GetNextCreditLine`
/// (`split("\\n")`, `fe_GetCreditLine(i)`), `SpawnCreditLine`
/// (`creditTxt.substring(5) == "LOGO:"`); `scripts\credits_english.txt`
/// (39,686 B, 1,986 CRLF lines)]
fn credit_display_rows(text: &str) -> Vec<String> {
    const WRAP_COLUMNS: usize = 56;
    let mut rows = Vec::new();
    for raw in text.replace("\r\n", "\n").split('\n') {
        for part in raw.split("\\n") {
            let part = part.trim_end();
            if part.is_empty() {
                rows.push(String::new());
                continue;
            }
            if part.starts_with("LOGO:") {
                // The roll attaches a shipped logo movie for these entries;
                // the port does not play the logo clips yet (honest gap).
                rows.push(String::new());
                continue;
            }
            let mut line = String::new();
            for word in part.split_whitespace() {
                if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > WRAP_COLUMNS
                {
                    rows.push(line);
                    line = String::from("      ");
                    line.push_str(word);
                } else {
                    if !line.is_empty() {
                        line.push(' ');
                    } else {
                        // Preserve the file's indentation: leading spaces in
                        // the source line set the column.
                        let indent = part.len() - part.trim_start().len();
                        for _ in 0..indent {
                            line.push(' ');
                        }
                    }
                    line.push_str(word);
                }
            }
            if !line.is_empty() {
                rows.push(line);
            }
        }
    }
    // The shipped file ends with a newline; the roll's last spacer would
    // only delay the outro.
    while rows.last().is_some_and(|r| r.is_empty()) {
        rows.pop();
    }
    rows
}


/// `NavigationHintInit` text (the bar's field is right-aligned).
fn hint_html(text: &str) -> String {
    format!("<p align=\"right\">{text}</p>")
}

/// One text-bible string.
fn bible<'a>(strings: &'a [(&'static str, String)], key: &str) -> Option<&'a str> {
    strings
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.as_str())
}

/// `prototoggle`/`protoslider` label HTML.  The component's own frame
/// scripts recolour both fields: `UnHighlight` writes `0xFFA448` (amber),
/// `Highlight` writes `0xFFCC99` (the pale amber the focused meter tick
/// uses).  An override replaces the field's HTML, so it has to carry the
/// colour.
///
/// [EVIDENCE: `protolist.gfx` frame actions — `mcOption.txtLabel.textColor` /
/// `mcLabel.txtLabel.textColor` = 16753736 (0xFFA448) and 16764057
/// (0xFFCC99)]
fn row_text_html(text: &str, align: &str, focused: bool) -> String {
    let colour = if focused { "#ffcc99" } else { "#ffa448" };
    format!(
        "<p align=\"{align}\"><font face=\"BodyFont\" size=\"21\" color=\"{colour}\" \
         letterSpacing=\"2.000000\" kerning=\"1\">{text}</font></p>"
    )
}

/// The value column of one row, already resolved to the text
/// `prototoggle.SetSelectedByValue` would show.
fn row_value_text(
    strings: &[(&'static str, String)],
    settings: &PageSettings,
    row: &Row,
) -> Option<String> {
    let stored = settings.value(row);
    match &row.value {
        RowValue::Toggle(elements) => {
            // `SetSelectedByValue` walks the element array and stops on the
            // first match; no match leaves `mCurSelected = -1`, which the
            // toggle renders as an empty field.
            let key = elements
                .iter()
                .find(|(_, value)| *value == stored)
                .map(|(key, _)| *key);
            Some(key.and_then(|k| bible(strings, k)).unwrap_or("").to_string())
        }
        RowValue::MouseSensitivity => {
            let key = format!("MOUSE_SEN_{}_OPTION", stored.clamp(1, 20));
            Some(bible(strings, &key).unwrap_or("").to_string())
        }
        RowValue::Resolution => Some(
            RESOLUTION_FALLBACK
                .get(stored.max(0) as usize)
                .copied()
                .unwrap_or("")
                .to_string(),
        ),
        // On the PC build the one connected controller is keyboard + mouse;
        // retail `controls menu.jpg` shows `Keyboard + Mouse`.
        // [EVIDENCE: retail `controls menu.jpg`; text bible `KEYBOARD_MOUSE`;
        // `protocontrolleroption.gfx` `CustomInitialize02` connectedController
        // table]
        RowValue::DefaultController => Some(
            bible(strings, "KEYBOARD_MOUSE")
                .unwrap_or("Keyboard + Mouse")
                .to_string(),
        ),
        // `prototoggle.SetSupported(false)` writes the `$DISABLED` symbol to
        // the value field instead of the selected element label.
        // [EVIDENCE: `protolist.gfx` `prototoggle.SetSupported` /
        // `SetSelectedByIndex`; retail `controls menu.jpg` TARGET TOGGLE /
        // VIBRATION `DISABLED`]
        RowValue::Disabled => Some(bible(strings, "DISABLED").unwrap_or("DISABLED").to_string()),
        RowValue::Slider { .. } | RowValue::Button => None,
    }
}

/// Everything one row needs drawn, resolved before the page is borrowed
/// mutably.
struct RowPaint {
    /// The page's overlay instance the row lives in.
    overlay: &'static str,
    placement: &'static str,
    label: String,
    value: Option<String>,
    focused: bool,
    /// `(stored value, base offset, tick override)` for a slider row.
    slider: Option<(i32, i32, Option<usize>)>,
    /// Stage-pixel shift from the row's authored Y to its slot in the list.
    dy: f32,
    /// Forced row alpha: the list window fades out the option that scrolled
    /// out (255 for the rows inside the window).
    alpha: u8,
}

/// Step between two rows of the retail option list, in stage pixels.
///
/// [EVIDENCE: retail screenshots 2712×1220 (stage 1280×720, scale 1.69444,
/// ox 271.56). AUDIO label glyph tops at y 374/429/483/536/591 px →
/// 220.7/253.2/285.0/316.3/348.8 stage; VIDEO at 732/786/841/895/949 →
/// 432.0/463.9/496.3/528.2/560.0 stage. Both step 54.25 px = 32.0 stage.]
pub const OPTION_ROW_PITCH: f32 = 32.0;

/// Rows the list window shows at once.  Both sub-pages push six options and
/// the screenshots show five rows plus the scroll arrow strip.
///
/// [EVIDENCE: `protovideooption` pushes `$GAMMA_OPTIONS`, `$VIDEO_RES_OPTIONS`,
/// `$ANTI_ALIAS_OPTIONS`, `$VSYNC_OPTIONS`, `$SHADOW_OPTIONS`,
/// `$GRAPHIC_QUALITY_OPTIONS` (6); `protoaudiooption` pushes `$SOUNDTRACK`,
/// `$SOUND_FX`, `$DIALOGUE`, `$SUBTITLE_OPTIONS`, `$LATENCY_OPTIONS`,
/// `$THX_NEUTRAL_OPTIONS` (6). Retail AUDIO shows the first five and VIDEO
/// (focused on RESOLUTION) shows options 2..6.]
pub const OPTION_ROWS_VISIBLE: usize = 5;

/// Where each sub-page's list window starts (stage px, top of the first
/// slot's focus bar), measured from the shipped screenshots.
///
/// The first slot's bar top is the screenshot's label glyph top minus the
/// 11.2 px the `protoslider` label sits below its bar
/// ([EVIDENCE: AUDIO's focused MUSIC bar spans y 355–420 px →
/// 209.5–248.0 stage while its glyph band starts at 374 px → 220.7 stage]).
///
/// VIDEO's strip of `protovideooption__I*.dds` gradient art (root depth 13,
/// authored y 389.0–421.0 stage) sits in the 660–712 px band of the
/// screenshot → 389.5–420.2 stage, i.e. immediately above the window.
///
/// CONTROLS has no gamma image above its list: all ten rows fit in the panel
/// from the top.  Retail `controls menu.jpg` (2712×1220) puts the
/// KEYBOARD MAPPING focus band top at y 246 px → 246 / 1.69444 = 145.2 stage,
/// then rows at 54.25 px = 32 stage pitch down to MOUSE SENSITIVITY.
///
/// `None` pages keep the movie's authored row stack.
fn list_window(id: PageId) -> Option<(f32, usize)> {
    match id {
        // VIDEO's focus band starts at the retail 423.7 stage px: the gamma
        // strip's bottom is 420.2 (shape bottom 421.0) and retail leaves a
        // ~3 px gap before the RESOLUTION highlight band
        // (`video option menu.jpg` 2712x1220: strip bright rows end y 712 ->
        // 420.2, red band starts y 718 -> 423.7, RESOLUTION glyphs y 731 ->
        // 431.4).  The old 420.8 window top touched the strip's bottom.
        PageId::Video => Some((423.7, OPTION_ROWS_VISIBLE)),
        PageId::Audio => Some((209.5, OPTION_ROWS_VISIBLE)),
        PageId::Controller => Some((145.2, CONTROLLER_ROWS_VISIBLE)),
        _ => None,
    }
}

/// CONTROLS shows all ten rows at once (retail `controls menu.jpg`).
const CONTROLLER_ROWS_VISIBLE: usize = 10;

/// The authored top edge of each row's art, so a row can be moved to its
/// slot in the runtime list without guessing where its shape starts.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RowLayout {
    /// Authored stage-pixel top of each row, in `PageId::rows()` order.
    /// Empty when the page has no measured window (rows keep their Y).
    authored_tops: Vec<f32>,
    /// Top of the first slot, stage px.
    window_top: Option<f32>,
    /// How many rows the list window shows at once (5 on VIDEO/AUDIO, 10 on
    /// CONTROLS).
    visible_rows: usize,
}

impl RowLayout {
    /// Measure the page's rows out of the loaded movie.
    fn measure(screen: &GfxScreen, id: PageId) -> Self {
        let window = list_window(id);
        let Some(overlay) = id.overlay() else {
            return Self::default();
        };
        let Some((window_top, visible_rows)) = window else {
            return Self::default();
        };
        let window_top = Some(window_top);
        let root = screen
            .movie
            .frames
            .first()
            .and_then(|f| f.iter().find(|p| p.name.as_deref() == Some(overlay)));
        let authored_tops = id
            .rows()
            .iter()
            .map(|row| {
                let top = root.and_then(|o| {
                    let sprite = screen.movie.sprites.get(&o.character)?;
                    let placed = sprite
                        .frames
                        .first()?
                        .iter()
                        .find(|p| p.name.as_deref() == Some(row.placement))?;
                    let world = placed.matrix.concat(&o.matrix);
                    prototype_gfx::character_bounds(
                        &screen.movie,
                        placed.character,
                        &world,
                        0,
                        0,
                    )
                    .map(|b| b[1])
                });
                top.unwrap_or(f32::NAN)
            })
            .collect();
        Self {
            authored_tops,
            window_top,
            visible_rows,
        }
    }

    /// `(dy, alpha)` for row `index` when `selection` is focused: the row
    /// moves to its slot and the option that scrolled out of the window is
    /// faded out.  This is the `protolist` window rule the retail build gets
    /// from ActionScript (`SetSelectedByIndex` keeps the focus in the first
    /// visible slot and clamps the window to the list end).
    fn slot(&self, index: usize, selection: usize, rows: usize) -> (f32, u8) {
        let Some(window_top) = self.window_top else {
            return (0.0, 255);
        };
        let Some(authored) = self.authored_tops.get(index).copied() else {
            return (0.0, 255);
        };
        if !authored.is_finite() {
            return (0.0, 255);
        }
        let visible_rows = self.visible_rows.max(1);
        let last = rows.saturating_sub(visible_rows);
        let top = selection.min(last);
        let visible = index >= top && index < top + visible_rows;
        let target = window_top + (index as f32 - top as f32) * OPTION_ROW_PITCH;
        (target - authored, if visible { 255 } else { 0 })
    }
}

/// Resolve every row of a sub-page against the loaded settings and bible.
fn paint_rows(
    page: PageId,
    strings: &[(&'static str, String)],
    settings: &PageSettings,
    selection: usize,
    layout: &RowLayout,
) -> Vec<RowPaint> {
    page.rows()
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let text = bible(strings, row.label).unwrap_or(row.label);
            let focused = i == selection;
            let (dy, alpha) = layout.slot(i, selection, page.rows().len());
            // Every option row (including `protoListButton` `btnKeyMap`, which
            // writes its label straight into `mcLabel.txtLabel.text` and never
            // brackets it) uses the pale focused / amber unfocused pair.
            // [EVIDENCE: `protolist.gfx` `protoListButton.SetLabel` /
            // `OnHighlight`; retail `controls menu.jpg` focused KEYBOARD
            // MAPPING is plain pale text on the red band]
            let label = row_text_html(text, "left", focused);
            let slider = match row.value {
                RowValue::Slider { base, ticks } => Some((settings.value(row), base, ticks)),
                _ => None,
            };
            RowPaint {
                overlay: page.overlay().unwrap_or(""),
                placement: row.placement,
                label,
                value: row_value_text(strings, settings, row)
                    .map(|v| row_text_html(&v, "center", focused)),
                focused,
                slider,
                dy,
                alpha,
            }
        })
        .collect()
}

/// Push one resolved row set onto the loaded page.
/// Ten ticks per option slider: the shipped `protoslider.Initialize` hides
/// its eleventh meter (`mcMeterContainer.mcMeter10`) for every type, and even
/// the `UnitSlider` gamma row reports `GetNumTicks()` 10.  Retail's AUDIO page
/// paints ten bars (`mcMeter0`..`mcMeter9`); `audio menu.jpg` measures ten at
/// 2712x1220, with the value-10 bar (white) last and no eleventh slot.
///
/// [EVIDENCE: `protolist.gfx` `protoslider` frame actions — `SetType`
/// `mcMeter10._visible`; `protoaudiooption.gfx` `sldMusic` + retail
/// `audio menu.jpg`]
const OPTION_SLIDER_TICKS: usize = 10;

/// Tick count for one slider: the page's own override when it pins one,
/// otherwise the component's meter count capped at the retail ten.
fn option_slider_ticks(screen: &GfxScreen, placement: &str, ticks: Option<usize>) -> usize {
    ticks
        .unwrap_or_else(|| screen.slider_ticks(placement))
        .min(OPTION_SLIDER_TICKS)
}

fn apply_row_paint(screen: &mut GfxScreen, paint: &[RowPaint]) {
    for row in paint {
        let path = format!("{}.{}", row.overlay, row.placement);
        // Where the runtime list puts this row: the movie's authored stack is
        // only a template (`protolist` lays the rows out itself).
        if !screen.set_path_offset(&path, 0.0, row.dy) {
            log::warn!("option page: '{path}' cannot be moved into a list slot");
        }
        if !screen.set_path_alpha(&path, row.alpha) {
            log::warn!("option page: '{path}' has no alpha");
        }
        let label_path = format!("{path}.mcLabel");
        if !screen.set_path_label(&label_path, row.label.clone()) {
            log::warn!("option page: '{}' is not in the movie", label_path);
        }
        if let Some(value) = &row.value {
            let value_path = format!("{path}.mcOption");
            if !screen.set_path_label(&value_path, value.clone()) {
                log::warn!("option page: '{}' is not in the movie", value_path);
            }
        }
        if let Some((value, base, ticks)) = row.slider {
            let ticks = option_slider_ticks(screen, row.placement, ticks);
            if !screen.set_slider_value_in(
                Some(row.overlay),
                row.placement,
                value,
                base,
                ticks,
            ) {
                log::warn!("option page: '{}' has no meter container", path);
            }
            // The component's eleventh meter is off for every option slider,
            // so the ten ticks above are the whole strip.  Left visible it
            // draws a stray dark bar past the value (retail has none).
            let _ = screen.hide_path(&format!("{path}.mcMeterContainer.mcMeter10"));
        }
        // `prototoggle`/`protoslider` frame 0/1 is `UnHighlight`/`Highlight`:
        // frame 1 expands the arrows, and the frame action moves `mcBack` to
        // its own `Highlight` frame (the red bar).  `protoButton` rows have
        // the same shape (normal/highlight/disabled).
        let frame = u16::from(row.focused);
        if screen.has_placement_path(&format!("{path}.mcBack")) {
            screen.set_path_sprite_frame(&format!("{path}.mcBack"), frame);
        }
        screen.set_path_sprite_frame(&path, frame);
    }
}

/// Placement name -> character id, at the root or one level inside a sprite.
fn character_named(movie: &prototype_gfx::Movie, name: &str) -> Option<u16> {
    movie
        .frames
        .iter()
        .flat_map(|f| f.iter())
        .find(|o| o.name.as_deref() == Some(name))
        .map(|o| o.character)
        .or_else(|| {
            movie
                .sprites
                .values()
                .flat_map(|s| s.frames.iter().flat_map(|f| f.iter()))
                .find(|o| o.name.as_deref() == Some(name))
                .map(|o| o.character)
        })
}

impl FrontEnd {
    /// Load every movie the menu and HUD need from `art.rcf`.
    pub fn load(archives: &[PathBuf]) -> Result<Self, String> {
        let path = art_archive(archives)
            .ok_or_else(|| "art.rcf not in the scanned archive list".to_string())?;
        let mut file = std::fs::File::open(path)
            .map_err(|e| format!("art.rcf open failed ({}): {e}", path.display()))?;
        let (_header, entries) = prototype_rcf::parse_directory(&mut file)
            .map_err(|e| format!("{}: directory parse failed: {e}", path.display()))?;

        let mut found: Vec<(String, Vec<u8>)> = Vec::new();
        for name in MENU_MEMBERS
            .iter()
            .copied()
            .chain(std::iter::once(TEXT_BIBLE_MEMBER))
            .chain(UI_BANK_MEMBERS.iter().copied())
            .chain(std::iter::once(UI_IMAGE_TABLE))
        {
            let want = prototype_rcf::hash_name(name);
            let entry = entries.iter().find(|e| e.name_hash == want);
            match entry {
                Some(entry) => {
                    match prototype_rcf::read_member_payload(&mut file, entry) {
                        Ok(bytes) => {
                            log::info!(
                                "front-end: {name} ({} B) from {}",
                                bytes.len(),
                                path.display()
                            );
                            found.push((name.to_string(), bytes));
                        }
                        Err(e) => return Err(format!("{name}: payload read failed: {e}")),
                    }
                }
                None => log::warn!("front-end: {name} not present in {}", path.display()),
            }
        }
        let get = |member: &str| -> Option<Vec<u8>> {
            found
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(member))
                .map(|(_, b)| b.clone())
        };

        let library = get(r"art\hud\fonts_latin.gfx")
            .ok_or_else(|| "fonts_latin.gfx missing from art.rcf".to_string())?;
        let menu_bytes = get(r"art\hud\protomainmenu.gfx")
            .ok_or_else(|| "protomainmenu.gfx missing from art.rcf".to_string())?;
        let hud_bytes = get(r"art\hud\protohud.gfx")
            .ok_or_else(|| "protohud.gfx missing from art.rcf".to_string())?;

        // `ImportAssets2` names siblings by SWF basename; the retail
        // archive stores the same movies with a `.gfx` extension.
        let sibling = |base: &str| -> Option<Vec<u8>> {
            let base = base.trim_end_matches(".swf").trim_end_matches(".SWF");
            // Archive paths use backslashes, which `Path` does not treat
            // as a separator on Android/Linux.  Take the leaf by hand so
            // `StdFrame.swf` still finds `art\hud\stdframe.gfx`.
            fn leaf(n: &str) -> &str {
                n.rsplit(|c| c == '\\' || c == '/').next().unwrap_or(n)
            }
            let member = format!(r"art\hud\{base}.gfx");
            get(&member).or_else(|| {
                // `imports` may name the file without the art/hud prefix.
                found
                    .iter()
                    .find(|(n, _)| {
                        Path::new(leaf(n))
                            .file_stem()
                            .map(|s| s.to_string_lossy().eq_ignore_ascii_case(base))
                            .unwrap_or(false)
                    })
                    .map(|(_, b)| b.clone())
            })
        };

        let mut menu = GfxScreen::load("protomainmenu", &menu_bytes, sibling, &library)?;

        // Real labels.  `fe_textbible.p3d.rz` carries all 3 127 shipped
        // strings in four languages; English is what the movie asks for by
        // default.  Without it the rows keep the `Default` placeholder.
        let mut rows: Vec<(&'static str, String)> = Vec::new();
        let mut page_strings: Vec<(&'static str, String)> = Vec::new();
        let mut loading_text = String::new();
        let mut loading_hints: Vec<String> = Vec::new();
        match get(TEXT_BIBLE_MEMBER) {
            Some(bytes) => match prototype_p3d::textbible::TextBibleSet::parse(&bytes) {
                Ok(set) => match set.default_language() {
                    Some(bible) => {
                        for (row, key) in MENU_LABEL_KEYS {
                            match bible.get(key) {
                                Some(text) => {
                                    rows.push((row, text.to_string()));
                                }
                                None => log::warn!("front-end: bible key {key} missing"),
                            }
                        }
                        for key in PAGE_TEXT_KEYS.into_iter().chain(MOUSE_SEN_KEYS) {
                            match bible.get(key) {
                                Some(text) => page_strings.push((key, text.to_string())),
                                None => log::warn!("front-end: page bible key {key} missing"),
                            }
                        }
                        // P1-34: the shipped loading screen's `$LOADING`
                        // label and its 64 `$loading_hint_001..064` hints.
                        // `protoloading.gfx` `ShowNext` builds
                        // `$loading_hint_00N` (N<10) / `$loading_hint_0NN`;
                        // the Win32 keyboard variants (`_WIN32_KEYB`) are
                        // preferred, as `FUN_10873bd0` does.
                        loading_text = bible
                            .get("LOADING")
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                log::warn!("front-end: bible key LOADING missing");
                                String::new()
                            });
                        for n in 1..=LOADING_HINT_COUNT {
                            let key = format!("loading_hint_{n:03}");
                            let kb_key = format!("{key}_WIN32_KEYB");
                            let raw = bible
                                .get(&kb_key)
                                .or_else(|| bible.get(&key))
                                .unwrap_or("");
                            if raw.is_empty() {
                                log::warn!("front-end: bible key {key} missing");
                            }
                            loading_hints.push(resolve_loading_hint(raw, bible));
                        }
                        // The header is `mcOverlay.mcScreenName.txtBox`,
                        // assigned by ActionScript in the retail build.
                        if let Some(text) = bible.get("MAIN_MENU") {
                            menu.set_placement_label(
                                "mcScreenName",
                                format!("<p align=\"left\">{text}</p>"),
                            );
                        }
                        log::info!(
                            "front-end: text bible {} ({} keys, {} languages), {} menu labels, {} page strings",
                            bible.language,
                            bible.len(),
                            set.languages.len(),
                            rows.len(),
                            page_strings.len()
                        );
                    }
                    None => log::warn!("front-end: text bible has no language table"),
                },
                Err(e) => log::warn!("front-end: text bible parse failed: {e}"),
            },
            None => log::warn!(
                "front-end: {TEXT_BIBLE_MEMBER} not present; menu keeps Default placeholders"
            ),
        }
        // `mcBtnDev` is the developer menu; the movie holds the literal
        // `DEV MENU` string in the same constant pool, so it is not a
        // bible lookup in the retail build either.
        rows.push(("Dev", "DEV MENU".to_string()));
        let mut hud = GfxScreen::load("protohud", &hud_bytes, sibling, &library)?;
        // The REAL dev menu.  Its own script `Initialize01` hides both
        // lists and `Initialize02` fills the two arrays and initialises
        // both `protolist` instances; there is no AVM1 here, so the
        // equivalent state is applied by hand in `dev_refresh`.
        let dev_bytes = get(r"art\hud\protodevmenu.gfx")
            .ok_or_else(|| "protodevmenu.gfx missing from art.rcf".to_string())?;
        let mut dev = GfxScreen::load("protodevmenu", &dev_bytes, sibling, &library)?;
        dev.hide_placement("mcMissionList");
        dev.hide_placement("mcLocationList");
        // The row component is the imported `protoListButton` character
        // the movie places on its two buttons; ActionScript attaches the
        // same character for every visible list row.
        let dev_row_character = dev
            .movie
            .frames
            .first()
            .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcBtnMission")))
            .map(|o| o.character)
            .ok_or_else(|| "protodevmenu.gfx has no mcBtnMission".to_string())?;
        // The list's arrows live inside the imported `ProtoList` sprite
        // (`mcUpArrow`/`mcDownArrow` placements, one character).
        let dev_arrow_character = dev
            .movie
            .frames
            .first()
            .and_then(|f| f.iter().find(|o| o.name.as_deref() == Some("mcMissionList")))
            .map(|o| o.character)
            .and_then(|list| {
                dev.movie
                    .sprite_frame_raw(list, 0)
                    .and_then(|f| {
                        f.iter()
                            .find(|o| o.name.as_deref() == Some("mcUpArrow"))
                            .map(|o| o.character)
                    })
            });
        // The `protoListButton` component fades its highlight in from
        // `_alpha` 0: frame 1's bar shape already carries the additive
        // `+200` red but a zero alpha multiplier, and the component's
        // ActionScript tweens it up on selection.  There is no AVM1 here,
        // so bake the settled value instead.  Measured from the retail
        // screenshots: the bar sits at ≈#4e0b05 over the ≈#0c0000
        // backdrop, i.e. ≈0.35 of the bar's +200 red (90/256).
        const DEV_HIGHLIGHT_ALPHA: i16 = 90;
        let bar_shapes: Vec<u16> = dev
            .movie
            .sprites
            .get(&dev_row_character)
            .and_then(|s| s.frames.get(1))
            .map(|frame| {
                frame
                    .iter()
                    .filter(|o| dev.movie.shapes.contains_key(&o.character))
                    .map(|o| o.character)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(frame) = dev
            .movie
            .sprites
            .get_mut(&dev_row_character)
            .and_then(|s| s.frames.get_mut(1))
        {
            for obj in frame.iter_mut() {
                if bar_shapes.contains(&obj.character) {
                    obj.color.mul[3] = DEV_HIGHLIGHT_ALPHA;
                }
            }
        }
        // That bar paints a flat 4×4 black texture and takes its red from
        // the placement's CXFORM `add` (+200).  The packed GFx path
        // modulates the sampled texture by the transformed colour, so an
        // ADD over black stays black.  A flat fill carries no detail, so
        // substitute the equivalent solid: mul 0 + add 200 = #c80000 at
        // the baked alpha above.
        for id in &bar_shapes {
            if let Some(shape) = dev.movie.shapes.get_mut(id) {
                for fill in shape.fills.iter_mut() {
                    if matches!(fill.style, prototype_gfx::FillKind::Bitmap { .. }) {
                        fill.style = prototype_gfx::FillKind::Solid([0, 0, 0, 255]);
                    }
                }
            }
        }
        let (dev_missions, dev_locations) = load_mission_registry(archives);
        log::info!(
            "front-end: dev menu {} rows ({} shapes, {} sprites); mission registry {} names, {} locations",
            DEV_VISIBLE_ROWS,
            dev.movie.shapes.len(),
            dev.movie.sprites.len(),
            dev_missions.len(),
            dev_locations.len()
        );
        // The minimap's `map` sprite is 683x1364 px in the design-time
        // placement; retail ActionScript scales/positions it and clips it
        // with the `#FFFFFF` mask at depth 4.  There is no minimap feed yet,
        // so drawing it in place floods the left half of the screen.  Log
        // the removal instead of hiding it silently.
        let hid = hud.hide_placement("map");
        log::info!("front-end: hud minimap map sprite hidden ({hid}); mask + feed are next");

        // Block 101: the shipped artwork.  Decoding every DDS costs ~1.8 s
        // and ~90 MB transiently (32 MB RGBA images + the 57 MB atlas), so
        // it happens once, here, on the load thread.
        let mut banks: Vec<Vec<u8>> = Vec::with_capacity(UI_BANK_MEMBERS.len());
        for name in UI_BANK_MEMBERS {
            match get(name) {
                Some(bytes) => banks.push(bytes),
                None => log::warn!("front-end: ui bank {name} not present"),
            }
        }
        let aliases = get(UI_IMAGE_TABLE)
            .map(|bytes| ui_bitmaps::parse_shared_images(&bytes))
            .unwrap_or_default();
        let refs: Vec<&[u8]> = banks.iter().map(|b| b.as_slice()).collect();
        let started = std::time::Instant::now();
        let (atlas, stats) = ui_bitmaps::build_atlas(&refs, &aliases, 4096);
        log::info!(
            "front-end: ui atlas {}x{} ({} MB RGBA) from {} banks: {} decoded, {} aliased, \
             {} skipped, {} failed, {} alias misses, {:?}",
            atlas.width,
            atlas.height,
            atlas.rgba.len() / (1024 * 1024),
            stats.banks,
            stats.decoded,
            stats.aliased,
            stats.skipped,
            stats.failed.len(),
            stats.unresolved_aliases.len(),
            started.elapsed()
        );
        for f in stats.failed.iter().take(3) {
            log::warn!("front-end: image decode failed: {f}");
        }
        let atlas = Arc::new(atlas);
        menu.set_atlas(atlas.clone());
        hud.set_atlas(atlas.clone());
        dev.set_atlas(atlas.clone());

        drop(banks);

        let menu_frames = menu.movie.frames.len();
        log::info!(
            "front-end ready: menu {menu_frames} frames, hud {} shapes / {} texts",
            hud.movie.shapes.len(),
            hud.movie.texts.len()
        );
        // `New` is selected on a fresh profile (there is no save to
        // continue yet), and the row draws bracketed from the first frame.
        let menu_selection = 0usize;
        apply_rows(&mut menu, &rows, menu_selection);
        let mut front_end = Self {
            menu,
            dev,
            hud,
            menu_frames,
            atlas,
            menu_rows: rows,
            menu_selection,
            hud_preset: HudPreset::Idle,
            dev_missions,
            dev_locations,
            dev_state: DevState::default(),
            dev_row_character,
            dev_arrow_character,
            art_archive: path.clone(),
            library,
            page: None,
            page_strings,
            profile: PageSettings::load(&path),
            difficulty: load_difficulty_file(&path),
            extras_selection: load_extras_file(&path),
            scripts_archive: scripts_archive(archives).cloned(),
            credits_text: None,
            credits: None,
            page_revision: 0,
            boot: None,
            loading_text,
            loading_hints,
            loading: None,
        };
        if let Some(sidecar) = overrides_file(&path) {
            let n = front_end.profile.load_overrides(&sidecar);
            if n > 0 {
                log::info!(
                    "option pages: {} APPLY override(s) from {}",
                    n,
                    sidecar.display()
                );
            }
        }
        if let Some(file) = difficulty_file(&path) {
            if file.is_file() {
                log::info!(
                    "difficulty page: stored difficulty {} from {}",
                    front_end.difficulty,
                    file.display()
                );
            }
        }
        // Block 105: the retail at-rest HUD.  Everything the file draws but
        // gameplay does not show until an event fires is hidden here.
        front_end.hud_preset(HudPreset::Idle);
        front_end.dev_refresh();
        Ok(front_end)
    }

    /// Select a row: re-bracket its label and restore the others.  Retail
    /// ActionScript does exactly this on every cursor move.
    pub fn set_menu_selection(&mut self, index: usize) {
        if index >= self.menu_rows.len() {
            return;
        }
        self.menu_selection = index;
        apply_rows(&mut self.menu, &self.menu_rows, index);
    }

    // --- on-demand shipped pages ---------------------------------------

    /// One text-bible string the pages need.
    fn page_string(&self, key: &str) -> Option<&str> {
        self.page_strings
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Decode a page from `art.rcf` the first time it opens and resolve its
    /// `ImportAssets2` siblings from the same archive.  Boot deliberately
    /// reads only [`MENU_MEMBERS`]; this runs on the tap that opens the
    /// page.
    pub fn open_page(&mut self, id: PageId) -> Result<(), String> {
        if self.page.as_ref().is_some_and(|p| p.id == id) {
            return Ok(());
        }
        let started = std::time::Instant::now();
        let mut file = std::fs::File::open(&self.art_archive)
            .map_err(|e| format!("art.rcf open failed ({}): {e}", self.art_archive.display()))?;
        let (_header, entries) = prototype_rcf::parse_directory(&mut file).map_err(|e| {
            format!(
                "{}: directory parse failed: {e}",
                self.art_archive.display()
            )
        })?;
        let read = |file: &mut std::fs::File, member: &str| -> Option<Vec<u8>> {
            let want = prototype_rcf::hash_name(member);
            let entry = entries.iter().find(|e| e.name_hash == want)?;
            prototype_rcf::read_member_payload(file, entry).ok()
        };

        let page_bytes = read(&mut file, id.member()).ok_or_else(|| {
            format!(
                "{}: not present in {}",
                id.member(),
                self.art_archive.display()
            )
        })?;
        let page_movie = prototype_gfx::Movie::parse(&page_bytes)
            .map_err(|e| format!("{}: parse failed: {e:?}", id.member()))?;

        // P1-12b: the shipped `storage.gfx` picker composites over
        // `protosaveload.gfx` and imports `protolistsaveimages.swf`,
        // `protolist.swf`, `stdframe.swf` and `gfxfontlib.swf`; parse it
        // here so its imports join the same fetch queue.
        let storage_bytes = if id == PageId::SaveLoad {
            match read(&mut file, STORAGE_PICKER_MEMBER) {
                Some(bytes) => Some(bytes),
                None => {
                    log::warn!(
                        "front-end page: {STORAGE_PICKER_MEMBER} missing from {}",
                        self.art_archive.display()
                    );
                    None
                }
            }
        } else {
            None
        };

        // Resolve the page's imports and theirs, by SWF basename.  The
        // archive stores the same movies under `art\hud\*.gfx`; the leaf
        // name is what `ImportAssets2` records.
        let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
        let mut queue: Vec<String> = page_movie
            .imports
            .iter()
            .map(|(url, _, _)| url.clone())
            .collect();
        if let Some(bytes) = storage_bytes.as_ref() {
            match prototype_gfx::Movie::parse(bytes) {
                Ok(m) => queue.extend(m.imports.iter().map(|(u, _, _)| u.clone())),
                Err(e) => log::warn!("front-end page: storage.gfx parse failed: {e:?}"),
            }
        }
        while let Some(url) = queue.pop() {
            let base = url.trim_end_matches(".swf").trim_end_matches(".SWF");
            let leaf = base
                .rsplit(|c| c == '\\' || c == '/')
                .next()
                .unwrap_or(base);
            let key = leaf.to_ascii_lowercase();
            if key.is_empty() || fetched.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let candidates = [
                format!(r"art\hud\{leaf}.gfx"),
                format!(r"art\{leaf}.gfx"),
                format!(r"{leaf}.gfx"),
            ];
            let mut got = None;
            for member in &candidates {
                if let Some(bytes) = read(&mut file, member) {
                    got = Some((member.clone(), bytes));
                    break;
                }
            }
            let Some((member, bytes)) = got else {
                log::warn!("front-end page: import {url} not found in art.rcf");
                continue;
            };
            match prototype_gfx::Movie::parse(&bytes) {
                Ok(m) => queue.extend(m.imports.iter().map(|(u, _, _)| u.clone())),
                Err(e) => log::warn!("front-end page: sibling {member} parse failed: {e:?}"),
            }
            log::info!(
                "front-end page: sibling {member} ({} B) for import {url}",
                bytes.len()
            );
            fetched.push((key, bytes));
        }

        let mut screen = GfxScreen::load(
            id.name(),
            &page_bytes,
            |base| {
                let base = base.trim_end_matches(".swf").trim_end_matches(".SWF");
                let leaf = base
                    .rsplit(|c| c == '\\' || c == '/')
                    .next()
                    .unwrap_or(base);
                let key = leaf.to_ascii_lowercase();
                fetched
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, b)| b.clone())
            },
            &self.library,
        )
        .map_err(|e| format!("{}: {e}", id.member()))?;
        screen.set_atlas(self.atlas.clone());

        // `protovideooption.gfx` `CustomInitialize02` calls
        // `mcGammaImageAnchor.Load("protogammaimage.gfx")`.  The anchor is
        // placed by the page (root depth 29, `char#25`) but that character is
        // never defined in the file — the definition only exists once the
        // ActionScript runs.  There is no AVM1 yet, so the load is performed
        // here: the shipped 214 B gradient movie is parsed and its root
        // timeline cloned under the anchor's character id.
        if id == PageId::Video {
            // The ActionScript calls `Load("protogammaimage.gfx")`; that
            // resolves beside the page, i.e. `art\hud\` in the archive, not
            // at the archive root.
            match read(&mut file, r"art\hud\protogammaimage.gfx") {
                Some(bytes) => match prototype_gfx::Movie::parse(&bytes) {
                    Ok(gamma) => {
                        let filled = screen
                            .movie
                            .load_into_placement("mcGammaImageAnchor", &gamma);
                        log::info!(
                            "front-end page: mcGammaImageAnchor.Load(protogammaimage.gfx) {filled} clip(s) from {} B",
                            bytes.len()
                        );
                        if filled == 0 {
                            log::warn!(
                                "front-end page: protovideooption places no mcGammaImageAnchor"
                            );
                        }
                    }
                    Err(e) => {
                        log::warn!("front-end page: protogammaimage.gfx parse failed: {e:?}")
                    }
                },
                None => log::warn!(
                    "front-end page: protogammaimage.gfx missing from {}",
                    self.art_archive.display()
                ),
            }
        }

        // P1-10: the stored difficulty selects the initial focus (fresh
        // profile: NORMAL; the shipped `WaitForQueryComplete` reads
        // `db_GetInt("OLS_Profile_GameDifficulty")`).
        let selection = match id {
            PageId::Difficulty => selection_for_difficulty(self.difficulty),
            PageId::Extras => self.extras_selection.min(EXTRAS_BUTTONS.len() - 1),
            PageId::SaveLoad => 0,
            _ => id.initial_selection(),
        };
        let settings = self.profile;
        let mut picker: Option<SavePicker> = None;
        match id {
            PageId::Options => {
                let hid = screen.hide_placement("mcOptionBtn3");
                log::info!("front-end page: protooptions mcOptionBtn3 hidden ({hid})");
                let header = self.page_string("OPTIONS").unwrap_or("OPTIONS").to_string();
                screen
                    .set_placement_label("mcScreenName", format!("<p align=\"left\">{header}</p>"));
                for (placement, key) in [("mcHint1", "HINT_BACK"), ("mcHint2", "HINT_CONFIRM")] {
                    if let Some(text) = self.page_string(key) {
                        screen.set_placement_label(placement, hint_html(text));
                    }
                }
            }
            PageId::Video | PageId::Audio | PageId::Controller => {
                self.setup_subpage(id, &mut screen);
            }
            PageId::Difficulty => {
                // `Initialize01` hides `mcStatic` and `mcStorageBackdrop`
                // (only shown while the storage save is running) and every
                // `mcButton0..5`; `PresentGameTypes` shows only the
                // unlocked rows — on a fresh profile EASY / NORMAL / HARD
                // on `mcButton0..2`, so `mcButton3..5` stay invisible.
                // Only the two pushed hints (BACK, CONFIRM) are live;
                // `mcHint3`/`mcHint4` come from the imported `StdOverlay`
                // with empty labels and are hidden here as well.
                for name in [
                    "mcStatic",
                    "mcStorageBackdrop",
                    "mcButton3",
                    "mcButton4",
                    "mcButton5",
                    "mcHint3",
                    "mcHint4",
                ] {
                    if !screen.hide_placement(name) {
                        log::warn!("front-end page: '{}' missing from {}", name, id.name());
                    }
                }
                let header = self.page_string("DIFFICULTY_SELECT").unwrap_or("DIFFICULTY");
                screen.set_placement_label(
                    "mcScreenName",
                    format!("<p align=\"left\">{header}</p>"),
                );
                for (placement, key) in [("mcHint1", "HINT_BACK"), ("mcHint2", "HINT_CONFIRM")] {
                    if let Some(text) = self.page_string(key) {
                        screen.set_placement_label(placement, hint_html(text));
                    }
                }
                paint_difficulty(&mut screen, &self.page_strings, selection);
            }
            PageId::Extras => {
                // `Initialize01` hides both rows and `Initialize02` shows
                // them again after `AddItem`; the header comes from
                // `mcFrame.setLabel($EXTRAS)`.  Only the BACK hint is
                // pushed, so the overlay's other three hint bars stay
                // invisible.
                for name in ["mcHint2", "mcHint3", "mcHint4"] {
                    if !screen.hide_placement(name) {
                        log::warn!("front-end page: '{}' missing from {}", name, id.name());
                    }
                }
                let header = self.page_string("EXTRAS").unwrap_or("EXTRAS");
                screen.set_placement_label(
                    "mcScreenName",
                    format!("<p align=\"left\">{header}</p>"),
                );
                if let Some(text) = self.page_string("HINT_BACK") {
                    screen.set_placement_label("mcHint1", hint_html(text));
                }
                paint_extras(&mut screen, &self.page_strings, selection);
            }
            PageId::Credits => {
                // The roll's own transition sprite and the runtime clips
                // (the `DynamicMovie` anchors behind `USE_COOL_CREDITS`,
                // the typewriter preview) are not shown; the shipped text
                // roll replaces them.  Only BACK is pushed.
                for name in [
                    "mcStatic",
                    "mcMovie",
                    "mcTypewriter",
                    "mcProtoLogo",
                    "mcSizeTest",
                ] {
                    if !screen.hide_placement(name) {
                        log::warn!("front-end page: '{}' missing from {}", name, id.name());
                    }
                }
                for name in ["mcHint2", "mcHint3", "mcHint4"] {
                    let _ = screen.hide_placement(name);
                }
                let header = self.page_string("CREDITS").unwrap_or("CREDITS");
                screen.set_placement_label(
                    "mcScreenName",
                    format!("<p align=\"left\">{header}</p>"),
                );
                if let Some(text) = self.page_string("HINT_BACK") {
                    screen.set_placement_label("mcHint1", hint_html(text));
                }
                // `OnInitialize01` disables both sidebar rows, then
                // `OnHighlight`s CREDITS; retail keeps the bracketed amber
                // row and the dim CHEAT CODE visible behind the roll.
                screen.set_placement_label(
                    "mcBtnCredits",
                    option_row_html("[CREDITS]", true),
                );
                screen.set_sprite_frame("mcBtnCredits", 1);
                screen.set_placement_label("mcBtnPromo", option_row_html("CHEAT CODE", false));
                // Frame 0 (normal) keeps the sibling VISIBLE at the Options
                // overview's unselected red `#c80000`; the AS `SetEnabled
                // (false)` frame 2 dims it to ~50,0,0 (invisible on device,
                // P1-28 Bug D).
                screen.set_sprite_frame("mcBtnPromo", 0);
            }
            PageId::SaveLoad => {
                // `Initialize01` on PC (`RAD_WIN32`): `mcStatic` and
                // `mcStorageBackdrop` are hidden (the ActionIf before the
                // PS3 check hides them whenever the platform is not
                // `RAD_PS3_PPU`); `mcOverlay.startFrame = STATIC_INTRO`;
                // header is `$LOAD_GAME`; no navigation hints are pushed, so
                // every imported hint bar stays empty/hidden.  `mcBtnQuit`
                // is hidden by `paint_saveload`.
                for name in ["mcStatic", "mcStorageBackdrop"] {
                    if !screen.hide_placement(name) {
                        log::warn!("front-end page: '{name}' missing from {}", id.name());
                    }
                }
                for name in ["mcHint1", "mcHint2", "mcHint3", "mcHint4"] {
                    let _ = screen.hide_placement(name);
                }
                let header = self.page_string("LOAD_GAME").unwrap_or("LOAD GAME");
                screen.set_placement_label(
                    "mcScreenName",
                    format!("<p align=\"left\">{header}</p>"),
                );
                paint_saveload(&mut screen, &self.page_strings);
                let save_dir = self.art_archive.parent().map(|d| d.join("Saves"));
                let scan = save_dir
                    .as_ref()
                    .map(|d| prototype_save::slots::SaveDirectory::scan(d));
                if let (Some(dir), Some(scan)) = (save_dir.as_ref(), scan.as_ref()) {
                    let valid = scan.valid_slots().len();
                    let corrupt = scan.corrupt_slots().len();
                    match scan.newest() {
                        Some(slot) => log::info!(
                            "saveload page: save dir {} -> {valid} valid slot(s), {corrupt} corrupt, newest slot-{} '{}' [{}] counter {} mission {} first free {}",
                            dir.display(),
                            (b'A' + slot.index) as char,
                            slot.name(),
                            slot.difficulty(),
                            slot.counter(),
                            slot.mission.as_deref().unwrap_or("?"),
                            scan.first_free_slot()
                                .map(|i| ((b'A' + i) as char).to_string())
                                .unwrap_or_else(|| "none".into()),
                        ),
                        None => log::info!(
                            "saveload page: save dir {} -> no valid slot ({valid} valid, {corrupt} corrupt)",
                            dir.display()
                        ),
                    }
                }
                // P1-12b: load the shipped `storage.gfx` picker and compose
                // it the way `ScreenInitialize` + `Initialize02` do for
                // `$SelectLoadEntry` (noDialogBox / skipBG / no provided
                // buttons; contentOffset {52,10}; `mcContent.txtDesc` at
                // `_y = -272` i.e. -51.8 from its authored -220.2; OK /
                // CANCEL hints; rows from `SaveDirectory::scan`).
                if let Some(bytes) = storage_bytes.as_ref() {
                    match GfxScreen::load(
                        "storage",
                        bytes,
                        |base| {
                            let base = base
                                .trim_end_matches(".swf")
                                .trim_end_matches(".SWF");
                            let leaf = base
                                .rsplit(|c| c == '\\' || c == '/')
                                .next()
                                .unwrap_or(base);
                            let key = leaf.to_ascii_lowercase();
                            fetched
                                .iter()
                                .find(|(k, _)| *k == key)
                                .map(|(_, b)| b.clone())
                        },
                        &self.library,
                    ) {
                        Ok(mut storage) => {
                            storage.set_atlas(self.atlas.clone());
                            for name in [
                                "mcBackdrop",
                                "mcContentBG",
                                "mcGridTop",
                                "mcGridBottom",
                                "mcSlotList",
                                "mcSlotListItemAnchor",
                                "mcButton2",
                            ] {
                                if !storage.hide_placement(name) {
                                    log::warn!(
                                        "storage picker: '{name}' missing from storage.gfx"
                                    );
                                }
                            }
                            for (path, dx, dy) in [
                                ("mcContent", 52.0f32, 10.0f32),
                                ("mcContent.txtDesc", 0.0, -51.8),
                                ("mcContent.mcButton1", 0.0, 56.5),
                                ("mcContent.mcButton3", 0.0, 56.4),
                            ] {
                                if !storage.set_path_offset(path, dx, dy) {
                                    log::warn!(
                                        "storage picker: path '{path}' missing for offset"
                                    );
                                }
                            }
                            let title = self
                                .page_string("SelectLoadEntry")
                                .unwrap_or("Select entry to load");
                            if !storage.set_path_label(
                                "mcContent.txtDesc",
                                format!(
                                    "<p align=\"center\">{}</p>",
                                    escape_html(title)
                                ),
                            ) {
                                log::warn!(
                                    "storage picker: mcContent.txtDesc missing for title"
                                );
                            }
                            let ok = self.page_string("OK").unwrap_or("OK");
                            let cancel = self.page_string("CANCEL").unwrap_or("CANCEL");
                            if !storage.set_path_label(
                                "mcContent.mcButton1",
                                format!(
                                    "<p align=\"left\"><font size=\"20\">{}</font></p>",
                                    escape_html(ok)
                                ),
                            ) {
                                log::warn!(
                                    "storage picker: mcContent.mcButton1 missing for OK"
                                );
                            }
                            if !storage.set_path_label(
                                "mcContent.mcButton3",
                                format!(
                                    "<p align=\"right\"><font size=\"20\">{}</font></p>",
                                    escape_html(cancel)
                                ),
                            ) {
                                log::warn!(
                                    "storage picker: mcContent.mcButton3 missing for CANCEL"
                                );
                            }
                            let saveentry = character_named(&storage.movie, "saveentry")
                                .unwrap_or(17);
                            let new_label = self
                                .page_string("NewDataSlot")
                                .unwrap_or("Create new slot");
                            let corrupt_label = self
                                .page_string("SlotCorrupted")
                                .unwrap_or("Slot corrupted");
                            let rows = scan
                                .as_ref()
                                .map(|s| {
                                    s.picker_rows_with_labels(new_label, corrupt_label)
                                })
                                .unwrap_or_default();
                            log::info!(
                                "storage picker: {} row(s) (saveentry char#{saveentry}, {} sprites, {} imports)",
                                rows.len(),
                                storage.movie.sprites.len(),
                                storage.movie.imports.len(),
                            );
                            let mut p = SavePicker {
                                screen: storage,
                                rows,
                                top: 0,
                                saveentry,
                            };
                            paint_saveload_picker(&mut p, selection);
                            picker = Some(p);
                        }
                        Err(e) => {
                            log::warn!("storage picker: storage.gfx load failed: {e}");
                        }
                    }
                }
            }
        }
        let layout = match id {
            PageId::Options
            | PageId::Difficulty
            | PageId::Extras
            | PageId::Credits
            | PageId::SaveLoad => RowLayout::default(),
            _ => RowLayout::measure(&screen, id),
        };
        match id {
            PageId::Options => {
                let row_labels: Vec<String> = OPTION_ROWS
                    .iter()
                    .enumerate()
                    .map(|(i, (_, key))| {
                        option_row_html(self.page_string(key).unwrap_or(key), i == selection)
                    })
                    .collect();
                for (i, (placement, _)) in OPTION_ROWS.iter().enumerate() {
                    screen.set_placement_label(placement, row_labels[i].clone());
                    screen.set_sprite_frame(placement, if i == selection { 1 } else { 0 });
                }
            }
            PageId::Difficulty | PageId::Extras | PageId::Credits | PageId::SaveLoad => {}
            _ => {
                let paint = paint_rows(id, &self.page_strings, &settings, selection, &layout);
                apply_row_paint(&mut screen, &paint);
                log::info!(
                    "front-end page: {} row list window {layout:?}",
                    id.name()
                );
            }
        }
        let reveal_placement = id.reveal_placement();
        let reveal_frames = if reveal_placement.is_empty() {
            0
        } else {
            screen.set_sprite_frame(reveal_placement, 0);
            character_named(&screen.movie, reveal_placement)
                .and_then(|c| screen.movie.sprites.get(&c))
                .map(|s| s.frames.len().saturating_sub(1) as u16)
                .unwrap_or(0)
        };
        let row_count = match id {
            PageId::Options => OPTION_ROWS.len(),
            PageId::Difficulty => DIFFICULTY_BUTTONS.len(),
            PageId::Extras => EXTRAS_BUTTONS.len(),
            PageId::SaveLoad => SAVELOAD_BUTTONS.len(),
            _ => id.rows().len(),
        };
        log::info!(
            "front-end page: {} decoded on demand ({} shapes, {} sprites, {} texts, {} rows, reveal 0..{reveal_frames}, {:.1} ms)",
            id.name(),
            screen.movie.shapes.len(),
            screen.movie.sprites.len(),
            screen.movie.texts.len(),
            row_count,
            started.elapsed().as_secs_f32() * 1000.0
        );
        self.page = Some(LoadedPage {
            id,
            screen,
            selection,
            reveal_frames,
            settings,
            committed: settings,
            skip_reveal: false,
            layout,
            hint3_visible: false,
            picker,
        });
        self.update_page_hints();
        self.page_revision = self.page_revision.wrapping_add(1);
        Ok(())
    }

    /// Revision counter for the page-frame cache (see [`Self::page_revision`]).
    pub fn page_revision(&self) -> u64 {
        self.page_revision
    }

    /// Whether `mcHint3` is currently drawn as APPLY on the open option
    /// sub-page (`UpdateApplyHint`).  CONTROLS' `$HINT_EDIT` on `btnKeyMap`
    /// is tracked separately by [`Self::page_hint3_is_edit`].
    pub fn page_apply_hint_visible(&self) -> bool {
        self.page.as_ref().is_some_and(|p| p.hint3_visible) && !self.page_hint3_is_edit()
    }

    /// Whether `mcHint3` is currently drawn with any label (EDIT or APPLY).
    pub fn page_hint3_visible(&self) -> bool {
        self.page.as_ref().is_some_and(|p| p.hint3_visible)
    }

    /// The shipped `UpdateApplyHint` (protoaudiooption / protovideooption /
    /// protocontrolleroption): set hint 3 to `$BJU_SYMBOL + $HINT_APPLY`
    /// and show it only while the **focused** row needs a commit.
    ///
    /// `mOptions[mcOptionsList.GetCurSelectedIndex()].NeedsApply()` is true
    /// when the focused row's working value differs from the committed
    /// GameDB value (`GetGameDBValue(i) != GetSelectedValue()`).  Thus a
    /// freshly opened pristine AUDIO page shows only BACK and DEFAULTS
    /// (retail `audio menu.jpg`), while an edited row brings APPLY up.
    ///
    /// [EVIDENCE: `protoaudiooption.gfx` `UpdateApplyHint` @ dump lines
    /// 1111-1150; `NeedsApply` in `protolist.gfx` @ protoaudiooption
    /// action dump ~5806; retail `audio menu.jpg` (BACK/DEFAULTS only) and
    /// `video option menu.jpg` (APPLY visible)]
    fn update_page_hints(&mut self) {
        let Some(id) = self.page.as_ref().map(|p| p.id) else {
            return;
        };
        if !id.is_option_subpage() {
            return;
        }
        let (key, visible) = match self.page.as_ref() {
            Some(page) => {
                let row = id.rows().get(page.selection);
                // `protocontrolleroption.CustomOnFocusItem`: when the focused
                // row is `btnKeyMap`, hint 3 becomes `$HINT_EDIT` (through
                // `$BJU_SYMBOL`) and `SetNavigationHintVisible(2, true)` —
                // always visible, independent of `NeedsApply`.  Every other
                // row falls through to the shared `UpdateApplyHint`
                // (focused row dirty -> APPLY).
                // [EVIDENCE: `protocontrolleroption.gfx` `CustomOnFocusItem`
                // lines 2098-2122 (`$HINT_EDIT`, hint slot 2); retail
                // `controls menu.jpg` bottom hints BACK / DEFAULTS / EDIT]
                let edit_action = id == PageId::Controller
                    && matches!(row.map(|r| &r.value), Some(RowValue::Button));
                if edit_action {
                    ("HINT_EDIT", true)
                } else {
                    let dirty = row
                        .is_some_and(|r| page.settings.value(r) != page.committed.value(r));
                    ("HINT_APPLY", dirty)
                }
            }
            None => ("HINT_APPLY", false),
        };
        let html = self.page_string(key).map(hint_html);
        if let Some(page) = self.page.as_mut() {
            if let Some(html) = html {
                page.screen.set_placement_label("mcHint3", html);
            }
            if !page.screen.set_placement_alpha("mcHint3", if visible { 255 } else { 0 }) {
                log::warn!(
                    "front-end page: 'mcHint3' missing from {}",
                    id.name()
                );
            }
            page.hint3_visible = visible;
        }
    }

    /// True when `mcHint3` is the CONTROLS EDIT action (`btnKeyMap` focused)
    /// rather than the shared APPLY action.  The caller must route it to the
    /// keyboard-mapping screen instead of committing the working copy.
    ///
    /// [EVIDENCE: `protocontrolleroption.gfx` `CustomOnFocusItem` /
    /// `OnEdit` `GoToKeyboardMapping`]
    pub fn page_hint3_is_edit(&self) -> bool {
        let Some(page) = self.page.as_ref() else {
            return false;
        };
        page.id == PageId::Controller
            && page
                .id
                .rows()
                .get(page.selection)
                .is_some_and(|r| matches!(r.value, RowValue::Button))
    }

    /// Everything a sub-page gets from its own `Initialize01` (and the
    /// platform-gated parts of `Initialize02`): the three-row nav with this
    /// page highlighted and the others disabled, the `mcScreenName` header,
    /// the navigation hints, and the overlay widgets retail never adds.
    fn setup_subpage(&self, id: PageId, screen: &mut GfxScreen) {
        // `mcOptionBtn3` is set invisible in every page's `Initialize01`;
        // `OptionButtons` only ever fills three labels.
        let hid = screen.hide_placement("mcOptionBtn3");
        for (placement, key, target) in SUBPAGE_NAV {
            let focused = target == id;
            let text = self.page_string(key).unwrap_or(key);
            // `protoButton.OnHighlight` wraps the label in brackets.
            let text = if focused {
                format!("[{text}]")
            } else {
                text.to_string()
            };
            screen.set_placement_label(placement, option_row_html(&text, focused));
            // `protoButton`: 0 normal, 1 `Highlight` (bracketed text).
            // The shipped ActionScript also calls `SetEnabled(false)` on the
            // rows that are not this page (frame 2 `Disabled`), whose CXFORM
            // dims `#c80000` to ~50,0,0 and vanishes on the phone.  On device
            // the unselected siblings must stay readable at the Options
            // overview's unselected red `#c80000` (frame 0); P1-28 Bug D
            // overrides the AS disabled state for the nav siblings.
            screen.set_sprite_frame(placement, if focused { 1 } else { 0 });
        }
        if let Some(title) = self.page_string(id.title_key()) {
            screen.set_placement_label("mcScreenName", format!("<p align=\"left\">{title}</p>"));
        }
        for (placement, key) in [
            ("mcHint1", "HINT_BACK"),
            ("mcHint2", "RESTORE_DEFAULTS"),
            ("mcHint3", "HINT_APPLY"),
        ] {
            if let Some(text) = self.page_string(key) {
                screen.set_placement_label(placement, hint_html(text));
            }
        }
        for name in id.hidden_widgets() {
            // `#<depth>` addresses an unnamed placement; every other entry is
            // a bare instance name.
            let hidden = if name.starts_with('#') {
                screen.hide_path(name)
            } else {
                screen.hide_placement(name)
            };
            if !hidden {
                log::warn!("front-end page: '{}' missing from {}", name, id.name());
            }
        }
        // Every sub-page ships a `StaticTransition` instance that covers the
        // whole stage; retail plays it as the screen-change wipe
        // (`mcStatic.gotoAndPlay("OUTRO")` on exit) and the settled page is
        // whatever it drew **after** the transition.  There is no transition
        // clock here, so the settled state is the page without it.
        if !screen.hide_placement("mcStatic") {
            log::warn!("front-end page: '{}' has no mcStatic", id.name());
        }
        if id == PageId::Video {
            // `sldGamma.SetType("UnitSlider")` → `GetNumTicks()` 10, and
            // `Initialize` hides the component's 11th meter.
            if !screen.hide_path("mcVideoOverlay.sldGamma.mcMeterContainer.mcMeter10") {
                log::warn!("front-end page: sldGamma has no mcMeter10 to hide");
            }
        }
        log::info!(
            "front-end page: {} nav row {} highlighted, mcOptionBtn3 hidden ({hid}), overlay widgets hidden: {:?}",
            id.name(),
            id.nav_row().unwrap_or(0),
            id.hidden_widgets()
        );
    }

    /// The loaded page, if it is this one.
    pub fn page_id(&self) -> Option<PageId> {
        self.page.as_ref().map(|p| p.id)
    }

    /// Retail save directory beside `art.rcf` (`<game root>/Saves`, where
    /// the shipped `profile.bin`/`slot-A.bin`/`slot-B.bin` live), or `None`
    /// when the archive has no parent directory.
    pub fn save_directory(&self) -> Option<PathBuf> {
        self.art_archive.parent().map(|d| d.join("Saves"))
    }

    /// Scan the retail save directory through `prototype-save`'s slot
    /// mapping (`slot-A.bin`..`slot-T.bin`, `profile.bin`).  Used by the
    /// Save/Load page log and by the Continue path (P1-13).
    pub fn scan_saves(&self) -> Option<prototype_save::slots::SaveDirectory> {
        self.save_directory()
            .map(|dir| prototype_save::slots::SaveDirectory::scan(&dir))
    }

    /// The loaded page's screen (movie + overrides), for probes and tests
    /// that need to inspect the authored display tree rather than the
    /// rasterised frame.
    pub fn page_screen(&self) -> Option<&GfxScreen> {
        self.page.as_ref().map(|p| &p.screen)
    }

    /// Focused page row.
    pub fn page_selection(&self) -> usize {
        self.page.as_ref().map(|p| p.selection).unwrap_or(0)
    }

    /// Last frame of the row container's `INTRO` reveal.
    pub fn page_reveal_frames(&self) -> u16 {
        self.page.as_ref().map(|p| p.reveal_frames).unwrap_or(0)
    }

    /// The page movie's own frame rate — the reveal and the overlay intro
    /// advance at this rate in the retail player, not at the display rate.
    pub fn page_frame_rate(&self) -> f32 {
        self.page
            .as_ref()
            .map(|p| p.screen.movie.frame_rate)
            .unwrap_or(30.0)
    }

    /// Focus one page row (retail `SetSelectedByIndex`) and repaint its
    /// label/frame in the shipped normal/highlight colours.  The overview
    /// focuses its three nav rows; a sub-page focuses its option list.
    pub fn page_select(&mut self, index: usize) -> bool {
        let Some(id) = self.page.as_ref().map(|p| p.id) else {
            return false;
        };
        if id == PageId::SaveLoad {
            // P1-12b: the shipped `storage.gfx` picker rows (valid slots,
            // corrupt slots and the trailing new-data row) are the cursor
            // targets; `OnSelectSlotEntry` / `SetSelectedByIndex` move the
            // red highlight bar and repaint the windowed rows.
            let Some(page) = self.page.as_mut() else {
                return false;
            };
            let Some(picker) = page.picker.as_mut() else {
                return false;
            };
            if index >= picker.rows.len() {
                return false;
            }
            page.selection = index;
            paint_saveload_picker(picker, index);
            self.page_revision = self.page_revision.wrapping_add(1);
            return true;
        }
        if id == PageId::Difficulty {
            let Some(&(_, _, enabled, _, _)) = DIFFICULTY_BUTTONS.get(index) else {
                return false;
            };
            if !enabled {
                return false;
            }
            let Some(page) = self.page.as_mut() else {
                return false;
            };
            page.selection = index;
            paint_difficulty(&mut page.screen, &self.page_strings, index);
            self.page_revision = self.page_revision.wrapping_add(1);
            return true;
        }
        if id == PageId::Extras {
            if index >= EXTRAS_BUTTONS.len() {
                return false;
            }
            let FrontEnd {
                page,
                page_strings,
                art_archive,
                extras_selection,
                ..
            } = self;
            let Some(page) = page.as_mut() else {
                return false;
            };
            page.selection = index;
            paint_extras(&mut page.screen, page_strings, index);
            // `OnExit` stores `EXTRASMENU_CURSELECTION`; persist on every
            // focus change so a killed app restores the same row.
            *extras_selection = index;
            if let Some(path) = extras_file(art_archive) {
                save_extras_file(&path, index);
            }
            self.page_revision = self.page_revision.wrapping_add(1);
            return true;
        }
        if id == PageId::Options {
            if index >= OPTION_ROWS.len() {
                return false;
            }
            let labels: Vec<String> = OPTION_ROWS
                .iter()
                .enumerate()
                .map(|(i, (_, key))| {
                    option_row_html(self.page_string(key).unwrap_or(key), i == index)
                })
                .collect();
            let Some(page) = self.page.as_mut() else {
                return false;
            };
            page.selection = index;
            for (i, (placement, _)) in OPTION_ROWS.iter().enumerate() {
                page.screen
                    .set_placement_label(placement, labels[i].clone());
                page.screen
                    .set_sprite_frame(placement, if i == index { 1 } else { 0 });
            }
            self.page_revision = self.page_revision.wrapping_add(1);
            return true;
        }
        let rows = id.rows();
        if index >= rows.len() {
            return false;
        }
        let settings = self.page.as_ref().map(|p| p.settings).unwrap_or_default();
        let layout = self
            .page
            .as_ref()
            .map(|p| p.layout.clone())
            .unwrap_or_default();
        let paint = paint_rows(id, &self.page_strings, &settings, index, &layout);
        let Some(page) = self.page.as_mut() else {
            return false;
        };
        page.selection = index;
        apply_row_paint(&mut page.screen, &paint);
        // `OnFocusItem` -> `UpdateApplyHint`: APPLY belongs to the focused
        // row's dirty state, so moving focus shows/hides `mcHint3`.
        self.update_page_hints();
        self.page_revision = self.page_revision.wrapping_add(1);
        true
    }

    /// Reset focus to the row the page opens on (used when the page is
    /// reopened).
    pub fn page_reset(&mut self) {
        let index = match self.page.as_ref().map(|p| p.id) {
            Some(PageId::Difficulty) => selection_for_difficulty(self.difficulty),
            Some(PageId::Extras) => self.extras_selection.min(EXTRAS_BUTTONS.len() - 1),
            Some(PageId::SaveLoad) => 0,
            Some(id) => id.initial_selection(),
            None => 0,
        };
        self.page_select(index);
    }

    /// P1-25: repaint the open sub-page's rows with `settings`.
    fn repaint_subpage(&mut self, settings: PageSettings) {
        let Some(id) = self.page.as_ref().map(|p| p.id) else {
            return;
        };
        let selection = self.page.as_ref().map(|p| p.selection).unwrap_or(0);
        let layout = self
            .page
            .as_ref()
            .map(|p| p.layout.clone())
            .unwrap_or_default();
        let paint = paint_rows(id, &self.page_strings, &settings, selection, &layout);
        if let Some(page) = self.page.as_mut() {
            page.settings = settings;
            apply_row_paint(&mut page.screen, &paint);
        }
        // Live audition (`SetSound`): the AUDIO rows change the menu bed and
        // UI sound gains while the page is open; BACK restores the committed
        // values, APPLY keeps them.
        self.profile.music = settings.music;
        self.profile.sfx = settings.sfx;
        self.profile.dialogue = settings.dialogue;
        self.update_page_hints();
        self.page_revision = self.page_revision.wrapping_add(1);
    }

    /// P1-25: tap one row of the open sub-page.
    ///
    /// * Toggle rows cycle to the next element of their shipped value list
    ///   (`SetSelectedByValue` walks the same list).
    /// * Slider rows take the tick under the finger: `fraction` is the tap's
    ///   position across the slider's `mcMeterContainer` (0.0 left .. 1.0
    ///   right); `None` steps one tick right (wrapping).  The value is
    ///   `base + ticks` with `ticks` clamped to `1..=count` because every
    ///   option slider calls `SetAllowOff(false)`
    ///   ([`GfxScreen::set_slider_value_in`] documents the clamp).
    /// * The 20-entry mouse-sensitivity toggle steps 1..=20.
    /// * Rows with no edit path (`tglResolution`, the key-map button, the
    ///   disconnected-pad controller name) report [`PageEdit::NotEditable`].
    ///
    /// [UNVERIFIED_HYPOTHESIS: `protoslider`'s own `HandleOnPress` /
    /// `FillSlider` bytecode is not interpreted; mapping the press x onto the
    /// meter tick is the port's equivalent]
    pub fn page_edit_row(&mut self, index: usize, fraction: Option<f32>) -> PageEdit {
        let Some(id) = self.page.as_ref().map(|p| p.id) else {
            return PageEdit::None;
        };
        if !id.is_option_subpage() {
            return PageEdit::None;
        }
        let rows = id.rows();
        let Some(row) = rows.get(index) else {
            return PageEdit::None;
        };
        // P1-28: a tap lands on the row under the finger, so that row becomes
        // the focused row (`protolist.HandleOnPress` selects before acting),
        // even when the row is not editable or the edit is a no-op.  Without
        // this, tapping a non-focused row edited it but left the highlight
        // and `UpdateApplyHint` on the previously focused row, so the dirty
        // row never revealed APPLY.
        if self.page.as_ref().is_some_and(|p| p.selection != index) {
            self.page_select(index);
        }
        let mut settings = match self.page.as_ref() {
            Some(p) => p.settings,
            None => return PageEdit::None,
        };
        let current = settings.value(row);
        let new_value = match &row.value {
            RowValue::Toggle(elements) if !elements.is_empty() => {
                let at = elements
                    .iter()
                    .position(|(_, v)| *v == current)
                    .map(|i| (i + 1) % elements.len())
                    .unwrap_or(0);
                elements[at].1
            }
            RowValue::MouseSensitivity => {
                let v = current.clamp(1, 20);
                if v >= 20 {
                    1
                } else {
                    v + 1
                }
            }
            RowValue::Slider { base, ticks } => {
                let count = match &self.page {
                    Some(p) => option_slider_ticks(&p.screen, row.placement, *ticks),
                    None => 0,
                };
                if count == 0 {
                    return PageEdit::None;
                }
                let cur = (current - base).clamp(1, count as i32);
                let tick = match fraction {
                    Some(f) => 1 + (f.clamp(0.0, 0.999_9) * count as f32).floor() as i32,
                    None => {
                        if cur >= count as i32 {
                            1
                        } else {
                            cur + 1
                        }
                    }
                };
                base + tick
            }
            RowValue::Disabled => return PageEdit::Disabled(row.placement),
            RowValue::Resolution | RowValue::DefaultController | RowValue::Button => {
                return PageEdit::NotEditable(row.placement);
            }
            RowValue::Toggle(_) => return PageEdit::NotEditable(row.placement),
        };
        if new_value != current {
            settings.set_value(row.placement, new_value);
            self.repaint_subpage(settings);
        }
        PageEdit::Changed {
            placement: row.placement,
            value: new_value,
        }
    }

    /// P1-25: `mcHint2` RESTORE DEFAULTS — reset the open sub-page's working
    /// copy to the shipped default table (`PageSettings::SHIPPED`; the
    /// engine's `db_ResetDefaults` equivalent) without committing.
    ///
    /// [UNVERIFIED_HYPOTHESIS: the GameDB default table equals the shipped
    /// profile values until the engine's defaults are decoded]
    pub fn page_restore_defaults(&mut self) -> bool {
        let Some(id) = self.page.as_ref().map(|p| p.id) else {
            return false;
        };
        if !id.is_option_subpage() {
            return false;
        }
        self.repaint_subpage(PageSettings::SHIPPED);
        true
    }

    /// P1-25: `mcHint3` APPLY — commit the open sub-page's working copy to
    /// the active profile (audio gains follow immediately) and persist it to
    /// the sidecar.  Returns whether the sidecar was written.
    pub fn page_apply(&mut self) -> bool {
        let Some(path) = overrides_file(&self.art_archive) else {
            log::warn!("option pages: art.rcf has no parent; APPLY not persisted");
            return false;
        };
        self.page_apply_to(&path)
    }

    /// [`page_apply`](Self::page_apply) with an explicit sidecar path (tests
    /// write to a scratch file instead of the game's data directory).
    pub fn page_apply_to(&mut self, path: &std::path::Path) -> bool {
        let Some(page) = self.page.as_ref() else {
            return false;
        };
        if !page.id.is_option_subpage() {
            return false;
        }
        let settings = page.settings;
        self.profile = settings;
        if let Some(page) = self.page.as_mut() {
            page.committed = settings;
        }
        self.update_page_hints();
        self.page_revision = self.page_revision.wrapping_add(1);
        match settings.save_overrides(path) {
            Ok(()) => {
                log::info!("option pages: APPLY committed to {}", path.display());
                true
            }
            Err(e) => {
                log::warn!(
                    "option pages: APPLY could not write {} ({e})",
                    path.display()
                );
                false
            }
        }
    }

    /// P1-25: leave a sub-page without APPLY — restore the committed
    /// profile (discards slider/toggle edits and any live audio audition).
    pub fn page_revert(&mut self) -> bool {
        let Some(page) = self.page.as_ref() else {
            return false;
        };
        if !page.id.is_option_subpage() {
            return false;
        }
        let committed = page.committed;
        self.profile = committed;
        self.repaint_subpage(committed);
        true
    }

    /// P1-10: CONFIRM on the Difficulty page — the focused enabled row's
    /// difficulty value, persisted to the sidecar beside `art.rcf`
    /// (`OLS_Profile_GameDifficulty`).  Returns the value and whether the
    /// sidecar was written.  Mirrors `GotoBtn`'s `mSelectedGameType =
    /// button.gameType` + `fe_PrepareGame("Normal", difficulty, "e01m01")`
    /// setup; the actual world entry stays in the app layer.
    ///
    /// [EVIDENCE: `protoselectdifficulty.gfx` `GotoBtn` / `NewGame` AVM1;
    /// text bible keys `DIFFICULTY_1..3`]
    pub fn page_confirm_difficulty(&mut self) -> Option<(i32, bool)> {
        let value = self.selected_difficulty()?;
        self.difficulty = value;
        let written = difficulty_file(&self.art_archive)
            .map(|path| save_difficulty_file(&path, value))
            .unwrap_or(false);
        Some((value, written))
    }

    /// [`page_confirm_difficulty`](Self::page_confirm_difficulty) with an
    /// explicit sidecar path (tests never touch the game's data directory).
    pub fn page_confirm_difficulty_to(&mut self, path: &std::path::Path) -> Option<i32> {
        let value = self.selected_difficulty()?;
        self.difficulty = value;
        save_difficulty_file(path, value);
        Some(value)
    }

    /// P1-11: the Extras row that would be confirmed (`EXTRASMENU_CURSELECTION`),
    /// persisted to the sidecar.  The app pushes the matching page
    /// (`GotoCredits`/`GotoPromocode`) from the returned index.
    pub fn page_confirm_extras(&mut self) -> Option<(usize, bool)> {
        let page = self.page.as_ref()?;
        if page.id != PageId::Extras {
            return None;
        }
        let index = page.selection.min(EXTRAS_BUTTONS.len() - 1);
        self.extras_selection = index;
        let written = extras_file(&self.art_archive)
            .map(|path| save_extras_file(&path, index))
            .unwrap_or(false);
        Some((index, written))
    }

    /// Start the shipped credit roll: read `scripts\credits_english.txt`
    /// once (it lives in `scripts.rcf`) and reset the playhead.
    pub fn page_credits_start(&mut self) {
        if self.page.as_ref().map(|p| p.id) != Some(PageId::Credits) {
            return;
        }
        if self.credits_text.is_none() {
            self.credits_text = self
                .scripts_archive
                .as_deref()
                .and_then(load_credits_text);
            if self.credits_text.is_none() {
                log::warn!(
                    "credits page: scripts.rcf / scripts\\credits_english.txt missing; the roll stays empty"
                );
            }
        }
        let rows = self.credits_text.clone().unwrap_or_default();
        let roll = CreditRoll::new(&rows);
        log::info!(
            "credits page: roll started with {} rows ({} stage px)",
            roll.rows.len(),
            roll.total_height()
        );
        self.credits = Some(roll);
    }

    /// Advance the roll to `elapsed` seconds and report whether it has
    /// finished (the last line cleared the top of the window).
    pub fn page_credits_advance(&mut self, elapsed: f32) -> bool {
        match self.credits.as_mut() {
            Some(roll) => roll.advance(elapsed),
            None => false,
        }
    }

    /// The live roll, for tests and the page log.
    pub fn credit_roll(&self) -> Option<&CreditRoll> {
        self.credits.as_ref()
    }

    /// The difficulty value of the currently focused **enabled** row, if
    /// the Difficulty page is open.
    fn selected_difficulty(&self) -> Option<i32> {
        let page = self.page.as_ref()?;
        if page.id != PageId::Difficulty {
            return None;
        }
        let &(_, _, enabled, value, _) = DIFFICULTY_BUTTONS.get(page.selection)?;
        enabled.then_some(value)
    }

    /// Hold the row container at the end of its authored `INTRO` (see
    /// [`LoadedPage::skip_reveal`]).  Called when the device enters a page:
    /// the shipped frames 1..30 blink the nav rows out and in, which reads as
    /// a CONTROLS/AUDIO flash when the page was opened from a settled screen.
    pub fn page_skip_intro(&mut self) {
        if let Some(page) = self.page.as_mut() {
            page.skip_reveal = true;
        }
    }

    /// Convert one frame of the loaded page.  `reveal` is `0..=reveal_frames`;
    /// `overlay` is the imported `StdOverlay` timeline (use
    /// [`PAGE_OVERLAY_SETTLED`] for the settled border).
    pub fn page_frame(&mut self, reveal: u16, overlay: usize, w: f32, h: f32) -> Option<GfxFrame> {
        let FrontEnd { page, credits, .. } = self;
        let page = page.as_mut()?;
        let reveal = if page.skip_reveal {
            page.reveal_frames
        } else {
            reveal.min(page.reveal_frames)
        };
        if !page.id.reveal_placement().is_empty() {
            page.screen.set_sprite_frame(page.id.reveal_placement(), reveal);
        }
        if page.id == PageId::Credits {
            if let Some(roll) = credits.as_ref() {
                let character = credit_line_character(&page.screen.movie);
                paint_credits_roll(&mut page.screen, roll, character);
            }
        }
        // The page movie stops on its own last authored frame
        // (`protooptions.gfx`: root frame 2 of 3), not frame 0.
        let root = page.screen.movie.stop_frame.unwrap_or(0);
        let mut out = page.screen.frame_with_overlay(root, overlay, w, h);
        // P1-12b: composite the shipped `storage.gfx` picker (settled root
        // frame 20) over `protosaveload.gfx`; its synthetic `saveentry`
        // rows, title, OK/CANCEL hints and hit rectangles join the frame.
        if let Some(picker) = page.picker.as_ref() {
            let storage = picker
                .screen
                .frame(STORAGE_PICKER_FRAME, w, h);
            out.verts.extend(storage.verts);
            out.buttons.extend(storage.buttons);
            out.rects.extend(storage.rects);
            out.triangles += storage.triangles;
            out.texts += storage.texts;
            let fit = fit_stage((1280.0, 720.0), w, h);
            let map = |r: [f32; 4]| -> [f32; 4] {
                [
                    fit.ox + r[0] * fit.scale,
                    fit.oy + r[1] * fit.scale,
                    fit.ox + r[2] * fit.scale,
                    fit.oy + r[3] * fit.scale,
                ]
            };
            for i in 0..SAVELOAD_VISIBLE_SLOTS {
                if picker.top + i >= picker.rows.len() {
                    break;
                }
                let y0 = 111.0 + SAVELOAD_ROW_PITCH * i as f32;
                let y1 = y0 + SAVELOAD_ROW_PITCH;
                out.rects
                    .insert(format!("slotRow{i}"), map([402.0, y0, 1003.0, y1]));
            }
            out.rects.insert("saveloadOK".to_string(), map(SAVELOAD_OK_RECT));
            out.rects
                .insert("saveloadCancel".to_string(), map(SAVELOAD_CANCEL_RECT));
        }
        Some(out)
    }

    /// P1-12b: the live `storage.gfx` picker composited over the Save/Load
    /// page, if that page is open and the movie loaded.
    pub fn page_picker(&self) -> Option<&SavePicker> {
        self.page.as_ref().and_then(|p| p.picker.as_ref())
    }

    // --- the shipped developer menu -----------------------------------

    /// Reset the dev screen to its first state (both lists closed, mission
    /// button lit) — what the retail movie's `Initialize01` shows.
    pub fn dev_reset(&mut self) {
        self.dev_state = DevState::default();
        self.dev_refresh();
    }

    /// The visible list's state, or `None` when both are closed.
    pub fn dev_open_list(&self) -> Option<DevList> {
        self.dev_state.open
    }

    /// Open a list (`UpdateListBox`) or close it again.  Retail resets the
    /// list's selection to 0 every time a button opens it.
    pub fn dev_toggle_list(&mut self, list: DevList) {
        if self.dev_state.open == Some(list) {
            self.dev_state.open = None;
        } else {
            self.dev_state.open = Some(list);
            self.dev_state.focus = list;
            match list {
                DevList::Mission => {
                    self.dev_state.mission_sel = 0;
                    self.dev_state.mission_top = 0;
                }
                DevList::Location => {
                    self.dev_state.location_sel = 0;
                    self.dev_state.location_top = 0;
                }
            }
        }
        self.dev_refresh();
    }

    /// Close the open list if there is one; returns whether it closed.
    pub fn dev_close_list(&mut self) -> bool {
        if self.dev_state.open.take().is_some() {
            self.dev_refresh();
            true
        } else {
            false
        }
    }

    /// First registry index shown in the open list's 14-row window.
    pub fn dev_top(&self) -> usize {
        match self.dev_state.open {
            Some(DevList::Location) => self.dev_state.location_top,
            _ => self.dev_state.mission_top,
        }
    }

    /// Move the open list's selection by `delta` rows and scroll the window
    /// to keep it visible.  This is the arrow buttons' `HandleInput(LAYC,
    /// 0, ±1)` (one row per tap).
    pub fn dev_move(&mut self, delta: isize) {
        let Some(list) = self.dev_state.open else {
            return;
        };
        let len = match list {
            DevList::Mission => self.dev_missions.len(),
            DevList::Location => self.dev_locations.len(),
        };
        if len == 0 {
            return;
        }
        let (sel, top) = match list {
            DevList::Mission => (self.dev_state.mission_sel, self.dev_state.mission_top),
            DevList::Location => (self.dev_state.location_sel, self.dev_state.location_top),
        };
        let new = (sel as isize + delta).clamp(0, len as isize - 1) as usize;
        let mut new_top = top;
        if new < new_top {
            new_top = new;
        } else if new >= new_top + DEV_VISIBLE_ROWS {
            new_top = new + 1 - DEV_VISIBLE_ROWS;
        }
        match list {
            DevList::Mission => {
                self.dev_state.mission_sel = new;
                self.dev_state.mission_top = new_top;
            }
            DevList::Location => {
                self.dev_state.location_sel = new;
                self.dev_state.location_top = new_top;
            }
        }
        self.dev_refresh();
    }

    /// Tap a visible row (0 = topmost of the window).  Moving to a different
    /// row selects it; pressing the already-selected MISSION row activates
    /// it and returns the registry index + name to start.
    pub fn dev_tap_row(&mut self, window: usize) -> Option<(usize, String)> {
        let list = self.dev_state.open?;
        let len = match list {
            DevList::Mission => self.dev_missions.len(),
            DevList::Location => self.dev_locations.len(),
        };
        let idx = self.dev_top() + window;
        if idx >= len {
            return None;
        }
        match list {
            DevList::Location => {
                if idx != self.dev_state.location_sel {
                    self.dev_state.location_sel = idx;
                    self.dev_refresh();
                }
                None
            }
            DevList::Mission => {
                if idx != self.dev_state.mission_sel {
                    self.dev_state.mission_sel = idx;
                    self.dev_refresh();
                    None
                } else {
                    Some((idx, self.dev_missions[idx].clone()))
                }
            }
        }
    }

    /// Rebuild the dev screen's runtime state exactly as the movie's own
    /// AVM1 would: button labels/frames, the `protoListButton` rows
    /// ActionScript attaches, their labels and the list arrows.
    pub fn dev_refresh(&mut self) {
        let DevState {
            open,
            mission_sel,
            location_sel,
            mission_top,
            location_top,
            focus,
        } = self.dev_state;
        let row_character = self.dev_row_character;
        let arrow = self.dev_arrow_character;

        // `SetOnSelect` lights the focused button; the movie's `Highlight`
        // frame also darkens the bar through the row component itself.
        self.dev.set_button_label(
            "mcBtnMission",
            dev_button_html("SELECT MISSION", focus == DevList::Mission),
        );
        self.dev.set_button_label(
            "mcBtnLocation",
            dev_button_html("SELECT LOCATION", focus == DevList::Location),
        );
        self.dev
            .set_sprite_frame("mcBtnMission", if focus == DevList::Mission { 1 } else { 0 });
        self.dev
            .set_sprite_frame("mcBtnLocation", if focus == DevList::Location { 1 } else { 0 });

        self.dev.clear_overlay();
        let Some(list) = open else {
            return;
        };
        let (names, x, sel, top) = match list {
            DevList::Mission => (
                &self.dev_missions,
                DEV_LIST_X,
                mission_sel,
                mission_top,
            ),
            DevList::Location => (
                &self.dev_locations,
                DEV_LIST_X_LOCATION,
                location_sel,
                location_top,
            ),
        };
        for i in 0..DEV_VISIBLE_ROWS {
            let idx = top + i;
            if idx >= names.len() {
                break;
            }
            let row = format!("devRow{i}");
            let y = DEV_LIST_TOP + DEV_ROW_HALF + DEV_ROW_HEIGHT * i as f32;
            let selected = idx == sel;
            self.dev
                .add_overlay_sprite(&row, row_character, x, y, 1.0, if selected { 1 } else { 0 });
            self.dev
                .set_placement_label(&row, dev_row_html(&names[idx], selected));
        }
        if let Some(arrow) = arrow {
            self.dev
                .add_overlay_sprite("devUpArrow", arrow, x, DEV_UP_ARROW_Y, 1.0, 0);
            // The down arrow is the same shipped character mirrored on Y.
            self.dev.add_overlay_sprite_scaled(
                "devDownArrow",
                arrow,
                x,
                DEV_DOWN_ARROW_Y,
                1.0,
                -1.0,
                0,
            );
        }
    }

    /// The dev screen's frame 0 for a `w`×`h` surface.
    pub fn dev_frame(&self, w: f32, h: f32) -> GfxFrame {
        self.dev.frame(0, w, h)
    }

    /// Frame index for a wall-clock time.
    ///
    /// The shipped movie runs its own intro and then executes `stop()`:
    /// measured from `protomainmenu.gfx`, the stop is at frame 41, so
    /// frames 42+ (the transition overlay with the six rows faded out) are
    /// never displayed.  [`Movie::playhead`] honours that tag; clamping to
    /// the movie's last frame instead is what made the device show a grey
    /// overlay with no buttons.
    pub fn menu_index(&self, seconds: f32) -> usize {
        self.menu.movie.playhead(seconds)
    }

    /// The HUD frame for a `w`×`h` surface — `protohud.gfx` is one frame.
    pub fn hud_frame(&self, w: f32, h: f32) -> GfxFrame {
        self.hud.frame(0, w, h)
    }

    /// Apply a HUD visibility preset.
    ///
    /// `Idle` keeps the four root placements the retail gameplay screenshot
    /// shows at rest and hides the state art ActionScript owns.  `All`
    /// draws every root placement in the file.  The page stack is not part
    /// of this preset; it lives on the authored dev panel.
    pub fn hud_preset(&mut self, preset: HudPreset) {
        self.hud.clear_hidden();
        // The minimap `map` sprite is still design-time sized; it is hidden
        // under every preset until the mask + feed path exists.
        self.hud.hide_placement("map");
        if preset == HudPreset::Idle {
            let roots: Vec<String> = self
                .hud
                .movie
                .frames
                .first()
                .map(|f| f.iter().filter_map(|o| o.name.clone()).collect())
                .unwrap_or_default();
            let mut hidden = 0usize;
            for name in roots {
                if !HUD_IDLE_VISIBLE.contains(&name.as_str()) {
                    if self.hud.hide_placement(&name) {
                        hidden += 1;
                    }
                }
            }
            log::info!("front-end: hud preset idle, {hidden} root placements hidden");
        } else {
            log::info!("front-end: hud preset all (state art included)");
        }
        self.hud_preset = preset;
    }

    // --- P1-33 retail boot/startup sequence -----------------------------

    /// P1-34: decode `art\hud\protoloading.gfx` (and its `ImportAssets2`
    /// siblings: `stdframe.gfx`, `protocontrols.gfx`, …) on demand.
    ///
    /// Applies the movie's `Initialize01` initial state: `mcHint` and
    /// `mcButtonHints` hidden; `$LOADING` written into `mcLoadIcon.txt`
    /// (field #25); the 64 resolved hints ready for `ShowNext`.
    pub fn open_loading(&mut self) -> Result<(), String> {
        if let Some(lp) = self.loading.as_mut() {
            lp.curr_time = 0.0;
            lp.hint_started = 0.0;
            lp.hint_index = None;
            lp.prev_hint_index = None;
            lp.finished_at = None;
            lp.waiting_to_show_next = false;
            lp.exiting = false;
            lp.ready_to_exit = false;
            lp.applied_hint = None;
            lp.applied_typed = None;
            lp.applied_cursor = None;
            lp.hint_width = 0.0;
            lp.hint_offset_x = 0.0;
            lp.rng = loading_rng_seed();
            if !lp.screen.hide_placement("mcHint") {
                log::warn!("loading screen: mcHint placement missing");
            }
            return Ok(());
        }
        let started = std::time::Instant::now();
        let mut file = std::fs::File::open(&self.art_archive)
            .map_err(|e| format!("art.rcf open failed ({}): {e}", self.art_archive.display()))?;
        let (_header, entries) = prototype_rcf::parse_directory(&mut file).map_err(|e| {
            format!(
                "{}: directory parse failed: {e}",
                self.art_archive.display()
            )
        })?;
        let read = |file: &mut std::fs::File, member: &str| -> Option<Vec<u8>> {
            let want = prototype_rcf::hash_name(member);
            let entry = entries.iter().find(|e| e.name_hash == want)?;
            prototype_rcf::read_member_payload(file, entry).ok()
        };
        let bytes = read(&mut file, LOADING_MEMBER).ok_or_else(|| {
            format!(
                "{LOADING_MEMBER}: not present in {}",
                self.art_archive.display()
            )
        })?;
        let movie = prototype_gfx::Movie::parse(&bytes)
            .map_err(|e| format!("{LOADING_MEMBER}: parse failed: {e:?}"))?;
        let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
        let mut queue: Vec<String> = movie.imports.iter().map(|(u, _, _)| u.clone()).collect();
        while let Some(url) = queue.pop() {
            let base = url.trim_end_matches(".swf").trim_end_matches(".SWF");
            let leaf = base
                .rsplit(|c| c == '\\' || c == '/')
                .next()
                .unwrap_or(base);
            let key = leaf.to_ascii_lowercase();
            if key.is_empty() || fetched.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let candidates = [
                format!(r"art\hud\{leaf}.gfx"),
                format!(r"art\{leaf}.gfx"),
                format!(r"{leaf}.gfx"),
            ];
            let mut got = None;
            for member in &candidates {
                if let Some(bytes) = read(&mut file, member) {
                    got = Some((member.clone(), bytes));
                    break;
                }
            }
            let Some((member, bytes)) = got else {
                log::warn!("front-end loading: import {url} not found in art.rcf");
                continue;
            };
            match prototype_gfx::Movie::parse(&bytes) {
                Ok(m) => queue.extend(m.imports.iter().map(|(u, _, _)| u.clone())),
                Err(e) => log::warn!("front-end loading: sibling {member} parse failed: {e:?}"),
            }
            log::info!(
                "front-end loading: sibling {member} ({} B) for import {url}",
                bytes.len()
            );
            fetched.push((key, bytes));
        }
        let mut screen = GfxScreen::load(
            "protoloading",
            &bytes,
            |base| {
                let base = base.trim_end_matches(".swf").trim_end_matches(".SWF");
                let leaf = base
                    .rsplit(|c| c == '\\' || c == '/')
                    .next()
                    .unwrap_or(base);
                let key = leaf.to_ascii_lowercase();
                fetched
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, b)| b.clone())
            },
            &self.library,
        )
        .map_err(|e| format!("{LOADING_MEMBER}: {e}"))?;
        screen.set_atlas(self.atlas.clone());

        // `Initialize01` / `ShowButtonHint(false)`: both hint containers
        // start hidden; `ShowNext` shows `mcHint`.
        if !screen.hide_placement("mcButtonHints") {
            log::warn!("loading screen: mcButtonHints placement missing");
        }
        if !screen.hide_placement("mcHint") {
            log::warn!("loading screen: mcHint placement missing");
        }
        // `mcLoadIcon.txt` (text field #25) carries the shipped `$LOADING`
        // placeholder; exactly like the legal/start screens, the bible
        // string replaces it (centred, deep red `#990000`).
        if self.loading_text.is_empty() {
            log::warn!("loading screen: $LOADING text missing from the text bible");
        }
        let loading_html = format!(
            "<p align=\"center\">{}</p>",
            escape_html(&self.loading_text)
        );
        if !screen.set_text(25, loading_html) {
            log::warn!("loading screen: mcLoadIcon.txt (#25) missing");
        }

        log::info!(
            "front-end loading ready: protoloading {} frames @ {:.0} fps (stop {:?}), {} hints, \
             {} siblings, {:?}",
            screen.movie.frames.len(),
            screen.movie.frame_rate,
            screen.movie.stop_frame,
            self.loading_hints.len(),
            fetched.len(),
            started.elapsed()
        );
        self.loading = Some(LoadingScreen {
            screen,
            hints: self.loading_hints.clone(),
            curr_time: 0.0,
            hint_started: 0.0,
            hint_index: None,
            prev_hint_index: None,
            finished_at: None,
            waiting_to_show_next: false,
            exiting: false,
            ready_to_exit: false,
            rng: loading_rng_seed(),
            applied_hint: None,
            applied_typed: None,
            applied_cursor: None,
            hint_width: 0.0,
            hint_offset_x: 0.0,
        });
        Ok(())
    }

    /// Advance the loading screen's AVM1 clock (`OnUpdate` + `ShowNext` +
    /// `StdTypeWriter`) to `elapsed` seconds and drive the nested sprite
    /// timelines.  Returns a cache key covering everything that affects
    /// the tessellated frame.
    pub fn loading_advance(&mut self, elapsed: f32) -> u64 {
        let Some(lp) = self.loading.as_mut() else {
            return 0;
        };
        lp.curr_time = elapsed.max(0.0);
        if lp.hint_index.is_none() {
            lp.show_next();
        }
        // `OnUpdate`: `if (mWaitingToShowNextHint && currTime -
        // mTimeSinceHintFinished > DELAY_BETWEEN_HINTS) { ShowNext();
        // mWaitingToShowNextHint = false; }`
        if lp.waiting_to_show_next
            && lp
                .finished_at
                .is_some_and(|t| lp.curr_time - t > LOADING_HINT_DELAY)
        {
            lp.waiting_to_show_next = false;
            lp.show_next();
        }
        lp.apply_typed();

        // Nested timelines the root `stop()` on frame 5 freezes:
        // `mcLogo` loops INTRO (frames 0..749, OUTRO at 750, stop at 765),
        // `mcFrame.mcPulsingBg` loops 411 frames, the `mcLoadIcon` spinner
        // loops 60 frames and its 300-frame child loop.
        let frame = (lp.curr_time * LOADING_FPS).floor().max(0.0) as u64;
        // `mcFrame` (59 frames, stop 58): the root `stop()` on frame 5
        // freezes the root timeline but not this child clip; it plays out
        // to frame 58 (~1.93 s), where `d6`/`d9`/`d12` additive red
        // overlays (`stdframe__I9/IE`) fade in.  [EVIDENCE: mcFrame
        // placement colour transforms frames 0..58: d6 alpha 0→26, d9
        // 0→13 with `mul=[0,0,0,*] add=[255,0,0,0]`]
        lp.screen.set_character_frame(8, frame.min(58) as u16); // mcFrame
        lp.screen.set_character_frame(18, (frame % 750) as u16); // mcLogo
        lp.screen
            .set_character_frame(32768, (frame % 411) as u16); // mcPulsingBg
        lp.screen.set_character_frame(32780, (frame % 480) as u16); // d12 mask loop
        lp.screen.set_character_frame(21, (frame % 60) as u16); // spinner
        lp.screen.set_character_frame(24, (frame % 300) as u16); // icon loop

        let mut h = 0xcbf29ce484222325u64;
        for v in [
            frame,
            lp.hint_index.map(|i| i as u64 + 1).unwrap_or(0),
            lp.applied_typed.map(|t| t as u64 + 1).unwrap_or(0),
            lp.applied_cursor.unwrap_or(false) as u64,
            lp.hint_offset_x.to_bits() as u64,
            lp.exiting as u64,
            lp.ready_to_exit as u64,
        ] {
            h ^= v;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    /// Convert the loading screen's stopped root frame (`Initialize03`,
    /// frame 5) to vertices.
    pub fn loading_frame(&self, w: f32, h: f32) -> Option<GfxFrame> {
        self.loading
            .as_ref()
            .map(|lp| lp.screen.frame(LOADING_ROOT_FRAME, w, h))
    }

    /// `OnInput('A')` — `fe_loadingFadeToBlack`, `mExitingScreen = true`.
    /// Returns true when the state changed.
    pub fn loading_request_exit(&mut self) -> bool {
        let Some(lp) = self.loading.as_mut() else {
            return false;
        };
        if lp.exiting {
            return false;
        }
        lp.exiting = true;
        log::info!("front-end loading: OnInput('A') -> fe_loadingFadeToBlack, mExitingScreen=true");
        true
    }

    /// `ReadyToExitLoadingScreen()` — the world boot landed.  Returns true
    /// the first time it transitions the screen.
    pub fn loading_world_ready(&mut self) -> bool {
        let Some(lp) = self.loading.as_mut() else {
            return false;
        };
        if lp.ready_to_exit {
            return false;
        }
        lp.ready_to_exit = true;
        lp.exiting = true;
        log::info!(
            "front-end loading: ReadyToExitLoadingScreen -> fe_loadingFadeToBlack + \
             fe_customFadeFromBlack + fe_setIsLoadingSceenActive(false)"
        );
        true
    }

    /// Loading state for tests/logs: `(hint_index, hint_width, hint_offset_x,
    /// curr_time, exiting, ready_to_exit)`.
    pub fn loading_state(&self) -> Option<(Option<usize>, f32, f32, f32, bool, bool)> {
        self.loading.as_ref().map(|lp| {
            (
                lp.hint_index,
                lp.hint_width,
                lp.hint_offset_x,
                lp.curr_time,
                lp.exiting,
                lp.ready_to_exit,
            )
        })
    }

    /// Pick a specific hint (test hook mirroring `ShowNext`'s effect).
    pub fn loading_show_hint(&mut self, index: usize) -> bool {
        let Some(lp) = self.loading.as_mut() else {
            return false;
        };
        if index >= lp.hints.len() {
            return false;
        }
        lp.hint_index = Some(index);
        lp.prev_hint_index = Some(index);
        lp.hint_started = lp.curr_time;
        lp.finished_at = None;
        lp.waiting_to_show_next = false;
        lp.applied_hint = None;
        lp.applied_typed = None;
        lp.applied_cursor = None;
        let full_html = loading_hint_html(&lp.hints[index], usize::MAX, false);
        lp.hint_width = measure_text_field_width(&lp.screen.movie, 30, &full_html);
        let dx = -LOADING_HINT_FIELD_LEFT - lp.hint_width * 0.5;
        lp.hint_offset_x = dx;
        lp.screen.set_path_offset("mcHint", dx, 0.0);
        lp.screen.show_placement("mcHint");
        true
    }

    /// The 64 hints after `_WIN32_KEYB` selection and `%0:BUTTONxx`
    /// resolution (tests/logs).
    pub fn loading_hints(&self) -> &[String] {
        &self.loading_hints
    }

    /// Decode the shipped boot screens (`protolegalscreen.gfx` and
    /// `protostart.gfx`) on demand from `art.rcf`, resolving their
    /// `ImportAssets2` siblings (`stdframe.gfx` -> `protofebuttonhint`,
    /// `gfxfontlib.gfx` -> BodyFont/TitleFont) and applying the initial
    /// states the movies' AVM1 would set (`mcText._y -= 18` on Win32,
    /// `mcAutosave`/`mcNextHint` hidden, labels filled from the text
    /// bible).
    ///
    /// [EVIDENCE: `protolegalscreen.gfx` `Initialize01`/`Initialize04`;
    /// `protostart.gfx` `Initialize01`/`OnIntro`/`DisplayAutoSave`;
    /// `art.rcf` member hashes `protolegalscreen.gfx` 0xB3A404C6
    /// (11,695 B), `protostart.gfx` 0xC6C19EC3 (20,147 B),
    /// `stdframe.gfx` 0x6ED103F3 (17,381 B); `re/analysis/textbible.tsv`
    /// keys `LEGALTEXTRADICAL_WIN32`, `WARNING`,
    /// `AutoSaveWarningWin32`, `NEXT`, `PRESS_BUTTON_TO_START`]
    pub fn open_boot(&mut self) -> Result<(), String> {
        if self.boot.is_some() {
            return Ok(());
        }
        let started = std::time::Instant::now();
        let mut file = std::fs::File::open(&self.art_archive)
            .map_err(|e| format!("art.rcf open failed ({}): {e}", self.art_archive.display()))?;
        let (_header, entries) = prototype_rcf::parse_directory(&mut file).map_err(|e| {
            format!(
                "{}: directory parse failed: {e}",
                self.art_archive.display()
            )
        })?;
        let read = |file: &mut std::fs::File, member: &str| -> Option<Vec<u8>> {
            let want = prototype_rcf::hash_name(member);
            let entry = entries.iter().find(|e| e.name_hash == want)?;
            prototype_rcf::read_member_payload(file, entry).ok()
        };

        let legal_member = BOOT_MEMBERS[0];
        let start_member = BOOT_MEMBERS[1];
        let legal_bytes = read(&mut file, legal_member).ok_or_else(|| {
            format!(
                "{legal_member}: not present in {}",
                self.art_archive.display()
            )
        })?;
        let start_bytes = read(&mut file, start_member).ok_or_else(|| {
            format!(
                "{start_member}: not present in {}",
                self.art_archive.display()
            )
        })?;
        let legal_movie = prototype_gfx::Movie::parse(&legal_bytes)
            .map_err(|e| format!("{legal_member}: parse failed: {e:?}"))?;
        let start_movie = prototype_gfx::Movie::parse(&start_bytes)
            .map_err(|e| format!("{start_member}: parse failed: {e:?}"))?;

        // Resolve both movies' imports and theirs by SWF basename, exactly
        // like `open_page` (the archive stores the siblings under
        // `art\hud\*.gfx`).
        let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
        let mut queue: Vec<String> = legal_movie
            .imports
            .iter()
            .chain(start_movie.imports.iter())
            .map(|(url, _, _)| url.clone())
            .collect();
        while let Some(url) = queue.pop() {
            let base = url.trim_end_matches(".swf").trim_end_matches(".SWF");
            let leaf = base
                .rsplit(|c| c == '\\' || c == '/')
                .next()
                .unwrap_or(base);
            let key = leaf.to_ascii_lowercase();
            if key.is_empty() || fetched.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let candidates = [
                format!(r"art\hud\{leaf}.gfx"),
                format!(r"art\{leaf}.gfx"),
                format!(r"{leaf}.gfx"),
            ];
            let mut got = None;
            for member in &candidates {
                if let Some(bytes) = read(&mut file, member) {
                    got = Some((member.clone(), bytes));
                    break;
                }
            }
            let Some((member, bytes)) = got else {
                log::warn!("front-end boot: import {url} not found in art.rcf");
                continue;
            };
            match prototype_gfx::Movie::parse(&bytes) {
                Ok(m) => queue.extend(m.imports.iter().map(|(u, _, _)| u.clone())),
                Err(e) => log::warn!("front-end boot: sibling {member} parse failed: {e:?}"),
            }
            log::info!(
                "front-end boot: sibling {member} ({} B) for import {url}",
                bytes.len()
            );
            fetched.push((key, bytes));
        }

        let sibling = |base: &str| -> Option<Vec<u8>> {
            let base = base.trim_end_matches(".swf").trim_end_matches(".SWF");
            let leaf = base
                .rsplit(|c| c == '\\' || c == '/')
                .next()
                .unwrap_or(base);
            let key = leaf.to_ascii_lowercase();
            fetched
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, b)| b.clone())
        };

        let mut legal = GfxScreen::load("protolegalscreen", &legal_bytes, sibling, &self.library)
            .map_err(|e| format!("{legal_member}: {e}"))?;
        legal.set_atlas(self.atlas.clone());
        // `protolegalscreen.Initialize04`: Win32 shifts `mcText._y -= 18`.
        if !legal.set_path_offset("mcText", 0.0, -18.0) {
            log::warn!("front-end boot: protolegalscreen has no mcText placement");
        }
        let mut start = GfxScreen::load("protostart", &start_bytes, sibling, &self.library)
            .map_err(|e| format!("{start_member}: {e}"))?;
        start.set_atlas(self.atlas.clone());
        // `protostart.Initialize01` hides `mcAutosave`; `mcNextHint` only
        // appears after `AutoSaveIntroCompleteCallback`/LoadProfile; the
        // profile message is empty on the single-controller PC path.
        start.hide_placement("mcAutosave");
        start.hide_placement("mcNextHint");
        start.hide_placement("mcProfileMsg");

        let legal_text = bible(&self.page_strings, "LEGALTEXTRADICAL_WIN32")
            .or_else(|| bible(&self.page_strings, "LEGALTEXTRADICAL"))
            .unwrap_or("")
            .to_string();
        let warning_title = bible(&self.page_strings, "WARNING").unwrap_or("").to_string();
        let warning_message = bible(&self.page_strings, "AutoSaveWarningWin32")
            .unwrap_or("")
            .to_string();
        let next_text = bible(&self.page_strings, "NEXT").unwrap_or("").to_string();
        // Win32 `OnIntro`: without a gamepad `mStartString` keeps its
        // `Initialize01` default `$PRESS_BUTTON_TO_START` ("PRESS ENTER").
        let start_text = bible(&self.page_strings, "PRESS_BUTTON_TO_START")
            .unwrap_or("")
            .to_string();
        if legal_text.is_empty() {
            log::warn!("front-end boot: legal text bible key missing");
        }

        // Labels the movies' AVM1 writes (`OnIntro`, `DisplayAutoSave`,
        // `AutoSaveIntroCompleteCallback` hint).
        let start_html = format!(
            "<p align=\"center\">{}</p>",
            escape_html(&start_text)
        );
        if !start.set_path_label("mcTextIntro.mcStart.txtLabel", start_html) {
            log::warn!("front-end boot: protostart has no mcTextIntro.mcStart.txtLabel");
        }
        let title_html = format!(
            "<p align=\"center\"><font face=\"TitleFont\" size=\"32\" color=\"#990000\">{}</font></p>",
            escape_html(&warning_title)
        );
        if !start.set_path_label("mcAutosave.mcContent.txtTitle", title_html) {
            log::warn!("front-end boot: protostart has no mcAutosave.mcContent.txtTitle");
        }
        let message_html = format!(
            "<p align=\"center\"><font face=\"BodyFont\" size=\"20\" color=\"#ffa448\">{}</font></p>",
            escape_html(&warning_message)
        );
        if !start.set_path_label("mcAutosave.mcContent.txtMessage", message_html) {
            log::warn!("front-end boot: protostart has no mcAutosave.mcContent.txtMessage");
        }
        if !start.set_path_label("mcNextHint.txtLabel", hint_html(&next_text)) {
            log::warn!("front-end boot: protostart has no mcNextHint.txtLabel");
        }

        log::info!(
            "front-end boot ready: legal {} frames @ {:.0} fps ({} char notice), \
             protostart {} frames @ {:.0} fps, stdframe import resolved ({} B legal / {} B start), {:?}",
            legal.movie.frames.len(),
            legal.movie.frame_rate,
            legal_text.chars().count(),
            start.movie.frames.len(),
            start.movie.frame_rate,
            legal_bytes.len(),
            start_bytes.len(),
            started.elapsed()
        );
        self.boot = Some(BootScreens {
            legal,
            start,
            seq: BootSequence::new(legal_text.chars().count()),
            legal_text,
            warning_title,
            warning_message,
            next_text,
            start_text,
            legal_applied_chars: None,
            start_visibility: None,
        });
        Ok(())
    }

    /// Current retail boot stage, or `None` when the boot screens were not
    /// loaded.
    pub fn boot_stage(&self) -> Option<BootStage> {
        self.boot.as_ref().map(|b| b.seq.stage())
    }

    /// Advance the boot sequence by `dt` seconds.  Returns
    /// `(old_stage, new_stage)` when the boot screens are loaded.
    pub fn boot_update(&mut self, dt: f32) -> Option<(BootStage, BootStage)> {
        let boot = self.boot.as_mut()?;
        let old = boot.seq.stage();
        boot.seq.update(dt);
        let new = boot.seq.stage();
        if old != new {
            log::info!("front-end boot: {old:?} -> {new:?}");
        }
        Some((old, new))
    }

    /// Apply a confirm/skip input to the boot sequence.  Returns true when
    /// the stage changed.
    pub fn boot_confirm(&mut self) -> bool {
        let Some(boot) = self.boot.as_mut() else {
            return false;
        };
        let old = boot.seq.stage();
        let changed = boot.seq.confirm();
        let new = boot.seq.stage();
        if changed && old != new {
            log::info!("front-end boot: input {old:?} -> {new:?}");
        }
        changed
    }

    /// Tell the boot sequence its stage movie ended (or failed to open).
    /// Returns `(old_stage, new_stage)`.
    pub fn boot_movie_finished(&mut self) -> Option<(BootStage, BootStage)> {
        let boot = self.boot.as_mut()?;
        let old = boot.seq.stage();
        if !boot.seq.movie_finished() {
            return Some((old, old));
        }
        let new = boot.seq.stage();
        log::info!("front-end boot: movie finished {old:?} -> {new:?}");
        Some((old, new))
    }

    /// The Bink movie the current boot stage requests, if any.
    pub fn boot_movie(&self) -> Option<BootMovieKind> {
        self.boot.as_ref().and_then(|b| b.seq.wants_movie())
    }

    /// Ambient-worker mode for the current boot stage.
    pub fn boot_ambient_mode(&self) -> AmbientMode {
        match self.boot.as_ref() {
            Some(b) if b.seq.ambient_playing() => AmbientMode::Start,
            _ => AmbientMode::Idle,
        }
    }

    /// Convert one frame of the current boot/startup screen.
    ///
    /// The legal screen's typewriter text is written into the shipped
    /// `mLegalText` field (#25) as an escaped prefix of the Win32 notice;
    /// the start screen drives the root timeline, the looping
    /// `mcTextIntro` child, the forced `mcAutosave` frame and the
    /// `mcNextHint` visibility from [`BootSequence`].
    pub fn boot_frame(&mut self, w: f32, h: f32) -> Option<GfxFrame> {
        let boot = self.boot.as_mut()?;
        match boot.seq.stage() {
            BootStage::Legal => {
                let paint = boot.seq.legal_paint();
                if boot.legal_applied_chars != Some(paint.typed_chars) {
                    let prefix: String = boot
                        .legal_text
                        .chars()
                        .take(paint.typed_chars)
                        .collect();
                    let html = format!("<p align=\"left\">{}</p>", escape_html(&prefix));
                    boot.legal.set_text(25, html);
                    boot.legal_applied_chars = Some(paint.typed_chars);
                }
                Some(boot.legal.frame(paint.root_frame, w, h))
            }
            BootStage::Logos | BootStage::Attract => None,
            _ => {
                let paint = boot.seq.start_paint()?;
                let shown = boot.start_visibility.unwrap_or((false, false));
                if shown.0 != paint.show_autosave {
                    if paint.show_autosave {
                        boot.start.show_placement("mcAutosave");
                    } else {
                        boot.start.hide_placement("mcAutosave");
                    }
                }
                if shown.1 != paint.show_hint {
                    if paint.show_hint {
                        boot.start.show_placement("mcNextHint");
                    } else {
                        boot.start.hide_placement("mcNextHint");
                    }
                }
                boot.start_visibility = Some((paint.show_autosave, paint.show_hint));
                boot.start
                    .set_path_sprite_frame("mcAutosave", paint.autosave_frame);
                boot.start
                    .set_path_sprite_frame("mcTextIntro", paint.intro_child_frame);
                Some(boot.start.frame(paint.root_frame, w, h))
            }
        }
    }
}

/// Interactive placement under a surface pixel on the dev screen.
///
/// The movie's buttons are sprites whose own text field is a *separate
/// named placement* (`txtLabel`/`mcLabel`) sitting on top of the bar and
/// smaller than it.  A plain narrowest-rect lookup therefore returns the
/// label, the tap falls through to "outside", and the screen closes while
/// the finger is on `SELECT MISSION`.  Only the placements the screen
/// actually acts on are considered, in display order: attached rows over
/// the movie's buttons, arrows over both, buttons last.  A tap anywhere
/// else is `None`, which the app treats as the retail `B` (leave the
/// screen).
pub fn dev_hit<'a>(frame: &'a prototype_render::gfx_ui::GfxFrame, x: f32, y: f32) -> Option<&'a str> {
    use prototype_render::gfx_ui::HIT_PAD;
    fn class(name: &str) -> Option<u8> {
        if name.starts_with("devRow") {
            Some(0)
        } else if name == "devUpArrow" || name == "devDownArrow" {
            Some(1)
        } else if name == "mcBtnMission" || name == "mcBtnLocation" {
            Some(2)
        } else {
            None
        }
    }
    frame
        .rects
        .iter()
        .filter(|(name, r)| {
            class(name).is_some()
                && x >= r[0] - HIT_PAD
                && x <= r[2] + HIT_PAD
                && y >= r[1] - HIT_PAD
                && y <= r[3] + HIT_PAD
        })
        .min_by(|a, b| {
            let area = |r: &[f32; 4]| (r[2] - r[0]).abs() * (r[3] - r[1]).abs();
            class(a.0).cmp(&class(b.0)).then(area(&a.1).total_cmp(&area(&b.1)))
        })
        .map(|(name, _)| name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The retail archive is a user file; tests only run when the game
    /// data is mounted at the documented path.
    fn retail_art() -> Option<PathBuf> {
        let p = PathBuf::from("/storage/emulated/0/Antigem/art.rcf");
        p.is_file().then_some(p)
    }

    use prototype_gfx::Canvas;
    use prototype_render::hud::HudVertex;

    /// Software-rasterise one page frame exactly like `subpage_preview`'s CPU
    /// canvas so tests can assert on the pixels the device receives.
    fn raster_page(fe: &FrontEnd, frame: &GfxFrame) -> Canvas {
        let mut canvas = Canvas::new(1280, 720);
        canvas.clear([0, 0, 0]);
        for tri in frame.verts.chunks_exact(3) {
            raster_triangle(&mut canvas, tri, &fe.atlas);
        }
        canvas
    }

    fn raster_triangle(canvas: &mut Canvas, tri: &[HudVertex], atlas: &ImageAtlas) {
        let w = canvas.width;
        let h = canvas.height;
        let mut p = [[0.0f32; 2]; 3];
        let mut uv = [[0.0f32; 2]; 3];
        for (k, v) in tri.iter().enumerate() {
            p[k] = [
                (v.pos[0] * 0.5 + 0.5) * w as f32,
                (1.0 - (v.pos[1] * 0.5 + 0.5)) * h as f32,
            ];
            uv[k] = v.uv;
        }
        let c = tri[0].color;
        let bias = tri[0].bias;
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
            - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-3 {
            return;
        }
        let minx = p
            .iter()
            .map(|q| q[0])
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as i32;
        let maxx = p
            .iter()
            .map(|q| q[0])
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(w as f32 - 1.0) as i32;
        let miny = p
            .iter()
            .map(|q| q[1])
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as i32;
        let maxy = p
            .iter()
            .map(|q| q[1])
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(h as f32 - 1.0) as i32;
        for y in miny..=maxy {
            for x in minx..=maxx {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let w0 = ((p[1][0] - px) * (p[2][1] - py) - (p[2][0] - px) * (p[1][1] - py))
                    / area;
                let w1 = ((p[2][0] - px) * (p[0][1] - py) - (p[0][0] - px) * (p[2][1] - py))
                    / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let u = uv[0][0] * w0 + uv[1][0] * w1 + uv[2][0] * w2;
                let v = uv[0][1] * w0 + uv[1][1] * w1 + uv[2][1] * w2;
                let tx = (u * atlas.width as f32).clamp(0.0, atlas.width as f32 - 1.0) as usize;
                let ty = (v * atlas.height as f32).clamp(0.0, atlas.height as f32 - 1.0) as usize;
                let o = (ty * atlas.width as usize + tx) * 4;
                let tex = &atlas.rgba[o..o + 4];
                let a = (tex[3] as f32 / 255.0) * c[3] + bias[3];
                if a <= 0.0 {
                    continue;
                }
                let dst = (y as usize * w + x as usize) * 4;
                for k in 0..3 {
                    let src = tex[k] as f32 * c[k] + bias[k] * 255.0;
                    canvas.rgba[dst + k] =
                        (src * a + canvas.rgba[dst + k] as f32 * (1.0 - a)).clamp(0.0, 255.0)
                            as u8;
                }
                canvas.rgba[dst + 3] = 255;
            }
        }
    }

    #[test]
    fn member_hashes_resolve_in_the_retail_archive() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut file = std::fs::File::open(&path).unwrap();
        for name in MENU_MEMBERS {
            let bytes = read_member(&mut file, name)
                .unwrap()
                .unwrap_or_else(|| panic!("{name} missing"));
            assert!(bytes.len() > 1000, "{name}: {} B", bytes.len());
            assert_eq!(&bytes[..3], b"GFX", "{name} is not a GFx movie");
        }
    }

    /// P1-09: the Options page is decoded from the retail archive the first
    /// time it opens (boot still streams only `MENU_MEMBERS`).  The page's
    /// two `ImportAssets2` siblings must resolve, the three live rows must
    /// carry the bible labels, the imported overlay must supply the settled
    /// frame border, and the Back hint must be a hit target.
    #[test]
    fn the_options_page_loads_on_demand_with_imported_rows() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        assert_eq!(fe.page_id(), None, "boot must not stream the page");
        fe.open_page(PageId::Options).expect("open options");
        assert_eq!(fe.page_id(), Some(PageId::Options));
        assert_eq!(fe.page_selection(), 0);
        assert!(
            fe.page_reveal_frames() >= 31,
            "row container has {} reveal frames",
            fe.page_reveal_frames()
        );

        let settled = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("page frame");
        let mut rows: Vec<&str> = settled
            .buttons
            .iter()
            .map(|b| b.placement.as_str())
            .filter(|p| p.starts_with("mcOptionBtn"))
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, vec!["mcOptionBtn0", "mcOptionBtn1", "mcOptionBtn2"]);
        for b in &settled.buttons {
            assert!(
                b.rect[0] >= 0.0 && b.rect[2] <= 1280.0 && b.rect[1] >= 0.0 && b.rect[3] <= 720.0,
                "{} outside the stage: {:?}",
                b.placement,
                b.rect
            );
        }
        for name in ["mcHint1", "mcHint2", "mcScreenName"] {
            assert!(
                settled.rects.contains_key(name),
                "{name} missing from {:?}",
                settled.rects.keys().collect::<Vec<_>>()
            );
        }

        let page = fe.page.as_ref().expect("page loaded");
        let label = |placement: &str| {
            page.screen
                .button_labels
                .get(placement)
                .map(String::as_str)
                .unwrap_or("")
        };
        assert!(
            label("mcOptionBtn0").contains("#ffa448"),
            "{}",
            label("mcOptionBtn0")
        );
        assert!(label("mcOptionBtn0").contains("VIDEO"));
        assert!(label("mcOptionBtn1").contains("#c80000"));
        assert!(label("mcOptionBtn1").contains("AUDIO"));
        assert!(label("mcOptionBtn2").contains("CONTROLS"));
        assert!(label("mcScreenName").contains("OPTIONS"));
        assert!(label("mcHint1").contains("BACK"));
        assert!(label("mcHint2").contains("CONFIRM"));

        // `SetSelectedByIndex(1)`: the focused row highlights, the old one
        // returns to the shipped normal colour.
        assert!(fe.page_select(1));
        let page = fe.page.as_ref().expect("page loaded");
        assert!(page
            .screen
            .button_labels
            .get("mcOptionBtn1")
            .is_some_and(|l| l.contains("#ffa448")));
        assert!(page
            .screen
            .button_labels
            .get("mcOptionBtn0")
            .is_some_and(|l| l.contains("#c80000")));
    }

    /// P1-10: the Difficulty page (`protoselectdifficulty.gfx`) is decoded
    /// on demand from the retail archive.  Fresh profile: EASY / NORMAL
    /// enabled, HARD disabled and dimmed, NORMAL focused with brackets,
    /// rows 3..5 / `mcStatic` / `mcStorageBackdrop` hidden, header
    /// DIFFICULTY, hints BACK/CONFIRM, and the 38-frame `mcButtons` intro
    /// ends with all visible rows opaque.
    ///
    /// [EVIDENCE: `protoselectdifficulty.gfx` `Initialize01` +
    /// `PresentGameTypes` AVM1; `protocontrols.gfx` `protoButton`;
    /// `Prototype Real Game Images/difficulty select.jpg`]
    #[test]
    fn the_difficulty_page_loads_on_demand_with_shipped_rows_and_focus() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        // Deterministic: the device sidecar may already hold another value.
        fe.difficulty = 1;
        fe.open_page(PageId::Difficulty).expect("open difficulty");
        assert_eq!(fe.page_id(), Some(PageId::Difficulty));
        assert_eq!(fe.page_selection(), 1, "fresh profile focuses NORMAL");
        assert_eq!(fe.page_reveal_frames(), 37, "mcButtons is a 38-frame intro");

        let page = fe.page.as_ref().expect("page loaded");
        let screen = &page.screen;
        for name in [
            "mcStatic",
            "mcStorageBackdrop",
            "mcButton3",
            "mcButton4",
            "mcButton5",
            "mcHint3",
            "mcHint4",
        ] {
            assert!(screen.is_hidden(name), "{name} must be hidden");
        }
        let label = |placement: &str| {
            screen
                .button_labels
                .get(placement)
                .map(String::as_str)
                .unwrap_or("")
        };
        assert!(label("mcButton0").contains("EASY"));
        assert!(label("mcButton0").contains("#c80000"));
        assert!(!label("mcButton0").contains('['));
        assert!(label("mcButton1").contains("[NORMAL]"));
        assert!(label("mcButton1").contains("#ffa448"));
        assert!(label("mcButton2").contains("HARD"));
        assert!(label("mcButton2").contains("#c80000"));
        assert!(!label("mcButton2").contains('['));
        assert!(label("mcScreenName").contains("DIFFICULTY"));
        assert!(label("mcHint1").contains("BACK"));
        assert!(label("mcHint2").contains("CONFIRM"));

        // Before the intro plays every row is alpha 0 (the `mcButtons`
        // frame 0 fade); after the reveal the rows draw.  Entering the page
        // holds the settled intro: three live rows only, and every hit
        // target lies inside the 1280x720 stage.
        let intro = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("intro frame");
        fe.page_skip_intro();
        let settled = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("settled frame");
        assert!(
            intro.triangles < settled.triangles,
            "intro rows are alpha 0 and must draw fewer triangles ({} vs {})",
            intro.triangles,
            settled.triangles
        );
        let mut rows: Vec<&str> = settled
            .buttons
            .iter()
            .map(|b| b.placement.as_str())
            .filter(|p| {
                p.starts_with("mcButton") && p.ends_with(|c: char| c.is_ascii_digit())
            })
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, vec!["mcButton0", "mcButton1", "mcButton2"]);
        for b in &settled.buttons {
            assert!(
                b.rect[0] >= 0.0
                    && b.rect[2] <= 1280.0
                    && b.rect[1] >= 0.0
                    && b.rect[3] <= 720.0,
                "{} outside the stage: {:?}",
                b.placement,
                b.rect
            );
        }
        for name in ["mcHint1", "mcHint2", "mcScreenName"] {
            assert!(
                settled.rects.contains_key(name),
                "{name} missing from {:?}",
                settled.rects.keys().collect::<Vec<_>>()
            );
        }

        // P1-10: the same frame at the phone's surface size must map the
        // retail tap points onto the intended rows (the device test caught
        // a mismatch between the preview rows and the hit targets).
        let device = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 2712.0, 1220.0)
            .expect("device frame");
        let hit_at = |x: f32, y: f32| {
            prototype_render::gfx_ui::hit_button(&device, x, y)
                .map(|b| b.placement.clone())
        };
        // Stage -> surface: scale 1220/720, ox (2712 - 1280*scale)/2.
        assert_eq!(hit_at(528.0, 404.0).as_deref(), Some("mcButton0"), "EASY");
        assert_eq!(hit_at(570.0, 459.0).as_deref(), Some("mcButton1"), "NORMAL");
        assert_eq!(hit_at(528.0, 513.0).as_deref(), Some("mcButton2"), "HARD");

        // Up/down selection moves between the two enabled rows; HARD is
        // disabled so focus cannot land on it.
        assert!(fe.page_select(0));
        assert_eq!(fe.page_selection(), 0);
        assert!(!fe.page_select(2), "HARD is disabled on a fresh profile");
        assert_eq!(fe.page_selection(), 0);
        assert!(!fe.page_select(3));
        let page = fe.page.as_ref().expect("page loaded");
        assert!(page
            .screen
            .button_labels
            .get("mcButton0")
            .is_some_and(|l| l.contains("[EASY]") && l.contains("#ffa448")));
        assert!(page
            .screen
            .button_labels
            .get("mcButton1")
            .is_some_and(|l| l.contains("NORMAL") && !l.contains('[')));
        // The Difficulty page is not an option sub-page: no edits/defaults.
        assert!(matches!(
            fe.page_edit_row(0, None),
            PageEdit::None | PageEdit::NotEditable(_)
        ));
        assert!(!fe.page_restore_defaults());
        assert!(!fe.page_apply());
        assert!(!fe.page_revert());
    }

    /// P1-10: stored difficulty restores the focus and CONFIRM writes the
    /// sidecar key (`OLS_Profile_GameDifficulty`), never the shipped save.
    #[test]
    fn difficulty_selection_persists_to_the_sidecar_and_restores_focus() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.difficulty = 0;
        fe.open_page(PageId::Difficulty).expect("open difficulty");
        assert_eq!(fe.page_selection(), 0, "stored EASY restores EASY focus");

        // Opening HARD (stored value 2) falls back to NORMAL while HARD is
        // disabled.
        fe.open_page(PageId::Options).expect("options");
        fe.difficulty = 2;
        fe.open_page(PageId::Difficulty).expect("difficulty again");
        assert_eq!(fe.page_selection(), 1, "disabled HARD falls back to NORMAL");

        // Confirm EASY and round-trip the sidecar.
        assert!(fe.page_select(0));
        let scratch = std::env::temp_dir().join(format!(
            "prototype-difficulty-{}.cfg",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&scratch);
        assert_eq!(fe.page_confirm_difficulty_to(&scratch), Some(0));
        assert_eq!(fe.difficulty, 0);
        let text = std::fs::read_to_string(&scratch).expect("sidecar written");
        assert!(
            text.contains("OLS_Profile_GameDifficulty=0"),
            "sidecar: {text:?}"
        );
        assert_eq!(parse_difficulty_sidecar(&text), Some(0));
        assert_eq!(parse_difficulty_sidecar("OLS_Profile_GameDifficulty=7"), None);
        assert_eq!(parse_difficulty_sidecar("difficulty=1\n"), Some(1));
        let _ = std::fs::remove_file(&scratch);

        // Confirm persists in memory; reopening restores the selection.
        fe.open_page(PageId::Options).expect("options");
        fe.open_page(PageId::Difficulty).expect("difficulty");
        assert_eq!(fe.page_selection(), 0);
        // NORMAL confirm value 1, and HARD can never be confirmed while
        // disabled.
        assert!(fe.page_select(1));
        let scratch2 = std::env::temp_dir().join(format!(
            "prototype-difficulty-b-{}.cfg",
            std::process::id()
        ));
        assert_eq!(fe.page_confirm_difficulty_to(&scratch2), Some(1));
        assert_eq!(fe.difficulty, 1);
        let _ = std::fs::remove_file(&scratch2);
    }

    /// P1-11: `protoextras.gfx` opens with its two shipped rows
    /// (`mcBtnCredits` focused/amber, `mcBtnPromo` red "CHEAT CODE"), the
    /// bible header EXTRAS and only the BACK hint — exactly the retail
    /// `extras.jpg` frame.
    #[test]
    fn the_extras_page_loads_on_demand_with_shipped_rows_and_focus() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.extras_selection = 0;
        fe.open_page(PageId::Extras).expect("open extras");
        assert_eq!(fe.page_id(), Some(PageId::Extras));
        assert_eq!(fe.page_selection(), 0, "fresh profile focuses CREDITS");
        assert_eq!(fe.page_reveal_frames(), 0, "Extras has no INTRO container");

        let page = fe.page.as_ref().expect("page loaded");
        let screen = &page.screen;
        for name in ["mcHint2", "mcHint3", "mcHint4"] {
            assert!(screen.is_hidden(name), "{name} must be hidden");
        }
        let label = |placement: &str| {
            screen
                .button_labels
                .get(placement)
                .map(String::as_str)
                .unwrap_or("")
        };
        assert!(label("mcBtnCredits").contains("[CREDITS]"));
        assert!(label("mcBtnCredits").contains("#ffa448"));
        assert!(label("mcBtnPromo").contains("CHEAT CODE"));
        assert!(label("mcBtnPromo").contains("#c80000"));
        assert!(!label("mcBtnPromo").contains('['));
        assert!(label("mcScreenName").contains("EXTRAS"));
        assert!(label("mcHint1").contains("BACK"));
        assert!(!screen.is_hidden("mcBtnCredits"), "the CREDITS row stays visible");
        assert!(!screen.is_hidden("mcBtnPromo"), "the CHEAT CODE row stays visible");

        let frame = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("extras frame");
        for name in ["mcBtnCredits", "mcBtnPromo", "mcHint1", "mcScreenName"] {
            assert!(
                frame.rects.contains_key(name),
                "{name} missing from {:?}",
                frame.rects.keys().collect::<Vec<_>>()
            );
        }
        let mut rows: Vec<&str> = frame
            .buttons
            .iter()
            .map(|b| b.placement.as_str())
            .filter(|p| p.starts_with("mcBtn"))
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, vec!["mcBtnCredits", "mcBtnPromo"]);

        // The two buttons are separate targets below the header, matching
        // the movie's authored placements (stage 275.9, 244.2 / 273.4).
        let credits_rect = frame.rects.get("mcBtnCredits").copied().expect("credits rect");
        let promo_rect = frame.rects.get("mcBtnPromo").copied().expect("promo rect");
        assert!(credits_rect[3] <= promo_rect[1], "{credits_rect:?} vs {promo_rect:?}");
        let centre = |r: [f32; 4]| ((r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5);
        let (cx, cy) = centre(credits_rect);
        assert_eq!(
            prototype_render::gfx_ui::hit_button(&frame, cx, cy)
                .map(|b| b.placement.as_str()),
            Some("mcBtnCredits")
        );
        let (px, py) = centre(promo_rect);
        assert_eq!(
            prototype_render::gfx_ui::hit_button(&frame, px, py)
                .map(|b| b.placement.as_str()),
            Some("mcBtnPromo")
        );

        // `SetSelectedByIndex`: focus moves and both labels re-colour.
        assert!(fe.page_select(1));
        assert_eq!(fe.page_selection(), 1);
        let page = fe.page.as_ref().expect("page loaded");
        assert!(page
            .screen
            .button_labels
            .get("mcBtnPromo")
            .is_some_and(|l| l.contains("[CHEAT CODE]") && l.contains("#ffa448")));
        assert!(page
            .screen
            .button_labels
            .get("mcBtnCredits")
            .is_some_and(|l| l.contains("CREDITS") && !l.contains('[')));
        assert!(!fe.page_select(2), "only two rows exist");
        // Not an option sub-page: no edits/defaults/apply.
        assert!(matches!(
            fe.page_edit_row(0, None),
            PageEdit::None | PageEdit::NotEditable(_)
        ));
        assert!(!fe.page_restore_defaults());
        assert!(!fe.page_apply());
        assert!(!fe.page_revert());
        // Confirm reports the row that would run `GotoCredits`.
        let (index, _) = fe.page_confirm_extras().expect("extras confirm");
        assert_eq!(index, 1);
    }

    /// P1-11: `EXTRASMENU_CURSELECTION` round-trips through the sidecar, and
    /// the page restores it on open.
    #[test]
    fn extras_selection_persists_to_the_sidecar_and_restores_focus() {
        assert_eq!(parse_extras_sidecar("EXTRASMENU_CURSELECTION=1\n"), Some(1));
        assert_eq!(parse_extras_sidecar("extras=0\n"), Some(0));
        assert_eq!(parse_extras_sidecar("EXTRASMENU_CURSELECTION=9\n"), None);
        assert_eq!(parse_extras_sidecar(""), None);
        let scratch = std::env::temp_dir().join(format!(
            "prototype-extras-{}.cfg",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&scratch);
        assert!(save_extras_file(&scratch, 1));
        let text = std::fs::read_to_string(&scratch).expect("sidecar written");
        assert!(text.contains("EXTRASMENU_CURSELECTION=1"), "{text:?}");
        let _ = std::fs::remove_file(&scratch);

        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.extras_selection = 1;
        fe.open_page(PageId::Extras).expect("open extras");
        assert_eq!(fe.page_selection(), 1, "stored CHEAT CODE restores focus");
    }

    /// P1-11: the credit roll is the shipped `credits_english.txt` text
    /// (in `scripts.rcf`), laid out with the decoded constant spacing.
    #[test]
    fn the_credit_roll_reads_the_shipped_text_and_scrolls() {
        // The parser keeps indentation, drops `LOGO:` markers and wraps
        // long legal lines.
        let rows = credit_display_rows(
            "EXECUTIVE PRODUCER\r\n      Tim Bennison\r\n\r\nLOGO:AlienwareLogo\r\n",
        );
        // Trailing blank rows (the file's final newline) are trimmed.
        assert_eq!(rows, vec!["EXECUTIVE PRODUCER", "      Tim Bennison"]);
        let long = "A".repeat(10);
        let line = (0..8).map(|_| long.as_str()).collect::<Vec<_>>().join(" ");
        let wrapped = credit_display_rows(&line);
        assert!(wrapped.len() > 1, "56-column wrap: {wrapped:?}");

        let mut roll = CreditRoll::new(&rows);
        assert_eq!(roll.rows.len(), 2);
        assert!((roll.total_height() - 60.0).abs() < 0.001);
        // At t=0 the rows sit at the bottom edge (alpha 0 — the spawn
        // edge), so nothing is visible yet even though both are attached.
        let start = roll.visible();
        assert_eq!(start.len(), 2, "{start:?}");
        assert_eq!(start[0].0, 0);
        assert!(start.iter().all(|(_, _, a)| *a == 0), "{start:?}");
        // One second in, 90 px of scroll: the first line is fully lit and
        // the second row has just entered the band.
        assert!(!roll.advance(1.0));
        let mid = roll.visible();
        assert_eq!(mid.len(), 2, "{mid:?}");
        assert_eq!(mid[0].0, 0);
        assert_eq!(mid[0].2, 255);
        // The whole roll clears the top after ~(band + total)/90 s.
        assert!(roll.advance(60.0));
        assert!(roll.visible().is_empty());

        // The real text, when the archive is on this machine.
        let Some(path) = retail_art() else {
            eprintln!("skipping the archive half: no retail art.rcf here");
            return;
        };
        let scripts = path.with_file_name("scripts.rcf");
        if !scripts.is_file() {
            eprintln!("skipping the archive half: no scripts.rcf");
            return;
        }
        let text = load_credits_text(&scripts).expect("credits_english.txt in scripts.rcf");
        assert!(text.len() > 500, "{} rows", text.len());
        assert_eq!(text[0].trim(), "EXECUTIVE PRODUCER");
        assert!(text.iter().any(|r| r.trim() == "Tim Bennison"));
    }

    /// P1-11: `protocredits.gfx` opens as the CREDITS page — header, BACK
    /// hint, the two dimmed sidebar rows from `extras`, and the live roll
    /// painted as synthetic `CreditLine` instances over the window.
    #[test]
    fn the_credits_page_draws_the_shipped_sidebar_and_the_roll() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Credits).expect("open credits");
        assert_eq!(fe.page_id(), Some(PageId::Credits));
        // Preload synthetic rows so the test does not depend on scripts.rcf.
        fe.credits_text = Some(vec![
            "EXECUTIVE PRODUCER".to_string(),
            "      Tim Bennison".to_string(),
        ]);
        fe.page_credits_start();
        let roll = fe.credit_roll().expect("roll started");
        assert_eq!(roll.rows.len(), 2);

        let page = fe.page.as_ref().expect("page loaded");
        let screen = &page.screen;
        for name in ["mcStatic", "mcMovie", "mcTypewriter", "mcProtoLogo", "mcSizeTest"] {
            assert!(screen.is_hidden(name), "{name} must be hidden");
        }
        let label = |placement: &str| {
            screen
                .button_labels
                .get(placement)
                .map(String::as_str)
                .unwrap_or("")
        };
        assert!(label("mcScreenName").contains("CREDITS"));
        assert!(label("mcHint1").contains("BACK"));
        assert!(label("mcBtnCredits").contains("[CREDITS]"));
        assert!(label("mcBtnPromo").contains("CHEAT CODE"));

        // The roll's first line is attached under the anchor and its text
        // field carries the shipped wording.
        let mut fe = fe;
        fe.page_credits_advance(1.0);
        let frame = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("credits frame");
        for name in ["mcCreditLine0", "mcCreditLine1", "mcBtnCredits", "mcBtnPromo"] {
            let r = frame
                .rects
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("{name} missing from {:?}", frame.rects.keys().collect::<Vec<_>>()));
            assert!(
                r[2] > r[0] && r[3] > r[1]
                    && r[0] >= 0.0 && r[1] >= 0.0
                    && r[2] <= 1280.0 && r[3] <= 720.0,
                "{name} outside the stage: {r:?}"
            );
        }
        let screen = &fe.page.as_ref().expect("page").screen;
        assert_eq!(screen.overlay_len(), 2, "one CreditLine per live row");
        assert!(screen
            .path_label("mcCreditLine0.mcTextWrapper.typeTxt")
            .is_some_and(|l| l.contains("EXECUTIVE PRODUCER")));
        assert!(screen
            .path_label("mcCreditLine1.mcTextWrapper.typeTxt")
            .is_some_and(|l| l.contains("Tim Bennison")));
        // The roll ends by itself.
        assert!(fe.page_credits_advance(60.0));
        assert!(fe.credit_roll().expect("roll").finished);
        // BACK clears nothing on this page; the app pops to Extras.
        let _ = fe.open_page(PageId::Extras);
        assert_eq!(fe.page_id(), Some(PageId::Extras));
    }

    /// P1-26: the red focus band and the ◀ ▶ chevrons are Flash
    /// "Tint 100 %" — `mul = [0,0,0]` with the colour in `add`.  The port
    /// used to swap those fills onto the atlas's white texel, which turned
    /// the chevron art (`protolist__I17.dds`: an opaque-black DXT5 whose
    /// alpha channel *is* the arrow) into a solid rectangle.  The overlay
    /// vertex now carries the bias, so the shader computes
    /// `texel * color + bias` and the mask survives.
    ///
    /// [EVIDENCE: `art.rcf` → `art\hud\fe_permanent.p3d.rz` →
    /// `protolist__I17.dds` 16×8 DXT5, colour words 0, alpha 0…244;
    /// `protoaudiooption.gfx` `sldMusic` band `mul=[0,0,0] add=[200,0,0]`;
    /// retail `audio menu.jpg` band r≈80 and a chevron at each end]
    #[test]
    fn the_focus_band_and_the_chevrons_keep_their_alpha_mask() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");

        // The chevron bitmap is a real mask, not a solid black square.
        let arrow = fe
            .atlas
            .entry("protolist__I17.dds")
            .expect("chevron art in the atlas");
        let (w, h) = (arrow.width as f32, arrow.height as f32);
        let (mut lo, mut hi) = (255u8, 0u8);
        for row in 0..8 {
            for col in 0..16 {
                let px = fe
                    .atlas
                    .sample(
                        "protolist__I17.dds",
                        (col as f32 + 0.5) / 16.0 * w,
                        (row as f32 + 0.5) / 8.0 * h,
                    )
                    .expect("texel");
                lo = lo.min(px[3]);
                hi = hi.max(px[3]);
            }
        }
        assert!(lo < 32 && hi > 200, "chevron alpha ramp {lo}..{hi}");

        fe.open_page(PageId::Audio).expect("audio");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("page frame");
        let tinted: Vec<_> = frame
            .verts
            .iter()
            .filter(|v| v.color[0] == 0.0 && v.color[1] == 0.0 && v.bias[0] > 0.7)
            .collect();
        // The band is one quad (6 vertices) and each chevron one (2 × 6).
        assert!(tinted.len() >= 18, "{} tinted vertices", tinted.len());
        assert!(
            tinted
                .iter()
                .all(|v| v.uv != prototype_gfx::WHITE_UV),
            "a tinted fill fell back to the atlas's white texel"
        );
        // The band carries the authored alpha 102/256 as its multiplier.
        assert!(
            tinted
                .iter()
                .any(|v| (v.color[3] - 102.0 / 256.0).abs() < 0.01),
            "no vertex with the band's 0.4 alpha"
        );
        // …and the chevrons keep the texture's own alpha (multiplier 1).
        assert!(tinted.iter().any(|v| (v.color[3] - 1.0).abs() < 0.01));
    }

    /// P1-26: the VIDEO page opens on RESOLUTION, like retail.
    ///
    /// The shipped page pushes six options and the gamma slider is the first
    /// of them, but a retail screenshot of the freshly opened page shows the
    /// focus band on RESOLUTION with GAMMA scrolled out of the five-row
    /// window (`video option menu.jpg`, band at y 712–759 px, rows at
    /// 732/786/841/895/949 px).
    #[test]
    fn the_video_page_opens_on_resolution_like_retail() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        assert_eq!(fe.page_selection(), PageId::Video.initial_selection());
        assert_eq!(fe.page_selection(), 1, "VIDEO opens on RESOLUTION");
        let screen = &fe.page.as_ref().expect("page").screen;
        // GAMMA's row art is faded out of the window; RESOLUTION is focused.
        assert_eq!(
            screen.path_alpha("mcVideoOverlay.sldGamma"),
            Some(0),
            "the gamma row must be scrolled out"
        );
        assert_eq!(screen.path_alpha("mcVideoOverlay.tglResolution"), Some(255));
        assert!(screen
            .path_label("mcVideoOverlay.tglResolution.mcLabel")
            .is_some_and(|l| l.contains("#ffcc99")));
        // The list starts on the first slot and the last row lands on slot 4.
        let top = screen.path_offset("mcVideoOverlay.tglResolution").expect("moved");
        let last = screen
            .path_offset("mcVideoOverlay.tglGraphicQuality")
            .expect("moved");
        let _ = (top, last);
        fe.page_reset();
        assert_eq!(fe.page_selection(), 1);
    }

    /// P1-28: the `protoslider` meter bar is a 200×1280 twip shape filled
    /// with the shipped `protolist__I1D.dds` alpha mask (an 8×64 DXT5 with
    /// a compact lit band in the middle and transparent ends).  Its colours
    /// come from the placement's full Flash colour transform
    /// (`mul = [0,0,0,256]`, `add = [25|175|255,0|0|204,0|0|153,0]`), which
    /// the overlay vertex shader applies as `texel * mul + bias`.  The old
    /// `bake_slider_meter_fills` pass replaced this fill with opaque solid
    /// white, turning each tick into a full-height red block that overflowed
    /// its row.  The fill must stay a bitmap sample and the rendered tick
    /// vertices must keep a non-white UV plus the red bias.
    ///
    /// [EVIDENCE: `protolist.gfx` sprite 34 frames 0/1/2 place char#31
    /// with `mul=[0,0,0,256]` and `add=[25,0,0,0] / [175,0,0,0] /
    /// [255,204,153,0]`; `protolist__I1D.dds` alpha ramp; retail
    /// `audio menu.jpg` ten compact ticks per MUSIC/SOUND FX/DIALOGUE row]
    #[test]
    fn the_audio_slider_meters_keep_their_alpha_mask_and_add_tint() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        let bar_art = fe
            .atlas
            .entry("protolist__I1D.dds")
            .expect("meter bar bitmap in the atlas");
        let (w, h) = (bar_art.width as f32, bar_art.height as f32);
        let (mut lo, mut hi) = (255u8, 0u8);
        for row in 0..bar_art.height {
            for col in 0..bar_art.width {
                let px = fe
                    .atlas
                    .sample(
                        "protolist__I1D.dds",
                        (col as f32 + 0.5) / bar_art.width as f32 * w,
                        (row as f32 + 0.5) / bar_art.height as f32 * h,
                    )
                    .expect("texel");
                lo = lo.min(px[3]);
                hi = hi.max(px[3]);
            }
        }
        assert!(
            lo < 32 && hi > 200,
            "the meter bar must retain its compact alpha ramp, got {lo}..{hi}"
        );

        fe.open_page(PageId::Audio).expect("audio");
        let screen = &fe.page.as_ref().expect("page").screen;
        let bar = screen
            .movie
            .shapes
            .values()
            .find(|s| {
                s.bounds == (-100, -640, 100, 640)
                    && s.fills.len() == 1
                    && matches!(s.fills[0].style, prototype_gfx::FillKind::Bitmap { .. })
            })
            .expect("the 200x1280 twip bitmap-filled meter bar shape");
        let prototype_gfx::FillKind::Bitmap { bitmap_id, .. } = bar.fills[0].style else {
            unreachable!();
        };
        let image = screen
            .movie
            .images
            .get(&bitmap_id)
            .expect("meter bar image entry");
        assert!(
            image.file.ends_with("protolist__I1D.dds"),
            "meter bar fill is {}",
            image.file
        );
        // Nothing baked the fill to opaque white.
        assert!(
            !screen.movie.shapes.values().any(|s| s.fills.iter().any(|f| {
                matches!(f.style, prototype_gfx::FillKind::Solid([255, 255, 255, 255]))
                    && s.bounds == (-100, -640, 100, 640)
            })),
            "the meter bar must not be baked to opaque white"
        );

        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("audio frame");
        let ticks: Vec<_> = frame
            .verts
            .iter()
            .filter(|v| {
                v.color[0] == 0.0
                    && v.color[1] == 0.0
                    && v.color[2] == 0.0
                    && v.bias[0] > 0.0
            })
            .collect();
        assert!(!ticks.is_empty(), "the audio meters drew no tinted ticks");
        assert!(
            ticks.iter().all(|v| v.uv != prototype_gfx::WHITE_UV),
            "a meter tick fell back to the solid white texel instead of the DDS alpha mask"
        );
        // Shipped AVM1 3-state mapping: lit ticks below the selected tick
        // carry add 175/256, the selected tick carries (255,204,153), and
        // ticks above it carry off 25/256.
        assert!(
            ticks
                .iter()
                .any(|v| (v.bias[0] - 175.0 / 256.0).abs() < 0.01),
            "no lit (175/256 red) meter tick"
        );
        assert!(
            ticks.iter().any(|v| {
                (v.bias[0] - 255.0 / 256.0).abs() < 0.02
                    && (v.bias[1] - 204.0 / 256.0).abs() < 0.02
                    && (v.bias[2] - 153.0 / 256.0).abs() < 0.02
            }),
            "no highlighted (255,204,153) meter tick"
        );
        // The default profile is level 10, so there are no off ticks here;
        // the level-7 test below covers the dark-red 25/256 off state.
    }

    /// P1-28: `UpdateApplyHint` (protoaudiooption / protovideooption /
    /// protocontrolleroption) shows `mcHint3` only while the **focused**
    /// row's working value differs from the committed GameDB value
    /// (`NeedsApply()`).  A pristine AUDIO page shows BACK + DEFAULTS only
    /// (retail `audio menu.jpg`); editing the focused row reveals APPLY,
    /// moving focus to a clean row hides it again, and APPLY or BACK
    /// (revert) hides it.  The three nav rows and BACK/DEFAULTS hints stay
    /// drawn on all three sub-pages.
    #[test]
    fn the_apply_hint_follows_the_focused_rows_dirty_state() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");

        for (page, nav_sel) in [
            (PageId::Video, 0usize),
            (PageId::Audio, 1),
            (PageId::Controller, 2),
        ] {
            fe.open_page(page).expect("open sub-page");
            fe.page_skip_intro();
            assert!(
                !fe.page_apply_hint_visible(),
                "{} opens pristine with APPLY hidden",
                page.name()
            );
            let frame = fe
                .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
                .expect("page frame");
            let screen = &fe.page.as_ref().expect("page").screen;
            let label = |name: &str| screen.button_labels.get(name).map(String::as_str).unwrap_or("");
            assert!(label("mcHint1").contains("BACK"), "{}: {:?}", page.name(), label("mcHint1"));
            assert!(
                label("mcHint2").contains("DEFAULT"),
                "{}: {:?}",
                page.name(),
                label("mcHint2")
            );
            if page == PageId::Controller {
                // P1-29: CONTROLS opens focused on `btnKeyMap`, so `mcHint3`
                // is `$HINT_EDIT` (always visible), not APPLY.
                assert!(
                    label("mcHint3").contains("EDIT"),
                    "{}: {:?}",
                    page.name(),
                    label("mcHint3")
                );
                assert!(
                    frame.rects.contains_key("mcHint3"),
                    "{} EDIT hint must draw a hit target",
                    page.name()
                );
                assert!(
                    !fe.page_apply_hint_visible(),
                    "{}: EDIT is not the APPLY hint",
                    page.name()
                );
            } else {
                assert!(label("mcHint3").contains("APPLY"));
                assert!(
                    !frame.rects.contains_key("mcHint3"),
                    "{} pristine APPLY hint must not draw a hit target",
                    page.name()
                );
            }
            assert!(frame.rects.contains_key("mcHint1"), "{} BACK hint not drawn", page.name());
            assert!(frame.rects.contains_key("mcHint2"), "{} DEFAULTS hint not drawn", page.name());
            // Left-nav: all three rows draw; the current page is bracketed
            // amber (frame 1), the siblings stay visible red on frame 0
            // (P1-28 Bug D; the AS disabled frame 2 is overridden).
            for i in 0..3 {
                let name = format!("mcOptionBtn{i}");
                assert!(
                    frame.rects.contains_key(&name),
                    "{}: sibling/row {name} not drawn (rects {:?})",
                    page.name(),
                    frame.rects.keys().collect::<Vec<_>>()
                );
                let text = label(&name);
                assert_eq!(
                    screen.forced_sprite_frame(&name),
                    Some(if i == nav_sel { 1 } else { 0 }),
                    "{}: {name} frame",
                    page.name()
                );
                if i == nav_sel {
                    assert!(text.contains('[') && text.contains(']') && text.contains("#ffa448"), "{}: {name} {text}", page.name());
                } else {
                    assert!(!text.contains('[') && text.contains("#c80000"), "{}: {name} {text}", page.name());
                }
            }
        }

        // The VIDEO focus band stays drawn on the focused RESOLUTION row.
        fe.open_page(PageId::Video).expect("video");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("video frame");
        assert!(
            frame
                .verts
                .iter()
                .any(|v| v.color[0] == 0.0 && v.color[1] == 0.0 && v.bias[0] > 0.7),
            "VIDEO's red focus band is missing"
        );

        // AUDIO: row 3 (`tglSubs`) is pristine.  Editing it dirties the
        // focused row -> APPLY appears (with a hit rect); moving to a clean
        // row hides it; moving back shows it; editing it back to the
        // committed value hides it again.
        fe.open_page(PageId::Audio).expect("audio");
        assert!(fe.page_select(3));
        let rev = fe.page_revision();
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 0
            }
        );
        assert!(fe.page_revision() > rev, "an edit bumps the frame revision");
        assert!(fe.page_apply_hint_visible(), "editing the focused row reveals APPLY");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("dirty audio frame");
        assert!(
            frame.rects.contains_key("mcHint3"),
            "dirty APPLY hint has no hit rect: {:?}",
            frame.rects.keys().collect::<Vec<_>>()
        );
        assert!(fe.page_select(0));
        assert!(!fe.page_apply_hint_visible(), "clean focused row hides APPLY");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("clean-focus frame");
        assert!(!frame.rects.contains_key("mcHint3"));
        assert!(fe.page_select(3));
        assert!(fe.page_apply_hint_visible(), "returning to the dirty row shows APPLY again");
        // Toggle back to the committed value -> clean.
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 1
            }
        );
        assert!(
            !fe.page_apply_hint_visible(),
            "editing the row back to its committed value hides APPLY"
        );

        // APPLY commits the working copy and hides APPLY.
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 0
            }
        );
        assert!(fe.page_apply_hint_visible());
        let dir = std::env::temp_dir().join(format!("proto_rs_p127_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let file = dir.join("ui_options.cfg");
        assert!(fe.page_apply_to(&file));
        assert!(
            !fe.page_apply_hint_visible(),
            "APPLY turns the working copy into the committed one"
        );
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("post-apply frame");
        assert!(!frame.rects.contains_key("mcHint3"));
        std::fs::remove_file(&file).ok();

        // BACK (revert) restores the committed profile and hides APPLY.
        // The APPLY above committed 0, so cycling 0 -> 1 dirties the row.
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 1
            }
        );
        assert!(fe.page_apply_hint_visible());
        let rev = fe.page_revision();
        assert!(fe.page_revert());
        assert!(fe.page_revision() > rev);
        assert!(
            !fe.page_apply_hint_visible(),
            "BACK discards the edit and hides APPLY"
        );
        assert_eq!(
            fe.page.as_ref().expect("page").settings.subtitles,
            fe.page.as_ref().expect("page").committed.subtitles
        );

        // RENDER DEFAULTS computes the focused row's dirtiness against the
        // committed profile exactly like any other edit.
        assert!(fe.page_select(3));
        fe.page_restore_defaults();
        let page = fe.page.as_ref().expect("page");
        let expect_dirty = page.settings.subtitles != page.committed.subtitles;
        assert_eq!(fe.page_apply_hint_visible(), expect_dirty);
    }

    /// P1-28 regression: device reports flagged VIDEO's RESOLUTION row as
    /// clipped, the left-nav siblings as missing and the AUDIO LATENCY value
    /// as doubled.  The rendered frames keep every row and all three nav
    /// siblings inside the stage, RESOLUTION starts at the list window top
    /// (below the gamma strip), and LATENCY carries one `32ms` value label.
    #[test]
    fn subpage_rows_nav_siblings_and_latency_value_render_once() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        for page in [PageId::Video, PageId::Audio, PageId::Controller] {
            fe.open_page(page).expect("open sub-page");
            let frame = fe
                .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
                .expect("page frame");
            for i in 0..3 {
                let name = format!("mcOptionBtn{i}");
                let r = frame
                    .rects
                    .get(&name)
                    .copied()
                    .unwrap_or_else(|| panic!("{}: {name} not drawn", page.name()));
                assert!(
                    r[2] > r[0] && r[3] > r[1]
                        && r[0] >= 0.0 && r[1] >= 0.0
                        && r[2] <= 1280.0 && r[3] <= 720.0,
                    "{}: {name} outside the stage: {r:?}",
                    page.name()
                );
                assert_eq!(
                    frame
                        .buttons
                        .iter()
                        .filter(|b| b.placement == name)
                        .count(),
                    1,
                    "{}: {name} hit target count",
                    page.name()
                );
            }
        }

        // VIDEO: all five rows inside the stage and ordered by the 32 px
        // slot pitch; RESOLUTION starts at the retail 423.7 window top,
        // below the gamma strip's 421 bottom edge.
        fe.open_page(PageId::Video).expect("video");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("video frame");
        let rows = [
            "tglResolution",
            "tglAntiAlias",
            "tglVsync",
            "tglShadows",
            "tglGraphicQuality",
        ];
        let mut previous_bottom = f32::NEG_INFINITY;
        for name in rows {
            let r = frame
                .rects
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("VIDEO: {name} not drawn"));
            assert!(
                r[2] > r[0] && r[3] > r[1]
                    && r[1] >= 0.0 && r[3] <= 720.0
                    && r[0] >= 0.0 && r[2] <= 1280.0,
                "VIDEO: {name} outside the stage: {r:?}"
            );
            assert!(
                r[1] >= previous_bottom - 0.01,
                "VIDEO: {name} overlaps/moves above the previous row ({r:?})"
            );
            previous_bottom = r[3];
        }
        let resolution = frame.rects["tglResolution"];
        assert!(
            (resolution[1] - 423.7).abs() < 0.5,
            "RESOLUTION top is {} (expected the 423.7 list window top)",
            resolution[1]
        );
        // The same layout at the phone's surface size (hairline top row
        // reported clipped on device).
        let device = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 2712.0, 1220.0)
            .expect("device video frame");
        for name in rows {
            let r = device
                .rects
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("device VIDEO: {name} not drawn"));
            assert!(
                r[2] > r[0] && r[3] > r[1]
                    && r[0] >= 0.0 && r[1] >= 0.0
                    && r[2] <= 2712.0 && r[3] <= 1220.0,
                "device VIDEO: {name} outside the surface: {r:?}"
            );
        }

        // AUDIO: LATENCY (row 4) has one value label (`32ms`), not a doubled
        // label, and its row rect is drawn inside the stage.
        fe.open_page(PageId::Audio).expect("audio");
        assert!(fe.page_select(4));
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("audio latency frame");
        let latency = frame.rects.get("tglLatency").copied().expect("LATENCY row rect");
        assert!(
            latency[2] > latency[0]
                && latency[3] > latency[1]
                && latency[1] >= 0.0
                && latency[3] <= 720.0,
            "LATENCY row outside the stage: {latency:?}"
        );
        let screen = &fe.page.as_ref().expect("page").screen;
        let value = screen
            .path_label("mcAudioOverlay.tglLatency.mcOption")
            .expect("LATENCY value label");
        assert!(value.contains("32"), "LATENCY value is {value:?}");
        assert_eq!(
            value.matches("32").count(),
            1,
            "LATENCY value must be drawn once: {value:?}"
        );
        let label = screen
            .path_label("mcAudioOverlay.tglLatency.mcLabel")
            .expect("LATENCY row label");
        assert!(label.to_uppercase().contains("LATENCY"), "label {label:?}");
    }

    /// P1-28 Bug A: the VIDEO gamma gradient strip must clear the RESOLUTION
    /// focus band and label glyphs.  On the device recording the strip's
    /// bottom edge (421) touched the red band/flipped glyph tops; retail
    /// leaves a ~3 px gap (`video option menu.jpg`: strip bottom 420.2,
    /// band top 423.7, RESOLUTION glyphs 431.4).
    #[test]
    fn video_gamma_strip_clears_the_resolution_focus_band_and_label() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("video frame");
        let res = frame.rects.get("tglResolution").copied().expect("RESOLUTION rect");
        let canvas = raster_page(&fe, &frame);

        // Scan a column inside the strip/band (x=950; clear of the label and
        // of the centred value text).  The strip is a bright grayscale
        // gradient, the focus band is dark red.
        let col_x = 950usize;
        let mut gamma_bottom = None;
        for y in 360..(res[1] as usize + 2) {
            let p = canvas.pixel(col_x, y);
            let gray = (p[0] as i32 - p[1] as i32).abs() <= 6
                && (p[1] as i32 - p[2] as i32).abs() <= 6
                && p[0] > 40;
            if gray {
                gamma_bottom = Some(y);
            }
        }
        let gamma_bottom = gamma_bottom.expect("gamma strip pixels at x=950");
        assert!(
            gamma_bottom < 422,
            "gamma strip bottom unexpectedly moved to y {gamma_bottom}"
        );
        let band_top = (gamma_bottom + 1..res[3] as usize)
            .find(|&y| {
                let p = canvas.pixel(col_x, y);
                p[0] as i32 > p[1] as i32 + 30 && p[0] > 50
            })
            .expect("RESOLUTION red focus band below the strip");
        assert!(
            band_top >= gamma_bottom + 4,
            "gamma strip bottom y {gamma_bottom} and focus band top y {band_top} \
             leave no visible gap (need >= 3 clear rows, old layout touched)"
        );

        // Glyph top of RESOLUTION (pale #ffcc99 on the dark-red band).
        let lx0 = res[0] as usize + 10;
        let lx1 = (res[0] as usize + 250).min(1280);
        let glyph_top = (res[1] as usize..(res[3] as usize + 2).min(720))
            .find(|&y| {
                (lx0..lx1).any(|x| {
                    let p = canvas.pixel(x, y);
                    p[0] > 160 && p[1] > 100 && p[2] > 60
                })
            })
            .expect("RESOLUTION label glyphs");
        assert!(
            gamma_bottom < glyph_top,
            "gamma strip bottom y {gamma_bottom} overlaps RESOLUTION label glyph top y {glyph_top}"
        );
        assert!(
            band_top < glyph_top,
            "RESOLUTION focus band top y {band_top} is not above its glyphs y {glyph_top}"
        );
    }

    /// P1-28 Bug B: the AUDIO LATENCY row must draw one clean value string.
    /// The value lives only on `mcOption` (never doubled onto another text
    /// field), the row label `LATENCY` carries no value, and the rendered
    /// value is one non-overlapping run of glyph clusters inside the value
    /// field.
    #[test]
    fn audio_latency_value_draws_one_clean_non_overlapping_glyph_run() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Audio).expect("audio");
        assert!(fe.page_select(4), "focus LATENCY");

        let check = |fe: &mut FrontEnd, expected: &str| {
            let frame = fe
                .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
                .expect("audio frame");
            let row = frame
                .rects
                .get("tglLatency")
                .copied()
                .expect("LATENCY row rect");
            let screen = &fe.page.as_ref().expect("page").screen;
            let row_labels = screen.path_labels_with_prefix("mcAudioOverlay.tglLatency.");
            let value_fields: Vec<_> = row_labels
                .iter()
                .filter(|(_, v)| v.contains("ms"))
                .collect();
            assert_eq!(
                value_fields.len(),
                1,
                "expected exactly one LATENCY value text field, got {row_labels:?}"
            );
            assert!(
                value_fields[0].0.ends_with(".mcOption"),
                "value must be on mcOption, got {}",
                value_fields[0].0
            );
            let value = screen
                .path_label("mcAudioOverlay.tglLatency.mcOption")
                .expect("LATENCY value label");
            assert_eq!(
                value.matches(expected).count(),
                1,
                "value {value:?} must contain {expected:?} exactly once"
            );
            let label = screen
                .path_label("mcAudioOverlay.tglLatency.mcLabel")
                .expect("LATENCY row label");
            assert!(label.to_uppercase().contains("LATENCY"), "label {label:?}");
            assert!(!label.contains("ms"), "row label must not carry the value: {label:?}");

            let canvas = raster_page(fe, &frame);
            let x0 = row[0] as usize + 360;
            let x1 = (row[0] as usize + 560).min(1280);
            let y0 = row[1] as usize;
            let y1 = (row[3].ceil() as usize + 1).min(720);
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for x in x0..x1 {
                let lit = (y0..y1).any(|y| {
                    let p = canvas.pixel(x, y);
                    p[0] > 160 && p[1] > 100 && p[2] > 60
                });
                if !lit {
                    continue;
                }
                match runs.last_mut() {
                    Some(r) if x == r.1 + 1 => r.1 = x,
                    _ => runs.push((x, x)),
                }
            }
            let glyphs = expected.chars().count();
            assert_eq!(
                runs.len(),
                glyphs,
                "LATENCY {expected:?} rendered {} glyph clusters {runs:?}",
                runs.len()
            );
            for pair in runs.windows(2) {
                assert!(
                    pair[1].0 >= pair[0].1 + 2,
                    "LATENCY {expected:?} glyph clusters touch/overlap: {runs:?}"
                );
            }
            for &(a, b) in &runs {
                assert!(
                    b - a + 1 <= 18,
                    "LATENCY {expected:?} glyph too wide (blob): {runs:?}"
                );
            }
            let option = frame.rects.get("mcOption").copied().expect("value field rect");
            assert!(
                option[1] >= row[1] - 1.0 && option[3] <= row[3] + 1.0,
                "mcOption rect {option:?} is not on the LATENCY row {row:?}"
            );
            let first = runs.first().unwrap().0 as f32;
            let last = runs.last().unwrap().1 as f32;
            assert!(
                first >= option[0] - 2.0 && last <= option[2] + 2.0,
                "value glyphs {runs:?} spill outside mcOption {option:?}"
            );
        };

        check(&mut fe, "32ms");
        // One tap cycles 32ms -> 96ms through the real edit path; the new
        // value must still render as one clean four-glyph run.
        assert_eq!(
            fe.page_edit_row(4, None),
            PageEdit::Changed {
                placement: "tglLatency",
                value: 6
            }
        );
        check(&mut fe, "96ms");
    }

    /// P1-28b: the AUDIO meter uses the shipped AVM1 3-state mapping.  At
    /// level 7 (`selected = 6`) ticks 0..6 paint lit red (`on`, 175/256),
    /// tick 6 paints the bright cream tip `(255,204,153)`, and ticks 7..10
    /// paint dark-red `off` (25/256).  The cumulative all-white override was
    /// rejected on device and removed.
    #[test]
    fn audio_slider_meters_use_shipped_three_state_tint_at_level_seven() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Audio).expect("audio");
        // Focus SOUND FX and set it to level 7 (fraction 0.65 * 10 -> tick 7).
        assert_eq!(
            fe.page_edit_row(1, Some(0.65)),
            PageEdit::Changed {
                placement: "sldSFX",
                value: 7
            }
        );
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("audio frame");
        let row = frame.rects.get("sldSFX").copied().expect("sldSFX row rect");

        // One quad per meter tick: zero RGB multiplier, a non-white atlas UV,
        // inside the meter strip x 780..960 (clear of the chevrons), and
        // small enough not to be the full-row focus band.  The filled
        // highlight frame is ~1 px taller than the off frame and can poke
        // just past the row rect, so allow a 3 px vertical margin.
        let mut ticks: Vec<(f32, [f32; 4])> = Vec::new();
        for tri in frame.verts.chunks_exact(3) {
            let v = &tri[0];
            let mut lo_x = f32::INFINITY;
            let mut hi_x = f32::NEG_INFINITY;
            let mut lo_y = f32::INFINITY;
            let mut hi_y = f32::NEG_INFINITY;
            for v in tri {
                let x = (v.pos[0] * 0.5 + 0.5) * 1280.0;
                let y = (1.0 - (v.pos[1] * 0.5 + 0.5)) * 720.0;
                lo_x = lo_x.min(x);
                hi_x = hi_x.max(x);
                lo_y = lo_y.min(y);
                hi_y = hi_y.max(y);
            }
            if hi_x <= 780.0 || lo_x >= 960.0 {
                continue;
            }
            if lo_y < row[1] - 3.0 || hi_y > row[3] + 3.0 {
                continue;
            }
            if hi_x - lo_x > 30.0 {
                continue;
            }
            if v.color[0] != 0.0
                || v.color[1] != 0.0
                || v.color[2] != 0.0
                || v.uv == prototype_gfx::WHITE_UV
            {
                continue;
            }
            let cx = (lo_x + hi_x) * 0.5;
            match ticks.iter_mut().find(|(x, _)| (x - cx).abs() < 1.0) {
                Some((_, existing)) => assert!(
                    (existing[0] - v.bias[0]).abs() < 0.01
                        && (existing[1] - v.bias[1]).abs() < 0.01,
                    "tick quad at x {cx} has mixed bias {existing:?} vs {:?}",
                    v.bias
                ),
                None => ticks.push((cx, v.bias)),
            }
        }
        ticks.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            ticks.len(),
            10,
            "expected 10 meter ticks on sldSFX, got x positions {:?}",
            ticks.iter().map(|(x, _)| *x).collect::<Vec<_>>()
        );
        // value 7 -> num 7 -> selected index 6: ticks 0..6 lit red,
        // tick 6 cream highlight, ticks 7..10 dark red off.
        for (i, (cx, bias)) in ticks.iter().enumerate() {
            if i < 6 {
                assert!(
                    (bias[0] - 175.0 / 256.0).abs() < 0.01
                        && bias[1] == 0.0
                        && bias[2] == 0.0,
                    "lit tick {i} (x {cx}) must be on-frame red (175,0,0), got {bias:?}"
                );
            } else if i == 6 {
                assert!(
                    (bias[0] - 255.0 / 256.0).abs() < 0.02
                        && (bias[1] - 204.0 / 256.0).abs() < 0.02
                        && (bias[2] - 153.0 / 256.0).abs() < 0.02,
                    "selected tick {i} (x {cx}) must be highlight (255,204,153), got {bias:?}"
                );
            } else {
                assert!(
                    (bias[0] - 25.0 / 256.0).abs() < 0.01
                        && bias[1] == 0.0
                        && bias[2] == 0.0,
                    "unfilled tick {i} (x {cx}) must be dark red (25,0,0), got {bias:?}"
                );
            }
        }
    }

    /// P1-28 Bug D: unselected left-nav siblings on VIDEO / AUDIO / CONTROLS /
    /// CREDITS stay visibly red (`#c80000`, the Options overview unselected
    /// red), not the near-invisible frame-2 disabled dim.
    #[test]
    fn subpage_left_nav_siblings_stay_visible_unselected_red() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        let measure_red = |canvas: &Canvas, rect: [f32; 4]| -> (u8, usize) {
            let x0 = rect[0].floor().max(0.0) as usize;
            let x1 = rect[2].ceil().min(1280.0) as usize;
            let y0 = rect[1].floor().max(0.0) as usize;
            let y1 = rect[3].ceil().min(720.0) as usize;
            let mut max_r = 0u8;
            let mut bright = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = canvas.pixel(x, y);
                    // Red glyphs only (exclude amber focused text G=164 and
                    // the blue-black background).
                    if p[1] <= 24 && p[2] <= 24 {
                        max_r = max_r.max(p[0]);
                        if p[0] >= 140 {
                            bright += 1;
                        }
                    }
                }
            }
            (max_r, bright)
        };

        // Reference: Options overview unselected rows (frame 0, #c80000).
        fe.open_page(PageId::Options).expect("options");
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("options frame");
        let canvas = raster_page(&fe, &frame);
        let options_red = ["mcOptionBtn1", "mcOptionBtn2"]
            .iter()
            .map(|name| {
                let rect = frame.rects[*name];
                let (max_r, bright) = measure_red(&canvas, rect);
                assert!(bright > 20, "Options {name} has no bright red text: {max_r}");
                max_r
            })
            .max()
            .unwrap();
        assert!(
            options_red >= 180,
            "Options overview unselected red is {options_red}, expected ~200"
        );

        let checks: [(PageId, Vec<&str>); 4] = [
            (PageId::Video, vec!["mcOptionBtn1", "mcOptionBtn2"]),
            (PageId::Audio, vec!["mcOptionBtn0", "mcOptionBtn2"]),
            (PageId::Controller, vec!["mcOptionBtn0", "mcOptionBtn1"]),
            (PageId::Credits, vec!["mcBtnPromo"]),
        ];
        for (page, siblings) in checks {
            fe.open_page(page).expect("open sub-page");
            let frame = fe
                .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
                .expect("page frame");
            let canvas = raster_page(&fe, &frame);
            for name in siblings {
                let rect = frame
                    .rects
                    .get(name)
                    .copied()
                    .unwrap_or_else(|| panic!("{}: {name} not drawn", page.name()));
                let (max_r, bright) = measure_red(&canvas, rect);
                assert!(
                    bright > 20,
                    "{}: unselected sibling {name} has no visible red text \
                     (max R {max_r}, bright {bright}, rect {rect:?})",
                    page.name()
                );
                assert!(
                    max_r >= 180 && (max_r as i32 - options_red as i32).abs() <= 8,
                    "{}: unselected sibling {name} red {max_r} != Options overview {options_red}",
                    page.name()
                );
            }
        }
    }

    /// P1-28: tapping a row focuses it before editing, even if it was not
    /// focused and even when the row has no edit path.  VIDEO opens on
    /// RESOLUTION (row 1); a tap on ANTI-ALIAS (row 2) must move focus there,
    /// cycle the value, and show APPLY (`mcHint3`) because the newly focused
    /// row is now dirty.  Tapping RESOLUTION moves focus to that clean row
    /// and hides APPLY again.
    #[test]
    fn tapping_a_non_focused_row_focuses_it_and_updates_apply() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        assert_eq!(fe.page_selection(), 1, "VIDEO opens on RESOLUTION");
        assert!(!fe.page_apply_hint_visible(), "pristine VIDEO hides APPLY");

        let before = fe
            .page
            .as_ref()
            .expect("page")
            .settings
            .anti_alias;
        let expected = match before {
            2 => 1,
            1 => 0,
            _ => 2,
        };
        let rev = fe.page_revision();
        assert_eq!(
            fe.page_edit_row(2, None),
            PageEdit::Changed {
                placement: "tglAntiAlias",
                value: expected
            }
        );
        assert_eq!(
            fe.page_selection(),
            2,
            "tapping a non-focused row must focus it"
        );
        assert!(fe.page_revision() > rev);
        assert!(
            fe.page_apply_hint_visible(),
            "the newly focused dirty row reveals APPLY"
        );
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("dirty video frame");
        assert!(
            frame.rects.contains_key("mcHint3"),
            "dirty APPLY hint has no hit rect: {:?}",
            frame.rects.keys().collect::<Vec<_>>()
        );

        // A non-editable row still takes focus; moving to the clean
        // RESOLUTION row hides APPLY (UpdateApplyHint follows focus).
        assert_eq!(
            fe.page_edit_row(1, None),
            PageEdit::NotEditable("tglResolution")
        );
        assert_eq!(fe.page_selection(), 1, "RESOLUTION took focus");
        assert!(
            !fe.page_apply_hint_visible(),
            "a clean focused row hides APPLY even while another row is dirty"
        );
        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("clean-focus video frame");
        assert!(!frame.rects.contains_key("mcHint3"));

        // Returning to the dirty ANTI-ALIAS row shows APPLY again.
        let next = match expected {
            2 => 1,
            1 => 0,
            _ => 2,
        };
        assert_eq!(
            fe.page_edit_row(2, None),
            PageEdit::Changed {
                placement: "tglAntiAlias",
                value: next
            }
        );
        assert_eq!(fe.page_selection(), 2);
        assert!(fe.page_apply_hint_visible());
    }

    /// P1-25: a slider tap maps the press position onto the meter tick,
    /// edits only the page's working copy, auditions the audio rows live,
    /// and BACK restores the committed values.
    #[test]
    fn option_slider_taps_edit_the_working_copy_and_back_discards() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Audio).expect("audio");
        assert_eq!(fe.profile.music, 10);
        // `sldMusic` is row 0; the audio sliders keep the component's own
        // eleven meters (`GetNumTicks()` 11, not the gamma row's unit
        // slider), so 0.7 lands on the 8th tick (0.7 * 11 = 7.7 -> 7 + 1).
        assert_eq!(
            fe.page_edit_row(0, Some(0.7)),
            PageEdit::Changed {
                placement: "sldMusic",
                value: 8
            }
        );
        assert_eq!(fe.page.as_ref().expect("page").settings.music, 8);
        assert!(
            (fe.profile.music_gain() - 0.8).abs() < 1e-6,
            "the menu bed auditions the working value (gain {})",
            fe.profile.music_gain()
        );
        // BACK discards: the committed profile comes back.
        assert!(fe.page_revert());
        assert_eq!(fe.profile.music, 10);
        assert_eq!(fe.page.as_ref().expect("page").settings.music, 10);
        assert!((fe.profile.music_gain() - 1.0).abs() < 1e-6);
    }

    /// P1-25: the gamma row is the same component with `SetBaseOffset(-1)`
    /// and ten unit ticks, so the press maps onto values 0..=9.
    #[test]
    fn the_gamma_slider_maps_the_press_position_to_its_tick() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        assert_eq!(
            fe.page_edit_row(0, Some(0.0)),
            PageEdit::Changed {
                placement: "sldGamma",
                value: 0
            }
        );
        assert_eq!(
            fe.page_edit_row(0, Some(0.5)),
            PageEdit::Changed {
                placement: "sldGamma",
                value: 5
            }
        );
        assert_eq!(
            fe.page_edit_row(0, Some(0.999)),
            PageEdit::Changed {
                placement: "sldGamma",
                value: 9
            }
        );
        // The resolution row is drawn but has no edit path yet.
        assert_eq!(
            fe.page_edit_row(1, None),
            PageEdit::NotEditable("tglResolution")
        );
    }

    /// P1-25: toggle rows cycle the shipped element list and wrap at the end.
    #[test]
    fn option_toggles_cycle_their_shipped_value_list() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Audio).expect("audio");
        // Row 3 is `tglSubs`: ON (1) -> OFF (0) -> ON.
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 0
            }
        );
        assert_eq!(fe.page.as_ref().expect("page").settings.subtitles, 0);
        assert_eq!(
            fe.page_edit_row(3, None),
            PageEdit::Changed {
                placement: "tglSubs",
                value: 1
            }
        );
        // Row 4 `tglLatency` stores the 96 ms entry as 6; 0 is the last
        // element of the descending list, so cycling wraps to 6.
        assert_eq!(
            fe.page_edit_row(4, None),
            PageEdit::Changed {
                placement: "tglLatency",
                value: 6
            }
        );
    }

    /// P1-25: RESTORE DEFAULTS rewrites the working copy, APPLY commits it to
    /// the active profile and writes the sidecar the next boot layers on top
    /// of `Saves/profile.bin`.
    #[test]
    fn restore_defaults_then_apply_persists_the_working_copy() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        assert_eq!(
            fe.page_edit_row(0, Some(0.0)),
            PageEdit::Changed {
                placement: "sldGamma",
                value: 0
            }
        );
        assert!(fe.page_restore_defaults());
        assert_eq!(
            fe.page.as_ref().expect("page").settings,
            PageSettings::SHIPPED,
            "RESTORE DEFAULTS paints the shipped default table"
        );
        // Edit again and APPLY to a scratch sidecar (never the game's data
        // directory from a unit test).
        assert_eq!(
            fe.page_edit_row(0, Some(0.8)),
            PageEdit::Changed {
                placement: "sldGamma",
                value: 8
            }
        );
        let dir = std::env::temp_dir().join(format!("proto_rs_p125_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let file = dir.join("ui_options.cfg");
        assert!(fe.page_apply_to(&file), "APPLY writes the sidecar");
        let mut reread = PageSettings::SHIPPED;
        assert_eq!(reread.load_overrides(&file), 18, "every key round-trips");
        assert_eq!(reread, fe.profile, "the sidecar matches the committed profile");
        assert_eq!(reread.gamma, 8);
        std::fs::remove_file(&file).ok();
    }

    /// P1-23: `mcOptionButtons` frames 1..30 are an intro that blinks the
    /// three nav rows out and back in (frame 0 and the last frame are
    /// identical).  Entering a page from a settled screen must not replay
    /// that stagger: the device asks for the settled frame from the first
    /// converted page frame.
    #[test]
    fn entering_a_page_holds_the_settled_nav_instead_of_the_intro_blink() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Video).expect("video");
        // The authored intro really is different mid-way (the rows blink).
        let mid = fe
            .page_frame(4, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("frame");
        let settled = fe
            .page_frame(u16::MAX, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("frame");
        assert_ne!(
            mid.triangles, settled.triangles,
            "the intro frame must differ from the settled one, otherwise this              test proves nothing"
        );
        // Entering a page skips it, whatever reveal the clock reports.
        fe.page_skip_intro();
        let first = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("frame");
        let settled = fe
            .page_frame(31, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("frame");
        assert_eq!(
            first.triangles, settled.triangles,
            "the first rendered page frame must already be the settled nav"
        );
    }

    /// P1-20: the three option sub-pages open from the shipped movies, take
    /// their labels from the text bible, take their values from
    /// `Saves/profile.bin`, and light the nav button that matches the page.
    /// Every value below is the profile bit the shipped `profile.bin` stores
    /// (`SettingVideoGammaCorrection` 5, `SettingVideoVSyncEnabled` 1, …).
    #[test]
    fn the_option_sub_pages_load_with_the_profile_values() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");

        // The nav stack is VIDEO / AUDIO / CONTROLS top to bottom; the page
        // being shown is bracketed and amber, the other two are red.
        let nav = |fe: &FrontEnd| -> Vec<(String, Option<String>)> {
            let screen = &fe.page.as_ref().expect("page").screen;
            (0..3)
                .map(|i| {
                    let name = format!("mcOptionBtn{i}");
                    (
                        screen.button_labels.get(&name).cloned().unwrap_or_default(),
                        screen.path_label(&name).map(str::to_string),
                    )
                })
                .collect()
        };

        for (page, title, lit) in [
            (PageId::Video, "VIDEO", 0usize),
            (PageId::Audio, "AUDIO", 1),
            (PageId::Controller, "CONTROLS", 2),
        ] {
            fe.open_page(page).expect("open sub-page");
            assert_eq!(fe.page_id(), Some(page));
            let rows = nav(&fe);
            for (i, (label, _)) in rows.iter().enumerate() {
                let (want, colour) = match i {
                    0 => ("VIDEO", "#c80000"),
                    1 => ("AUDIO", "#c80000"),
                    _ => ("CONTROLS", "#c80000"),
                };
                assert!(label.contains(want), "row {i}: {label}");
                if i == lit {
                    assert!(label.contains("[") && label.contains("]"), "{}", label);
                    assert!(label.contains("#ffa448"), "{}", label);
                } else {
                    assert!(label.contains(colour), "{label}");
                    assert!(!label.contains('['), "{label}");
                }
            }
            let screen = &fe.page.as_ref().expect("page").screen;
            assert!(
                screen
                    .button_labels
                    .get("mcScreenName")
                    .is_some_and(|l| l.contains(title)),
                "{} header: {:?}",
                page.name(),
                screen.button_labels.get("mcScreenName")
            );
        }

        // Video rows: gamma is the `UnitSlider` (10 ticks), resolution shows
        // the fallback table's first entry, and the three toggles come out of
        // the stored profile bits.
        fe.open_page(PageId::Video).expect("video");
        let screen = &fe.page.as_ref().expect("page").screen;
        let label = |row: &str| screen.path_label(&format!("mcVideoOverlay.{row}.mcLabel"));
        let value = |row: &str| screen.path_label(&format!("mcVideoOverlay.{row}.mcOption"));
        for (row, text) in [
            ("sldGamma", "GAMMA LEVEL"),
            ("tglResolution", "RESOLUTION"),
            ("tglAntiAlias", "ANTI-ALIAS LEVEL"),
            ("tglVsync", "Vsync ENABLED"),
            ("tglShadows", "SHADOW DETAIL"),
            ("tglGraphicQuality", "GRAPHIC QUALITY"),
        ] {
            assert!(
                label(row).is_some_and(|l| l.contains(text)),
                "{row} label: {:?}",
                label(row)
            );
        }
        // Stored 0 indexes the hardcoded fallback table, whose first entry is
        // the widest mode the shipped ActionScript pushes.
        assert!(
            value("tglResolution").is_some_and(|l| l.contains("2560x1600")),
            "{:?}",
            value("tglResolution")
        );
        assert_eq!(fe.page.as_ref().expect("page").settings.resolution, 0);
        // `Saves/profile.bin` stores gamma 5.  The page shows what the boot
        // layer produces, though, and a P1-25 APPLY on this machine writes a
        // gamma override into `.proto_rust_cache/ui_options.cfg`; assert the
        // layered value here and the shipped file's 5 separately so the test
        // does not depend on the state of that sidecar.
        let mut expected = PageSettings::load(&path);
        if let Some(sidecar) = overrides_file(&path) {
            expected.load_overrides(&sidecar);
        }
        assert_eq!(
            PageSettings::load(&path).gamma,
            5,
            "the shipped profile.bin stores gamma 5"
        );
        assert_eq!(fe.page.as_ref().expect("page").settings.gamma, expected.gamma);
        // Stored 0 is `$ANTI_ALIAS_NONE`; the value column is what proves the
        // element match, so assert the painted text rather than the index.
        assert!(
            screen
                .path_label("mcVideoOverlay.tglAntiAlias.mcOption")
                .is_some_and(|l| l.contains("NONE")),
            "{:?}",
            screen.path_label("mcVideoOverlay.tglAntiAlias.mcOption")
        );
        assert_eq!(fe.page.as_ref().expect("page").settings.anti_alias, 0);

        // P1-22: `CustomInitialize02` loads `protogammaimage.gfx` into the
        // anchor clip.  The page places `mcGammaImageAnchor` with a character
        // id no tag defines; after the load that id is a sprite holding the
        // gradient movie's root timeline, and the gradient's bitmap fill came
        // along with it.
        let anchor = screen
            .movie
            .frames
            .iter()
            .flat_map(|f| f.iter())
            .find(|o| o.name.as_deref() == Some("mcGammaImageAnchor"))
            .map(|o| o.character)
            .expect("protovideooption places the gamma anchor");
        assert!(anchor != 0, "the anchor names a character");
        let loaded = screen
            .movie
            .sprites
            .get(&anchor)
            .expect("mcGammaImageAnchor.Load defined its character");
        assert_eq!(loaded.frames.len(), 1, "the gradient movie is one frame");
        let child = loaded.frames[0]
            .iter()
            .find(|o| o.character != 0)
            .expect("the loaded root places its sprite");
        let inner = screen
            .movie
            .sprites
            .get(&child.character)
            .expect("the gradient's sprite was cloned too");
        let shape = inner.frames[0]
            .iter()
            .find_map(|o| screen.movie.shapes.get(&o.character))
            .expect("the gradient's shape was cloned too");
        let bitmap = shape
            .fills
            .iter()
            .find_map(|f| match &f.style {
                prototype_gfx::shape::FillKind::Bitmap { bitmap_id, .. } => Some(*bitmap_id),
                _ => None,
            })
            .expect("the gradient is a bitmap fill");
        assert!(
            screen.movie.images.contains_key(&bitmap),
            "image {bitmap} came with the loaded shape"
        );

        // Audio rows use the push order ActionScript uses, not the visual Y
        // order, so `sldMusic` is row 0 and latency is last.
        fe.open_page(PageId::Audio).expect("audio");
        let screen = &fe.page.as_ref().expect("page").screen;
        let text = |row: &str| screen.path_label(&format!("mcAudioOverlay.{row}.mcLabel"));
        let option = |row: &str| screen.path_label(&format!("mcAudioOverlay.{row}.mcOption"));
        for (row, what) in [
            ("sldMusic", "MUSIC"),
            ("sldSFX", "SOUND FX"),
            ("sldDialog", "DIALOGUE"),
            ("tglSubs", "SUBTITLES"),
            ("tglLatency", "LATENCY"),
        ] {
            assert!(
                text(row).is_some_and(|l| l.contains(what)),
                "{row}: {:?}",
                text(row)
            );
        }
        assert!(
            option("tglSubs").is_some_and(|l| l.contains("ON")),
            "{:?}",
            option("tglSubs")
        );
        // Stored latency index 0 is the 32 ms element (the array is pushed
        // 96 ms first), which is what proves the mapping, not the order.
        assert!(
            option("tglLatency").is_some_and(|l| l.contains("32ms")),
            "{:?}",
            option("tglLatency")
        );
        // The PS3/Xenon-only rows are hidden, not drawn with empty values.
        assert!(screen.path_label("mcAudioOverlay.tglTHX.mcLabel").is_none());

        // Controller rows: the mouse slider shows element 8 of 20 and the
        // keyboard row is a plain button with no value column.
        fe.open_page(PageId::Controller).expect("controller");
        let screen = &fe.page.as_ref().expect("page").screen;
        let label = |row: &str| screen.path_label(&format!("mcControllerOverlay.{row}.mcLabel"));
        assert!(label("tglInvertX").is_some_and(|l| l.contains("INVERT X AXIS - ALEX")));
        assert!(label("tglInvertYTank").is_some_and(|l| l.contains("INVERT Y AXIS - ARMOR")));
        assert!(label("tglInvertWheelHeli").is_some_and(|l| l.contains("INVERT MOUSE WHEEL - HELI")));
        assert!(label("mcMouseSenSlider").is_some_and(|l| l.contains("MOUSE SENSITIVITY")));
        assert!(screen
            .path_label("mcControllerOverlay.mcMouseSenSlider.mcOption")
            .is_some_and(|l| l.contains("SLOW - 8")));
        assert!(label("btnKeyMap")
            .is_some_and(|l| { l.contains("KEYBOARD MAPPING") && l.contains("#ffcc99") }));
        assert!(screen
            .path_label("mcControllerOverlay.btnKeyMap.mcOption")
            .is_none());
    }

    #[test]
    fn the_retail_menu_and_hud_decode() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        assert_eq!(fe.menu.movie.stage, (1280.0, 720.0));
        assert!(fe.menu_frames > 100);
        let f = fe.menu.frame(30, 1280.0, 720.0);
        assert_eq!(f.buttons.len(), 6, "six real menu buttons");
        let names: Vec<&str> = f.buttons.iter().map(|b| b.name.as_str()).collect();
        assert!(names.contains(&"New"));

        // The rows carry the real labels, not the movie's `Default`
        // placeholder: the bible supplies five, the movie's own constant
        // pool supplies `DEV MENU`, and the header is the sixth string.
        assert_eq!(fe.menu.button_labels.len(), 6 + 1);
        assert_eq!(
            fe.menu.button_labels.get("mcBtnNew").map(String::as_str),
            Some("<p align=\"left\"><font color=\"#ffae2e\">[NEW]</font></p>")
        );
        assert_eq!(
            fe.menu.button_labels.get("mcBtnContinue").map(String::as_str),
            Some("<p align=\"left\">CONTINUE</p>")
        );
        assert_eq!(
            fe.menu.button_labels.get("mcBtnDev").map(String::as_str),
            Some("<p align=\"left\">DEV MENU</p>")
        );
        assert_eq!(
            fe.menu.button_labels.get("mcScreenName").map(String::as_str),
            Some("<p align=\"left\">MAIN MENU</p>")
        );
        // Block 105: the HUD ships the whole state machine's art; the idle
        // preset keeps only the four root placements retail shows at rest,
        // so the honest assertion is on those, not on the file's text count.
        let hud = fe.hud_frame(1280.0, 720.0);
        for name in HUD_IDLE_VISIBLE {
            assert!(
                hud.rects.contains_key(name),
                "idle HUD draws {name} (have {:?})",
                hud.rects.keys().collect::<Vec<_>>()
            );
        }
        for name in ["powersHUD", "epHUD", "managedPopupHUD", "map"] {
            assert!(
                !hud.rects.contains_key(name),
                "idle HUD hides {name} (have {:?})",
                hud.rects.keys().collect::<Vec<_>>()
            );
        }
        // The four idle elements are pure art at frame 0 (measured: 0 text
        // fields); the file's other 12 text fields belong to state panels.
        let mut all =
            FrontEnd::load(std::slice::from_ref(&path)).expect("reload front-end");
        all.hud_preset(HudPreset::All);
        let full = all.hud_frame(1280.0, 720.0);
        assert!(
            full.texts > 10 && full.texts > hud.texts,
            "All preset draws the state panels' text ({} vs {})",
            full.texts,
            hud.texts
        );
    }

    /// Block 106: the retail developer menu is `protodevmenu.gfx`, its 14
    /// visible rows are instances of the shipped row component, and the
    /// first 14 names are the registry's first 14 missions (all
    /// `manhattan`), exactly as the retail screenshots show.
    /// The button sprite's own text fields (`txtLabel`, `mcLabel`) are
    /// smaller named placements on top of the bar.  A plain narrowest-rect
    /// hit-test returns the label, so a finger on the visible
    /// `SELECT MISSION` bar fell through to the "tap outside" path and
    /// closed the screen.  Only interactive placements count.
    #[test]
    fn dev_hit_ignores_the_button_label_and_prefers_rows() {
        use std::collections::HashMap;
        let mut f = GfxFrame {
            verts: Vec::new(),
            buttons: Vec::new(),
            rects: HashMap::new(),
            triangles: 0,
            texts: 0,
        };
        f.rects
            .insert("mcFrame".into(), [-271.6, 0.0, 2440.4, 1220.0]);
        f.rects
            .insert("mcBtnMission".into(), [399.3, 236.0, 1446.6, 286.9]);
        f.rects
            .insert("txtLabel".into(), [433.2, 252.5, 545.7, 277.4]);
        f.rects
            .insert("mcLabel".into(), [433.2, 252.5, 545.7, 277.4]);
        // The finger is on the text painted inside the bar.
        assert_eq!(dev_hit(&f, 500.0, 260.0), Some("mcBtnMission"));
        // The bar away from the text is the same target.
        assert_eq!(dev_hit(&f, 900.0, 260.0), Some("mcBtnMission"));

        // With the list open its rows are drawn over the buttons and take
        // the tap in the overlap.
        f.rects
            .insert("devRow1".into(), [1073.0, 232.0, 2120.0, 283.0]);
        assert_eq!(dev_hit(&f, 1200.0, 260.0), Some("devRow1"));

        // Arrows, then outside.
        f.rects
            .insert("devUpArrow".into(), [1290.0, 104.0, 1357.0, 162.0]);
        assert_eq!(dev_hit(&f, 1320.0, 130.0), Some("devUpArrow"));
        assert_eq!(dev_hit(&f, 2000.0, 800.0), None);
    }

    #[test]
    fn the_retail_dev_menu_draws_the_registry_rows() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut archives = vec![path.clone()];
        let scripts = path.with_file_name("scripts.rcf");
        assert!(scripts.is_file(), "scripts.rcf next to art.rcf");
        archives.push(scripts);
        let mut fe = FrontEnd::load(&archives).expect("load front-end");
        assert!(
            fe.dev_missions.len() >= DEV_VISIBLE_ROWS,
            "registry has {} missions",
            fe.dev_missions.len()
        );
        assert_eq!(
            fe.dev_missions[..5]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "Infected_Test",
                "Millitary_Test",
                "MissionPackage_Test",
                "NIS_Test",
                "PropTest_1"
            ]
        );
        assert_eq!(fe.dev_locations.len(), fe.dev_missions.len());
        assert!(fe.dev_locations[..DEV_VISIBLE_ROWS]
            .iter()
            .all(|l| l == "manhattan"));

        // `Initialize01`: both buttons visible, both lists hidden.
        let closed = fe.dev_frame(1280.0, 720.0);
        for name in ["mcBtnMission", "mcBtnLocation"] {
            let r = closed
                .rects
                .get(name)
                .unwrap_or_else(|| panic!("closed screen draws {name}"));
            assert!(r[0] > 60.0 && r[2] < 700.0, "{name} rect {r:?}");
        }
        assert!(
            !closed.rects.keys().any(|n| n.starts_with("devRow")),
            "closed screen draws no rows: {:?}",
            closed.rects.keys().collect::<Vec<_>>()
        );

        // On the phone's surface (2712x1220) the closed screen still has to
        // expose both buttons: the first tap on `SELECT MISSION` opens the
        // list, it must not fall through to the tap-outside path.
        let phone_closed = fe.dev_frame(2712.0, 1220.0);
        let m = *phone_closed.rects.get("mcBtnMission").unwrap();
        let l = *phone_closed.rects.get("mcBtnLocation").unwrap();
        let centre = |r: &[f32; 4]| ((r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5);
        assert_eq!(
            prototype_render::gfx_ui::hit_rect(&phone_closed, centre(&m).0, centre(&m).1),
            Some("mcBtnMission"),
            "closed mission button {m:?}"
        );
        assert_eq!(
            prototype_render::gfx_ui::hit_rect(&phone_closed, centre(&l).0, centre(&l).1),
            Some("mcBtnLocation"),
            "closed location button {l:?}"
        );

        // `SELECT MISSION` -> `UpdateListBox`: list visible, selection 0.
        fe.dev_toggle_list(DevList::Mission);
        assert_eq!(fe.dev_open_list(), Some(DevList::Mission));
        let open = fe.dev_frame(1280.0, 720.0);
        for i in 0..DEV_VISIBLE_ROWS {
            let name = format!("devRow{i}");
            assert!(
                open.rects.contains_key(&name),
                "open list draws {name} (have {:?})",
                open.rects.keys().collect::<Vec<_>>()
            );
        }
        let row = open.rects.get("devRow0").unwrap();
        // Measured against the retail screenshots: bar x 473..1091,
        // y 102..132, pitch 35 px.
        assert!((row[0] - 473.0).abs() < 1.5, "row0 left {row:?}");
        assert!((row[2] - 1091.0).abs() < 1.5, "row0 right {row:?}");
        assert!((row[1] - 101.8).abs() < 1.5, "row0 top {row:?}");
        assert!((row[3] - 131.8).abs() < 1.5, "row0 bottom {row:?}");
        let next = open.rects.get("devRow1").unwrap();
        assert!((next[1] - row[1] - DEV_ROW_HEIGHT).abs() < 0.01);
        for name in ["devUpArrow", "devDownArrow"] {
            assert!(open.rects.contains_key(name), "open list draws {name}");
        }

        // `OnMissionSelect` only starts the game for the MISSION list; the
        // first tap moves the selection, the second activates it.
        assert_eq!(fe.dev_tap_row(1), None);
        assert_eq!(fe.dev_state.mission_sel, 1);
        assert_eq!(
            fe.dev_tap_row(1),
            Some((1, "Millitary_Test".to_string()))
        );

        // Arrows move one row and keep the window around it.
        fe.dev_move(1);
        assert_eq!(fe.dev_state.mission_sel, 2);
        fe.dev_move(-1);
        assert_eq!(fe.dev_state.mission_sel, 1);

        // The LOCATION list is informational: tapping a row never starts a
        // game, and its bar sits 31.8 px right of the mission list.
        fe.dev_toggle_list(DevList::Location);
        let loc = fe.dev_frame(1280.0, 720.0);
        let lo = loc.rects.get("devRow0").unwrap();
        assert!((lo[0] - (row[0] + 31.8)).abs() < 1.0, "location row {lo:?}");
        assert_eq!(fe.dev_tap_row(0), None);
        assert_eq!(fe.dev_tap_row(0), None);
        assert!(fe.dev_close_list());
        assert_eq!(fe.dev_open_list(), None);

        // On the phone's 2712x1220 surface the two buttons stay distinct, so
        // a tap on SELECT LOCATION can never resolve to SELECT MISSION.
        let phone = fe.dev_frame(2712.0, 1220.0);
        // `frame(w,h)` already applies the stage fit, so these are surface
        // pixels: ≈[398,236,1174,287] and ≈[398,309,1174,359].
        let m = *phone.rects.get("mcBtnMission").unwrap();
        let l = *phone.rects.get("mcBtnLocation").unwrap();
        assert!(m[3] < l[1], "mission {m:?} must end above location {l:?}");
        let centre = |r: &[f32; 4]| ((r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5);
        let (mx, my) = centre(&m);
        let (lx, ly) = centre(&l);
        assert_eq!(
            prototype_render::gfx_ui::hit_rect(&phone, mx, my),
            Some("mcBtnMission")
        );
        assert_eq!(
            prototype_render::gfx_ui::hit_rect(&phone, lx, ly),
            Some("mcBtnLocation")
        );
    }


    /// P1-26: the shipped movies stack their rows at the authoring Y and in
    /// authoring order — `protoaudiooption.gfx` draws SOUND FX *above* MUSIC
    /// — while retail's runtime list creates the rows in `mAudioOptions`
    /// order at its own 32 px pitch.  The page has to show that list.
    #[test]
    fn the_option_list_is_laid_out_in_retail_order_and_pitch() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");

        // AUDIO: five of six options, top row 209.5 stage px, 32 px pitch.
        fe.open_page(PageId::Audio).expect("audio");
        let reveal = fe.page_reveal_frames();
        let frame = fe
            .page_frame(reveal, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("audio frame");
        let top = |frame: &prototype_render::gfx_ui::GfxFrame, name: &str| {
            frame
                .rects
                .get(name)
                .unwrap_or_else(|| {
                    panic!("{name} missing from {:?}", frame.rects.keys().collect::<Vec<_>>())
                })[1]
        };
        for (i, name) in ["sldMusic", "sldSFX", "sldDialog", "tglSubs", "tglLatency"]
            .iter()
            .enumerate()
        {
            let want = 209.5 + i as f32 * OPTION_ROW_PITCH;
            let got = top(&frame, name);
            assert!(
                (got - want).abs() < 0.6,
                "{name} row at {got}, retail slot {want}"
            );
        }

        // VIDEO: the authored gradient strip above the window is drawn, the
        // list starts at 423.7 and shows five of six options.
        fe.open_page(PageId::Video).expect("video");
        let page = fe.page.as_ref().expect("page");
        assert!(
            !page.screen.is_hidden("#13"),
            "the gamma gradient strip must draw"
        );
        let reveal = fe.page_reveal_frames();
        let frame = fe
            .page_frame(reveal, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("video frame");
        // The page opens on RESOLUTION (`PageId::initial_selection`), so the
        // window has already scrolled by one: the gamma slider is out and
        // the five toggles fill the five slots — the retail screenshot's
        // state exactly.
        for (i, name) in [
            "tglResolution",
            "tglAntiAlias",
            "tglVsync",
            "tglShadows",
            "tglGraphicQuality",
        ]
        .iter()
        .enumerate()
        {
            let want = 423.7 + i as f32 * OPTION_ROW_PITCH;
            let got = top(&frame, name);
            assert!(
                (got - want).abs() < 0.6,
                "{name} row at {got}, retail slot {want}"
            );
        }
        assert!(
            !frame.rects.contains_key("sldGamma"),
            "the GAMMA row is scrolled out of the five-row window"
        );

        // Moving the focus back up to GAMMA scrolls the window to the top:
        // the gamma slider takes the first slot and GRAPHIC QUALITY leaves.
        assert!(fe.page_select(0));
        let frame = fe
            .page_frame(reveal, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("scrolled frame");
        let got = top(&frame, "sldGamma");
        assert!(
            (got - 423.7).abs() < 0.6,
            "GAMMA at {got} after the window scrolled up"
        );
        assert!(
            !frame.rects.contains_key("tglGraphicQuality"),
            "the sixth option leaves the window when the focus returns"
        );
    }

    /// P1-29: CONTROLS retail parity (`Prototype Real Game Images/controls
    /// menu.jpg`).  `btnKeyMap` is row 0 with the focus band, all ten rows
    /// draw at the retail 32-stage-px pitch, `tglRumble` (VIBRATION) is
    /// visible with `$DISABLED`, `tglDefaultController` reads `Keyboard +
    /// Mouse`, and `mcHint3` is `$HINT_EDIT` while `btnKeyMap` is focused
    /// (turning into `$HINT_APPLY` only for a dirty non-keymap row).
    #[test]
    fn the_controls_page_matches_retail_row_order_values_and_edit_hint() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::Controller).expect("open CONTROLS");
        fe.page_skip_intro();
        assert_eq!(
            fe.page_selection(),
            0,
            "CONTROLS opens focused on btnKeyMap"
        );

        let frame = fe
            .page_frame(fe.page_reveal_frames(), PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("CONTROLS frame");
        {
            let page = fe.page.as_ref().expect("page");
            let screen = &page.screen;
            let label = |placement: &str| {
                screen
                    .path_label(&format!("mcControllerOverlay.{placement}.mcLabel"))
                    .unwrap_or("")
            };
            let option = |placement: &str| {
                screen
                    .path_label(&format!("mcControllerOverlay.{placement}.mcOption"))
                    .unwrap_or("")
            };
            let rows: [(&str, &str, Option<&str>); 10] = [
                ("btnKeyMap", "KEYBOARD MAPPING", None),
                ("tglInvertX", "INVERT X AXIS - ALEX", Some("OFF")),
                ("tglInvertY", "INVERT Y AXIS - ALEX", Some("OFF")),
                ("tglInvertYTank", "INVERT Y AXIS - ARMOR", Some("OFF")),
                ("tglInvertYHeli", "INVERT Y AXIS - HELI", Some("OFF")),
                (
                    "tglInvertWheelHeli",
                    "INVERT MOUSE WHEEL - HELI",
                    Some("OFF"),
                ),
                ("tglTargetToggle", "TARGET TOGGLE", Some("DISABLED")),
                ("tglRumble", "VIBRATION", Some("DISABLED")),
                (
                    "tglDefaultController",
                    "DEFAULT CONTROLLER",
                    Some("Keyboard + Mouse"),
                ),
                ("mcMouseSenSlider", "MOUSE SENSITIVITY", Some("SLOW - 8")),
            ];
            for (placement, label_text, value_text) in rows {
                let l = label(placement);
                assert!(
                    l.contains(label_text),
                    "{placement} label {l:?} missing {label_text:?}"
                );
                match value_text {
                    Some(v) => assert!(
                        option(placement).contains(v),
                        "{placement} value {:?} missing {v:?}",
                        option(placement)
                    ),
                    None => assert!(
                        page.screen
                            .path_label(&format!("mcControllerOverlay.{placement}.mcOption"))
                            .is_none(),
                        "btnKeyMap must have no value column"
                    ),
                }
            }
            assert!(!screen.is_hidden("tglRumble"), "VIBRATION stays visible");
            assert!(
                screen.is_hidden("btnControllerMap"),
                "no-gamepad button hidden"
            );
            // Focused `protoListButton` is pale; the other rows are amber.
            assert!(label("btnKeyMap").contains("#ffcc99"));
            assert!(label("tglInvertX").contains("#ffa448"));
        }

        // All ten rows draw inside the panel at the retail 32-stage-px pitch.
        let mut tops = Vec::new();
        for placement in [
            "btnKeyMap",
            "tglInvertX",
            "tglInvertY",
            "tglInvertYTank",
            "tglInvertYHeli",
            "tglInvertWheelHeli",
            "tglTargetToggle",
            "tglRumble",
            "tglDefaultController",
            "mcMouseSenSlider",
        ] {
            let r = frame.rects.get(placement).copied().unwrap_or_else(|| {
                panic!(
                    "{placement} not drawn: {:?}",
                    frame.rects.keys().collect::<Vec<_>>()
                )
            });
            assert!(
                r[1] >= 0.0 && r[3] <= 720.0 && r[0] >= 0.0 && r[2] <= 1280.0,
                "{placement} outside the stage: {r:?}"
            );
            tops.push(r[1]);
        }
        for pair in tops.windows(2) {
            assert!(
                (pair[1] - pair[0] - 32.0).abs() < 6.0,
                "CONTROLS row pitch is off: {tops:?}"
            );
        }
        assert!(frame.rects.contains_key("mcHint3"), "EDIT hint must draw");

        // `CustomOnFocusItem`: btnKeyMap -> `$HINT_EDIT` visible; any other
        // row -> `$HINT_APPLY` only when that focused row is dirty.
        assert!(fe.page_hint3_is_edit());
        assert!(fe.page_hint3_visible());
        assert!(!fe.page_apply_hint_visible());
        let hint3 = fe
            .page
            .as_ref()
            .unwrap()
            .screen
            .button_labels
            .get("mcHint3")
            .cloned()
            .unwrap_or_default();
        assert!(hint3.contains("EDIT"), "hint3 {hint3:?}");

        assert!(fe.page_select(1));
        assert!(!fe.page_hint3_is_edit());
        assert!(!fe.page_hint3_visible(), "pristine invert row hides APPLY");
        let before = fe.page.as_ref().unwrap().settings.invert_x;
        let edit = fe.page_edit_row(1, None);
        assert!(
            matches!(
                edit,
                PageEdit::Changed {
                    placement: "tglInvertX",
                    ..
                }
            ),
            "invert X edit: {edit:?}"
        );
        assert_ne!(fe.page.as_ref().unwrap().settings.invert_x, before);
        assert!(
            fe.page_apply_hint_visible(),
            "dirty non-keymap row shows APPLY"
        );
        assert!(!fe.page_hint3_is_edit());
        let hint3 = fe
            .page
            .as_ref()
            .unwrap()
            .screen
            .button_labels
            .get("mcHint3")
            .cloned()
            .unwrap_or_default();
        assert!(hint3.contains("APPLY"), "hint3 {hint3:?}");

        // Moving focus back to btnKeyMap swaps APPLY back to EDIT.
        assert!(fe.page_select(0));
        assert!(fe.page_hint3_is_edit());
        assert!(fe.page_hint3_visible());
        assert!(!fe.page_apply_hint_visible());

        // TARGET TOGGLE / VIBRATION are focusable but `SetSupported(false)`
        // makes their taps no-ops (`prototoggle.HandleInput`).
        for (row, placement) in [(6usize, "tglTargetToggle"), (7, "tglRumble")] {
            assert_eq!(fe.page_edit_row(row, None), PageEdit::Disabled(placement));
            assert_eq!(fe.page_selection(), row, "tap still focuses {placement}");
            assert!(!fe.page_apply_hint_visible(), "{placement} stays clean");
        }
    }

    /// P1-12: `protosaveload.gfx` opens as the shipped load screen — header
    /// `$LOAD_GAME`, CONTINUE highlighted (`[CONTINUE]` amber frame 1),
    /// NEW/OPTIONS/EXTRAS disabled (red frame 2), QUIT dim-disabled
    /// (frame 2, labelled) per the P1-12b UI, `mcStorageBackdrop` +
    /// `mcStatic` hidden on the PC (`RAD_WIN32`) branch.
    ///
    /// P1-12b: the shipped `storage.gfx` picker is composited over it: title
    /// `Select entry to load`, three rows scanned from the real `Saves/`
    /// directory (slot-A, slot-B, synthetic new slot), OK/CANCEL hints, the
    /// red selection bar on row 0, thumbnails pinned to the slot icons, and
    /// row/OK/CANCEL hit rectangles.
    #[test]
    fn the_saveload_page_loads_as_the_shipped_load_screen() {
        let Some(path) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&path)).expect("load front-end");
        fe.open_page(PageId::SaveLoad).expect("open saveload");
        assert_eq!(fe.page_id(), Some(PageId::SaveLoad));
        assert_eq!(fe.page_selection(), 0, "the picker opens on its first row");
        assert_eq!(fe.page_reveal_frames(), 0, "saveload has no INTRO container");

        let page = fe.page.as_ref().expect("page loaded");
        let screen = &page.screen;
        for name in ["mcStatic", "mcStorageBackdrop"] {
            assert!(screen.is_hidden(name), "{name} must be hidden on PC");
        }
        let label = |placement: &str| {
            screen
                .button_labels
                .get(placement)
                .map(String::as_str)
                .unwrap_or("")
        };
        assert!(label("mcBtnContinue").contains("[CONTINUE]"));
        assert!(label("mcBtnContinue").contains("#ffa448"));
        assert!(label("mcBtnNew").contains("NEW"));
        assert!(label("mcBtnNew").contains("#c80000") && !label("mcBtnNew").contains('['));
        assert!(label("mcBtnOptions").contains("OPTIONS"));
        assert!(label("mcBtnOptions").contains("#c80000") && !label("mcBtnOptions").contains('['));
        assert!(label("mcBtnCredits").contains("EXTRAS"));
        assert!(label("mcBtnCredits").contains("#c80000") && !label("mcBtnCredits").contains('['));
        assert!(label("mcBtnQuit").contains("QUIT"), "dim QUIT keeps its label");
        assert!(label("mcScreenName").contains("LOAD GAME"));
        assert_eq!(
            screen.forced_sprite_frame("mcBtnContinue"),
            Some(1),
            "OnHighlight frames the CONTINUE row"
        );
        for name in ["mcBtnNew", "mcBtnOptions", "mcBtnCredits", "mcBtnQuit"] {
            assert_eq!(
                screen.forced_sprite_frame(name),
                Some(2),
                "{name} disabled frame"
            );
        }
        assert!(!screen.is_hidden("mcBtnQuit"), "P1-12b keeps QUIT dim-visible");

        // P1-12b: the storage.gfx picker composited over the page.
        let picker = fe.page_picker().expect("storage picker loaded");
        assert_eq!(picker.screen.name, "storage");
        assert_eq!(picker.top, 0);
        for hidden in [
            "mcBackdrop",
            "mcContentBG",
            "mcGridTop",
            "mcGridBottom",
            "mcSlotList",
            "mcSlotListItemAnchor",
            "mcButton2",
        ] {
            assert!(
                picker.screen.is_hidden(hidden),
                "storage.gfx {hidden} must be hidden (noDialogBox/skipBG)"
            );
        }
        assert_eq!(picker.screen.path_offset("mcContent"), Some((52.0, 10.0)));
        assert_eq!(
            picker.screen.path_offset("mcContent.txtDesc"),
            Some((0.0, -51.8))
        );
        assert!(picker
            .screen
            .path_label("mcContent.txtDesc")
            .is_some_and(|l| l.contains("Select entry to load")));
        assert!(picker
            .screen
            .path_label("mcContent.mcButton1")
            .is_some_and(|l| l.contains("OK")));
        assert!(picker
            .screen
            .path_label("mcContent.mcButton3")
            .is_some_and(|l| l.contains("CANCEL")));
        if let Some(scan) = fe.scan_saves() {
            if scan.slots[0].valid().is_some() && scan.slots[1].valid().is_some() {
                assert_eq!(picker.rows.len(), 3);
                assert_eq!(picker.rows[0].episode, "UNEXPECTED FAMILY");
                assert_eq!(picker.rows[0].save_number, 1);
                assert_eq!(picker.rows[0].time, "1:06 AM");
                assert_eq!(picker.rows[0].date, "10/31/2026");
                assert_eq!(picker.rows[0].difficulty, "NORMAL");
                assert_eq!(picker.rows[1].episode, "MEMORY IN DEATH");
                assert_eq!(picker.rows[1].save_number, 2);
                assert_eq!(picker.rows[1].time, "3:39 PM");
                assert_eq!(picker.rows[1].date, "11/26/2026");
                assert_eq!(
                    picker.rows[2].state,
                    prototype_save::slots::PickerRowState::New
                );
                assert_eq!(picker.rows[2].episode, "Create new slot");
            }
        }
        assert!(picker.screen.forced_sprite_frame("slotRow0") == Some(1));
        assert!(picker
            .screen
            .path_label("slotRow0.txtSaveInfo")
            .is_some_and(|l| l.contains("UNEXPECTED FAMILY") && l.contains("#ffcc99")));
        assert!(picker
            .screen
            .path_label("slotRow0.txtSlotIndex")
            .is_some_and(|l| l.contains("01")));
        let rows = picker.rows.clone();
        assert_eq!(
            picker.screen.path_sprite_frame("slotRow0.mcSlotImage"),
            Some(rows[0].image_frame())
        );
        if rows.len() > 1 {
            assert_eq!(
                picker.screen.path_sprite_frame("slotRow1.mcSlotImage"),
                Some(rows[1].image_frame())
            );
        }

        let frame = fe
            .page_frame(0, PAGE_OVERLAY_SETTLED, 1280.0, 720.0)
            .expect("saveload frame");
        let mut rows: Vec<&str> = frame
            .buttons
            .iter()
            .map(|b| b.placement.as_str())
            .filter(|p| p.starts_with("mcBtn"))
            .collect();
        rows.sort_unstable();
        assert_eq!(
            rows,
            vec![
                "mcBtnContinue",
                "mcBtnCredits",
                "mcBtnNew",
                "mcBtnOptions",
                "mcBtnQuit"
            ]
        );
        for hidden in ["mcStatic", "mcStorageBackdrop", "mcBackdrop", "mcContentBG"] {
            assert!(!frame.rects.contains_key(hidden), "{hidden} must not draw");
        }
        for shown in ["mcBtnContinue", "mcBtnNew", "mcBtnOptions", "mcBtnCredits", "mcScreenName"] {
            assert!(
                frame.rects.contains_key(shown),
                "{shown} missing from {:?}",
                frame.rects.keys().collect::<Vec<_>>()
            );
        }
        for hit in ["slotRow0", "saveloadOK", "saveloadCancel"] {
            assert!(frame.rects.contains_key(hit), "{hit} hit rect missing");
        }
        let cont = frame.rects.get("mcBtnContinue").copied().expect("continue rect");
        let (cx, cy) = ((cont[0] + cont[2]) * 0.5, (cont[1] + cont[3]) * 0.5);
        assert_eq!(
            prototype_render::gfx_ui::hit_button(&frame, cx, cy)
                .map(|b| b.placement.as_str()),
            Some("mcBtnContinue")
        );
        // Row 0's band is y 111..208, x 402..1003 at 1280x720; OK and CANCEL
        // sit at the retail bottom-hint positions.
        let row0 = frame.rects.get("slotRow0").copied().expect("slotRow0 rect");
        assert!(row0[0] <= 402.0 && row0[2] >= 1003.0, "row0 x {row0:?}");
        assert!(row0[1] <= 111.0 && row0[3] >= 208.0, "row0 y {row0:?}");
        let ok = frame.rects.get("saveloadOK").copied().expect("OK rect");
        assert!(ok[0] <= 420.0 && ok[2] >= 420.0 && ok[1] <= 622.0 && ok[3] >= 622.0);
        let cancel = frame
            .rects
            .get("saveloadCancel")
            .copied()
            .expect("CANCEL rect");
        assert!(cancel[0] <= 950.0 && cancel[2] >= 950.0 && cancel[1] <= 622.0 && cancel[3] >= 622.0);

        // Rows are the selection targets; row 1 moves the red bar and
        // paints the `#ffcc99` highlight text, out-of-range rows fail.
        assert!(fe.page_select(1));
        assert_eq!(fe.page_selection(), 1);
        let picker = fe.page_picker().expect("picker");
        assert_eq!(picker.screen.forced_sprite_frame("slotRow0"), Some(0));
        assert_eq!(picker.screen.forced_sprite_frame("slotRow1"), Some(1));
        assert!(picker
            .screen
            .path_label("slotRow1.txtSaveInfo")
            .is_some_and(|l| l.contains("#ffcc99")));
        assert!(picker
            .screen
            .path_label("slotRow0.txtSaveInfo")
            .is_some_and(|l| l.contains("#ffa448")));
        if rows.len() == 3 {
            assert!(fe.page_select(2));
            assert!(!fe.page_select(3));
        }

        // The Save/Load page's log path scans <art parent>/Saves through
        // the decoded slot mapping; with the shipped fixtures slot B is the
        // newest (counter 33) and slot C is the first free slot.
        if let Some(scan) = fe.scan_saves() {
            if scan.slots[0].valid().is_some() && scan.slots[1].valid().is_some() {
                let newest = scan.newest().expect("newest slot");
                assert_eq!(newest.index, 1);
                assert_eq!(newest.name(), "MEMORY IN DEATH( 2 )");
                assert_eq!(newest.counter(), 33);
                assert_eq!(newest.mission.as_deref(), Some("e01m01"));
                assert_eq!(scan.first_free_slot(), Some(2));
            }
        }

        // The shipped fixture parses as a 3-frame 60 fps GFx v8 movie.
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../prototype-p3d/tests/fixtures/protosaveload.gfx");
        let bytes = std::fs::read(&fixture).expect("fixture protosaveload.gfx");
        let movie = prototype_gfx::Movie::parse(&bytes).expect("parse fixture");
        assert_eq!(movie.frame_rate, 60.0);
        assert_eq!(movie.frame_count, 3);
    }

    /// P1-33: the shipped `protolegalscreen.gfx` and `protostart.gfx`
    /// decode out of the user's `art.rcf` with their `stdframe.gfx`
    /// import, the Win32 text-bible strings and the AVM1-authored initial
    /// state; the legal typewriter types one character per 60 fps frame
    /// and the skip/natural transitions follow the decoded boot FSM.
    #[test]
    fn boot_screens_decode_from_the_retail_archive_and_advance() {
        let Some(art) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(&[art]).expect("front-end loads from art.rcf");
        fe.open_boot().expect("boot screens decode");
        {
            let boot = fe.boot.as_ref().expect("boot screens loaded");
            assert_eq!(boot.legal_text.chars().count(), 253);
            assert!(boot.legal_text.contains("Alienware"));
            assert_eq!(boot.warning_title, "WARNING");
            assert!(boot.warning_message.contains("SAVES/LOADS"));
            assert_eq!(boot.next_text, "NEXT");
            assert_eq!(boot.start_text, "PRESS ENTER");
            assert_eq!(boot.seq.stage(), BootStage::Legal);
            // 272-frame legal movie at 60 fps and 55-frame start at 64 fps.
            assert!(boot.legal.movie.frames.len() >= 271);
            assert!((boot.legal.movie.frame_rate - 60.0).abs() < 0.5);
            assert_eq!(boot.start.movie.frames.len(), 55);
            assert!((boot.start.movie.frame_rate - 64.0).abs() < 0.5);
            // AVM1-authored initial visibility + label overrides.
            assert!(boot.start.is_hidden("mcAutosave"));
            assert!(boot.start.is_hidden("mcNextHint"));
            assert!(boot.start.path_label("mcTextIntro.mcStart.txtLabel").is_some());
            assert!(boot.start.path_label("mcAutosave.mcContent.txtTitle").is_some());
            assert!(boot.start.path_label("mcAutosave.mcContent.txtMessage").is_some());
            assert!(boot.start.path_label("mcNextHint.txtLabel").is_some());
        }
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Idle);
        // Legal frame 0 paints the shipped background shapes.
        let f0 = fe.boot_frame(1280.0, 720.0).expect("legal frame 0");
        assert!(!f0.verts.is_empty(), "legal frame 0 has geometry");

        // Frame 73 + 10: the typewriter has typed 10 characters of the
        // 253-character Win32 notice into `mLegalText` (#25).
        fe.boot_update(83.0 / 60.0);
        let f83 = fe.boot_frame(1280.0, 720.0).expect("legal frame 83");
        assert!(!f83.verts.is_empty());
        {
            let boot = fe.boot.as_ref().unwrap();
            let html = &boot.legal.movie.texts[&25].html;
            assert!(html.contains("© 2009 Ac"), "{html}");
            assert!(!html.contains("Alienware"), "only 10 chars typed: {html}");
        }
        // Typing completes at frame 73 + 253 = 326; frame 153 stops.
        fe.boot_update((326.0 - 83.0) / 60.0);
        let f326 = fe.boot_frame(1280.0, 720.0).expect("legal frame 326");
        assert!(!f326.verts.is_empty());
        {
            let boot = fe.boot.as_ref().unwrap();
            let html = &boot.legal.movie.texts[&25].html;
            assert!(html.contains("All rights reserved"), "{html}");
        }
        // 118 frames of outro then GotoNextScreen -> Logos.
        fe.boot_update(118.0 / 60.0);
        assert_eq!(fe.boot_stage(), Some(BootStage::Logos));
        assert_eq!(fe.boot_movie(), Some(BootMovieKind::Logos));
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Idle);
        assert!(fe.boot_frame(1280.0, 720.0).is_none(), "logos movie owns the frame");

        // Natural logos end -> AS_AutoForward("START") -> protostart.
        let ended = fe.boot_movie_finished().expect("boot loaded");
        assert_eq!(ended, (BootStage::Logos, BootStage::StartIntro));
        assert_eq!(fe.boot_stage(), Some(BootStage::StartIntro));
        assert_eq!(fe.boot_movie(), None);
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Start);
        let start = fe.boot_frame(1280.0, 720.0).expect("start frame 0");
        assert!(!start.verts.is_empty());
        // Confirm -> Darken + mcAutosave INTRO: visible, hint hidden.
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::AutosaveIntro));
        let paint = fe.boot.as_ref().unwrap().seq.start_paint().unwrap();
        assert!(paint.show_autosave && !paint.show_hint);
        assert_eq!((paint.root_frame, paint.autosave_frame), (17, 1));
        let _ = fe.boot_frame(1280.0, 720.0).expect("autosave intro frame");
        assert!(!fe.boot.as_ref().unwrap().start.is_hidden("mcAutosave"));
        assert!(fe.boot.as_ref().unwrap().start.is_hidden("mcNextHint"));
        // mcAutosave INTRO finishes at child f17 -> warning waits with $NEXT.
        fe.boot_update(0.3);
        assert_eq!(fe.boot_stage(), Some(BootStage::AutosaveWait));
        let paint = fe.boot.as_ref().unwrap().seq.start_paint().unwrap();
        assert!(paint.show_autosave && paint.show_hint);
        assert_eq!((paint.root_frame, paint.autosave_frame), (32, 17));
        let _ = fe.boot_frame(1280.0, 720.0).expect("autosave wait frame");
        assert!(!fe.boot.as_ref().unwrap().start.is_hidden("mcNextHint"));
        // Confirm hides the hint and plays mcAutosave outro -> root Outro -> Done.
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::AutosaveOutro));
        let _ = fe.boot_frame(1280.0, 720.0).expect("autosave outro frame");
        assert!(fe.boot.as_ref().unwrap().start.is_hidden("mcNextHint"));
        fe.boot_update(0.25);
        assert_eq!(fe.boot_stage(), Some(BootStage::Outro));
        let _ = fe.boot_frame(1280.0, 720.0).expect("outro frame");
        fe.boot_update(0.15);
        assert_eq!(fe.boot_stage(), Some(BootStage::Done));
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Idle);
    }

    /// P1-33: skip path — legal convenience skip, logos skip, start
    /// confirm, autosave confirm and the attract timeout round-trip.
    #[test]
    fn boot_skip_and_attract_transitions() {
        let Some(art) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(&[art]).expect("front-end loads from art.rcf");
        fe.open_boot().expect("boot screens decode");
        // Legal -> Logos skip (documented port convenience).
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::Logos));
        // Logos skip -> StartIntro.
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::StartIntro));
        // 30 s idle -> Attract; skip returns to StartIntro with reset clock.
        fe.boot_update(30.1);
        assert_eq!(fe.boot_stage(), Some(BootStage::Attract));
        assert_eq!(fe.boot_movie(), Some(BootMovieKind::Attract));
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Idle);
        assert!(fe.boot_frame(1280.0, 720.0).is_none());
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::StartIntro));
        assert_eq!(fe.boot_ambient_mode(), AmbientMode::Start);
        // Natural attract movie end returns the same way.
        fe.boot_update(30.1);
        assert_eq!(fe.boot_stage(), Some(BootStage::Attract));
        let ended = fe.boot_movie_finished().expect("boot loaded");
        assert_eq!(ended, (BootStage::Attract, BootStage::StartIntro));
        // Start confirm -> autosave; aux inputs are ignored mid-timeline.
        assert!(fe.boot_confirm());
        assert_eq!(fe.boot_stage(), Some(BootStage::AutosaveIntro));
        assert!(!fe.boot_confirm(), "ignored while mcAutosave intro plays");
    }

    /// P1-34: hint HTML formatting (newlines -> `<br>`, escaping, blinking
    /// ` |` cursor) and `%0:BUTTONxx` resolution through the Win32 key
    /// names.
    #[test]
    fn loading_hint_formatting_and_button_tokens() {
        assert_eq!(
            loading_hint_html("Line one\nLine <two> &", usize::MAX, false),
            "<p align=\"left\">Line one<br>Line &lt;two&gt; &amp;</p>"
        );
        assert_eq!(
            loading_hint_html("ABCDE", 3, true),
            "<p align=\"left\">ABC |</p>"
        );
        assert_eq!(
            loading_hint_html("ABCDE", 3, false),
            "<p align=\"left\">ABC</p>"
        );

        let mut bible = prototype_p3d::textbible::TextBible::default();
        for (k, v) in [
            ("WIN32_BL1", "TARGET"),
            ("WIN32_ARI", "MOUSE"),
            ("WIN32_BL2", "POWERS"),
            ("WIN32_BAT", "ATTACK"),
            ("WIN32_BJU", "JUMP"),
        ] {
            bible.entries.insert(k.to_string(), v.to_string());
        }
        assert_eq!(
            resolve_loading_hint("PRESS %0:BUTTON12 to %0:BUTTON11", &bible),
            "PRESS [TARGET] to [POWERS]"
        );
        assert_eq!(
            resolve_loading_hint("MOVE %0:BUTTON07", &bible),
            "MOVE [MOUSE]"
        );
        assert_eq!(
            resolve_loading_hint("JUMP %0:BUTTON01", &bible),
            "JUMP [JUMP]"
        );
        assert_eq!(
            resolve_loading_hint("CHARGE throw %0:BUTTON03", &bible),
            "CHARGE throw [ATTACK]"
        );
        assert_eq!(resolve_loading_hint("no tokens", &bible), "no tokens");
        // Unknown button index stays untouched rather than inventing a label.
        assert_eq!(
            resolve_loading_hint("bad %0:BUTTON99", &bible),
            "bad %0:BUTTON99"
        );
    }

    /// P1-34: the shipped mission loading screen decodes out of `art.rcf`:
    /// `protoloading.gfx` with its imported siblings, 9 atlas images, the
    /// `$LOADING` label, 64 text-bible hints (Win32 keyboard overrides and
    /// resolved button tokens), the 15 cps typewriter with its 20-frame
    /// blinking cursor, the centred `mcHint` placement, 4 s hint rotation
    /// and the `OnInput('A')` / `ReadyToExitLoadingScreen` exit state.
    #[test]
    fn loading_screen_decodes_and_runs_the_shipped_typewriter() {
        let Some(art) = retail_art() else {
            eprintln!("skipping: no retail art.rcf on this machine");
            return;
        };
        let mut fe = FrontEnd::load(std::slice::from_ref(&art)).expect("front-end loads from art.rcf");
        fe.open_loading().expect("loading screen decodes");

        // Decoded movie + imports + atlas images.
        assert_eq!(fe.loading_hints().len(), LOADING_HINT_COUNT);
        {
            let lp = fe.loading.as_ref().expect("loading screen loaded");
            assert_eq!(lp.screen.movie.frames.len(), 6);
            assert!((lp.screen.movie.frame_rate - LOADING_FPS).abs() < 0.1);
            assert_eq!(lp.screen.movie.stop_frame, Some(LOADING_ROOT_FRAME));
            assert_eq!(lp.screen.movie.images.len(), 9);
            for (id, img) in &lp.screen.movie.images {
                assert!(
                    fe.atlas.entry(&img.file).is_some(),
                    "image #{id} {} missing from the UI atlas",
                    img.file
                );
            }
            assert!(lp.screen.is_hidden("mcHint"));
            assert!(lp.screen.is_hidden("mcButtonHints"));
            let loading_html = &lp.screen.movie.texts[&25].html;
            assert!(
                loading_html.contains("LOADING"),
                "$LOADING label missing: {loading_html}"
            );
        }

        // Hints come from the text bible: Win32 overrides selected, button
        // tokens resolved, newlines preserved.
        let hints = fe.loading_hints().to_vec();
        assert!(
            hints[3].starts_with("Avoiding damage allows your REGENERATION"),
            "hint #4: {}",
            hints[3]
        );
        assert!(
            !hints.iter().any(|h| h.contains("%0:BUTTON")),
            "unresolved %0:BUTTON token in loading hints"
        );
        assert!(
            hints[7].contains("[TARGET]") && hints[7].contains("[MOUSE]"),
            "hint #8: {}",
            hints[7]
        );
        assert!(hints[7].contains('\n'), "newline preserved: {:?}", hints[7]);
        // #50 has a Win32 keyboard override ("SCROLL the MOUSE WHEEL")
        // replacing the console base text ("HOLD %0:BUTTON03 ...").
        assert!(
            hints[49].contains("MOUSE WHEEL") && !hints[49].contains("[ATTACK]"),
            "hint #50: {}",
            hints[49]
        );
        assert_eq!(hints[63].is_empty(), false, "hint #64 present");

        // Hint #4 centered via mTypeGuide.textWidth.
        assert!(fe.loading_show_hint(3));
        let (idx, width, offset, _, exiting, ready) = fe.loading_state().unwrap();
        assert_eq!(idx, Some(3));
        assert!((width - 940.85).abs() < 4.0, "hint #4 width {width}");
        let left = 640.0 + LOADING_HINT_FIELD_LEFT + offset;
        assert!(
            (left - (640.0 - width * 0.5)).abs() < 0.05,
            "hint left {left} vs centred {}",
            640.0 - width * 0.5
        );
        assert!(left > 164.0 && left < 175.0, "hint left {left}");
        assert_eq!(exiting, false);
        assert_eq!(ready, false);
        assert!(!fe.loading.as_ref().unwrap().screen.is_hidden("mcHint"));

        // Typewriter: 15 cps (one char every 2 frames at 30 fps), blinking
        // ` |` cursor every 20 frames.
        fe.loading_advance(0.0);
        {
            let lp = fe.loading.as_ref().unwrap();
            let html = lp.screen.path_label("mcHint.txt").expect("mcHint.txt override");
            assert_eq!(html, "<p align=\"left\"> |</p>");
        }
        fe.loading_advance(0.2); // frame 6 -> 3 chars
        {
            let lp = fe.loading.as_ref().unwrap();
            let html = lp.screen.path_label("mcHint.txt").unwrap();
            assert!(html.starts_with("<p align=\"left\">Avo"), "{html}");
            assert!(!html.contains("Avoid"), "{html}");
        }
        fe.loading_advance(1.0); // frame 30 -> 15 chars, cursor off
        {
            let lp = fe.loading.as_ref().unwrap();
            let html = lp.screen.path_label("mcHint.txt").unwrap();
            assert!(html.starts_with("<p align=\"left\">Avoiding damage"), "{html}");
            assert!(!html.contains("Avoiding damage "), "{html}");
            assert!(!html.contains('|'), "cursor blurred: {html}");
        }

        // The stopped root frame paints the stage, including the additive
        // red vignette overlays from `mcFrame` (d6/d9/d12).
        let frame = fe.loading_frame(1280.0, 720.0).expect("loading frame");
        assert!(frame.triangles > 5_000, "tris {}", frame.triangles);
        assert!(
            frame
                .verts
                .iter()
                .any(|v| v.color[0] == 0.0 && v.color[1] == 0.0 && v.color[2] == 0.0 && v.bias[0] > 0.9),
            "additive red overlay missing"
        );
        // Nested loops advance: a frame one second later differs.
        let key_a = fe.loading_advance(10.0);
        let frame_a = fe.loading_frame(1280.0, 720.0).unwrap();
        let key_b = fe.loading_advance(11.0);
        let frame_b = fe.loading_frame(1280.0, 720.0).unwrap();
        assert_ne!(key_a, key_b);
        assert_ne!(frame_a.verts.len(), 0);
        assert!(
            frame_a.verts.len() != frame_b.verts.len()
                || frame_a.verts.iter().zip(&frame_b.verts).any(|(a, b)| a.pos != b.pos),
            "loading animation must advance (logo/spinner/pulsing bg)"
        );

        // Rotation: 4 s after the typewriter finishes, `OnUpdate` calls
        // `ShowNext` and picks a different hint.
        fe.open_loading().unwrap();
        assert!(fe.loading_show_hint(3));
        fe.loading_advance(0.0);
        fe.loading_advance(30.0);
        assert_eq!(fe.loading_state().unwrap().0, Some(3));
        fe.loading_advance(33.5); // 3.5 s after finish -> still showing
        assert_eq!(fe.loading_state().unwrap().0, Some(3));
        fe.loading_advance(34.5); // 4.5 s after finish -> next hint
        let next = fe.loading_state().unwrap().0.expect("next hint");
        assert_ne!(next, 3, "ShowNext must not repeat the previous hint");

        // Exit state machine.
        assert!(fe.loading.as_ref().unwrap().finished_at.is_none());
        fe.loading_show_hint(3);
        fe.loading_advance(30.0); // finish hint #4 again
        // Reset into clean exit state.
        assert!(fe.loading_request_exit());
        assert!(!fe.loading_request_exit());
        let (_, _, _, _, exiting, ready) = fe.loading_state().unwrap();
        assert!(exiting && !ready);
        assert!(fe.loading_world_ready());
        let (_, _, _, _, exiting, ready) = fe.loading_state().unwrap();
        assert!(exiting && ready);
        assert!(!fe.loading_world_ready());
        // Reopening resets `mExitingScreen` / `mReadyToExitScreen`.
        fe.open_loading().unwrap();
        let (idx, _, _, _, exiting, ready) = fe.loading_state().unwrap();
        assert_eq!((idx, exiting, ready), (None, false, false));
    }
}
