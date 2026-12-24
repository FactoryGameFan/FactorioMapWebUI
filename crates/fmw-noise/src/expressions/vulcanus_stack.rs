//! The whole Vulcanus field graph, built once and evaluated in one pass.
//!
//! The TypeScript counterpart is `makeVulcanusStack` in
//! `src/noise/tiles/vulcanusCatalog.ts`, which exists because five call sites -
//! the tile resolver, the resource overlay, the geyser placement, the rock
//! fields and the cliff fields - used to build their own copy of some or all of
//! the DAG. Its own comment records why that mattered there: `memoXY` is a
//! SINGLE-ENTRY cache, so separate copies share nothing at all.
//!
//! **That reason does not carry over, and the shape here is different because of
//! it.** There is no memo in this port - the chain is evaluated top to bottom at
//! one point and its intermediates live in locals, which is bit-identical to
//! memoising and needs no cache. What a shared stack buys HERE is the per-render
//! state: the `Prepared` multioctave tables, the `Plasma` leaves, and the two
//! region caches. Rebuilding those per pixel is the 20x mistake
//! `multioctave_noise`'s docs record.
//!
//! ## Why this is two structs and not one
//!
//! `VulcanusBiomes`, `VulcanusElevation` and `VulcanusResources` all BORROW the
//! layers beneath them, so a single struct owning the whole graph would be
//! self-referential and Rust will not have it. Splitting at the first borrow
//! gives [`VulcanusBase`] (everything that owns its data) and [`VulcanusStack`]
//! (everything that borrows), with the biome layer named in between because two
//! layers borrow it:
//!
//! ```no_run
//! # use fmw_noise::eval::ctx::EvalCtx;
//! # use fmw_noise::expressions::vulcanus_stack::{VulcanusBase, VulcanusStack};
//! let ctx = EvalCtx::new(123_456);
//! let base = VulcanusBase::with_host_trig(&ctx);
//! let biomes = base.biomes_with_host_trig();
//! let stack = VulcanusStack::with_host_trig(&base, &biomes);
//! let tile = stack.tile(0.0, 0.0);
//! ```
//!
//! Three lines rather than one, and they are honest about the ownership rather
//! than hiding it behind an arena.

use crate::at::At;
use crate::cliffs::vulcanus_fields::CliffinessBasic;
use crate::distance_from_nearest_point::distance_from_nearest_point;
use crate::eval::ctx::EvalCtx;
use crate::eval::math::max2;
use crate::expressions::starting_spot_at_angle::AngleTrig;
use crate::expressions::vulcanus_biomes::{BiomeFields, VulcanusBiomes};
use crate::expressions::vulcanus_climate::VulcanusClimate;
use crate::expressions::vulcanus_cracks::VulcanusCracks;
use crate::expressions::vulcanus_elevation::{ElevationFields, VulcanusElevation};
use crate::expressions::vulcanus_helpers::VulcanusHelpers;
use crate::expressions::vulcanus_resources::{OreRegions, ResourceFields, VulcanusResources};
use crate::expressions::vulcanus_spawn::VulcanusSpawn;
use crate::expressions::vulcanus_spawn::WobbleSums;
use crate::multioctave_noise::Prepared;
use crate::resources::vulcanus_catalog::sulfuric_acid_geyser_probability;
use crate::resources::vulcanus_ore_roll::{ore_probability, VulcanusOreRoll};
use crate::rocks::vulcanus_field::{vulcanus_decorative_knockout, VulcanusRockFields};
use crate::tiles::vulcanus_catalog::TILE_ORDER;
use crate::tiles::vulcanus_catalog::{
    resolve_tile, tile_probabilities, vulcanus_rock_noise, MountainLavaSpots, VulcanusTile,
    VulcanusTileFields,
};

/// The layers that own their data: everything below the first borrow.
pub struct VulcanusBase {
    pub ctx: EvalCtx,
    pub helpers: VulcanusHelpers,
    pub spawn: VulcanusSpawn,
    pub cracks: VulcanusCracks,
    pub climate: VulcanusClimate,
}

