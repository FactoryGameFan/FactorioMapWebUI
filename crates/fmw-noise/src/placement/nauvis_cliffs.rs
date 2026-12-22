//! Nauvis's cliffs as a REAL surface places them (#16, slice 4), and the
//! rocks, trees, spawners and worms they block.
//!
//! Gleba's recipe (`super::gleba_cliffs`), applied chunk by chunk:
//!
//! 1. **Placement** with no rejection: real map generation tests no
//!    collision in `tryToAddCliff` (`cliffs::connections::ApplyCollision`).
//!    The fields are `cliff_elevation_nauvis` and `cliffiness_nauvis`
//!    ([`crate::cliffs::fields`]), sampled at the 4-tile corner lattice.
//! 2. **The tile half of `applyCliffs`' collision test**: whether a queued
//!    cliff's oriented box meets a blocking tile (both waters carry
//!    `water_tile`, which the cliff mask holds). It reads no other cliff and
//!    no order, so [`nauvis_cliffs`] answers it with step 1.
//! 3. **The apply step** (`super::nauvis`, with
//!    `cliffs::standing::LiveCliffs`): each chunk creates its cliffs,
//!    destroys the blocked ones and those whose QUEUED box meets a rock,
//!    tree, spawner or worm an earlier chunk placed (`applyCliffs`' entity
//!    half), and runs `updateConnections` on its outer ring. Each standing
//!    cliff then blocks the entities of its own chunk and later ones. A
//!    resource's `ResourceEntity::postSetup` (`cliff_removal_probability`, 1
//!    for every resource) destroys every standing cliff whose LIVE box its
//!    tile-widened box reaches (an ore's own tile, a crude-oil well's 3 by
//!    3). A neighbour that loses an end to any of these destroys and then
//!    meets a standing entity with its smaller box destroys itself
//!    (`Cliff::destroyEnd`).
//!
//! [`NauvisCliffRules::fold_removal`] is a control: it folds the resources'
//! removal into step 2 with the QUEUED orientation. It misplaces one cliff of
//! the default map and the trees around a removed run: a tree served before
//! the ores is blocked by a cliff an ore later removes.

use std::collections::BTreeSet;

use crate::cliffs::catalog::{modified_elevation_interval, CliffControls, CliffSettings};
use crate::cliffs::collision::{get_aabb, placed_box, rotation_word, tile_collides};
use crate::cliffs::connections::ApplyCollision;
use crate::cliffs::fields::NauvisCliffFields;
use crate::cliffs::placement::{CliffBands, CliffPlacement, TileCollision};
use crate::cliffs::standing::{queue_cliffs, QueuedCliff};
use crate::cliffs::vulcanus_ore_rejection::reaches_an_occupied_tile;
use crate::placement::nauvis::{NauvisPlaced, NauvisTiles, CRUDE_OIL};
use crate::tiles::nauvis_resolve::is_water_tile;

/// An ore's collision half-extent, 0.1 as the game holds it: 25/256.
const ORE_HALF: f64 = 25.0 / 256.0;
/// A crude-oil well's: 1.4, as 358/256.
const WELL_HALF: f64 = 358.0 / 256.0;

/// Levers on the cliff pass. [`Default`] is the game; each `false` is a
/// control the tests use to show the rule matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NauvisCliffRules {
    /// Destroy a cliff whose box meets a water tile.
    pub tile_half: bool,
    /// Destroy a cliff whose QUEUED box reaches a resource's tile in step 2,
    /// as Gleba's stone. A control: the game removes them later, in the
    /// entity apply step.
    pub fold_removal: bool,
}

impl Default for NauvisCliffRules {
    fn default() -> Self {
        Self {
            tile_half: true,
            fold_removal: false,
        }
    }
}

/// The tiles under the resources a surface places, by the tile each stands
/// on: the ores, and the crude-oil wells.
#[derive(Debug, Default, Clone)]
pub struct ResourceTiles {
    pub ores: BTreeSet<(i64, i64)>,
    pub wells: BTreeSet<(i64, i64)>,
}

impl ResourceTiles {
    /// From placed entities; anything but a resource is ignored.
    #[must_use]
    pub fn new(placed: &[NauvisPlaced]) -> Self {
        let mut out = Self::default();
        for p in placed.iter().filter(|p| p.is_resource()) {
            let t = (p.x.div_euclid(256), p.y.div_euclid(256));
            if p.proto == CRUDE_OIL {
                out.wells.insert(t);
            } else {
                out.ores.insert(t);
            }
        }
        out
    }
}

/// Tiles a cliff may not stand on: water. An unknown tile blocks, so a box
/// past the computed area is refused rather than placed on a guess.
struct Blocking<'a>(NauvisTiles<'a>);

impl TileCollision for Blocking<'_> {
    fn collides(&self, x: i64, y: i64) -> bool {
        (self.0)(x, y).is_none_or(is_water_tile)
    }
}

/// The tile half of `wouldCollide`, and the resources' removal.
struct ApplyTest<'a> {
    tiles: Blocking<'a>,
    resources: &'a ResourceTiles,
    rules: NauvisCliffRules,
}

impl ApplyCollision for ApplyTest<'_> {
    fn collides(&self, orientation: u8, x: f64, y: f64) -> bool {
        if self.rules.tile_half && tile_collides(orientation, x, y, &self.tiles) {
            return true;
        }
        self.rules.fold_removal && self.reaches_a_resource(orientation, x, y)
    }
}

impl ApplyTest<'_> {
    /// Whether a resource's tile-widened box reaches the cliff's oriented
    /// box.
    fn reaches_a_resource(&self, orientation: u8, x: f64, y: f64) -> bool {
        let cliff = placed_box(orientation, x, y);
        let rot = rotation_word(orientation);
        let aabb = get_aabb(&cliff, rot);
        let r = self.resources;
        (!r.ores.is_empty()
            && reaches_an_occupied_tile(&cliff, rot, &aabb, ORE_HALF, |tx, ty| {
                r.ores.contains(&(tx, ty))
            }))
            || (!r.wells.is_empty()
                && reaches_an_occupied_tile(&cliff, rot, &aabb, WELL_HALF, |tx, ty| {
                    r.wells.contains(&(tx, ty))
                }))
    }
}

/// The cliffs map generation queues whose cell is in chunks `cx` by `cy`
/// (inclusive), each with whether it is blocked by a tile. `tiles` must cover
/// those chunks with their corrected tiles; a tile past them blocks.
/// `resources` is read only under [`NauvisCliffRules::fold_removal`].
#[must_use]
pub fn nauvis_cliffs(
    fields: &NauvisCliffFields,
    controls: &CliffControls,
    settings: &CliffSettings,
    tiles: NauvisTiles<'_>,
    resources: &ResourceTiles,
    (cx, cy): ((i64, i64), (i64, i64)),
    rules: NauvisCliffRules,
) -> Vec<QueuedCliff> {
    if controls.continuity <= 0.0 || controls.frequency <= 0.0 || settings.richness <= 0.0 {
        return Vec::new();
    }
    let placement = CliffPlacement::new(
        fields,
        CliffBands {
            elevation0: settings.cliff_elevation_0,
            interval: modified_elevation_interval(
                settings.cliff_elevation_interval,
                controls.frequency,
            ),
            // Nauvis sets `cliff_smoothing` to 0.
            smoothing: 0.0,
            ..CliffBands::default()
        },
    );
    let test = ApplyTest {
        tiles: Blocking(tiles),
        resources,
        rules,
    };
    queue_cliffs(&placement, &test, (cx, cy))
}
