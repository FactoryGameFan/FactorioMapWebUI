//! Nauvis's 21 autoplace tiles and the argmax that picks between them. Ported
//! from `src/noise/tiles/catalog.ts` and `src/noise/tiles/resolve.ts`.
//!
//! Transcribed from the game's `base/prototypes/tile/tiles.lua`
//! `probability_expression` and `map_color` fields.
//!
//! ## The order is data, not decoration
//!
//! Tile selection is a pure argmax over the 21 probabilities, ties keeping the
//! FIRST tile in catalog order. Catalog order is the data file's registration
//! order, so [`TILE_ORDER`] is ground truth: rearranging it changes which tile
//! the game places at a tie. A strict `>` never displaces the running winner,
//! which is what makes "first" mean first.
//!
//! ## Two shapes, and the asymmetry between them
//!
//! The two water tiles are [`water_base`] alone - no noise layer and no climate
//! dependence at all. The nineteen land tiles are all
//! `expression_in_range_base(...) + noise_layer_noise(N)`, some with the range
//! term being a `max` of two climate boxes. Only `sand-1` breaks the pattern,
//! with an unbounded coastal term over (elevation, aux) rather than a second
//! (aux, moisture) box.
//!
//! ## Every probability is a COMPOSITE, so the argmax alone cannot grade them
//!
//! A mis-transcribed `max` arity, a swapped `from`/`to`, or a wrong noise-layer
//! seed can still produce a plausible winner. [`NauvisTileCatalog::probabilities`]
//! therefore returns the whole vector rather than only the winner, and the
//! formulas live here once and are never copied into a test.

use crate::at::At;
use crate::eval::math::{f32r, max2};
use crate::multioctave_noise::Prepared;
use crate::tiles::expression_in_range::expression_in_range;
use crate::tiles::helpers::{expression_in_range_base, noise_layer_noise, water_base};

/// Every tile Nauvis can place through autoplace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NauvisTile {
    Deepwater,
    Water,
    Grass1,
    Grass2,
    Grass3,
    Grass4,
    DryDirt,
    Dirt1,
    Dirt2,
    Dirt3,
    Dirt4,
    Dirt5,
    Dirt6,
    Dirt7,
    Sand1,
    Sand2,
    Sand3,
    RedDesert0,
    RedDesert1,
    RedDesert2,
    RedDesert3,
}

/// The 21 tiles in the data file's REGISTRATION order.
///
/// This is the argmax's tie-break, so it is ground truth rather than a listing.
pub const TILE_ORDER: [NauvisTile; 21] = [
    NauvisTile::Deepwater,
    NauvisTile::Water,
    NauvisTile::Grass1,
    NauvisTile::Grass2,
    NauvisTile::Grass3,
    NauvisTile::Grass4,
    NauvisTile::DryDirt,
    NauvisTile::Dirt1,
    NauvisTile::Dirt2,
    NauvisTile::Dirt3,
    NauvisTile::Dirt4,
    NauvisTile::Dirt5,
    NauvisTile::Dirt6,
    NauvisTile::Dirt7,
    NauvisTile::Sand1,
    NauvisTile::Sand2,
    NauvisTile::Sand3,
    NauvisTile::RedDesert0,
    NauvisTile::RedDesert1,
    NauvisTile::RedDesert2,
    NauvisTile::RedDesert3,
];