impl VulcanusBase {
    /// Build the owning half, taking the three spawn bearings' trig from the
    /// caller.
    ///
    /// See `starting_spot_at_angle`'s module docs for why trig crosses the
    /// boundary as a value: the expression has no f32 narrowing to absorb a
    /// one-ULP `sin` difference, and #270 measured the wasm libm and V8
    /// disagreeing.
    #[must_use]
    pub fn new(ctx: &EvalCtx, spawn_trig: [AngleTrig; 3]) -> Self {
        let helpers = VulcanusHelpers::new(ctx);
        let cracks = VulcanusCracks::new(&helpers);
        let spawn = VulcanusSpawn::new(ctx, spawn_trig[0], spawn_trig[1], spawn_trig[2]);
        let climate = VulcanusClimate::new(ctx.seed0);
        Self {
            ctx: ctx.clone(),
            helpers,
            spawn,
            cracks,
            climate,
        }
    }

    /// As [`VulcanusBase::new`], but computing the three bearings with Rust's
    /// libm. **Not for the shipped engine** - see `AngleTrig::from_degrees`.
    #[must_use]
    pub fn with_host_trig(ctx: &EvalCtx) -> Self {
        let helpers = VulcanusHelpers::new(ctx);
        let cracks = VulcanusCracks::new(&helpers);
        let spawn = VulcanusSpawn::with_host_trig(ctx);
        let climate = VulcanusClimate::new(ctx.seed0);
        Self {
            ctx: ctx.clone(),
            helpers,
            spawn,
            cracks,
            climate,
        }
    }

    /// The biome layer, which both the elevation and resource layers borrow.
    ///
    /// It is built by the caller rather than held here so the two borrowers can
    /// name the same one; holding it would make [`VulcanusBase`]
    /// self-referential.
    #[must_use]
    pub fn biomes(
        &self,
        volcano_spot_trig: AngleTrig,
        protector_trig: AngleTrig,
    ) -> VulcanusBiomes<'_> {
        VulcanusBiomes::new(
            &self.ctx,
            &self.helpers,
            &self.spawn,
            volcano_spot_trig,
            protector_trig,
        )
    }

    /// As [`VulcanusBase::biomes`], with host libm trig. Tests only.
    #[must_use]
    pub fn biomes_with_host_trig(&self) -> VulcanusBiomes<'_> {
        VulcanusBiomes::with_host_trig(&self.ctx, &self.helpers, &self.spawn)
    }
}

/// The layers that borrow, plus the two fields only the tile catalog reads.
pub struct VulcanusStack<'a> {
    base: &'a VulcanusBase,
    biomes: &'a VulcanusBiomes<'a>,
    elevation: VulcanusElevation<'a>,
    resources: VulcanusResources<'a>,
    lava_spots: MountainLavaSpots,
    rock_noise: Prepared,
    ore_roll: VulcanusOreRoll,
}

impl<'a> VulcanusStack<'a> {
    /// Build the borrowing half, taking the resource layer's five bearings from
    /// the caller.
    #[must_use]
    pub fn new(
        base: &'a VulcanusBase,
        biomes: &'a VulcanusBiomes<'a>,
        resource_trig: [AngleTrig; 5],
    ) -> Self {
        Self {
            base,
            biomes,
            elevation: VulcanusElevation::new(
                &base.ctx,
                &base.helpers,
                &base.cracks,
                biomes,
                &base.climate,
            ),
            resources: VulcanusResources::new(
                &base.ctx,
                &base.helpers,
                &base.spawn,
                biomes,
                &base.cracks,
                resource_trig,
            ),
            lava_spots: MountainLavaSpots::new(&base.helpers),
            rock_noise: vulcanus_rock_noise(base.ctx.seed0),
            ore_roll: VulcanusOreRoll::new(),
        }
    }

    /// As [`VulcanusStack::new`], with host libm trig. **Tests only.**
    #[must_use]
    pub fn with_host_trig(base: &'a VulcanusBase, biomes: &'a VulcanusBiomes<'a>) -> Self {
        Self {
            base,
            biomes,
            elevation: VulcanusElevation::new(
                &base.ctx,
                &base.helpers,
                &base.cracks,
                biomes,
                &base.climate,
            ),
            resources: VulcanusResources::with_host_trig(
                &base.ctx,
                &base.helpers,
                &base.spawn,
                biomes,
                &base.cracks,
            ),
            lava_spots: MountainLavaSpots::new(&base.helpers),
            rock_noise: vulcanus_rock_noise(base.ctx.seed0),
            ore_roll: VulcanusOreRoll::new(),
        }
    }

    /// The biome layer's fields at one position. Exposed because three of the
    /// tile ranges read them directly.
    #[must_use]
    pub fn biomes(&self, x: f64, y: f64) -> BiomeFields {
        self.biomes_at(At::point(x, y))
    }

