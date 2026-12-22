//! Gleba's cliffs as a REAL surface places them (#454, the cliffs slice), and
//! the plants and stromatolites they block.
//!
//! A real surface applies each chunk's cliffs before its entities
//! (`EntityMapGenerationTask::apply`: `applyCliffs`, then `applyEntities`).
//! The port, graded on `oracle-gleba-real-surface-cliffs.seed123456.json`:
//!
//! 1. **Placement** with no rejection: real map generation tests no
//!    collision in `tryToAddCliff` (`cliffs::connections::ApplyCollision`).
//! 2. **`applyCliffs`**, chunk by chunk
//!    ([`crate::cliffs::standing::LiveCliffs`]): a queued cliff
//!    whose box meets a blocking tile, or a plant, stromatolite or nest an
//!    earlier chunk placed, is created and then destroyed, cascading into its
//!    neighbours. Then the chunk's outer ring runs `updateConnections`,
//!    which tests a side only against a chunk that is already finished.
//! 3. **Cliffs block entities**: a plant, stromatolite or nest whose box
//!    meets a standing cliff's oriented box, on a shared layer, is not placed.
//! 4. **Stone removes cliffs** (`ResourceEntity::postSetup`,
//!    `cliff_removal_probability` 1): a standing cliff whose oriented box
//!    reaches a stone's tile goes, when that stone is placed.
//!
//! Until #606 the port ran `updateConnections` once, after every chunk, and
//! had no entity half in step 2. Both showed only where the shared edge of
//! two chunks came out differently in each, or where an entity crossed one:
//! nowhere in the 1024 window at default controls and map seed 123456, and
//! in 7 cliffs of it at seed 2026.

use crate::cliffs::collision::tile_collides;
use crate::cliffs::connections::ApplyCollision;
use crate::cliffs::gleba_fields::{
    GlebaCliffFields, GLEBA_CLIFF_ELEVATION_0, GLEBA_CLIFF_ELEVATION_INTERVAL,
    GLEBA_CLIFF_RICHNESS, GLEBA_CLIFF_SMOOTHING,
};
use crate::cliffs::placement::{CliffBands, CliffPlacement, TileCollision};
use crate::cliffs::standing::{queue_cliffs, QueuedCliff};
pub use crate::cliffs::standing::{StandingCliff as GlebaCliff, CLIFF_FOOTPRINT_AABB};
use crate::eval::math::f32r;
use crate::expressions::gleba_stack::GlebaStack;
use crate::placement::gleba::{layer, tile_layers, GlebaTiles};

/// The cliff's collision layers: the engine default for a `cliff`, which
/// `cliff-gleba` does not override.
pub const CLIFF_LAYERS: u32 = layer::ITEM
    | layer::MELTABLE
    | layer::OBJECT
    | layer::PLAYER
    | layer::WATER_TILE
    | layer::IS_LOWER_OBJECT
    | layer::IS_OBJECT;

/// `cliff-gleba`'s `map_color`.
pub const GLEBA_CLIFF_COLOR: [u8; 3] = [144, 119, 87];

/// The `gleba_cliff` control. Neutral is 1 for both.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlebaCliffControls {
    /// `control:gleba_cliff:frequency`: divides the elevation interval.
    pub frequency: f64,
    /// `control:gleba_cliff:size`, the continuity: multiplies the cliff
    /// richness, and 0 turns cliffs off.
    pub continuity: f64,
}

impl Default for GlebaCliffControls {
    fn default() -> Self {
        Self {
            frequency: 1.0,
            continuity: 1.0,
        }
    }
}

/// Tiles a cliff may not stand on: any whose layers meet the cliff's. An
/// unknown tile blocks, so a box past the computed area is refused rather
/// than placed on a guess.
struct Blocking<'a>(GlebaTiles<'a>);

impl TileCollision for Blocking<'_> {
    fn collides(&self, x: i64, y: i64) -> bool {
        (self.0)(x, y).is_none_or(|t| tile_layers(t) & CLIFF_LAYERS != 0)
    }
}

impl ApplyCollision for Blocking<'_> {
    fn collides(&self, orientation: u8, x: f64, y: f64) -> bool {
        tile_collides(orientation, x, y, self)
    }
}

/// The cliffs map generation queues whose cell is in chunks `cx` by `cy`
/// (inclusive), each with whether it is blocked by a tile. `tiles` must cover
/// those chunks with their corrected tiles; a tile past them blocks.
#[must_use]
pub fn queued_gleba_cliffs(
    stack: &GlebaStack,
    seed0: u32,
    controls: &GlebaCliffControls,
    tiles: GlebaTiles<'_>,
    cx: (i64, i64),
    cy: (i64, i64),
) -> Vec<QueuedCliff> {
    if controls.continuity <= 0.0 || controls.frequency <= 0.0 {
        return Vec::new();
    }
    let richness = f32r(GLEBA_CLIFF_RICHNESS * controls.continuity);
    let fields = GlebaCliffFields::new(stack, seed0, richness);
    let placement = CliffPlacement::new(
        &fields,
        CliffBands {
            elevation0: GLEBA_CLIFF_ELEVATION_0,
            interval: GLEBA_CLIFF_ELEVATION_INTERVAL / controls.frequency,
            smoothing: GLEBA_CLIFF_SMOOTHING,
            ..CliffBands::default()
        },
    );
    queue_cliffs(&placement, &Blocking(tiles), (cx, cy))
}
