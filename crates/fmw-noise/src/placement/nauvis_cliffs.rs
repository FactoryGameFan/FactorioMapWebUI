//! Nauvis's cliffs as a REAL surface places them (#16, slice 4), and the
//! rocks, trees, spawners and worms they block.
//!
//! Gleba's recipe (`super::gleba_cliffs`), with the entities and the cliffs
//! applied chunk by chunk:
//!
//! 1. **Placement** with no rejection: real map generation tests no
//!    collision in `tryToAddCliff` (`cliffs::connections::ApplyCollision`).
//!    The fields are `cliff_elevation_nauvis` and `cliffiness_nauvis`
//!    ([`crate::cliffs::fields`]), sampled at the 4-tile corner lattice.
//! 2. **`applyCliffs`' tile half**: a queued cliff whose oriented box meets
//!    a blocking tile (both waters carry `water_tile`, which the cliff mask
//!    holds) is created and then destroyed, cascading into its neighbours,
//!    and the chunk's outer ring runs `updateConnections`
//!    (`apply_cliff_connections`). [`nauvis_cliffs`] does steps 1 and 2.
//! 3. **The entity apply step** (`super::nauvis`, `CliffApply`, with
//!    `cliffs::standing::LiveCliffs`): at the start of each chunk's queue
//!    its cliffs are created, and one whose QUEUED box meets a rock, tree,
//!    spawner or worm an earlier chunk placed is destroyed (`applyCliffs`'
//!    entity half). Each standing cliff then blocks the entities of its own
//!    chunk and later ones. A resource's `ResourceEntity::postSetup`
//!    (`cliff_removal_probability`, 1 for every resource) destroys every
//!    standing cliff whose LIVE box its tile-widened box reaches (an ore's
//!    own tile, a crude-oil well's 3 by 3). A neighbour that loses an end to
//!    any of these destroys and then meets a standing entity with its
//!    smaller box destroys itself (`Cliff::destroyEnd`).
//!
//! Gleba's stone, which needs no roll, is folded into step 2 with the
//! QUEUED orientation instead, and is exact there. On Nauvis that fold
//! ([`NauvisCliffRules::fold_removal`], a control) misplaces one cliff of
//! the default map and the trees around a removed run: a tree served before
//! the ores is blocked by a cliff an ore later removes.

use std::collections::{BTreeMap, BTreeSet};

use crate::cliffs::catalog::{
    cliff_orientation_for_code, modified_elevation_interval, CliffControls, CliffSettings,
};
use crate::cliffs::collision::{get_aabb, placed_box, rotation_word, tile_collides};
use crate::cliffs::connections::{
    apply_cliff_connections, cell_index, ApplyCollision, CliffConnectionOptions,
};
use crate::cliffs::fields::NauvisCliffFields;
use crate::cliffs::placement::{CliffBands, CliffPlacement, TileCollision};
use crate::cliffs::standing::{QueuedCliff, StandingCliff};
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
    /// Run `updateConnections` on each chunk's outer ring.
    pub connections: bool,
    /// Destroy a cliff whose QUEUED box reaches a resource's tile in step 2,
    /// as Gleba's stone. A control: the game removes them later, in the
    /// entity apply step.
    pub fold_removal: bool,
}

impl Default for NauvisCliffRules {
    fn default() -> Self {
        Self {
            tile_half: true,
            connections: true,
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

/// The cliffs standing before any entity, whose cell is in chunks `cx` by
/// `cy` (inclusive). `tiles` must cover those chunks and one more ring with
/// their corrected tiles: the connection pass reads each kept chunk's
/// neighbours, so cells are placed one chunk further out and dropped after.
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
    #[allow(clippy::cast_precision_loss)]
    let (x0, y0, x1, y1) = (
        ((cx.0 - 1) * 32) as f64,
        ((cy.0 - 1) * 32) as f64,
        ((cx.1 + 2) * 32) as f64,
        ((cy.1 + 2) * 32) as f64,
    );
    let placed = placement.placed_cells(x0, y0, x1, y1);
    let test = ApplyTest {
        tiles: Blocking(tiles),
        resources,
        rules,
    };
    let kept = |c: &QueuedCliff| {
        let (kx, ky) = c.cliff.chunk();
        (cx.0..=cx.1).contains(&kx) && (cy.0..=cy.1).contains(&ky)
    };
    let queued: BTreeMap<(i64, i64), u8> = placed
        .iter()
        .filter_map(|c| cliff_orientation_for_code(c.code).map(|o| (cell_index(c.x, c.y), o)))
        .collect();
    apply_cliff_connections(
        &placed,
        &CliffConnectionOptions {
            collides: Some(&test),
            no_update_connections: !rules.connections,
            ..CliffConnectionOptions::default()
        },
    )
    .into_iter()
    .map(|c| QueuedCliff {
        cliff: StandingCliff {
            x: c.x,
            y: c.y,
            orientation: c.orientation,
        },
        queued: queued
            .get(&cell_index(c.x, c.y))
            .copied()
            .unwrap_or(c.orientation),
    })
    .filter(kept)
    .collect()
}