impl NauvisTile {
    /// The tile's prototype name, which is what the oracle fixture records.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Deepwater => "deepwater",
            Self::Water => "water",
            Self::Grass1 => "grass-1",
            Self::Grass2 => "grass-2",
            Self::Grass3 => "grass-3",
            Self::Grass4 => "grass-4",
            Self::DryDirt => "dry-dirt",
            Self::Dirt1 => "dirt-1",
            Self::Dirt2 => "dirt-2",
            Self::Dirt3 => "dirt-3",
            Self::Dirt4 => "dirt-4",
            Self::Dirt5 => "dirt-5",
            Self::Dirt6 => "dirt-6",
            Self::Dirt7 => "dirt-7",
            Self::Sand1 => "sand-1",
            Self::Sand2 => "sand-2",
            Self::Sand3 => "sand-3",
            Self::RedDesert0 => "red-desert-0",
            Self::RedDesert1 => "red-desert-1",
            Self::RedDesert2 => "red-desert-2",
            Self::RedDesert3 => "red-desert-3",
        }
    }

    /// The tile's effective layer (layer group plus offset), as the game
    /// reports it at runtime (`prototypes.tile[name].layer`), stored in
    /// `oracle-nauvis-real-surface.seed123456.json`. Tile correction compares
    /// nothing else; `nauvis_layers_match_the_game` checks all 21.
    ///
    /// Both water tiles sit at 67 (the `water` group), so correction never
    /// rewrites one into the other.
    #[must_use]
    pub fn layer(self) -> u16 {
        match self {
            Self::Deepwater | Self::Water => 67,
            Self::Grass1 => 170,
            Self::Grass2 => 172,
            Self::Grass3 => 173,
            Self::Grass4 => 174,
            Self::DryDirt => 162,
            Self::Dirt1 => 163,
            Self::Dirt2 => 164,
            Self::Dirt3 => 165,
            Self::Dirt4 => 166,
            Self::Dirt5 => 167,
            Self::Dirt6 => 168,
            Self::Dirt7 => 169,
            Self::Sand1 => 152,
            Self::Sand2 => 153,
            Self::Sand3 => 154,
            Self::RedDesert0 => 175,
            Self::RedDesert1 => 158,
            Self::RedDesert2 => 159,
            Self::RedDesert3 => 160,
        }
    }

    /// The tile's `map_color`, 0-255 verbatim from the data file.
    ///
    /// `sand-2` and `red-desert-3` share `[128, 93, 52]`, which is why a
    /// name-level fixture grades this layer and a rendered image cannot.
    #[must_use]
    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Deepwater => [38, 64, 73],
            Self::Water => [51, 83, 95],
            Self::Grass1 => [55, 53, 11],
            Self::Grass2 => [66, 57, 15],
            Self::Grass3 => [65, 52, 28],
            Self::Grass4 => [59, 40, 18],
            Self::DryDirt => [94, 66, 37],
            Self::Dirt1 => [141, 104, 60],
            Self::Dirt2 => [136, 96, 59],
            Self::Dirt3 => [133, 92, 53],
            Self::Dirt4 => [103, 72, 43],
            Self::Dirt5 => [91, 63, 38],
            Self::Dirt6 => [80, 55, 31],
            Self::Dirt7 => [80, 54, 28],
            Self::Sand1 => [138, 103, 58],
            Self::Sand2 => [128, 93, 52],
            Self::Sand3 => [115, 83, 47],
            Self::RedDesert0 => [103, 70, 32],
            Self::RedDesert1 => [116, 81, 39],
            Self::RedDesert2 => [116, 84, 43],
            Self::RedDesert3 => [128, 93, 52],
        }
    }
}

/// The field values the 21 probability expressions read, at one position.
///
/// `elevation` is `elevation_nauvis` - the cliff-carrying tree, not
/// `elevation_nauvis_no_cliff`, and not the 4-tile cliff channel. Wiring the
/// wrong one is issue #83's category error, and it is invisible to any bound.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NauvisTileFields {
    pub x: f64,
    pub y: f64,
    pub elevation: f64,
    pub aux: f64,
    pub moisture: f64,
    /// Whether `(x, y)` is a world TILE evaluated by chunk-grid map
    /// generation, so the noise layers take the grid path (#451). `x` and `y`
    /// must then be whole numbers.
    pub grid: bool,
}

impl NauvisTileFields {
    /// The position as an [`At`].
    #[must_use]
    pub fn at(&self) -> At {
        if self.grid {
            At::tile(self.x as i32, self.y as i32)
        } else {
            At::point(self.x, self.y)
        }
    }
}

/// The `noise_layer_noise` seed of each land tile, in [`TILE_ORDER`] from
/// `grass-1` on.
///
/// The seeds are 6-13, 19-22, 30-33 and 36-38 - not a contiguous range, because
/// they are the game's own global noise-layer ids and other prototypes hold the
/// gaps. Getting one wrong yields a plausible but wrong jitter, which is why
/// they are written out rather than generated from a range.
const LAND_LAYERS: [u32; LAND_COUNT] = [
    19, 20, 21, 22, // grass-1 to grass-4
    13, // dry-dirt
    6, 7, 8, 9, 10, 11, 12, // dirt-1 to dirt-7
    36, 37, 38, // sand-1 to sand-3
    30, 31, 32, 33, // red-desert-0 to red-desert-3
];

