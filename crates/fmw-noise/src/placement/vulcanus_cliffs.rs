//! Vulcanus's cliffs as a REAL surface queues them, for the entity apply step
//! (`super::vulcanus`).
//!
//! Nauvis's recipe (`super::nauvis_cliffs`) with Vulcanus's own fields and
//! band settings: placement with no rejection, then the tile half of
//! `applyCliffs`' collision test on the corrected tiles. What the resources,
//! rocks and crater rings do to a cliff happens as the chunks are applied
//! (`cliffs::standing::LiveCliffs`).

use crate::cliffs::collision::tile_collides;
use crate::cliffs::connections::ApplyCollision;
use crate::cliffs::placement::{CliffBands, CliffPlacement, TileCollision};
use crate::cliffs::standing::{queue_cliffs, QueuedCliff};
use crate::cliffs::vulcanus_fields::{
    VulcanusCliffFields, VULCANUS_CLIFF_ELEVATION_0, VULCANUS_CLIFF_ELEVATION_INTERVAL,
    VULCANUS_CLIFF_SMOOTHING,
};
use crate::placement::vulcanus::VulcanusTiles;
use crate::tiles::vulcanus_catalog::VulcanusTile;

/// The tiles a cliff's box may not meet. An unknown tile blocks.
struct Blocking<'a>(VulcanusTiles<'a>);

impl TileCollision for Blocking<'_> {
    fn collides(&self, x: i64, y: i64) -> bool {
        (self.0)(x, y).is_none_or(VulcanusTile::is_cliff_blocking)
    }
}

impl ApplyCollision for Blocking<'_> {
    fn collides(&self, orientation: u8, x: f64, y: f64) -> bool {
        tile_collides(orientation, x, y, self)
    }
}

/// The cliffs map generation queues whose cell is in chunks `cx` by `cy`
/// (inclusive), each with whether a tile blocks it. `tiles` must cover those
/// chunks.
#[must_use]
pub fn vulcanus_cliffs(
    fields: &VulcanusCliffFields<'_, '_>,
    tiles: VulcanusTiles<'_>,
    chunks: ((i64, i64), (i64, i64)),
) -> Vec<QueuedCliff> {
    let placement = CliffPlacement::new(
        fields,
        CliffBands {
            elevation0: VULCANUS_CLIFF_ELEVATION_0,
            interval: VULCANUS_CLIFF_ELEVATION_INTERVAL,
            smoothing: VULCANUS_CLIFF_SMOOTHING,
            ..CliffBands::default()
        },
    );
    queue_cliffs(&placement, &Blocking(tiles), chunks)
}