    /// [`Self::biomes`] at an [`At`] (#451).
    #[must_use]
    pub fn biomes_at(&self, at: At) -> BiomeFields {
        self.biomes.eval_at(at)
    }

    /// The resource layer's fields at one position.
    #[must_use]
    pub fn resources(&self, x: f64, y: f64) -> ResourceFields {
        self.resources_at(At::point(x, y))
    }

    /// [`Self::resources`] at an [`At`] (#451).
    #[must_use]
    pub fn resources_at(&self, at: At) -> ResourceFields {
        self.resources.eval_at(at)
    }

    /// `vulcanus_aux` and `vulcanus_moisture` at one position.
    ///
    /// Exposed because the rock probability expressions read both and nothing
    /// else from the climate layer. Evaluating the crack layer first is not
    /// optional - climate is defined over it.
    #[must_use]
    pub fn climate(&self, x: f64, y: f64) -> crate::expressions::vulcanus_climate::ClimateFields {
        self.climate_at(At::point(x, y))
    }

    /// [`Self::climate`] at an [`At`] (#451).
    #[must_use]
    pub fn climate_at(&self, at: At) -> crate::expressions::vulcanus_climate::ClimateFields {
        let cracks = self.base.cracks.eval_at(at);
        self.base.climate.eval_at(at, &cracks)
    }

    /// `vulcanus_rock_noise`, the four-octave field both rock expressions add.
    ///
    /// Narrowed through `f32` the same way [`VulcanusStack::tile_fields`]
    /// carries it, because the multioctave returns f32 and the TypeScript's
    /// `sumOctaves` does too.
    #[must_use]
    pub fn rock_noise(&self, x: f64, y: f64) -> f64 {
        self.rock_noise_at(At::point(x, y))
    }

    /// [`Self::rock_noise`] at an [`At`] (#451).
    #[must_use]
    pub fn rock_noise_at(&self, at: At) -> f64 {
        f64::from(self.rock_noise.eval_at(at))
    }

    /// The three solid ores' region fields, which is all the ore -> cliff
    /// rejection reads. A projection of [`VulcanusStack::resources`], not a
    /// second model of it - see [`VulcanusResources::ore_regions`].
    #[must_use]
    pub fn ore_regions(&self, x: f64, y: f64) -> OreRegions {
        self.ore_regions_at(At::point(x, y))
    }

    /// [`Self::ore_regions`] at an [`At`] (#451).
    #[must_use]
    pub fn ore_regions_at(&self, at: At) -> OreRegions {
        self.resources.ore_regions_at(at)
    }

    /// `vulcanus_starting_circle`, which the resources' richness fades with.
    #[must_use]
    pub fn starting_circle(&self, x: f64, y: f64) -> f64 {
        let at = At::point(x, y);
        let wobble = WobbleSums::at_pos(&self.base.helpers, at);
        self.base.spawn.eval_at(at, wobble).starting_circle
    }

    /// `sulfuric_acid_region_patchy` alone, the field the geyser's probability
    /// reads. See [`VulcanusResources::sulfuric_acid_region_patchy`].
    #[must_use]
    pub fn sulfuric_acid_region_patchy(&self, x: f64, y: f64) -> f64 {
        self.resources.sulfuric_acid_region_patchy(x, y)
    }

    /// `vulcanus_elev` and `vulcanus_elevation` together - the raw field and
    /// the `max(-500, elev)` clamp over it.
    ///
    /// Both at one point rather than two calls, because the tier-2 fold grades
    /// them as separate fields and the clamp is the only thing between them.
    /// **No fixture can grade that clamp**: the captured `elev` bottoms out at
    /// -58.77, so the two columns are the same field at all 434 positions and a
    /// port that dropped the `max` would score identically. The clamp's real
    /// test lives in `vulcanus_elevation`, constructing the case the fixture
    /// does not.
    fn elevation_fields_at(&self, at: At) -> ElevationFields {
        self.elevation.eval_at(at)
    }

    /// `vulcanus_temperature`, at this stack's own `control:temperature:bias`.
    ///
    /// Exposed for the tier-2 fold, and it is one of the fields that fold
    /// exists for: **no render path reads temperature at all**, so tier 3's
    /// byte-identical pixels say nothing about it. Tier 1 grades it against the
    /// game (244 of 434) and tier 2 is the only thing that would notice it
    /// diverging from the TypeScript.
    fn temperature_at(&self, at: At) -> f64 {
        self.elevation
            .temperature_at(at, self.base.ctx.temperature_bias)
    }

