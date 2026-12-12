//! HUD meter layout — the NUMERIC contract recovered from the retail
//! engine's `proto::FEHudMeter` (`prototypeenginef.dll`, image base
//! `0x10000000`).
//!
//! # Provenance (all values read from the shipped binary)
//!
//! * `FEHudMeter::UpdatePercentage` @ `0x104cc2e0` clamps the incoming
//!   float against `[0x10d977e0]` = **100.0f**, clamps negatives to 0,
//!   then multiplies by `[0x11099430]` = **3.0f** before writing the
//!   bar width.  The same function computes `percentage - 300.0f`
//!   (`[0x10e143d4]` = **300.0f**) for the bar offset slot and writes
//!   the raw percentage into the text/percentage slots.
//! * The second branch @ `0x104cc470` scales by `3.0f * 0.5f`
//!   (`[0x10d94cc4]` = **0.5f**) and centres the flare with
//!   `3.0f * 50.0f` (`[0x10da3664]` = **50.0f**) = **150 px**.
//! * `[0x10e14540]` is the double **300.0** written to the fixed
//!   clip slots; `[0x10e14550]` is the double **-150.0**.
//!
//! The Flash clip's own page-space origin is not in the DLL (it lives
//! in `protohud.gfx`'s `PlaceObject2` matrix), so these constants are
//! deliberately expressed as *relative* bar-space pixels.  A caller
//! adds the clip anchor it recovered from the GFx file.
//!
//! Everything here is pure arithmetic and device-free.

/// Highest percentage the retail meter accepts (`0x42c80000`).
pub const MAX_PERCENT: f32 = 100.0;
/// Bar pixels per percentage point (`0x40400000`).
pub const PIXELS_PER_PERCENT: f32 = 3.0;
/// Full bar width in pixels (`0x43960000`, double `0x10e14540`).
pub const BAR_WIDTH_PX: f32 = 300.0;
/// The flare is centred on the 50 % mark (`0x42480000`).
pub const FLARE_CENTER_PERCENT: f32 = 50.0;
/// `PIXELS_PER_PERCENT * FLARE_CENTER_PERCENT` = 150 px.
pub const FLARE_CENTER_PX: f32 = 150.0;
/// Drain mask travel is the full bar width (`300.0 - fill`).
pub const DRAIN_MASK_WIDTH_PX: f32 = BAR_WIDTH_PX;
/// Flash `_alpha`/visibility threshold used by the bar caps.
pub const VISIBLE_EPSILON: f32 = 0.0;

/// One frame's meter geometry, in bar-space pixels.
///
/// `fill_width_px` is the visible bar; `drain_mask_x_px` is where the
/// drain mask's left edge sits; `flare_x_px` is the flare centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterLayout {
    /// Clamped percentage (0..=100).
    pub percent: f32,
    /// `percent * 3.0`, the `mcBar0._width` value.
    pub fill_width_px: f32,
    /// `300.0 - fill_width_px`, the `mcDrain.mcMask._x` value.
    pub drain_mask_x_px: f32,
    /// `percent * 3.0 * 0.5`, the flare's centre in bar space.
    pub flare_x_px: f32,
    /// `percent - 300.0`, the offset slot the DLL writes.
    pub bar_offset_px: f32,
    /// Whether the fill is non-empty.
    pub fill_visible: bool,
}

/// Clamp to the retail range.  `NaN` becomes 0 (the DLL's `comiss`
/// path treats unordered input as below the lower bound).
pub fn clamp_percent(percent: f32) -> f32 {
    if percent.is_nan() {
        return 0.0;
    }
    percent.clamp(0.0, MAX_PERCENT)
}

/// Compute the meter layout for a percentage.
pub fn meter_layout(percent: f32) -> MeterLayout {
    let percent = clamp_percent(percent);
    let fill_width_px = percent * PIXELS_PER_PERCENT;
    MeterLayout {
        percent,
        fill_width_px,
        drain_mask_x_px: DRAIN_MASK_WIDTH_PX - fill_width_px,
        flare_x_px: fill_width_px * 0.5,
        bar_offset_px: percent - BAR_WIDTH_PX,
        fill_visible: fill_width_px > VISIBLE_EPSILON,
    }
}

/// Place a bar-space x coordinate into screen pixels on a 1280×720
/// reference page (the retail HUD page size; the caller scales the
/// result to its own viewport).  `anchor_x_px` is the Flash clip's
/// recovered origin.
pub fn bar_x_to_page(bar_x_px: f32, anchor_x_px: f32) -> f32 {
    anchor_x_px + bar_x_px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_the_retail_floats() {
        // The exact bit patterns read from prototypeenginef.dll.
        assert_eq!(MAX_PERCENT.to_bits(), 0x42c8_0000);
        assert_eq!(PIXELS_PER_PERCENT.to_bits(), 0x4040_0000);
        assert_eq!(BAR_WIDTH_PX.to_bits(), 0x4396_0000);
        assert_eq!(FLARE_CENTER_PERCENT.to_bits(), 0x4248_0000);
        assert_eq!(FLARE_CENTER_PX, 150.0);
        assert_eq!(DRAIN_MASK_WIDTH_PX, 300.0);
    }

    #[test]
    fn zero_is_empty_and_full_is_300_px() {
        let empty = meter_layout(0.0);
        assert_eq!(empty.fill_width_px, 0.0);
        assert_eq!(empty.drain_mask_x_px, 300.0);
        assert_eq!(empty.bar_offset_px, -300.0);
        assert!(!empty.fill_visible);

        let full = meter_layout(100.0);
        assert_eq!(full.fill_width_px, 300.0);
        assert_eq!(full.drain_mask_x_px, 0.0);
        assert_eq!(full.bar_offset_px, -200.0);
        assert!(full.fill_visible);
    }

    #[test]
    fn half_fills_150_px_and_centres_the_flare() {
        let half = meter_layout(50.0);
        assert_eq!(half.fill_width_px, 150.0);
        assert_eq!(half.drain_mask_x_px, 150.0);
        assert_eq!(half.flare_x_px, 75.0);
        assert_eq!(half.flare_x_px, FLARE_CENTER_PX * 0.5);
    }

    #[test]
    fn over_and_under_range_clamp_like_the_dll() {
        assert_eq!(clamp_percent(-5.0), 0.0);
        assert_eq!(clamp_percent(250.0), 100.0);
        assert_eq!(clamp_percent(f32::NAN), 0.0);
        assert_eq!(meter_layout(250.0), meter_layout(100.0));
        assert_eq!(meter_layout(-1.0), meter_layout(0.0));
    }

    #[test]
    fn monotonic_fill_and_reciprocal_drain() {
        let mut previous = -1.0;
        for p in 0..=100 {
            let l = meter_layout(p as f32);
            assert!(l.fill_width_px >= previous);
            assert_eq!(l.fill_width_px + l.drain_mask_x_px, 300.0);
            previous = l.fill_width_px;
        }
    }

    #[test]
    fn page_offset_adds_the_flash_anchor() {
        assert_eq!(bar_x_to_page(-300.0, 640.0), 340.0);
        assert_eq!(bar_x_to_page(0.0, 100.0), 100.0);
    }
}
