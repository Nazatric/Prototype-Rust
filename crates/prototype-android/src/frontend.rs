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
use prototype_render::gfx_ui::{GfxFrame, GfxScreen};
use prototype_render::ui_bitmaps;

use prototype_engine::missions_load::find_mission_members;
use prototype_engine::runtime::run_mission_script;
use prototype_lua::Lua51File;
use prototype_rcf::RcfArchive;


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
const PAGE_TEXT_KEYS: [&str; 6] = [
    "VIDEO",
    "AUDIO",
    "PAUSE_CONTROLLER",
    "OPTIONS",
    "HINT_BACK",
    "HINT_CONFIRM",
];

/// Rows `protooptions.gfx` labels in `Initialize01`; `mcOptionBtn3` is set
/// invisible in the same function, so the page shows these three.
const OPTION_ROWS: [(&str, &str); 3] = [
    ("mcOptionBtn0", "VIDEO"),
    ("mcOptionBtn1", "AUDIO"),
    ("mcOptionBtn2", "PAUSE_CONTROLLER"),
];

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
const UI_BANK_MEMBERS: [&str; 3] = [
    r"art\hud\fe_ingame.p3d.rz",
    r"art\hud\fe_permanent.p3d.rz",
    r"art\hud\fe_frontend.p3d.rz",
];
const UI_IMAGE_TABLE: &str = r"art\hud\fe_resourcetable.p3d.rz";

/// The two real screens this build can draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// `protomainmenu.gfx` — the shipped title menu.
    Menu,
    /// `protodevmenu.gfx` — the shipped developer menu (mission/location
    /// select), the same screen the retail build opens from `DEV MENU`.
    Dev,
    /// A shipped sub-page (`protooptions.gfx`, …) loaded on demand.
    Page(PageId),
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
}

impl PageId {
    /// Archive member the page is decoded from.
    pub fn member(self) -> &'static str {
        match self {
            PageId::Options => r"art\hud\protooptions.gfx",
        }
    }

    /// Short name for logs and test failures.
    pub fn name(self) -> &'static str {
        match self {
            PageId::Options => "protooptions",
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
    /// Index of the focused row (`mcOptionBtn{selection}`).
    pub selection: usize,
    /// Frames in the row container's `INTRO` reveal.
    pub reveal_frames: u16,
}

impl Screen {
    /// True for the GFx title/dev/page screens, false for the game.  The
    /// ambient Bink movie and the freeze-the-world rule apply to all of them.
    pub fn is_front_end(self) -> bool {
        matches!(self, Screen::Menu | Screen::Dev | Screen::Page(_))
    }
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

/// `NavigationHintInit` text (the bar's field is right-aligned).
fn hint_html(text: &str) -> String {
    format!("<p align=\"right\">{text}</p>")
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
                        for key in PAGE_TEXT_KEYS {
                            match bible.get(key) {
                                Some(text) => page_strings.push((key, text.to_string())),
                                None => log::warn!("front-end: page bible key {key} missing"),
                            }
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
        };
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

        // Resolve the page's imports and theirs, by SWF basename.  The
        // archive stores the same movies under `art\hud\*.gfx`; the leaf
        // name is what `ImportAssets2` records.
        let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
        let mut queue: Vec<String> = page_movie
            .imports
            .iter()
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

        let selection = 0usize;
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
        }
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
        screen.set_sprite_frame("mcOptionButtons", 0);
        let reveal_frames = character_named(&screen.movie, "mcOptionButtons")
            .and_then(|c| screen.movie.sprites.get(&c))
            .map(|s| s.frames.len().saturating_sub(1) as u16)
            .unwrap_or(0);
        log::info!(
            "front-end page: {} decoded on demand ({} shapes, {} sprites, {} texts, {} rows, reveal 0..{reveal_frames}, {:.1} ms)",
            id.name(),
            screen.movie.shapes.len(),
            screen.movie.sprites.len(),
            screen.movie.texts.len(),
            OPTION_ROWS.len(),
            started.elapsed().as_secs_f32() * 1000.0
        );
        self.page = Some(LoadedPage {
            id,
            screen,
            selection,
            reveal_frames,
        });
        Ok(())
    }

    /// The loaded page, if it is this one.
    pub fn page_id(&self) -> Option<PageId> {
        self.page.as_ref().map(|p| p.id)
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

    /// Focus one Options row (retail `SetSelectedByIndex`) and repaint its
    /// label in the shipped normal/highlight colours.
    pub fn page_select(&mut self, index: usize) -> bool {
        if index >= OPTION_ROWS.len() {
            return false;
        }
        let labels: Vec<String> = OPTION_ROWS
            .iter()
            .enumerate()
            .map(|(i, (_, key))| option_row_html(self.page_string(key).unwrap_or(key), i == index))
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
        true
    }

    /// Reset focus to the first row (used when the page is reopened).
    pub fn page_reset(&mut self) {
        self.page_select(0);
    }

    /// Convert one frame of the loaded page.  `reveal` is `0..=reveal_frames`;
    /// `overlay` is the imported `StdOverlay` timeline (use
    /// [`PAGE_OVERLAY_SETTLED`] for the settled border).
    pub fn page_frame(&mut self, reveal: u16, overlay: usize, w: f32, h: f32) -> Option<GfxFrame> {
        let page = self.page.as_mut()?;
        page.screen
            .set_sprite_frame("mcOptionButtons", reveal.min(page.reveal_frames));
        // The page movie stops on its own last authored frame
        // (`protooptions.gfx`: root frame 2 of 3), not frame 0.
        let root = page.screen.movie.stop_frame.unwrap_or(0);
        Some(page.screen.frame_with_overlay(root, overlay, w, h))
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
}
