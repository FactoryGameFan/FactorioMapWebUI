//! Nauvis's six resources as the game's per-chunk entity generator reads
//! them (#16, #584): each autoplace's probability and richness at a tile's
//! integer corner, with crude oil's `random_penalty` batched per chunk.
//!
//! `resource_autoplace_settings` (`core/lualib/resource-autoplace.lua`,
//! 2.1.23) writes, for each resource, with `all_patches` the
//! `resource_autoplace_all_patches` field ([`ResourcePatches`]):
//!
//! ```text
//! probability = (size > 0) * clamp(all_patches, 0, 1)
//! richness    = (size > 0) * post * richness_control
//!                * (all_patches) * distance_factor
//! ```
//!
//! and for crude oil alone, whose `random_probability` is 1/48:
//!
//! ```text
//! probability = (size > 0) * (clamp(all_patches, 0, 1)
//!                * random_penalty{x, y, source = 1, amplitude = 48})
//! richness    = (size > 0) * post * richness_control
//!                * (all_patches / (1/48) + 220000) * distance_factor
//! ```
//!
//! **The penalty is one batch per chunk** (#584, measured on a real surface
//! at 2.1.23): the generator evaluates a chunk's 1,024 tiles as one batch,
//! row-major from the chunk's top-left tile at integer corners, so
//! `random_penalty` seeds once from that first tile and spends one draw per
//! tile from the last tile to the first (its source, 1, is above 0
//! everywhere). Six 1024 windows, 87 wells: every well sits on a tile whose
//! penalised value is above 0; column-major order puts 85 of them on a tile
//! whose value is not.
//!
//! The four ores' `random_probability` is 1, so they carry no penalty: a tile
//! inside a patch has probability 1 and is placed whatever it rolls, and only
//! a patch's edge, where the field is between 0 and 1, reads the roll.
//!
//! The resources' fields are the ones the old `resources` view reads, built
//! with the same partitioning ([`REGULAR_SKIP_SPAN`], [`STARTING_SKIP_SPAN`]).

use crate::distance_from_nearest_point::Point;
use crate::eval::math::f32r;
use crate::expressions::nauvis_map_type::NauvisElevation;
use crate::random_penalty::{random_penalty_batch, RandomPenaltyParams, RandomPenaltyPosition};

use super::nauvis_catalog::NAUVIS_RESOURCE_CATALOG;
use super::resolve_resource::{REGULAR_SKIP_SPAN, STARTING_SKIP_SPAN};
use super::resource_math::ResourceControlLevers;
use super::resource_patches::{ChunkPatches, ResourcePatches, ResourcePatchesCtx};

/// The six resources in the order the generator serves them: the ore group
/// (`order` `b`, by name), then crude oil and uranium (`order` `c`).
pub const NAUVIS_RESOURCE_ENTITY_NAMES: [&str; 6] = [
    "coal",
    "copper-ore",
    "iron-ore",
    "stone",
    "crude-oil",
    "uranium-ore",
];

/// For each entry of [`NAUVIS_RESOURCE_ENTITY_NAMES`], its index in
/// [`NAUVIS_RESOURCE_CATALOG`].
pub const STREAM_TO_CATALOG: [usize; 6] = [2, 1, 0, 3, 4, 5];

/// Crude oil's index in [`NAUVIS_RESOURCE_ENTITY_NAMES`].
pub const CRUDE_OIL: usize = 4;

/// Each resource's `tree_removal_probability`, in
/// [`NAUVIS_RESOURCE_ENTITY_NAMES`] order: 0.8 from the `resource` helper in
/// `base/prototypes/entity/resources.lua` for the four ores, 0.7 set on
/// crude oil and uranium themselves.
pub const TREE_REMOVAL_PROBABILITY: [f64; 6] = [0.8, 0.8, 0.8, 0.8, 0.7, 0.7];

/// Every resource's `tree_removal_max_distance`, `32 * 32` tiles.
pub const TREE_REMOVAL_MAX_DISTANCE: f64 = 32.0 * 32.0;

/// Crude oil's `random_penalty` amplitude, `1 / random_probability` with
/// `random_probability = 1/48`: 48 exactly once narrowed to f32.
const OIL_PENALTY_AMPLITUDE: f64 = 48.0;

/// The six resources' fields at one seed and set of controls.
pub struct NauvisResourceFields {
    /// In [`NAUVIS_RESOURCE_ENTITY_NAMES`] order.
    patches: Vec<ResourcePatches>,
    /// Whether each resource's `size` is above 0.
    on: [bool; 6],
}