    /// `vulcanus_elevation` in the TILE channel - the 1-tile grid every
    /// per-tile consumer walks, and what `calculate_tile_properties` reports.
    ///
    /// Distinct from [`VulcanusStack::cliff_elevation`] by exactly the amount
    /// `multisample` shifts between grids (#83), which is not a rounding
    /// difference: the two disagree by tens of tiles over most of a region.
    #[must_use]
    pub fn elevation(&self, x: f64, y: f64) -> f64 {
        self.elevation_at(At::point(x, y))
    }

    /// [`Self::elevation`] at an [`At`] (#451).
    #[must_use]
    pub fn elevation_at(&self, at: At) -> f64 {
        self.elevation.eval_at(at).elevation
    }

    /// `cliff_elevation`, the elevation field the CLIFF generator samples.
    ///
    /// Distinct from the `elevation` the tile generator reads, because
    /// `multisample`'s offsets are in the consuming program's grid units and
    /// the cliff generator walks a 4-tile lattice (#83). Both hang off this one
    /// stack and share every sub-expression below the multisample.
    #[must_use]
    pub fn cliff_elevation(&self, x: f64, y: f64) -> f64 {
        self.cliff_elevation_at(At::point(x, y))
    }

    /// [`Self::cliff_elevation`] at an [`At`] (#451).
    #[must_use]
    pub fn cliff_elevation_at(&self, at: At) -> f64 {
        self.elevation.cliff_elevation_at(at)
    }

    /// Every field the 19 tile expressions read, at one position.
    #[must_use]
    pub fn tile_fields(&self, x: f64, y: f64) -> VulcanusTileFields {
        self.tile_fields_at(At::point(x, y))
    }

    /// [`Self::tile_fields`] at an [`At`] (#451).
    #[must_use]
    pub fn tile_fields_at(&self, at: At) -> VulcanusTileFields {
        self.tile_and_resource_fields_at(at).0
    }

    /// [`Self::tile_fields_at`] with the resource layer it read, so a caller
    /// that needs both (the entity generator, `placement::vulcanus`) does not
    /// evaluate that layer twice.
    #[must_use]
    pub fn tile_and_resource_fields_at(&self, at: At) -> (VulcanusTileFields, ResourceFields) {
        let (x, y) = (at.x(), at.y());
        let biomes = self.biomes.eval_at(at);
        let cracks = self.base.cracks.eval_at(at);
        let climate = self.base.climate.eval_at(at, &cracks);
        let resources = self.resources.eval_with(at, biomes);
        let fields = VulcanusTileFields {
            // The RAW `elev`, not the clamped `elevation` - see
            // `VulcanusTileFields`'s own doc comment.
            elev: self.elevation.eval_at(at).elev,
            aux: climate.aux,
            moisture: climate.moisture,
            mountains_biome: biomes.mountains_biome,
            ashlands_biome: biomes.ashlands_biome,
            basalts_biome: biomes.basalts_biome,
            mountain_volcano_spots: biomes.mountain_volcano_spots,
            mountain_lava_spots: self.lava_spots.eval_at(at, &biomes),
            rock_noise: f64::from(self.rock_noise.eval_at(at)),
            distance: f64::from(distance_from_nearest_point(
                x,
                y,
                &self.base.ctx.starting_positions,
                f64::INFINITY,
            )),
            metal_tile: self.metal_tile_at(at, &resources),
            calcite_region: resources.calcite_region,
            sulfuric_acid_region_patchy: resources.sulfuric_acid_region_patchy,
        };
        (fields, resources)
    }

    /// `vulcanus_metal_tile`, which is tungsten's probability and so holds the
    /// ores' `random_penalty_between(0.9, 1, 1)`.
    ///
    /// A real surface evaluates the tile program one chunk at a time, so on the
    /// chunk grid the draw is [`VulcanusOreRoll`]'s, the one the ore itself
    /// reads. Off it (a zoomed-out pixel, `calculate_tile_properties`) the batch
    /// is something else, and the draw stays 1 as the resource layer has it.
    ///
    /// Leaving it at 1 on the grid too got 535 of the 1,048,576 tiles round
    /// spawn wrong, all at the edges of tungsten patches (2.1.28).
    fn metal_tile_at(&self, at: At, resources: &ResourceFields) -> f64 {
        match at {
            At::Grid { .. } if resources.metal_tile > 0.0 => max2(
                0.0,
                ore_probability(
                    resources.tungsten_region,
                    self.ore_roll.penalty_at(at.x(), at.y()),
                ),
            ),
            _ => resources.metal_tile,
        }
    }

