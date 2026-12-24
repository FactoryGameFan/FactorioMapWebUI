//! The whole Fulgora field graph, built once and evaluated in one pass.
//!
//! The TypeScript counterpart is `FulgoraStack` in
//! `src/noise/tiles/fulgoraCatalog.ts`, which exists so three call sites - the
//! tile resolver, the land probabilities and the scrap field - share one DAG
//! rather than building three.
//!
//! The Rust shape is different for the reason
//! [`super::fulgora_shared`](super::fulgora_shared) records: there is no memo,
//! because the chain is evaluated top to bottom at one point and its
//! intermediates live in locals. That is bit-identical to memoising and needs no
//! cache - legitimate only because every read is at the SAME `(x, y)`, checked
//! layer by layer.
//!
//! What still needs state is the four `Voronoi` fields and their point caches,
//! and the eight `Prepared` multioctave tables. Those are per-render, and
//! rebuilding them per pixel is the 20x mistake #275 measured.

use crate::at::At;
use crate::expressions::fulgora_cells::{CellFields, FulgoraCells};
use crate::expressions::fulgora_elevation::{ElevationFields, FulgoraElevation};
use crate::expressions::fulgora_masks::{self, MaskFields};
use crate::expressions::fulgora_roads::{FulgoraRoads, RoadFields};
use crate::expressions::fulgora_ruins::{FulgoraRuins, RuinFields};
use crate::expressions::fulgora_scrap::{FulgoraScrap, ScrapControls, ScrapFields};
use crate::expressions::fulgora_shared::{
    fulgora_bearing_angles, FulgoraCtx, FulgoraShared, SharedFields,
};
use crate::expressions::starting_spot_at_angle::AngleTrig;
use crate::tiles::correction::correct_window;
use crate::tiles::fulgora_catalog::{land_probabilities, resolve_tile, FulgoraTile, NAME_ORDER};

/// Every named expression on Fulgora, at one position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StackFields {
    pub shared: SharedFields,
    pub cells: CellFields,
    pub elevation: ElevationFields,
    pub masks: MaskFields,
    pub roads: RoadFields,
    pub ruins: RuinFields,
    pub scrap: ScrapFields,
}

impl StackFields {
    /// The eight land probabilities, in `LAND_ORDER`.
    #[must_use]
    pub fn land_probabilities(&self) -> [f64; 8] {
        land_probabilities(&self.cells, &self.elevation, &self.roads, &self.ruins)
    }

    /// The tile the game would place here.
    #[must_use]
    pub fn tile(&self) -> FulgoraTile {
        resolve_tile(&self.cells, &self.elevation, &self.roads, &self.ruins)
    }
}

/// The per-render state: four Voronoi fields, eight multioctave table sets, and
/// the slider-derived constants.
pub struct FulgoraStack {
    pub ctx: FulgoraCtx,
    shared: FulgoraShared,
    cells: FulgoraCells,
    elevation: FulgoraElevation,
    roads: FulgoraRoads,
    ruins: FulgoraRuins,
    scrap: FulgoraScrap,
}

impl FulgoraStack {
    /// Build the graph, taking the two bearings' trig from the caller.
    ///
    /// See `starting_spot_at_angle`'s module docs for why the trig is an input:
    /// the expression has no f32 narrowing to absorb a one-ULP `sin` difference,
    /// and #270 measured that the wasm libm and V8 really do disagree.
    #[must_use]
    pub fn new(
        ctx: &FulgoraCtx,
        scrap_controls: &ScrapControls,
        starting_trig: AngleTrig,
        vault_trig: AngleTrig,
    ) -> Self {
        let shared = FulgoraShared::new(ctx, starting_trig, vault_trig);
        let grid = shared.grid;
        Self {
            ctx: *ctx,
            cells: FulgoraCells::new(ctx, grid),
            elevation: FulgoraElevation::new(ctx, grid),
            roads: FulgoraRoads::new(ctx, grid),
            ruins: FulgoraRuins::new(ctx),
            scrap: FulgoraScrap::new(scrap_controls),
            shared,
        }
    }

    /// As [`FulgoraStack::new`], with both bearings computed from the game's own
    /// sin/cos polynomial (#531).
    ///
    /// For tier-1 tests and anything that is not the shipped engine.
    #[must_use]
    pub fn with_host_trig(ctx: &FulgoraCtx, scrap_controls: &ScrapControls) -> Self {
        // The same two bearings `FulgoraShared::with_host_trig` uses. This site
        // used to leave both un-narrowed (`seed0 / 360` and `angle + 180`),
        // which is not the game's `f32(f32(seed) / 360)` (#531).
        let (angle, vault_angle) = fulgora_bearing_angles(ctx.seed0);
        Self::new(
            ctx,
            scrap_controls,
            AngleTrig::from_degrees(angle),
            AngleTrig::from_degrees(vault_angle),
        )
    }

    /// `fulgora_grid`, the cell size the islands-frequency slider sets.
    #[must_use]
    pub fn grid(&self) -> f64 {
        self.shared.grid
    }

    /// Evaluate every layer at one position, in dependency order.
    pub fn eval(&mut self, x: f64, y: f64) -> StackFields {
        self.eval_at(At::point(x, y))
    }

    /// [`Self::eval`] at an [`At`] (#451).
    pub fn eval_at(&mut self, at: At) -> StackFields {
        let (x, y) = (at.x(), at.y());
        let shared = self.shared.eval_at(at);
        let cells = self.cells.eval(&shared);
        let elevation = self.elevation.eval_at(at, &shared, &cells);
        let masks = fulgora_masks::eval(&shared, &cells, &elevation);
        let roads = self.roads.eval(x, y, &shared, &cells);
        let ruins = self.ruins.eval_at(at, &cells, &masks, &roads);
        let scrap = self.scrap.eval(&shared, &cells, &elevation, &masks, &roads);
        StackFields {
            shared,
            cells,
            elevation,
            masks,
            roads,
            ruins,
            scrap,
        }
    }

