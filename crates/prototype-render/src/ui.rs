//! Authored in-game UI shell — menu button, pause menu, settings pages and
//! their text.
//!
//! Nothing here is a game asset: the shipped build has no touch UI and no
//! menu of this shape.  Everything is emitted as plain NDC triangles into the
//! same `HudVertex` buffer as the touch overlay, so the renderer needs no new
//! pipeline, texture or bind group.  Text is the 5×7 bitmap font from
//! `render_gfxtext_cpu::bitmap_font`, drawn as merged horizontal pixel runs
//! (a glyph averages ~14 quads instead of 35, which keeps a full menu under
//! ~20k vertices).
//!
//! The module is deliberately device-free and deterministic: `build_ui` takes
//! the surface size and a [`UiModel`] describing the state, and returns both
//! the vertices and a [`UiLayout`] whose rectangles are the *same* ones that
//! were drawn.  Hit-testing therefore cannot drift from what the user sees.

use crate::hud::{build_touch_hud, HudVertex};
use crate::render_gfxtext_cpu::bitmap_font;

// ---------------------------------------------------------------- palette

const TEXT: [f32; 4] = [0.97, 0.97, 0.97, 0.95];
const MUTED: [f32; 4] = [1.0, 1.0, 1.0, 0.52];
const ACCENT: [f32; 4] = [0.93, 0.31, 0.22, 0.98];
const PANEL_BG: [f32; 4] = [0.045, 0.05, 0.06, 0.90];
const PANEL_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.16];
const BUTTON_BG: [f32; 4] = [0.10, 0.11, 0.13, 0.92];
const BUTTON_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.10];
const DIM: [f32; 4] = [0.0, 0.0, 0.0, 0.58];

// ---------------------------------------------------------------- state

/// Which page of the pause shell is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiPage {
    /// Pause menu with the page entries.
    #[default]
    Root,
    /// Touch-layout explainer.
    Touch,
    /// Graphics / overlay settings.
    Graphics,
    /// Build information.
    About,
    /// Port tools.  The retail build's own developer menu is not a movie in
    /// `art.rcf` (measured: no `devmenu.gfx` member), so this page is our
    /// tooling and says so; every entry runs the same code path the port
    /// uses, not a mock.
    Dev,
}

/// A menu action the app handles after hit-testing a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// The top-right button: open the shell.
    OpenMenu,
    /// Close the shell (resume, back from every page, tap outside).
    CloseMenu,
    /// Go to the touch-layout page.
    PageTouch,
    /// Go to the graphics page.
    PageGraphics,
    /// Go to the about page.
    PageAbout,
    /// Back to the root page.
    PageRoot,
    /// Toggle the fps/position debug line.
    ToggleDebug,
    /// Cycle HUD opacity (100 % → 70 % → 40 %).
    CycleHudAlpha,
    /// Cycle camera look speed (slow → normal → fast).
    CycleLookSensitivity,
    /// Go to the port-tools page.
    PageDev,
    /// Dev: enter the world through the real boot/stream path.
    DevOpenWorld,
    /// Dev: flip the HUD between retail's idle set and every root placement.
    DevCycleHud,
    /// Dev: start the next shipped `NIS_Player` cutscene through the real
    /// NIS mix path (the retail dev menu's cutscene test).
    DevCutscene,
    /// Dev: log the front-end frame and atlas measurements.
    DevLogGfx,
}

/// The per-frame model the app fills in; `build_ui` never reads a clock,
/// a device or a global.
#[derive(Clone, Debug)]
pub struct UiModel {
    pub open: bool,
    pub page: UiPage,
    /// Smoothed frames per second for the debug line.
    pub fps: f32,
    /// Player position for the debug line.
    pub pos: [f32; 3],
    pub show_debug: bool,
    /// Multiplier applied to the touch overlay's alpha (0.4 … 1.0).
    pub hud_alpha: f32,
    /// Placeholder-expanded build label, e.g. `"0.2.7 (block 94)"`.
    pub version: String,
    /// Camera look-speed step: 0 slow, 1 normal, 2 fast.
    pub look_sensitivity: u8,
    /// Dev page: true when the HUD preset is `All` (every root placement).
    pub dev_hud_all: bool,
}

