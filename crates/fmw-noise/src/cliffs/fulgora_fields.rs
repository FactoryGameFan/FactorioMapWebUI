//! Fulgora's two cliff fields (#400).
//!
//! From `space-age/prototypes/planet/planet-fulgora-map-gen.lua` and
//! `planet-map-gen.lua` at 2.1.28: the surface maps `cliffiness` to
//! `fulgora_cliffiness` and leaves `cliff_elevation` at
//! `cliff_elevation_from_elevation`, which is `fulgora_elevation`.
//!
//! ```text
//! fulgora_cliffiness = 8 * slider_rescale(cliff_richness, 20)
//!                      * (fulgora_road_pyramids - 0.1 + max(0, 1 - 10 * fulgora_wobble_mask))
//!                      - 1000 * safe_start_excluder_h
//! ```
//!
//! The excluder is 1 in a ten-tile band along the x axis at spawn, one grid
//! cell long each way, so the way out of the starting island has no cliff.

use crate::at::At;
use crate::cliffs::placement::CliffFields;
use crate::eval::math::{f32r, max2, slider_rescale};
use crate::expressions::fulgora_stack::FulgoraStack;
use core::cell::RefCell;

/// `cliff_settings` on a Fulgora surface, as the game reads them back.
pub const FULGORA_CLIFF_ELEVATION_0: f64 = 80.0;
pub const FULGORA_CLIFF_ELEVATION_INTERVAL: f64 = 40.0;
pub const FULGORA_CLIFF_RICHNESS: f64 = 0.95f32 as f64;
pub const FULGORA_CLIFF_SMOOTHING: f64 = 0.0;

/// Both fields the placement pass needs, for one Fulgora stack.
pub struct FulgoraCliffFields<'a> {
    stack: &'a RefCell<FulgoraStack>,
    /// `8 * slider_rescale(cliff_richness, 20)`.
    scale: f64,
}

impl<'a> FulgoraCliffFields<'a> {
    /// `continuity` is `control:fulgora_cliff:size`; `cliff_richness` is the
    /// surface's own richness times it.
    #[must_use]
    pub fn new(stack: &'a RefCell<FulgoraStack>, continuity: f64) -> Self {
        let richness = f32r(FULGORA_CLIFF_RICHNESS * continuity);
        Self {
            stack,
            scale: f32r(8.0 * f64::from(slider_rescale(richness, 20.0))),
        }
    }
}

impl CliffFields for FulgoraCliffFields<'_> {
    fn cliff_elevation(&self, x: f64, y: f64) -> f64 {
        self.stack
            .borrow_mut()
            .eval_at(At::point(x, y))
            .elevation
            .elevation
    }

    fn cliffiness(&self, x: f64, y: f64) -> f64 {
        let mut stack = self.stack.borrow_mut();
        let grid = stack.grid();
        let f = stack.eval_at(At::point(x, y));
        let near_spawn = x < grid && x > -grid && y < 5.0 && y > -5.0;
        let open = max2(0.0, f32r(1.0 - f32r(10.0 * f.shared.wobble_mask)));
        let relief = f32r(f32r(f.roads.road_pyramids - f32r(0.1)) + open);
        f32r(f32r(self.scale * relief) - if near_spawn { 1000.0 } else { 0.0 })
    }
}