/// The two water tiles, which come first in [`TILE_ORDER`] and have no noise.
const WATER_COUNT: usize = 2;
const LAND_COUNT: usize = TILE_ORDER.len() - WATER_COUNT;

/// The nineteen `noise_layer_noise` generators the land tiles read, built once
/// per seed.
pub struct NauvisTileCatalog {
    /// In the order of [`LAND_LAYERS`].
    layers: [Prepared; LAND_COUNT],
}

impl NauvisTileCatalog {
    /// Build the nineteen noise layers for one map seed.
    #[must_use]
    pub fn new(seed0: u32) -> Self {
        Self {
            layers: LAND_LAYERS.map(|layer| noise_layer_noise(seed0, layer)),
        }
    }

    /// One land tile's score: its climate box plus its noise layer, one f32 add
    /// in the game (#521).
    fn land_score(&self, land: usize, climate: f64, at: At) -> f64 {
        f32r(climate + f64::from(self.layers[land].eval_at(at)))
    }

    /// All 21 probabilities at one position, in [`TILE_ORDER`].
    ///
    /// The whole vector rather than the winner, so a mis-transcribed formula
    /// can be caught by the field it belongs to rather than only when it
    /// happens to change an argmax.
    #[must_use]
    pub fn probabilities(&self, f: &NauvisTileFields) -> [f64; 21] {
        let at = f.at();
        let climate = land_climate(f);
        let water = water_scores(f);
        core::array::from_fn(|i| match i.checked_sub(WATER_COUNT) {
            None => water[i],
            Some(land) => self.land_score(land, climate[land], at),
        })
    }

    /// The tile the game would place here: the argmax over
    /// [`Self::probabilities`], ties keeping the first in [`TILE_ORDER`].
    ///
    /// `>` rather than `>=` is what "first wins" means, and it is not a style
    /// choice: two of these tiles share a colour and every land tile shares the
    /// same shape of climate box, so exact ties are reachable.
    ///
    /// [`argmax`] says what a NaN score does.
    ///
    /// It reads [`Self::contending_scores`], which has the same winner and a
    /// fraction of the noise.
    #[must_use]
    pub fn resolve(&self, f: &NauvisTileFields) -> NauvisTile {
        let best_index = argmax(&self.contending_scores(f));
        // A numeric hook cannot reach a DISCRETE output - measured in phase 3,
        // where a one-ULP nudge left the Fulgora tile test green. This is the
        // argmax's own control.
        TILE_ORDER[crate::poison::index_result(best_index, TILE_ORDER.len())]
    }

    /// [`Self::probabilities`], with `-inf` for a land tile that cannot win.
    ///
    /// The noise layers are nearly all of a land tile's cost and
    /// [`Prepared::bound`] limits what one can add. So a tile whose climate box
    /// plus that limit is still BELOW another tile's score has lost, and its
    /// layer is not read. Below and not equal: a tie goes by order, so a tile
    /// that could still tie is scored. The f32 rounding keeps the order of what
    /// it rounds, so the rounded limit is a limit on the rounded score.
    fn contending_scores(&self, f: &NauvisTileFields) -> [f64; 21] {
        let at = f.at();
        let climate = land_climate(f);
        let mut scores = [f64::NEG_INFINITY; 21];
        scores[..WATER_COUNT].copy_from_slice(&water_scores(f));

        // The tile with the best box first, so there is a score to beat.
        let mut first = 0;
        for (land, &c) in climate.iter().enumerate() {
            if c > climate[first] {
                first = land;
            }
        }
        let score = self.land_score(first, climate[first], at);
        scores[WATER_COUNT + first] = score;
        let mut best = max2(max2(scores[0], scores[1]), score);

        for (land, &c) in climate.iter().enumerate() {
            let limit = f32r(c + f64::from(self.layers[land].bound()));
            if land == first || limit < best {
                continue;
            }
            let score = self.land_score(land, c, at);
            scores[WATER_COUNT + land] = score;
            if score > best {
                best = score;
            }
        }
        scores
    }
}

/// The two water tiles' scores: `water_base` alone.
fn water_scores(f: &NauvisTileFields) -> [f64; WATER_COUNT] {
    [
        // water_base(-2, 200)
        water_base(f.elevation, -2.0, 200.0),
        // water_base(0, 100)
        water_base(f.elevation, 0.0, 100.0),
    ]
}

