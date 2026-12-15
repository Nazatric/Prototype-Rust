//! prototype-rs authored touch HUD — the visible move stick and look
//! hint drawn over the world pass.
//!
//! This is a customization layer (nothing in the shipped DLL draws it):
//! the original console/PC build has no touch UI.  Geometry is plain
//! triangle-list vertices in **NDC** (clip space with w = 1), so the
//! overlay is resolution independent and needs no matrices.  The
//! renderer's HUD pipeline blends it over the finished frame.
//!
//! Every vertex carries a UV into the UI atlas.  Untextured geometry
//! samples [`prototype_gfx::WHITE_UV`] — the atlas's opaque-white texel — so
//! the shipped UI (which has real bitmap fills) and this authored overlay
//! share ONE pipeline and keep their true z-order.

use prototype_gfx::WHITE_UV;

/// One HUD vertex: NDC position + straight-alpha colour + additive bias +
/// atlas UV.
///
/// `bias` is the `add` half of a Flash `CXFORM`: the fragment shader builds
/// `texel * color + bias`, so a *flat tint* (`mul` 0, colour in `add`) keeps
/// the artwork's **alpha** while replacing its RGB.  That is what retail
/// draws for every red focus band and for the ◀ ▶ chevrons: the chevron art
/// (`protolist__I17.dds`) is an opaque-black DXT5 whose alpha channel is the
/// arrow, so a modulate-only pipeline painted a solid red rectangle.
///
/// [EVIDENCE: `art.rcf` → `art\hud\fe_permanent.p3d.rz` →
/// `protolist__I17.dds`, DXT5 16×8, colour words 0 and an alpha ramp that
/// traces the chevron; `protoaudiooption.gfx` `sldMusic.mcArrowLeft` colour
/// transform `mul=[0,0,0] add=[200,0,0]`]
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub color: [f32; 4],
    /// Additive term of the colour transform (0 for every authored overlay).
    pub bias: [f32; 4],
    /// UI-atlas UV; [`WHITE_UV`] samples the opaque white texel.
    pub uv: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<HudVertex>() == 48);

/// Pack overlay vertices for the GPU (little-endian `f32` fields, matching
/// the WGSL `vec2<f32>` + `vec4<f32>` + `vec2<f32>` input).
///
/// The shipped `protohud.gfx` is ~108k triangles, so this conversion is
/// done ONCE per screen size and the bytes are cached.  The crate forbids
/// `unsafe`, hence the explicit loop instead of a `bytemuck::cast_slice`;
/// it never runs per frame for the HUD.
pub fn hud_bytes(verts: &[HudVertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(verts.len() * 48);
    for v in verts {
        for f in v
            .pos
            .iter()
            .chain(v.color.iter())
            .chain(v.bias.iter())
            .chain(v.uv.iter())
        {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    bytes
}

/// WGSL for the overlay pipeline: position + colour + atlas UV.
///
/// `uv == (0, 0)` is the atlas's opaque-white texel, so solid geometry is
/// `texture * colour` with no branch.
pub const HUD_WGSL: &str = r#"
struct VIn {
  @location(0) pos: vec2<f32>,
  @location(1) color: vec4<f32>,
  @location(2) bias: vec4<f32>,
  @location(3) uv: vec2<f32>,
};
struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) color: vec4<f32>,
  @location(1) bias: vec4<f32>,
  @location(2) uv: vec2<f32>,
};
@group(0) @binding(0) var ui_atlas: texture_2d<f32>;
@group(0) @binding(1) var ui_sampler: sampler;
@vertex
fn vs_main(in: VIn) -> VOut {
  var out: VOut;
  out.clip = vec4<f32>(in.pos, 0.0, 1.0);
  out.color = in.color;
  out.bias = in.bias;
  out.uv = in.uv;
  return out;
}
@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
  let texel = textureSample(ui_atlas, ui_sampler, in.uv);
  return texel * in.color + in.bias;
}
"#;