/// What [`NauvisResourceFields::new`] needs.
#[derive(Clone, Debug)]
pub struct NauvisResourceInputs {
    pub seed0: u32,
    /// Each resource's levers, in [`NAUVIS_RESOURCE_CATALOG`] order.
    pub controls: [ResourceControlLevers; 6],
    pub starting_positions: Vec<Point>,
    pub segmentation_multiplier: f64,
    pub water_level: f64,
    /// Which tree the map's `elevation` property names.
    pub elevation: NauvisElevation,
}

impl NauvisResourceFields {
    #[must_use]
    pub fn new(inputs: &NauvisResourceInputs) -> Self {
        let mut on = [false; 6];
        let patches = STREAM_TO_CATALOG
            .iter()
            .enumerate()
            .map(|(k, &c)| {
                let params = &NAUVIS_RESOURCE_CATALOG[c];
                let levers = inputs.controls[c];
                on[k] = levers.size > 0.0;
                ResourcePatches::new(
                    params,
                    &ResourcePatchesCtx {
                        seed0: inputs.seed0,
                        controls: levers,
                        starting_positions: inputs.starting_positions.clone(),
                        segmentation_multiplier: inputs.segmentation_multiplier,
                        water_level: inputs.water_level,
                        starting_lake_positions: None,
                        elevation: inputs.elevation,
                        regular_skip_span: REGULAR_SKIP_SPAN,
                        regular_skip_offset: params.patch_set_index,
                        starting_skip_span: STARTING_SKIP_SPAN,
                        starting_skip_offset: params.patch_set_index,
                    },
                )
            })
            .collect();
        Self { patches, on }
    }

    /// The probability of resource `k` ([`NAUVIS_RESOURCE_ENTITY_NAMES`]
    /// order) at tile corner `(x, y)`, with `penalty` crude oil's
    /// `random_penalty` there (read only for oil).
    #[must_use]
    pub fn probability(&self, k: usize, x: f64, y: f64, penalty: f64) -> f64 {
        if !self.on[k] {
            return 0.0;
        }
        let p = self.patches[k].probability(x, y);
        if k == CRUDE_OIL {
            f32r(p * penalty)
        } else {
            p
        }
    }

    /// The six fields over chunk `(cx, cy)`, for the generator.
    #[must_use]
    pub fn chunk(&self, cx: i64, cy: i64) -> ChunkResources<'_> {
        ChunkResources {
            fields: self,
            cx,
            cy,
            near: Default::default(),
            penalty: None,
        }
    }

    /// The richness of resource `k` at tile corner `(x, y)`.
    #[must_use]
    pub fn richness(&self, k: usize, x: f64, y: f64) -> f64 {
        self.patches[k].richness(x, y)
    }
}

/// The six fields over one chunk ([`NauvisResourceFields::chunk`]): each
/// resource's spots gathered the first time it is asked, and crude oil's
/// penalty batch made the first time oil is asked.
pub struct ChunkResources<'a> {
    fields: &'a NauvisResourceFields,
    cx: i64,
    cy: i64,
    near: [Option<ChunkPatches<'a>>; 6],
    penalty: Option<Vec<f64>>,
}

impl ChunkResources<'_> {
    /// [`NauvisResourceFields::probability`] at tile `(tx, ty)` of the chunk,
    /// bit for bit, with crude oil's penalty from the chunk's batch.
    pub fn probability(&mut self, k: usize, tx: i64, ty: i64) -> f64 {
        if !self.fields.on[k] {
            return 0.0;
        }
        let (x0, y0) = (self.cx * 32, self.cy * 32);
        #[allow(clippy::cast_precision_loss)]
        let near = self.near[k].get_or_insert_with(|| {
            self.fields.patches[k].near(x0 as f64, y0 as f64, (x0 + 31) as f64, (y0 + 31) as f64)
        });
        #[allow(clippy::cast_precision_loss)]
        let p = near.probability(tx as f64, ty as f64);
        if k == CRUDE_OIL {
            let (cx, cy) = (self.cx, self.cy);
            let penalty = self
                .penalty
                .get_or_insert_with(|| oil_chunk_penalties(cx, cy));
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let i = ((ty - y0) * 32 + (tx - x0)) as usize;
            f32r(p * penalty[i])
        } else {
            p
        }
    }
}

/// Crude oil's `random_penalty` over one chunk: source 1 at each of the
/// chunk's 1,024 tiles, row-major from its top-left tile, at integer corners.
#[must_use]
pub fn oil_chunk_penalties(cx: i64, cy: i64) -> Vec<f64> {
    #[allow(clippy::cast_precision_loss)]
    let positions: Vec<RandomPenaltyPosition> = (0..1024_i64)
        .map(|i| RandomPenaltyPosition {
            x: (cx * 32 + i % 32) as f64,
            y: (cy * 32 + i / 32) as f64,
        })
        .collect();
    random_penalty_batch(
        &positions,
        &[1.0; 1024],
        &RandomPenaltyParams {
            seed: 1.0,
            amplitude: OIL_PENALTY_AMPLITUDE,
        },
    )
}