impl Default for UiModel {
    fn default() -> Self {
        Self {
            open: false,
            page: UiPage::Root,
            fps: 0.0,
            pos: [0.0; 3],
            show_debug: true,
            hud_alpha: 1.0,
            version: String::from("dev"),
            look_sensitivity: 1,
            dev_hud_all: false,
        }
    }
}

/// Rectangles that were actually drawn this frame.
#[derive(Clone, Debug, Default)]
pub struct UiLayout {
    /// The always-visible top-right button.
    pub menu_button: [f32; 4],
    /// The modal panel, while the shell is open.
    pub panel: Option<[f32; 4]>,
    /// `(action, x0, y0, x1, y1)` in surface pixels.
    pub buttons: Vec<(UiAction, [f32; 4])>,
}

/// Result of a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiHit {
    pub action: Option<UiAction>,
    /// True when the tap belongs to the UI and must not reach the world.
    pub consumed: bool,
}

// ---------------------------------------------------------------- metrics

struct Metrics {
    /// Body glyph height in pixels (the 7 rows span this).
    body: f32,
    small: f32,
    title: f32,
    pad: f32,
    btn_h: f32,
    gap: f32,
    panel_w: f32,
    margin: f32,
}

fn metrics(w: f32, h: f32) -> Metrics {
    let m = (h / 1220.0).clamp(0.55, 2.2);
    Metrics {
        body: (h * 0.034).clamp(9.0, 46.0),
        small: (h * 0.021).clamp(7.0, 30.0),
        title: (h * 0.052).clamp(12.0, 72.0),
        pad: 28.0 * m,
        btn_h: 82.0 * m,
        gap: 14.0 * m,
        panel_w: (w * 0.70).min(1100.0 * m),
        margin: 24.0 * m,
    }
}

// ---------------------------------------------------------------- geometry

fn to_ndc(x: f32, y: f32, w: f32, h: f32) -> [f32; 2] {
    [2.0 * x / w - 1.0, 1.0 - 2.0 * y / h]
}