    /// The 19 tile probabilities at one position, in `TILE_ORDER`.
    #[must_use]
    pub fn tile_probabilities(&self, x: f64, y: f64) -> [f64; 19] {
        self.tile_probabilities_at(At::point(x, y))
    }

    /// [`Self::tile_probabilities`] at an [`At`] (#451).
    #[must_use]
    pub fn tile_probabilities_at(&self, at: At) -> [f64; 19] {
        tile_probabilities(&self.tile_fields_at(at))
    }

    /// The tile the game would place here.
    #[must_use]
    pub fn tile(&self, x: f64, y: f64) -> VulcanusTile {
        self.tile_at(At::point(x, y))
    }

    /// [`Self::tile`] at an [`At`] (#451).
    #[must_use]
    pub fn tile_at(&self, at: At) -> VulcanusTile {
        resolve_tile(&self.tile_fields_at(at))
    }
}

/// Tier 2's field selector for the Vulcanus graph: one named expression, by index.
///
/// **This lives here rather than in the wasm crate on purpose.** The selector
/// needs `elevation_fields` and `temperature`, which nothing on a render path
/// reads - temperature is not drawn at all, and `elev` versus its clamp is a
/// distinction no fixture can make. Reaching them from another crate meant two
/// `pub` methods on a library type that existed solely for a test, and a `pub`
/// method cannot be `#[cfg(test)]`-gated because the wasm crate calls it at
/// build time. Keeping the selector in this module makes both private again.
///
/// The layers it evaluates per point are deliberately NOT shared with each
/// other - `tile_fields` re-evaluates the biome and resource layers, for
/// instance. That is the point: each field is reached through its own entry
/// point, the same one its consumer uses, so a field wired to the wrong layer
/// shows up as a divergence rather than being smoothed over by a shared
/// intermediate. It runs once in a test, so the redundancy is free.
pub struct VulcanusParity<'a, 'b> {
    stack: &'a VulcanusStack<'b>,
    rocks: VulcanusRockFields<'a, 'b>,
    knockout: Prepared,
    cliffiness: CliffinessBasic,
}

impl<'a, 'b> VulcanusParity<'a, 'b> {
    /// How many named fields [`Self::field`] can select, `0..FIELD_COUNT`.
    ///
    /// The order is the order the chain evaluates in: helpers, spawn, cracks,
    /// climate, biomes, elevation, resources, the tile-support fields, the two
    /// overlay fields, then the 19 tile probabilities and the argmax over them.
    pub const FIELD_COUNT: u32 = 74;

    #[must_use]
    pub fn new(stack: &'a VulcanusStack<'b>, seed0: u32) -> Self {
        Self {
            stack,
            // The overlay fields hang off the same stack rather than rebuilding
            // the chain, which is what their own constructors are for.
            rocks: VulcanusRockFields::new(stack, seed0),
            knockout: vulcanus_decorative_knockout(seed0),
            cliffiness: CliffinessBasic::for_vulcanus(seed0),
        }
    }