/// Each land tile's score without its noise layer, in the order of
/// [`LAND_LAYERS`]. The comments give the whole expression.
#[allow(clippy::too_many_lines)]
fn land_climate(f: &NauvisTileFields) -> [f64; LAND_COUNT] {
    let (a, m) = (f.aux, f.moisture);

    // expression_in_range_base(-10,0.7,11,11) + noise_layer_noise(19)
    let grass_1 = expression_in_range_base(a, m, -10.0, 0.7, 11.0, 11.0);
    // expression_in_range_base(0.45,0.45,11,0.8) + noise_layer_noise(20)
    let grass_2 = expression_in_range_base(a, m, 0.45, 0.45, 11.0, 0.8);
    // expression_in_range_base(-10,0.6,0.65,0.9) + noise_layer_noise(21)
    let grass_3 = expression_in_range_base(a, m, -10.0, 0.6, 0.65, 0.9);
    // expression_in_range_base(-10,0.5,0.55,0.7) + noise_layer_noise(22)
    let grass_4 = expression_in_range_base(a, m, -10.0, 0.5, 0.55, 0.7);

    // expression_in_range_base(0.45,-10,0.55,0.35) + noise_layer_noise(13)
    let dry_dirt = expression_in_range_base(a, m, 0.45, -10.0, 0.55, 0.35);

    // max(expression_in_range_base(-10,0.25,0.45,0.3),
    //     expression_in_range_base(0.4,-10,0.45,0.25)) + noise_layer_noise(6)
    let dirt_1 = max2(
        expression_in_range_base(a, m, -10.0, 0.25, 0.45, 0.3),
        expression_in_range_base(a, m, 0.4, -10.0, 0.45, 0.25),
    );
    // expression_in_range_base(-10,0.3,0.45,0.35) + noise_layer_noise(7)
    let dirt_2 = expression_in_range_base(a, m, -10.0, 0.3, 0.45, 0.35);
    // expression_in_range_base(-10,0.35,0.55,0.4) + noise_layer_noise(8)
    let dirt_3 = expression_in_range_base(a, m, -10.0, 0.35, 0.55, 0.4);
    // max(expression_in_range_base(0.55,-10,0.6,0.35),
    //     expression_in_range_base(0.6,0.3,11,0.35)) + noise_layer_noise(9)
    let dirt_4 = max2(
        expression_in_range_base(a, m, 0.55, -10.0, 0.6, 0.35),
        expression_in_range_base(a, m, 0.6, 0.3, 11.0, 0.35),
    );
    // expression_in_range_base(-10,0.4,0.55,0.45) + noise_layer_noise(10)
    let dirt_5 = expression_in_range_base(a, m, -10.0, 0.4, 0.55, 0.45);
    // expression_in_range_base(-10,0.45,0.55,0.5) + noise_layer_noise(11)
    let dirt_6 = expression_in_range_base(a, m, -10.0, 0.45, 0.55, 0.5);
    // expression_in_range_base(-10,0.5,0.55,0.55) + noise_layer_noise(12)
    let dirt_7 = expression_in_range_base(a, m, -10.0, 0.5, 0.55, 0.55);

    // max(expression_in_range_base(-10,-10,0.25,0.15),
    //     expression_in_range(5, inf, elevation, aux, -1.5, 0.5, 1.5, 1)) + noise_layer_noise(36)
    //
    // The one tile whose second term is NOT an (aux, moisture) box: it is an
    // unbounded coastal term over (elevation, aux), and its `inf` peak
    // maximum is what lets sand-1 beat a saturated climate box on a shore.
    let sand_1 = max2(
        expression_in_range_base(a, m, -10.0, -10.0, 0.25, 0.15),
        expression_in_range(
            5.0,
            f64::INFINITY,
            &[f.elevation, a],
            &[-1.5, 0.5],
            &[1.5, 1.0],
        ),
    );
    // max(expression_in_range_base(-10,0.15,0.3,0.2),
    //     expression_in_range_base(0.25,-10,0.3,0.15)) + noise_layer_noise(37)
    let sand_2 = max2(
        expression_in_range_base(a, m, -10.0, 0.15, 0.3, 0.2),
        expression_in_range_base(a, m, 0.25, -10.0, 0.3, 0.15),
    );
    // max(expression_in_range_base(-10,0.2,0.4,0.25),
    //     expression_in_range_base(0.3,-10,0.4,0.2)) + noise_layer_noise(38)
    let sand_3 = max2(
        expression_in_range_base(a, m, -10.0, 0.2, 0.4, 0.25),
        expression_in_range_base(a, m, 0.3, -10.0, 0.4, 0.2),
    );

    // expression_in_range_base(0.55,0.35,11,0.5) + noise_layer_noise(30)
    let red_desert_0 = expression_in_range_base(a, m, 0.55, 0.35, 11.0, 0.5);
    // max(expression_in_range_base(0.6,-10,0.7,0.3),
    //     expression_in_range_base(0.7,0.25,11,0.3)) + noise_layer_noise(31)
    let red_desert_1 = max2(
        expression_in_range_base(a, m, 0.6, -10.0, 0.7, 0.3),
        expression_in_range_base(a, m, 0.7, 0.25, 11.0, 0.3),
    );
    // max(expression_in_range_base(0.7,-10,0.8,0.25),
    //     expression_in_range_base(0.8,0.2,11,0.25)) + noise_layer_noise(32)
    let red_desert_2 = max2(
        expression_in_range_base(a, m, 0.7, -10.0, 0.8, 0.25),
        expression_in_range_base(a, m, 0.8, 0.2, 11.0, 0.25),
    );
    // expression_in_range_base(0.8,-10,11,0.2) + noise_layer_noise(33)
    let red_desert_3 = expression_in_range_base(a, m, 0.8, -10.0, 11.0, 0.2);

    [
        grass_1,
        grass_2,
        grass_3,
        grass_4,
        dry_dirt,
        dirt_1,
        dirt_2,
        dirt_3,
        dirt_4,
        dirt_5,
        dirt_6,
        dirt_7,
        sand_1,
        sand_2,
        sand_3,
        red_desert_0,
        red_desert_1,
        red_desert_2,
        red_desert_3,
    ]
}