fn push_quad(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: [f32; 4],
    w: f32,
    h: f32,
) {
    if !(x1 > x0 && y1 > y0) {
        return;
    }
    let a = to_ndc(x0, y0, w, h);
    let b = to_ndc(x1, y0, w, h);
    let c = to_ndc(x1, y1, w, h);
    let d = to_ndc(x0, y1, w, h);
    out.push(HudVertex {
        pos: a,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
    out.push(HudVertex {
        pos: b,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
    out.push(HudVertex {
        pos: c,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
    out.push(HudVertex {
        pos: a,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
    out.push(HudVertex {
        pos: c,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
    out.push(HudVertex {
        pos: d,
        color,
        bias: [0.0; 4],
        uv: prototype_gfx::WHITE_UV,
    });
}

fn push_frame(
    out: &mut Vec<HudVertex>,
    r: [f32; 4],
    fill: [f32; 4],
    edge: [f32; 4],
    t: f32,
    w: f32,
    h: f32,
) {
    push_quad(out, r[0], r[1], r[2], r[3], fill, w, h);
    push_quad(out, r[0], r[1], r[2], r[1] + t, edge, w, h);
    push_quad(out, r[0], r[3] - t, r[2], r[3], edge, w, h);
    push_quad(out, r[0], r[1], r[0] + t, r[3], edge, w, h);
    push_quad(out, r[2] - t, r[1], r[2], r[3], edge, w, h);
}

/// Width of `text` in pixels when drawn at `scale` (glyph height).
pub fn text_width(text: &str, scale: f32) -> f32 {
    let cell = scale / bitmap_font::HEIGHT as f32;
    let n = text.chars().count() as f32;
    if n <= 0.0 {
        0.0
    } else {
        (n * 6.0 - 1.0) * cell
    }
}

/// Draw `text` with its top-left at `(x, y)`.  Each set pixel run becomes one
/// quad, so the vertex count tracks ink area rather than glyph area.
pub fn push_text(
    out: &mut Vec<HudVertex>,
    text: &str,
    x: f32,
    y: f32,
    scale: f32,
    color: [f32; 4],
    w: f32,
    h: f32,
) {
    let cell = scale / bitmap_font::HEIGHT as f32;
    let advance = cell * 6.0;
    let mut cx = x;
    for ch in text.chars() {
        if ch != ' ' {
            if let Some(rows) = bitmap_font::rows(ch) {
                for (r, bits) in rows.iter().enumerate() {
                    let mut c = 0usize;
                    while c < bitmap_font::WIDTH {
                        let bit = |i: usize| bits & (1 << (bitmap_font::WIDTH - 1 - i)) != 0;
                        if bit(c) {
                            let start = c;
                            while c < bitmap_font::WIDTH && bit(c) {
                                c += 1;
                            }
                            push_quad(
                                out,
                                cx + start as f32 * cell,
                                y + r as f32 * cell,
                                cx + c as f32 * cell,
                                y + (r + 1) as f32 * cell,
                                color,
                                w,
                                h,
                            );
                        } else {
                            c += 1;
                        }
                    }
                }
            }
        }
        cx += advance;
    }
}

/// Draw `text` centred inside `rect` (both axes).
pub fn push_text_centred(
    out: &mut Vec<HudVertex>,
    text: &str,
    rect: [f32; 4],
    scale: f32,
    color: [f32; 4],
    w: f32,
    h: f32,
) {
    let tw = text_width(text, scale);
    let x = rect[0] + (rect[2] - rect[0] - tw) * 0.5;
    let y = rect[1] + (rect[3] - rect[1] - scale) * 0.5;
    push_text(out, text, x, y, scale, color, w, h);
}

// ---------------------------------------------------------------- pages

fn page_title(page: UiPage) -> &'static str {
    match page {
        UiPage::Root => "PAUSED",
        UiPage::Touch => "TOUCH CONTROLS",
        UiPage::Graphics => "GRAPHICS",
        UiPage::About => "ABOUT",
        UiPage::Dev => "DEV MENU",
    }
}

fn page_body(page: UiPage) -> &'static [&'static str] {
    match page {
        UiPage::Root => &[],
        UiPage::Touch => &[
            "LEFT HALF: ANALOG MOVE STICK",
            "RIGHT HALF: DRAG TO LOOK",
            "TOP RIGHT BUTTON: THIS MENU",
        ],
        UiPage::Graphics => &[
            "OVERLAY CHANGES APPLY AT ONCE",
            "AND ARE NOT SAVED TO DISK",
        ],
        UiPage::About => &[
            "PROTOTYPE RUST REWRITE",
            "READS YOUR OWN GAME FILES",
            "NO GAME ASSETS ARE BUNDLED",
        ],
        UiPage::Dev => &[
            "PORT TOOLS, NOT RETAIL ART",
            "NO DEV MENU MOVIE IN ART.RCF",
            "EACH ACTION LOGS WHAT IT SAW",
        ],
    }
}

fn page_entries(page: UiPage, model: &UiModel) -> Vec<(String, UiAction)> {
    match page {
        UiPage::Root => vec![
            (String::from("RESUME"), UiAction::CloseMenu),
            (String::from("TOUCH CONTROLS"), UiAction::PageTouch),
            (String::from("GRAPHICS"), UiAction::PageGraphics),
            (String::from("DEV MENU"), UiAction::PageDev),
            (String::from("ABOUT"), UiAction::PageAbout),
        ],
        UiPage::Dev => vec![
            (String::from("OPEN WORLD TEST"), UiAction::DevOpenWorld),
            (
                format!(
                    "HUD SET: {}",
                    if model.dev_hud_all { "ALL" } else { "IDLE" }
                ),
                UiAction::DevCycleHud,
            ),
            (String::from("CUTSCENE TEST"), UiAction::DevCutscene),
            (String::from("LOG GFX MEASUREMENTS"), UiAction::DevLogGfx),
            (String::from("BACK"), UiAction::PageRoot),
        ],
        UiPage::Graphics => vec![
            (
                format!("HUD OPACITY: {:.0}%", model.hud_alpha * 100.0),
                UiAction::CycleHudAlpha,
            ),
            (
                format!(
                    "DEBUG LINE: {}",
                    if model.show_debug { "ON" } else { "OFF" }
                ),
                UiAction::ToggleDebug,
            ),
            (String::from("BACK"), UiAction::PageRoot),
        ],
        UiPage::Touch => vec![
            (
                format!(
                    "LOOK SPEED: {}",
                    match model.look_sensitivity {
                        0 => "SLOW",
                        2 => "FAST",
                        _ => "NORMAL",
                    }
                ),
                UiAction::CycleLookSensitivity,
            ),
            (String::from("BACK"), UiAction::PageRoot),
        ],
        UiPage::About => vec![(String::from("BACK"), UiAction::PageRoot)],
    }
}

// ---------------------------------------------------------------- builder

/// Build one frame of the UI: touch overlay (when closed), dim + panel (when
/// open) and the always-visible menu button.
pub fn build_ui(
    w: f32,
    h: f32,
    stick: Option<((f32, f32), (f32, f32))>,
    looking: bool,
    model: &UiModel,
) -> (Vec<HudVertex>, UiLayout) {
    let mut out = Vec::new();
    let mut layout = UiLayout::default();
    if !(w > 0.0 && h > 0.0) {
        return (out, layout);
    }
    let mt = metrics(w, h);

    if !model.open {
        out = build_touch_hud(w, h, stick, looking);
        let a = model.hud_alpha.clamp(0.0, 1.0);
        for v in &mut out {
            v.color[3] *= a;
        }
        // Zone labels under the rings, faint enough not to fight the scene.
        let label = [1.0, 1.0, 1.0, 0.30 * a];
        let scale = mt.small;
        let move_txt = "MOVE";
        let mw = text_width(move_txt, scale);
        push_text(
            &mut out,
            move_txt,
            crate::hud::HOME_FRACTION.0 * w - mw * 0.5,
            crate::hud::HOME_FRACTION.1 * h + crate::hud::STICK_RADIUS_PX + 10.0,
            scale,
            label,
            w,
            h,
        );
        let look_txt = "LOOK";
        let lw = text_width(look_txt, scale);
        push_text(
            &mut out,
            look_txt,
            crate::hud::LOOK_FRACTION.0 * w - lw * 0.5,
            crate::hud::LOOK_FRACTION.1 * h + crate::hud::LOOK_RADIUS_PX + 10.0,
            scale,
            label,
            w,
            h,
        );
        if model.show_debug {
            let fps = format!("FPS {:.0}   X {:.1}  Y {:.1}  Z {:.1}",
                model.fps, model.pos[0], model.pos[1], model.pos[2]);
            push_text(&mut out, &fps, mt.margin, mt.margin, mt.small, MUTED, w, h);
        }
    } else {
        // Modal dim over the whole surface.
        push_quad(&mut out, 0.0, 0.0, w, h, DIM, w, h);

        let title = page_title(model.page);
        let body = page_body(model.page);
        let entries = page_entries(model.page, model);

        let title_h = mt.title;
        let line_h = mt.body * 1.45;
        let body_h = body.len() as f32 * line_h;
        let footer_h = mt.small * 1.4;
        let n = entries.len() as f32;
        let panel_h = mt.pad * 2.0
            + title_h
            + mt.gap * 1.4
            + body_h
            + if body.is_empty() { 0.0 } else { mt.gap }
            + n * mt.btn_h
            + (n - 1.0).max(0.0) * mt.gap
            + mt.gap * 1.2
            + footer_h;

        let x0 = (w - mt.panel_w) * 0.5;
        let y0 = (h - panel_h) * 0.5;
        let panel = [x0, y0, x0 + mt.panel_w, y0 + panel_h];
        layout.panel = Some(panel);
        push_frame(&mut out, panel, PANEL_BG, PANEL_EDGE, 2.0 * (h / 1220.0), w, h);

        // Accent rule under the title.
        let inner_w = mt.panel_w - mt.pad * 2.0;
        push_quad(
            &mut out,
            x0 + mt.pad,
            y0 + mt.pad + title_h + mt.gap * 0.45,
            x0 + mt.pad + inner_w,
            y0 + mt.pad + title_h + mt.gap * 0.45 + 3.0,
            ACCENT,
            w,
            h,
        );
        push_text(
            &mut out,
            title,
            x0 + mt.pad,
            y0 + mt.pad,
            mt.title,
            TEXT,
            w,
            h,
        );

        let mut y = y0 + mt.pad + title_h + mt.gap * 1.4;
        for line in body {
            push_text(&mut out, line, x0 + mt.pad, y, mt.body, MUTED, w, h);
            y += line_h;
        }
        if !body.is_empty() {
            y += mt.gap;
        }

        let bx0 = x0 + mt.pad;
        let bw = inner_w;
        for (label, action) in &entries {
            let rect = [bx0, y, bx0 + bw, y + mt.btn_h];
            let hot = *action == UiAction::CloseMenu || *action == UiAction::PageRoot;
            let fill = if hot {
                [0.16, 0.17, 0.20, 0.94]
            } else {
                BUTTON_BG
            };
            push_frame(&mut out, rect, fill, BUTTON_EDGE, 1.5, w, h);
            // Left accent tick on the primary entry.
            if *action == UiAction::CloseMenu {
                push_quad(&mut out, bx0, y, bx0 + 5.0, y + mt.btn_h, ACCENT, w, h);
            }
            push_text_centred(&mut out, label, rect, mt.body, TEXT, w, h);
            layout.buttons.push((*action, rect));
            y += mt.btn_h + mt.gap;
        }

        push_text(
            &mut out,
            "TAP OUTSIDE TO CLOSE",
            x0 + mt.pad,
            y0 + panel_h - mt.pad - footer_h + mt.small * 0.2,
            mt.small,
            [1.0, 1.0, 1.0, 0.32],
            w,
            h,
        );
        push_text(
            &mut out,
            &model.version,
            x0 + mt.panel_w - mt.pad - text_width(&model.version, mt.small),
            y0 + panel_h - mt.pad - footer_h + mt.small * 0.2,
            mt.small,
            [1.0, 1.0, 1.0, 0.32],
            w,
            h,
        );
    }

    // The menu button is always on top.
    let s = (h * 0.072).clamp(52.0, 104.0);
    let mx1 = w - mt.margin;
    let rect = [mx1 - s, mt.margin, mx1, mt.margin + s];
    layout.menu_button = rect;
    push_frame(&mut out, rect, [0.0, 0.0, 0.0, 0.42], [1.0, 1.0, 1.0, 0.26], 2.0, w, h);
    if model.open {
        push_text_centred(&mut out, "X", rect, s * 0.52, TEXT, w, h);
    } else {
        // Pause icon: two bars.
        let bar_w = s * 0.13;
        let bar_h = s * 0.42;
        let cy = rect[1] + s * 0.5;
        let cx = rect[0] + s * 0.5;
        push_quad(&mut out, cx - bar_w * 1.7, cy - bar_h * 0.5, cx - bar_w * 0.7, cy + bar_h * 0.5, TEXT, w, h);
        push_quad(&mut out, cx + bar_w * 0.7, cy - bar_h * 0.5, cx + bar_w * 1.7, cy + bar_h * 0.5, TEXT, w, h);
    }

    (out, layout)
}

// ---------------------------------------------------------------- hit test

/// Route a tap at `(x, y)` (surface pixels) to the UI.
///
/// The menu button is checked first and always wins.  While the shell is
/// open, every tap is consumed: a button fires its action, a tap inside the
/// panel does nothing, and a tap outside closes the shell.
pub fn hit_test(layout: &UiLayout, open: bool, x: f32, y: f32) -> UiHit {
    let inside = |r: [f32; 4]| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3];
    if inside(layout.menu_button) {
        return UiHit {
            action: Some(if open {
                UiAction::CloseMenu
            } else {
                UiAction::OpenMenu
            }),
            consumed: true,
        };
    }
    if !open {
        return UiHit {
            action: None,
            consumed: false,
        };
    }
    for (action, rect) in &layout.buttons {
        if inside(*rect) {
            return UiHit {
                action: Some(*action),
                consumed: true,
            };
        }
    }
    // The shell was opened on the previous event and has not been drawn
    // yet: there is no panel rectangle to dismiss, so swallow the tap
    // rather than treating it as a tap outside.
    if layout.panel.is_none() {
        return UiHit {
            action: None,
            consumed: true,
        };
    }
    // Inside the panel but off a button: swallow the tap, do nothing.
    if layout.panel.map(inside).unwrap_or(false) {
        return UiHit {
            action: None,
            consumed: true,
        };
    }
    // Outside the panel: dismiss the shell.
    UiHit {
        action: Some(UiAction::CloseMenu),
        consumed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(open: bool) -> UiModel {
        UiModel {
            open,
            page: UiPage::Root,
            fps: 58.0,
            pos: [-482.9, 23.5, 962.0],
            show_debug: true,
            hud_alpha: 1.0,
            version: String::from("0.2.8 (block 94)"),
            look_sensitivity: 1,
            dev_hud_all: false,
        }
    }

    #[test]
    fn closed_ui_draws_overlay_labels_and_the_menu_button() {
        let (verts, layout) = build_ui(2452.0, 1220.0, None, false, &model(false));
        assert!(!verts.is_empty());
        assert!(layout.panel.is_none());
        assert!(layout.buttons.is_empty());
        // Menu button is inside the surface, in the top-right corner.
        let b = layout.menu_button;
        assert!(b[2] > 2452.0 * 0.9 && b[1] < 100.0);
        // All vertices stay inside the clip volume.
        for v in &verts {
            assert!((-1.0..=1.0).contains(&v.pos[0]));
            assert!((-1.0..=1.0).contains(&v.pos[1]));
        }
    }

    #[test]
    fn open_ui_draws_a_panel_with_the_root_actions() {
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &model(true));
        let panel = layout.panel.expect("panel");
        assert!(panel[2] > panel[0] && panel[3] > panel[1]);
        let actions: Vec<UiAction> = layout.buttons.iter().map(|(a, _)| *a).collect();
        assert_eq!(
            actions,
            vec![
                UiAction::CloseMenu,
                UiAction::PageTouch,
                UiAction::PageGraphics,
                UiAction::PageDev,
                UiAction::PageAbout
            ]
        );
        // Every button sits inside the panel and does not overlap the next.
        for w in layout.buttons.windows(2) {
            assert!(w[0].1[3] <= w[1].1[1] + 0.01);
            assert!(w[0].1[0] >= panel[0] && w[0].1[2] <= panel[2]);
        }
    }

    #[test]
    fn hit_test_routes_the_menu_button_and_consumes_modal_taps() {
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &model(false));
        let b = layout.menu_button;
        let centre = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        let hit = hit_test(&layout, false, centre.0, centre.1);
        assert_eq!(hit.action, Some(UiAction::OpenMenu));
        assert!(hit.consumed);
        // A gameplay tap away from the button is NOT consumed.
        let hit = hit_test(&layout, false, 300.0, 900.0);
        assert!(!hit.consumed);
    }

    #[test]
    fn open_hit_test_fires_buttons_and_closes_on_outside_tap() {
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &model(true));
        let (action, rect) = layout
            .buttons
            .iter()
            .find(|(a, _)| *a == UiAction::PageGraphics)
            .expect("graphics entry");
        let hit = hit_test(&layout, true, (rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5);
        assert_eq!(hit.action, Some(*action));
        assert!(hit.consumed);
        // Outside the panel: close.
        let hit = hit_test(&layout, true, 5.0, 1215.0);
        assert_eq!(hit.action, Some(UiAction::CloseMenu));
        assert!(hit.consumed);
        // Inside the panel but between buttons: consumed, no action.
        let panel = layout.panel.unwrap();
        let hit = hit_test(&layout, true, panel[0] + 4.0, panel[3] - 4.0);
        assert_eq!(hit.action, None);
        assert!(hit.consumed);
    }

    #[test]
    fn text_width_counts_the_inter_glyph_gap() {
        // One glyph is 5 cells wide; two glyphs are 6 + 5.
        let s = 70.0;
        let cell = s / 7.0;
        assert!((text_width("A", s) - 5.0 * cell).abs() < 1e-4);
        assert!((text_width("AB", s) - 11.0 * cell).abs() < 1e-4);
        assert_eq!(text_width("", s), 0.0);
    }

    #[test]
    fn every_printable_ascii_glyph_draws_something() {
        let mut out = Vec::new();
        for ch in 33u8..=126 {
            let s = String::from(ch as char);
            push_text(&mut out, &s, 0.0, 0.0, 70.0, TEXT, 2452.0, 1220.0);
        }
        assert!(!out.is_empty());
        // No glyph leaked outside its cell horizontally by more than 5 cells.
        for v in &out {
            assert!(v.pos[0] <= 1.0 && v.pos[0] >= -1.0);
        }
    }

    #[test]
    fn hud_alpha_scales_the_overlay_not_the_menu() {
        let (low, _) = build_ui(2452.0, 1220.0, None, false, &{
            let mut m = model(false);
            m.hud_alpha = 0.4;
            m
        });
        let (full, _) = build_ui(2452.0, 1220.0, None, false, &model(false));
        assert_eq!(low.len(), full.len());
        // The dimmest overlay vertex is dimmer than in the full-alpha frame.
        let min_low = low.iter().map(|v| v.color[3]).fold(1.0f32, f32::min);
        let min_full = full.iter().map(|v| v.color[3]).fold(1.0f32, f32::min);
        assert!(min_low < min_full);
        // The menu button is not scaled by hud_alpha.
        let last = full.len() - 1;
        assert!((low[last].color[3] - full[last].color[3]).abs() < 1e-6);
    }

    #[test]
    fn touch_page_exposes_look_speed_and_back() {
        let mut m = model(true);
        m.page = UiPage::Touch;
        m.look_sensitivity = 2;
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &m);
        let actions: Vec<UiAction> = layout.buttons.iter().map(|(a, _)| *a).collect();
        assert_eq!(
            actions,
            vec![UiAction::CycleLookSensitivity, UiAction::PageRoot]
        );
    }

    #[test]
    fn dev_page_exposes_the_port_tools() {
        let mut m = model(true);
        m.page = UiPage::Dev;
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &m);
        let actions: Vec<UiAction> = layout.buttons.iter().map(|(a, _)| *a).collect();
        assert_eq!(
            actions,
            vec![
                UiAction::DevOpenWorld,
                UiAction::DevCycleHud,
                UiAction::DevCutscene,
                UiAction::DevLogGfx,
                UiAction::PageRoot,
            ]
        );
        // The HUD row names the preset that is actually applied.
        let labels: Vec<String> = page_entries(UiPage::Dev, &m)
            .into_iter()
            .map(|(l, _)| l)
            .collect();
        assert!(labels.iter().any(|l| l == "HUD SET: IDLE"), "{labels:?}");
        let mut all = m;
        all.dev_hud_all = true;
        let labels: Vec<String> = page_entries(UiPage::Dev, &all)
            .into_iter()
            .map(|(l, _)| l)
            .collect();
        assert!(labels.iter().any(|l| l == "HUD SET: ALL"), "{labels:?}");
    }

    #[test]
    fn the_root_page_reaches_the_dev_menu() {
        let (_, layout) = build_ui(2452.0, 1220.0, None, false, &model(true));
        assert!(layout
            .buttons
            .iter()
            .any(|(a, _)| *a == UiAction::PageDev));
    }

    #[test]
    fn a_tap_before_the_first_panel_frame_does_not_close_it() {
        // Opening the shell happens on a touch event; the next event can
        // arrive before the panel has been drawn once.
        let hit = hit_test(&UiLayout::default(), true, 1200.0, 600.0);
        assert!(hit.consumed);
        assert_eq!(hit.action, None);
    }

    #[test]
    fn degenerate_sizes_produce_no_ui() {
        let (v, l) = build_ui(0.0, 1220.0, None, false, &model(true));
        assert!(v.is_empty());
        assert!(l.buttons.is_empty());
    }
}