/// Stick radius in surface pixels (matches the input's full-deflection
/// travel in `prototype-android`).
pub const STICK_RADIUS_PX: f32 = 170.0;
/// Knob radius in surface pixels.
pub const KNOB_RADIUS_PX: f32 = 34.0;
/// Where the resting ring lives (fraction of the surface).
pub const HOME_FRACTION: (f32, f32) = (0.19, 0.74);
/// The look hint's resting ring (fraction of the surface).
pub const LOOK_FRACTION: (f32, f32) = (0.84, 0.70);
/// Look-hint radius in surface pixels.
pub const LOOK_RADIUS_PX: f32 = 92.0;

/// One on-screen gamepad frame: where the two sticks sit and what they are
/// doing.  The pad replaces the old half-screen touch zones — a tap only
/// counts when it lands on a stick, so the rest of the screen stays inert.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GamepadState {
    /// Draw the pad at all (the chip stays visible so it can be brought
    /// back; the touch zones stay active either way).
    pub visible: bool,
    /// Left stick deflection, `(-1..1, -1..1)` with +y up.
    pub move_axis: (f32, f32),
    /// A finger is holding the left stick.
    pub move_active: bool,
    /// Right stick deflection, same convention.
    pub look_axis: (f32, f32),
    /// A finger is holding the right stick.
    pub look_active: bool,
    /// The hide chip is currently held (drawn brighter).
    pub chip_active: bool,
}

impl Default for GamepadState {
    fn default() -> Self {
        Self {
            visible: true,
            move_axis: (0.0, 0.0),
            move_active: false,
            look_axis: (0.0, 0.0),
            look_active: false,
            chip_active: false,
        }
    }
}

/// Where the gamepad's controls are on a `w`×`h` surface, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GamepadLayout {
    pub move_centre: (f32, f32),
    pub look_centre: (f32, f32),
    /// Both sticks share one radius: `min(w, h) * 0.15`, clamped so it
    /// stays usable from a small window to a 2712-px panel.
    pub radius: f32,
    /// The show/hide chip `[x0, y0, x1, y1]`, top centre.
    pub chip: [f32; 4],
    /// The pause/menu chip `[x0, y0, x1, y1]`, just right of the pad chip.
    pub menu_chip: [f32; 4],
}

/// The gamepad's geometry for a surface size.  One function so the drawn
/// rings and the touch hit tests can never disagree.
pub fn gamepad_layout(w: f32, h: f32) -> GamepadLayout {
    let radius = (w.min(h) * 0.13).clamp(70.0, 175.0);
    let chip_w = (w * 0.05).clamp(52.0, 130.0);
    let chip_h = (h * 0.06).clamp(40.0, 92.0);
    GamepadLayout {
        move_centre: (w * 0.16, h * 0.76),
        look_centre: (w * 0.84, h * 0.76),
        radius,
        chip: [
            w * 0.5 - chip_w - chip_h * 0.2,
            h * 0.008,
            w * 0.5 - chip_h * 0.2,
            h * 0.008 + chip_h,
        ],
        menu_chip: [
            w * 0.5 + chip_h * 0.2,
            h * 0.008,
            w * 0.5 + chip_h * 0.2 + chip_w,
            h * 0.008 + chip_h,
        ],
    }
}