/// The index of the largest score, the first one on a tie.
///
/// **A NaN loses, the first score included.** The game fills its best scores
/// with `-inf` before it reads any tile, then compares with a strict `>`
/// (`BasicTilesMapGenerationTask::generateBasicTiles`, 2.1.28 at `0x1d081a0`).
/// Starting at `p[0]` instead would let a NaN there beat every other tile
/// (#535). Measured on 2.1.28 with a mod that makes `deepwater`'s score NaN: the
/// game placed it on 0 of 262,144 tiles, against 144,570 without the mod.
///
/// No setting is known to put a NaN in any Nauvis score. [`water_base`] answers a
/// NaN elevation with `-inf`, nothing here multiplies that by a mask, and
/// `expression_in_range` drops a NaN climate value.
fn argmax(p: &[f64; 21]) -> usize {
    let mut best_index = 0usize;
    let mut best = f64::NEG_INFINITY;
    for (i, &v) in p.iter().enumerate() {
        if v > best {
            best = v;
            best_index = i;
        }
    }
    best_index
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names and colours must be a bijection onto the 21 variants, and the
    /// order must be the registration order. A duplicated arm in either `match`
    /// is a one-token slip that renders plausibly.
    #[test]
    fn the_catalog_is_twenty_one_distinct_tiles_in_registration_order() {
        assert_eq!(TILE_ORDER.len(), 21);

        let mut names: Vec<&str> = TILE_ORDER.iter().map(|t| t.name()).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "two tiles share a prototype name");

        // The two water tiles lead, because the data file registers them first
        // and the argmax's tie-break is that order.
        assert_eq!(TILE_ORDER[0].name(), "deepwater");
        assert_eq!(TILE_ORDER[1].name(), "water");
        assert_eq!(TILE_ORDER[20].name(), "red-desert-3");
    }

    /// Colours are NOT distinct, and that is the reason this layer is graded by
    /// name. Pinned so the collision is a recorded fact rather than a surprise.
    #[test]
    fn two_tiles_share_a_map_color_so_a_png_cannot_grade_this() {
        assert_eq!(NauvisTile::Sand2.color(), NauvisTile::RedDesert3.color());
        let mut colors: Vec<[u8; 3]> = TILE_ORDER.iter().map(|t| t.color()).collect();
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), 20, "expected exactly one colour collision");
    }

    /// Deep water excludes every land tile outright, so the argmax has to pick
    /// `deepwater` regardless of climate.
    #[test]
    fn deep_elevation_resolves_to_deepwater() {
        let catalog = NauvisTileCatalog::new(123_456);
        let f = NauvisTileFields {
            x: 0.0,
            y: 0.0,
            elevation: -50.0,
            aux: 0.5,
            moisture: 0.5,
            grid: false,
        };
        assert_eq!(catalog.resolve(&f), NauvisTile::Deepwater);

        // Between -2 and 0 only `water` survives: deepwater is excluded and the
        // land tiles are still far below water's influence of 100.
        let shallow = NauvisTileFields {
            elevation: -1.0,
            ..f
        };
        assert_eq!(catalog.resolve(&shallow), NauvisTile::Water);
    }

    /// A NaN loses the argmax wherever it sits, as it does in the game (#535).
    #[test]
    fn a_nan_score_loses_the_argmax_in_every_slot() {
        let mut p = [1.0; 21];
        p[20] = 2.0;
        for slot in 0..20 {
            let mut q = p;
            q[slot] = f64::NAN;
            assert_eq!(argmax(&q), 20, "a NaN in slot {slot} beat the best score");
        }
        p[20] = f64::NAN;
        assert_eq!(argmax(&p), 0, "the first of the tied rest");
    }

    /// No field value, NaN included, makes any of the 21 scores NaN. So the
    /// argmax's NaN rule is a guard on Nauvis, not something a setting reaches.
    #[test]
    fn no_field_value_makes_a_score_nan() {
        let catalog = NauvisTileCatalog::new(123_456);
        let values = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e39, -1e39, 0.5];
        let mut reached = 0;
        for elevation in values {
            for aux in values {
                for moisture in values {
                    let p = catalog.probabilities(&NauvisTileFields {
                        elevation,
                        aux,
                        moisture,
                        ..NauvisTileFields::default()
                    });
                    assert!(
                        p.iter().all(|v| !v.is_nan()),
                        "elevation {elevation} aux {aux} moisture {moisture}: {p:?}"
                    );
                    reached += usize::from(p[2] == f64::INFINITY);
                }
            }
        }
        // The control: with both climate values NaN, `grass-1` keeps its empty
        // minimum of +inf, so the odd values did reach the formulas.
        assert_eq!(reached, values.len());
    }

    /// Above sea level the water tiles are `-inf`, so a land tile must win.
    #[test]
    fn land_elevation_never_resolves_to_a_water_tile() {
        let catalog = NauvisTileCatalog::new(123_456);
        for aux in [0.0_f64, 0.25, 0.5, 0.75, 1.0] {
            for moisture in [0.0_f64, 0.25, 0.5, 0.75, 1.0] {
                let f = NauvisTileFields {
                    x: 17.0,
                    y: -23.0,
                    elevation: 10.0,
                    aux,
                    moisture,
                    grid: false,
                };
                let tile = catalog.resolve(&f);
                assert!(
                    tile != NauvisTile::Water && tile != NauvisTile::Deepwater,
                    "aux={aux} moisture={moisture} resolved to {}",
                    tile.name()
                );
            }
        }
    }

    /// The nineteen noise layers must be nineteen DIFFERENT generators. A
    /// copy-paste slip that builds two tiles on the same seed is invisible to
    /// the argmax most of the time, and this is the cheap way to catch it.
    #[test]
    fn the_nineteen_noise_layers_are_all_distinct() {
        let catalog = NauvisTileCatalog::new(123_456);
        let mut bits: Vec<u32> = catalog
            .layers
            .iter()
            .map(|l| l.eval(31.5, -17.25).to_bits())
            .collect();
        let count = bits.len();
        assert_eq!(count, 19);
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(count, bits.len(), "two noise layers share a seed");
    }

    /// The probability vector must be 21 long and in `TILE_ORDER`, so index `i`
    /// really is `TILE_ORDER[i]`'s probability. The water pair is the check that
    /// cannot be satisfied by accident: they are the only two entries with no
    /// noise term, so they are exactly `water_base` and nothing else.
    #[test]
    fn the_probability_vector_is_indexed_by_tile_order() {
        let catalog = NauvisTileCatalog::new(123_456);
        let f = NauvisTileFields {
            x: 3.0,
            y: 5.0,
            elevation: -3.0,
            aux: 0.5,
            moisture: 0.5,
            grid: false,
        };
        let p = catalog.probabilities(&f);
        assert_eq!(p.len(), TILE_ORDER.len());
        assert_eq!(p[0], water_base(f.elevation, -2.0, 200.0));
        assert_eq!(p[1], water_base(f.elevation, 0.0, 100.0));
    }

    /// Skipping a tile that cannot win must not change who wins.
    ///
    /// The climate sweep covers every box edge and the shore, where `sand-1`'s
    /// uncapped term is live, on both noise kernels. Every score that was read
    /// must be the full vector's, bit for bit, and every one that was not must
    /// be below the winner. The last assertion keeps the skip from being empty.
    #[test]
    fn a_skipped_land_tile_never_had_the_winning_score() {
        let catalog = NauvisTileCatalog::new(123_456);
        let (mut read, mut total) = (0usize, 0usize);
        for n in 0..60_000u32 {
            let step = |k: u32, m: u32| f64::from(n / k % m);
            let f = NauvisTileFields {
                x: f64::from(n % 211) - 105.0,
                y: f64::from(n % 199) - 99.0,
                elevation: [-3.0, -0.75, 0.25, 1.0, 9.0][(n % 5) as usize],
                aux: step(5, 41) / 40.0,
                moisture: step(205, 41) / 40.0,
                grid: n % 2 == 0,
            };
            let full = catalog.probabilities(&f);
            let scores = catalog.contending_scores(&f);
            let winner = argmax(&full);
            assert_eq!(argmax(&scores), winner, "{f:?}");
            for i in WATER_COUNT..21 {
                total += 1;
                if scores[i] == f64::NEG_INFINITY {
                    assert!(full[i] < full[winner], "{f:?}: skipped tile {i}");
                } else {
                    read += 1;
                    assert_eq!(scores[i].to_bits(), full[i].to_bits(), "{f:?}: tile {i}");
                }
            }
        }
        assert!(read * 2 < total, "read {read} of {total} noise layers");
    }

    /// An exact tie resolves to the EARLIER tile in [`TILE_ORDER`], and this is
    /// the test that sees `poison::index_result` rather than an inherited hook.
    ///
    /// The tie is real arithmetic, not a contrived pair of numbers.
    /// `water_base` gives `deepwater = 200 * min(-2 - e, 1)` and
    /// `water = 100 * min(0 - e, 1)`, which cross at `e = -2.5`: 200 * 0.5 and
    /// 100 * 1, both exactly 100. Every land tile is capped near 1 there, so
    /// the argmax really is between those two.
    ///
    /// **`poison::index_result` is the ONLY thing that can redden this, and
    /// that is measured.** Deleting that call and re-running under
    /// `--features poison` leaves this test green - and leaves the end-to-end
    /// fixture test green too, which is the surprising half: numeric poison
    /// applied to every field beneath the catalog does not move one of the 153
    /// tiles the game placed. The argmax absorbs it completely.
    #[test]
    fn an_exact_tie_resolves_to_the_earlier_tile_in_order() {
        let catalog = NauvisTileCatalog::new(123_456);
        let f = NauvisTileFields {
            x: 0.0,
            y: 0.0,
            elevation: -2.5,
            aux: 0.5,
            moisture: 0.5,
            grid: false,
        };
        let p = catalog.probabilities(&f);
        assert_eq!(p[0], p[1], "the tie this test rests on has moved");
        assert_eq!(p[0], 100.0);
        // Anti-vacuity: no land tile is anywhere near, so the argmax is
        // genuinely deciding between the tied pair.
        for (i, &v) in p.iter().enumerate().skip(2) {
            assert!(v < 100.0, "land tile {i} reached {v}, breaking the setup");
        }

        // deepwater is index 0 and water is index 1, so first wins.
        assert_eq!(catalog.resolve(&f), NauvisTile::Deepwater);
    }

    /// `sand-1`'s coastal term is the only uncapped one, and it must be able to
    /// exceed the 1.0 plateau every other range term is capped at. Without the
    /// `inf` peak maximum this tile would never win on a shore.
    #[test]
    fn sand_1s_coastal_term_is_uncapped() {
        // Deep inside the (elevation, aux) box: elevation 0, aux 0.75 is 0.25
        // from the aux edge, so 5 * 0.25 = 1.25 > 1.
        let coastal =
            expression_in_range(5.0, f64::INFINITY, &[0.0, 0.75], &[-1.5, 0.5], &[1.5, 1.0]);
        assert!(coastal > 1.0, "expected an uncapped plateau, got {coastal}");

        // And a capped climate box at the same depth cannot exceed 1.
        assert_eq!(
            expression_in_range_base(0.5, 0.5, -10.0, -10.0, 11.0, 11.0),
            1.0
        );
    }
}
