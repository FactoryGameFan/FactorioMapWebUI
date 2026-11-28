//! One Nauvis pixel's tile, with the water early-out.
//!
//! Ported from `makeTileResolver` in `src/noise/tiles/resolve.ts`, and lifted
//! out of `fmw-wasm`'s `render.rs` when the rock overlay landed: the terrain
//! sweep is no longer the only caller. A placement roll's `tile_allowed` gate
//! has to ask the same question - "is this tile water" - about tiles OUTSIDE
//! the render window, since a chunk straddles the edge, so it cannot read
//! painted pixels and needs the resolver itself.
//!
//! # The early-out is an optimisation with a proof
//!
//! `makeTileResolver` runs the full 21-way argmax at every position. This runs
//! it only where water is not already winning by enough, which skips 19
//! `noise_layer_noise` evaluations over open water. The two agree at every
//! position, which `render.rs`'s
//! `the_water_early_out_picks_the_same_tile_as_the_full_argmax` measures rather
//! than assumes.

use crate::at::At;
use crate::expressions::nauvis_stack::NauvisStack;
use crate::tiles::helpers::water_base;
use crate::tiles::nauvis_catalog::{NauvisTile, NauvisTileCatalog, NauvisTileFields};

/// The water early-out threshold, from `src/noise/preview/renderTerrain.ts`.
///
/// Whenever `water_base(elevation, 0, 100) >= 5`, water or deepwater beats every
/// land tile, so the land argmax can be skipped and the winner picked from the
/// two water tiles directly.
pub const WATER_EARLY_OUT_THRESHOLD: f64 = 5.0;

/// One pixel's tile.
#[must_use]
pub fn nauvis_tile_at(
    stack: &NauvisStack,
    catalog: &NauvisTileCatalog,
    x: f64,
    y: f64,
) -> NauvisTile {
    nauvis_tile(stack, catalog, At::point(x, y))
}

/// [`nauvis_tile_at`] at an [`At`]. An [`At::Grid`] is the terrain render at
/// one tile per pixel, where the game's preview runs chunk-grid map
/// generation, so every noise op underneath takes the grid path (#451).
#[must_use]
pub fn nauvis_tile(stack: &NauvisStack, catalog: &NauvisTileCatalog, at: At) -> NauvisTile {
    nauvis_tile_and_climate(stack, catalog, at).0
}

/// [`nauvis_tile`], and the `(moisture, aux)` it read to resolve a land tile.
/// The water early-out reads neither, so a water tile has none.
///
/// The real-surface entity render keeps these (`KeptClimate` in
/// `tiles::nauvis_correction`): the rock and tree fields read the same
/// `moisture_nauvis` and `aux_nauvis` at the same tiles.
#[must_use]
pub fn nauvis_tile_and_climate(
    stack: &NauvisStack,
    catalog: &NauvisTileCatalog,
    at: At,
) -> (NauvisTile, Option<(f64, f64)>) {
    let (x, y) = (at.x(), at.y());
    let elevation = stack.elevation_nauvis.eval_at(at);
    let water_influence = water_base(elevation, 0.0, 100.0);
    if water_influence >= WATER_EARLY_OUT_THRESHOLD {
        // Deepwater is first in `TILE_ORDER`, so the full argmax's strict `>`
        // never lets water displace it on an exact tie. `>=` here reproduces
        // that tie-break rather than merely resembling it.
        let deep_influence = water_base(elevation, -2.0, 200.0);
        let tile = if deep_influence >= water_influence {
            NauvisTile::Deepwater
        } else {
            NauvisTile::Water
        };
        return (tile, None);
    }
    let aux = stack.aux.eval_at(at);
    let moisture = stack.moisture.eval_at(at);
    let tile = catalog.resolve(&NauvisTileFields {
        x,
        y,
        elevation,
        aux,
        moisture,
        grid: matches!(at, At::Grid { .. }),
    });
    (tile, Some((moisture, aux)))
}

/// Whether a tile is one of the two water tiles.
///
/// The overlays' `tile_allowed` gate, matching `WATER_TILE_NAMES` in
/// `renderRocks.ts` / `renderEnemies.ts` / `renderResources.ts` - all three
/// spell the same two-name set by hand on that side.
#[must_use]
pub fn is_water_tile(tile: NauvisTile) -> bool {
    matches!(tile, NauvisTile::Water | NauvisTile::Deepwater)
}