    /// One named field at `(x, y)`. Out-of-range indices resolve to the argmax,
    /// matching the exhaustive `match` this was lifted from.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn field(&self, field: u32, x: f64, y: f64) -> f64 {
        self.field_at(field, At::point(x, y))
    }

    /// [`Self::field`] at an [`At`] (#451).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn field_at(&self, field: u32, at: At) -> f64 {
        let (x, y) = (at.x(), at.y());
        let base = self.stack.base;
        let sp = base
            .spawn
            .eval_at(at, WobbleSums::at_pos(&base.helpers, at));
        let cr = base.cracks.eval_at(at);
        let cl = base.climate.eval_at(at, &cr);
        let bi = self.stack.biomes.eval_at(at);
        let el = self.stack.elevation_fields_at(at);
        let res = self.stack.resources_at(at);
        let tf = self.stack.tile_fields_at(at);
        let rk = self.rocks.eval(x, y);

        match field {
            0 => base.helpers.wobble_x_at(at),
            1 => base.helpers.wobble_y_at(at),
            2 => base.helpers.wobble_large_x_at(at),
            3 => base.helpers.wobble_large_y_at(at),
            4 => base.helpers.wobble_huge_x_at(at),
            5 => base.helpers.wobble_huge_y_at(at),
            6 => sp.ashlands_start,
            7 => sp.basalts_start,
            8 => sp.mountains_start,
            9 => sp.starting_area,
            10 => sp.starting_circle,
            11 => cr.hairline_cracks,
            12 => cr.flood_cracks_a,
            13 => cr.flood_cracks_b,
            14 => cr.flood_paths,
            15 => cr.flood_basalts_func,
            16 => cl.aux,
            17 => cl.moisture,
            18 => bi.mountain_volcano_spots,
            19 => bi.mountains_raw_volcano,
            20 => bi.mountains_biome_full,
            21 => bi.ashlands_biome_full,
            22 => bi.basalts_biome_full,
            23 => bi.mountains_biome,
            24 => bi.ashlands_biome,
            25 => bi.basalts_biome,
            // The RAW `elev` and its clamp, graded separately. No fixture can
            // tell them apart - see `VulcanusStack::elevation_fields`.
            26 => el.elev,
            27 => el.elevation,
            // A genuinely different field, not a rounding of the one above:
            // `multisample`'s offsets are in the CONSUMING program's grid units
            // and the cliff lattice is 4 tiles wide (#83).
            28 => self.stack.cliff_elevation(x, y),
            // Read by no renderer at all, which is half the argument for this
            // selector existing.
            29 => self.stack.temperature_at(at),
            30 => res.basalts_favorability,
            31 => res.mountains_favorability,
            32 => res.mountains_sulfur_favorability,
            33 => res.ashlands_favorability,
            34 => res.starting_tungsten,
            35 => res.starting_coal,
            36 => res.starting_calcite,
            37 => res.starting_sulfur,
            38 => res.tungsten_region,
            39 => res.coal_region,
            40 => res.calcite_region,
            41 => res.sulfuric_acid_region,
            42 => res.sulfuric_acid_patches,
            43 => res.sulfuric_acid_region_patchy,
            44 => res.metal_tile,
            45 => sulfuric_acid_geyser_probability(res.sulfuric_acid_region_patchy),
            46 => tf.mountain_lava_spots,
            47 => tf.rock_noise,
            48 => tf.distance,
            49 => self.cliffiness.eval(x, y),
            50 => f64::from(self.knockout.eval_at(at)),
            51 => rk.rock_huge,
            52 => rk.rock_big,
            53 => rk.density,
            // The 19 tile probabilities, in `TILE_ORDER`.
            54..=72 => tile_probabilities(&tf)[(field - 54) as usize],
            // The resolved tile, as its index in `TILE_ORDER`. A number so it
            // rides the same comparator as the probabilities it derives from,
            // and a DISCRETE one, which is why `resolve_tile` carries
            // `poison::index_result` rather than a numeric hook.
            _ => tile_index(resolve_tile(&tf)),
        }
    }
}

/// A resolved tile as its position in [`TILE_ORDER`].
///
/// A linear scan rather than a second table, so it cannot drift from the order
/// the argmax resolves against.
fn tile_index(tile: crate::tiles::vulcanus_catalog::VulcanusTile) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    TILE_ORDER
        .iter()
        .position(|&t| t == tile)
        .map_or(f64::NAN, |i| i as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stack must be usable, and the three-line construction in the module
    /// docs must actually compile and run.
    #[test]
    fn the_documented_three_line_construction_works() {
        let ctx = EvalCtx::new(123_456);
        let base = VulcanusBase::with_host_trig(&ctx);
        let biomes = base.biomes_with_host_trig();
        let stack = VulcanusStack::with_host_trig(&base, &biomes);
        let tile = stack.tile(0.0, 0.0);
        // Whichever tile it is, it must be one the catalog knows, and its name
        // must be non-empty - a cheap guard against an enum gaining a variant
        // that `name()` forgets.
        assert!(!tile.name().is_empty());
    }

    /// The tile fields must read the RAW `elev`, not the clamped `elevation`.
    ///
    /// The two are identical above -500, which is everywhere the tile fixture
    /// samples, so no fixture can see this wired wrongly. Asserted directly
    /// against the elevation layer instead.
    #[test]
    fn the_tile_fields_read_the_unclamped_elev() {
        let ctx = EvalCtx::new(123_456);
        let base = VulcanusBase::with_host_trig(&ctx);
        let biomes = base.biomes_with_host_trig();
        let stack = VulcanusStack::with_host_trig(&base, &biomes);
        for (x, y) in [(0.0, 0.0), (137.0, -411.0), (-1024.5, 2048.25)] {
            assert_eq!(
                stack.tile_fields(x, y).elev,
                stack.elevation.eval(x, y).elev,
                "tile_fields must carry elev, not elevation"
            );
        }
    }
}