/// The chance one resource of kind `k` at `(x, y)` (1/256 tile) destroys a
/// tree its search finds, as `ResourceEntity::postSetup` computes it: the
/// probability scaled by `1 - d^2 / max^2`, with `d` the distance in tiles to
/// the nearest of `starts`. 0 past the max distance.
#[must_use]
pub fn tree_removal_chance(k: usize, x: i64, y: i64, starts: &[Point]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let (px, py) = (x as f64 * 0.003_906_25, y as f64 * 0.003_906_25);
    let d2 = starts
        .iter()
        .map(|s| {
            let (dx, dy) = (px - s.x, py - s.y);
            dy * dy + dx * dx
        })
        .fold(f64::INFINITY, f64::min);
    let max2 = TREE_REMOVAL_MAX_DISTANCE * TREE_REMOVAL_MAX_DISTANCE;
    if d2 <= max2 {
        (1.0 - d2 / max2) * TREE_REMOVAL_PROBABILITY[k]
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stream_order_maps_to_the_catalog() {
        for (k, &c) in STREAM_TO_CATALOG.iter().enumerate() {
            assert_eq!(
                NAUVIS_RESOURCE_CATALOG[c].name,
                NAUVIS_RESOURCE_ENTITY_NAMES[k]
            );
        }
        let mut sorted = NAUVIS_RESOURCE_ENTITY_NAMES[..4].to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, NAUVIS_RESOURCE_ENTITY_NAMES[..4]);
    }

    /// The generator's per-chunk path ([`ChunkResources`], which gathers each
    /// chunk's spots once and skips the basis noises where the field cannot
    /// be above 0) gives every tile's probability bit for bit as the point
    /// path does, over chunks that hold each resource's edges, the starting
    /// patches and wells.
    #[test]
    fn the_chunk_path_is_the_point_path() {
        let f = NauvisResourceFields::new(&NauvisResourceInputs {
            seed0: 123_456,
            controls: [ResourceControlLevers::defaults(); 6],
            starting_positions: vec![Point { x: 0.0, y: 0.0 }],
            segmentation_multiplier: 1.0,
            water_level: 0.0,
            elevation: crate::expressions::nauvis_map_type::NauvisElevation::Nauvis,
        });
        // Iron's edge at (107, -17); spawn; stone, copper, coal, oil and
        // uranium patches of the 1024 window at seed 123456.
        let chunks = [
            (3, -1),
            (0, 0),
            (-1, -1),
            (1, -16),
            (-8, -9),
            (-16, -14),
            (-16, -4),
            (5, 8),
        ];
        let (mut partial, mut full) = ([0usize; 6], [0usize; 6]);
        for (cx, cy) in chunks {
            let mut chunk = f.chunk(cx, cy);
            let penalty = oil_chunk_penalties(cx, cy);
            for i in 0..1024_i64 {
                let (tx, ty) = (cx * 32 + i % 32, cy * 32 + i / 32);
                for k in 0..6 {
                    let got = chunk.probability(k, tx, ty);
                    #[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
                    let want = f.probability(k, tx as f64, ty as f64, penalty[i as usize]);
                    assert_eq!(got.to_bits(), want.to_bits(), "{k} at {tx}, {ty}");
                    partial[k] += usize::from(got > 0.0 && got < 1.0);
                    full[k] += usize::from(got == 1.0);
                }
            }
        }
        eprintln!("partial {partial:?} full {full:?}");
        // Non-vacuity, frozen: every resource but oil reaches 1 in these
        // chunks; a patch's edge is sharp, so only one ore tile (iron's at
        // (107, -17)) sits between 0 and 1, and twelve of oil's penalised
        // values do.
        assert_eq!(
            (partial, full),
            ([0, 0, 1, 0, 12, 0], [549, 568, 287, 198, 0, 79])
        );
    }

    #[test]
    fn tree_removal_falls_off_with_distance_from_the_nearest_start() {
        let o = [Point { x: 0.0, y: 0.0 }];
        assert!(tree_removal_chance(0, 128, 128, &o) > 0.79);
        assert_eq!(tree_removal_chance(4, 0, 0, &o), 0.7);
        // 1,024 tiles is the edge; past it nothing is removed.
        assert_eq!(tree_removal_chance(0, 1024 * 256, 0, &o), 0.0);
        assert_eq!(tree_removal_chance(0, 1025 * 256, 0, &o), 0.0);
        // A second start near the far point brings it back.
        let two = [o[0], Point { x: 2000.0, y: 0.0 }];
        assert!((tree_removal_chance(0, 2000 * 256, 0, &two) - 0.8).abs() < 1e-12);
    }
}