    /// The tile at one position: the twelve-way argmax. The same layers as
    /// [`Self::eval_at`] up to the tile, without the scrap layer, which no
    /// tile reads.
    pub fn tile_at(&mut self, at: At) -> FulgoraTile {
        let (x, y) = (at.x(), at.y());
        let shared = self.shared.eval_at(at);
        let cells = self.cells.eval(&shared);
        let elevation = self.elevation.eval_at(at, &shared, &cells);
        let masks = fulgora_masks::eval(&shared, &cells, &elevation);
        let roads = self.roads.eval(x, y, &shared, &cells);
        let ruins = self.ruins.eval_at(at, &cells, &masks, &roads);
        resolve_tile(&cells, &elevation, &roads, &ruins)
    }

    /// The tiles of a window as a real surface holds them: the raw argmax at
    /// every whole tile (the chunk-grid kernel), then tile correction run over
    /// every chunk the window touches plus `margin_chunks` on each side, in
    /// columns order (`tiles::correction`). Row-major, `y` outer.
    ///
    /// The same shape as `GlebaStack::corrected_tiles`, through
    /// `correct_window`, which reads raw tiles lazily: a tile of the outer ring
    /// is evaluated only if a walk reaches it. Columns order is what
    /// the inside of a generated area gets: real surfaces made by radius
    /// requests of 7, 10 and 18 chunks hold the same window tile for tile,
    /// and this matches them. Within about two chunks of the edge of what the
    /// game was asked for, the order the game queues the tasks in
    /// (`tiles::correction::requested_correction_order`) moves a few tiles;
    /// no preview can know that edge.
    pub fn corrected_tiles(
        &mut self,
        (x0, y0): (i32, i32),
        (width, height): (u32, u32),
        margin_chunks: i32,
    ) -> Vec<FulgoraTile> {
        self.corrected_tiles_with(
            (x0, y0),
            (width, height),
            margin_chunks,
            &mut |stack, x, y| stack.tile_at(At::tile(x, y)),
        )
    }

    /// [`Self::corrected_tiles`] with the raw tile read through `tile`, so a
    /// caller can keep what it evaluates there (`placement::fulgora`).
    pub fn corrected_tiles_with(
        &mut self,
        (x0, y0): (i32, i32),
        (width, height): (u32, u32),
        margin_chunks: i32,
        tile: &mut dyn FnMut(&mut Self, i32, i32) -> FulgoraTile,
    ) -> Vec<FulgoraTile> {
        let layers = correction_layers();
        let mut raw = |x: i32, y: i32| correction_id(tile(self, x, y));
        // No Fulgora tile has `allowed_neighbors`, so every pair may touch.
        correct_window(
            &mut raw,
            &layers,
            None,
            (x0, y0),
            (width, height),
            margin_chunks,
        )
        .into_iter()
        .map(tile_from_correction_id)
        .collect()
    }
}

/// The margin, in chunks, [`FulgoraStack::corrected_tiles`] corrects around a
/// window for the renderer. See `fulgora_corrected_tiles_against_the_real_surface`
/// in `fixtures/fulgora_real_surface.rs` for the measurement behind it.
pub const CORRECTION_MARGIN_CHUNKS: i32 = 1;

/// A correction id back to its tile.
#[must_use]
pub fn tile_from_correction_id(id: u8) -> FulgoraTile {
    NAME_ORDER[usize::from(id) - 1]
}

/// A tile's id for `tiles::correction`: its index in `NAME_ORDER`, plus one (0
/// is the game's empty id).
#[must_use]
pub fn correction_id(t: FulgoraTile) -> u8 {
    let i = NAME_ORDER.iter().position(|o| *o == t).unwrap_or(0);
    (i + 1) as u8
}

/// The layer of each correction id; index 0 is unused.
#[must_use]
pub fn correction_layers() -> Vec<u16> {
    std::iter::once(0)
        .chain(NAME_ORDER.iter().map(|t| t.layer()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layers are evaluated in dependency order, so a field can only read
    /// what is already computed. Asserted by checking that a real sweep
    /// produces finite values everywhere rather than the NaN a use-before-set
    /// would give.
    #[test]
    fn a_real_sweep_produces_finite_values_in_every_layer() {
        let ctx = FulgoraCtx::new(2_967_702_466);
        let mut stack = FulgoraStack::with_host_trig(&ctx, &ScrapControls::default());
        let mut tiles = std::collections::BTreeSet::new();
        for j in 0..24 {
            for i in 0..24 {
                let (x, y) = (f64::from(i) * 37.0 - 444.0, f64::from(j) * 37.0 - 444.0);
                let f = stack.eval(x, y);
                for v in [
                    f.shared.wx,
                    f.cells.cells,
                    f.elevation.elevation,
                    f.masks.artificial,
                    f.roads.road_paving_2c,
                    f.ruins.tile_ruin_walls,
                    f.scrap.probability,
                ] {
                    assert!(v.is_finite(), "non-finite {v} at ({x}, {y})");
                }
                tiles.insert(f.tile().game_name());
            }
        }
        // Non-vacuity: a sweep that only ever saw ocean would say nothing about
        // the land layers above.
        assert!(tiles.len() >= 4, "sweep saw only {tiles:?}");
    }
}