pub fn gamepad_hit(layout: &GamepadLayout, x: f32, y: f32) -> Option<GamepadHit> {
    let in_chip = x >= layout.chip[0]
        && x <= layout.chip[2]
        && y >= layout.chip[1]
        && y <= layout.chip[3];
    if in_chip {
        return Some(GamepadHit::Chip);
    }
    let in_menu = x >= layout.menu_chip[0]
        && x <= layout.menu_chip[2]
        && y >= layout.menu_chip[1]
        && y <= layout.menu_chip[3];
    if in_menu {
        return Some(GamepadHit::Menu);
    }
    // 40% extra reach: a thumb that lands just outside the drawn rim must
    // still grab it, or the pad feels dead at the edges.
    let reach = layout.radius * 1.4;
    let dx = x - layout.move_centre.0;
    let dy = y - layout.move_centre.1;
    if dx * dx + dy * dy <= reach * reach {
        return Some(GamepadHit::Move);
    }
    let dx = x - layout.look_centre.0;
    let dy = y - layout.look_centre.1;
    if dx * dx + dy * dy <= reach * reach {
        return Some(GamepadHit::Look);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadHit {
    Move,
    Look,
    Chip,
    /// The pause chip: opens the shipped front-end over the world.
    Menu,
}

/// The pad's vertices: two sticks, the pad chip and the pause chip.
///
/// Authored (the retail build has no touch UI), so it is drawn to read
/// over BOTH the bright map/world and the dark menu: every control sits on
/// a dark disc, its rim is warm amber (the front-end's accent), and the
/// chips are labelled with an icon rather than a word — no font is
/// available outside the GFx movies.
pub fn build_gamepad(w: f32, h: f32, s: &GamepadState) -> Vec<HudVertex> {
    let mut out = Vec::with_capacity(RING_SEGMENTS * 90 + 64);
    if w <= 0.0 || h <= 0.0 {
        return out;
    }
    let l = gamepad_layout(w, h);
    let quad = |out: &mut Vec<HudVertex>, r: [f32; 4], color: [f32; 4]| {
        let q = [
            to_ndc(r[0], r[1], w, h),
            to_ndc(r[2], r[1], w, h),
            to_ndc(r[2], r[3], w, h),
            to_ndc(r[0], r[3], w, h),
        ];
        for tri in [[0, 1, 2], [0, 2, 3]] {
            for k in tri {
                push_vertex(out, q[k], color);
            }
        }
    };
    // Both chips are ALWAYS drawn: the pad chip is the way back when the
    // pad is hidden, the menu chip is the pause button.
    let chip_bg = if s.chip_active { [0.06, 0.06, 0.06, 0.72] } else { [0.02, 0.02, 0.02, 0.46] };
    quad(&mut out, l.chip, chip_bg);
    quad(&mut out, l.menu_chip, chip_bg);
    // The menu chip's icon: two pause bars.
    let (mx0, my0, mx1, my1) = (l.menu_chip[0], l.menu_chip[1], l.menu_chip[2], l.menu_chip[3]);
    let bw = (mx1 - mx0) * 0.10;
    let bh = (my1 - my0) * 0.30;
    let (mcx, mcy) = ((mx0 + mx1) * 0.5, (my0 + my1) * 0.5);
    for k in [0.0f32, 1.0] {
        let x = mcx - bw * 1.4 + k * bw * 1.9;
        quad(&mut out, [x, mcy - bh, x + bw, mcy + bh], [0.92, 0.92, 0.92, 0.88]);
    }
    // Three bars = the pad icon; dimmer when the pad is on, brighter when
    // it is hidden (the affordance to bring it back).
    let (cx0, cy0, cx1, cy1) = (l.chip[0], l.chip[1], l.chip[2], l.chip[3]);
    let bar_col = [0.92, 0.92, 0.92, if s.visible { 0.50 } else { 0.92 }];
    let bh = (cy1 - cy0) * 0.085;
    for i in 0..3 {
        let y = cy0 + (cy1 - cy0) * (0.30 + 0.20 * i as f32);
        let x0 = cx0 + (cx1 - cx0) * 0.24;
        let x1 = cx1 - (cx1 - cx0) * 0.24;
        quad(&mut out, [x0, y - bh, x1, y + bh], bar_col);
    }
    if !s.visible {
        return out;
    }
    // One stick = dark pad + amber rim + amber knob.  Amber is the menu's
    // own accent colour, so the pad belongs to the same product.
    for (centre, active, axis) in [
        (l.move_centre, s.move_active, s.move_axis),
        (l.look_centre, s.look_active, s.look_axis),
    ] {
        let c = to_ndc(centre.0, centre.1, w, h);
        push_disc(&mut out, c, l.radius, [0.02, 0.02, 0.02, 0.42], w, h);
        // A dark halo outside the rim is what makes the ring read on a
        // bright background (the tactical map / concrete) without needing
        // an opaque disc over the shipped HUD.
        // Thickness scales with the pad: a fixed 5 px rim is a hairline on
        // a 2712 px panel and disappears in the downsample.
        let rim_w = (l.radius * 0.06).max(4.0);
        push_ring(
            &mut out,
            c,
            l.radius + rim_w * 0.8,
            l.radius,
            [0.0, 0.0, 0.0, 1.0],
            w,
            h,
        );
        let rim = if active { [1.0, 0.62, 0.22, 1.0] } else { [1.0, 0.68, 0.32, 0.95] };
        push_ring(&mut out, c, l.radius, l.radius - rim_w, rim, w, h);
        // A faint cross marks the stick's neutral point.
        let arm = l.radius * 0.30;
        let thin = 1.5;
        let cross = [1.0, 1.0, 1.0, 0.20];
        for (ax, ay) in [(arm, thin), (thin, arm)] {
            quad(
                &mut out,
                [
                    centre.0 - ax,
                    centre.1 - ay,
                    centre.0 + ax,
                    centre.1 + ay,
                ],
                cross,
            );
        }
        let knob_r = l.radius * 0.30;
        // Travel stops where the knob's edge meets the rim, so the knob
        // never floats outside the control it belongs to.
        let travel = (l.radius - knob_r).max(1.0);
        let knob = to_ndc(
            centre.0 + axis.0.clamp(-1.0, 1.0) * travel,
            centre.1 - axis.1.clamp(-1.0, 1.0) * travel,
            w,
            h,
        );
        // The knob keeps a dark edge of its own so it does not dissolve
        // into pale concrete or the tactical map.
        push_ring(&mut out, knob, knob_r + 3.0, knob_r, [0.0, 0.0, 0.0, 1.0], w, h);
        let fill = if active { [1.0, 0.68, 0.28, 1.0] } else { [1.0, 0.72, 0.36, 0.92] };
        push_disc(&mut out, knob, knob_r, fill, w, h);
        push_disc(&mut out, knob, knob_r * 0.42, [0.05, 0.04, 0.03, 0.60], w, h);
    }
    out
}

const RING_SEGMENTS: usize = 64;

fn to_ndc(x: f32, y: f32, w: f32, h: f32) -> [f32; 2] {
    [2.0 * x / w - 1.0, 1.0 - 2.0 * y / h]
}

fn push_vertex(out: &mut Vec<HudVertex>, pos: [f32; 2], color: [f32; 4]) {
    out.push(HudVertex {
        pos,
        color,
        bias: [0.0; 4],
        uv: WHITE_UV,
    });
}

/// An annulus around `centre` (NDC), `r_out`/`r_in` in PIXELS, with the
/// aspect ratio applied per axis so the ring stays circular.
fn push_ring(
    out: &mut Vec<HudVertex>,
    centre: [f32; 2],
    r_out: f32,
    r_in: f32,
    color: [f32; 4],
    w: f32,
    h: f32,
) {
    let sx = 2.0 / w;
    let sy = 2.0 / h;
    for i in 0..RING_SEGMENTS {
        let a0 = i as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let inner0 = [centre[0] + c0 * r_in * sx, centre[1] + s0 * r_in * sy];
        let inner1 = [centre[0] + c1 * r_in * sx, centre[1] + s1 * r_in * sy];
        let outer0 = [centre[0] + c0 * r_out * sx, centre[1] + s0 * r_out * sy];
        let outer1 = [centre[0] + c1 * r_out * sx, centre[1] + s1 * r_out * sy];
        push_vertex(out, inner0, color);
        push_vertex(out, outer0, color);
        push_vertex(out, outer1, color);
        push_vertex(out, inner0, color);
        push_vertex(out, outer1, color);
        push_vertex(out, inner1, color);
    }
}

/// A filled disc (the knob).
fn push_disc(
    out: &mut Vec<HudVertex>,
    centre: [f32; 2],
    radius: f32,
    color: [f32; 4],
    w: f32,
    h: f32,
) {
    let sx = 2.0 / w;
    let sy = 2.0 / h;
    for i in 0..RING_SEGMENTS {
        let a0 = i as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        push_vertex(out, centre, color);
        push_vertex(
            out,
            [centre[0] + a0.cos() * radius * sx, centre[1] + a0.sin() * radius * sy],
            color,
        );
        push_vertex(
            out,
            [centre[0] + a1.cos() * radius * sx, centre[1] + a1.sin() * radius * sy],
            color,
        );
    }
}

/// Build the frame's HUD vertices.
///
/// * `w`/`h` — surface size in pixels;
/// * `stick` — `(origin_px, axis)` of the active left stick, if any;
/// * `looking` — a finger is currently dragging the look area.
pub fn build_touch_hud(
    w: f32,
    h: f32,
    stick: Option<((f32, f32), (f32, f32))>,
    looking: bool,
) -> Vec<HudVertex> {
    let mut out = Vec::with_capacity(RING_SEGMENTS * 18 + 8);
    if w <= 0.0 || h <= 0.0 {
        return out;
    }
    // The resting ring shows the move zone even before the first touch.
    let home = to_ndc(HOME_FRACTION.0 * w, HOME_FRACTION.1 * h, w, h);
    push_ring(
        &mut out,
        home,
        STICK_RADIUS_PX,
        STICK_RADIUS_PX - 4.0,
        [1.0, 1.0, 1.0, 0.16],
        w,
        h,
    );
    // The look hint stays faint; it brightens while a finger uses it.
    let look = to_ndc(LOOK_FRACTION.0 * w, LOOK_FRACTION.1 * h, w, h);
    let look_alpha = if looking { 0.30 } else { 0.10 };
    push_ring(
        &mut out,
        look,
        LOOK_RADIUS_PX,
        LOOK_RADIUS_PX - 3.0,
        [1.0, 1.0, 1.0, look_alpha],
        w,
        h,
    );
    if let Some(((ox, oy), (ax, ay))) = stick {
        let centre = to_ndc(ox, oy, w, h);
        push_ring(
            &mut out,
            centre,
            STICK_RADIUS_PX,
            STICK_RADIUS_PX - 5.0,
            [1.0, 1.0, 1.0, 0.45],
            w,
            h,
        );
        let knob_px = [
            ox + ax.clamp(-1.0, 1.0) * STICK_RADIUS_PX,
            oy - ay.clamp(-1.0, 1.0) * STICK_RADIUS_PX,
        ];
        let knob = to_ndc(knob_px[0], knob_px[1], w, h);
        push_disc(&mut out, knob, KNOB_RADIUS_PX, [1.0, 1.0, 1.0, 0.55], w, h);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P1-26: the overlay vertex carries both halves of a Flash `CXFORM`
    /// and the shader combines them, so a flat tint keeps the artwork's
    /// alpha (the ◀ ▶ chevrons) while a black 4x4 bitmap still paints as a
    /// red band.
    #[test]
    fn overlay_vertices_carry_the_cxform_bias() {
        let v = HudVertex {
            pos: [0.5, -0.25],
            color: [0.1, 0.2, 0.3, 0.4],
            bias: [0.5, 0.25, 0.0, 0.1],
            uv: [0.75, 0.125],
        };
        let bytes = hud_bytes(&[v]);
        assert_eq!(bytes.len(), 48, "one vertex: pos + colour + bias + uv");
        let f = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!((f(0), f(4)), (0.5, -0.25));
        assert_eq!((f(8), f(12), f(16), f(20)), (0.1, 0.2, 0.3, 0.4));
        assert_eq!((f(24), f(28), f(32), f(36)), (0.5, 0.25, 0.0, 0.1));
        assert_eq!((f(40), f(44)), (0.75, 0.125));
        // The shader is `texel * colour + bias`, not modulate-only.
        assert!(HUD_WGSL.contains("@location(2) bias: vec4<f32>"));
        assert!(HUD_WGSL.contains("texel * in.color + in.bias"));
        // …and every authored overlay vertex leaves the bias at zero.
        let hud = build_touch_hud(2582.0, 1220.0, None, false);
        assert!(hud.iter().all(|v| v.bias == [0.0; 4]));
    }

    #[test]
    fn resting_hud_has_the_home_and_look_rings_only() {
        let v = build_touch_hud(2582.0, 1220.0, None, false);
        // Two rings: 64 segments x 2 triangles x 3 vertices each.
        assert_eq!(v.len(), RING_SEGMENTS * 6 * 2);
        assert!(v.iter().all(|x| x.pos[0] >= -1.0 && x.pos[0] <= 1.0));
        assert!(v.iter().all(|x| x.pos[1] >= -1.0 && x.pos[1] <= 1.0));
    }

    #[test]
    fn active_stick_adds_a_ring_and_a_knob() {
        let v = build_touch_hud(1000.0, 500.0, Some(((250.0, 400.0), (0.0, 1.0))), true);
        // Resting: 2 rings.  Active: +1 ring +1 disc.
        assert_eq!(v.len(), RING_SEGMENTS * 6 * 3 + RING_SEGMENTS * 3);
        // The knob sits 170 px ABOVE the origin (screen y decreases).
        let knob = v[RING_SEGMENTS * 6 * 3]; // first vertex of the disc (centre)
        let expected = to_ndc(250.0, 400.0 - STICK_RADIUS_PX, 1000.0, 500.0);
        assert!((knob.pos[0] - expected[0]).abs() < 1e-5);
        assert!((knob.pos[1] - expected[1]).abs() < 1e-5);
        assert_eq!(knob.color[3], 0.55);
        // The look ring brightens while looking.
        let look_alpha = v[RING_SEGMENTS * 6].color[3];
        assert!((look_alpha - 0.30).abs() < 1e-6);
    }

    #[test]
    fn an_axis_is_clamped_to_the_ring() {
        let v = build_touch_hud(1000.0, 500.0, Some(((500.0, 250.0), (4.0, 0.0))), false);
        let knob = v[RING_SEGMENTS * 6 * 3];
        let expected = to_ndc(500.0 + STICK_RADIUS_PX, 250.0, 1000.0, 500.0);
        assert!((knob.pos[0] - expected[0]).abs() < 1e-5);
    }

    /// Block 104: the gamepad's chips and sticks are the only touch targets;
    /// the rest of the surface must be inert, and the two layouts must not
    /// overlap.
    #[test]
    fn gamepad_hits_only_its_controls() {
        let (w, h) = (2712.0f32, 1220.0f32);
        let l = gamepad_layout(w, h);
        assert_eq!(
            gamepad_hit(&l, (l.move_centre.0 + l.move_centre.1) * 0.0 + l.move_centre.0, l.move_centre.1),
            Some(GamepadHit::Move)
        );
        assert_eq!(gamepad_hit(&l, l.look_centre.0, l.look_centre.1), Some(GamepadHit::Look));
        let chip_c = ((l.chip[0] + l.chip[2]) * 0.5, (l.chip[1] + l.chip[3]) * 0.5);
        let menu_c = (
            (l.menu_chip[0] + l.menu_chip[2]) * 0.5,
            (l.menu_chip[1] + l.menu_chip[3]) * 0.5,
        );
        assert_eq!(gamepad_hit(&l, chip_c.0, chip_c.1), Some(GamepadHit::Chip));
        assert_eq!(gamepad_hit(&l, menu_c.0, menu_c.1), Some(GamepadHit::Menu));
        // Bottom-left (the old accidental "enter the game" corner).
        assert_eq!(gamepad_hit(&l, 40.0, h - 40.0), None);
        // Right edge, above the look stick — not a pause hotspot any more.
        assert_eq!(gamepad_hit(&l, w - 30.0, 40.0), None);
        // The chips do not overlap each other.
        assert!(l.chip[2] <= l.menu_chip[0], "{:?} {:?}", l.chip, l.menu_chip);
        // The sticks stay clear of the chips.
        assert!(l.move_centre.1 - l.radius > l.chip[3]);
    }

    #[test]
    fn hiding_the_pad_keeps_the_chips() {
        let s = GamepadState {
            visible: false,
            ..GamepadState::default()
        };
        let v = build_gamepad(1200.0, 700.0, &s);
        assert!(!v.is_empty());
        // Chips = 2 quads = 12 vertices; bars and pause bars add more, but
        // the two stick rims/knobs are absent when hidden.
        let hidden = v.len();
        let shown = build_gamepad(1200.0, 700.0, &GamepadState::default()).len();
        assert!(shown > hidden, "shown {shown}, hidden {hidden}");
    }

    #[test]
    fn degenerate_sizes_produce_nothing() {
        assert!(build_touch_hud(0.0, 100.0, None, false).is_empty());
        assert!(build_touch_hud(100.0, 0.0, None, false).is_empty());
    }
}
