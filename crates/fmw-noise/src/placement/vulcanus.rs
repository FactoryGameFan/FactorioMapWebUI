//! Vulcanus's crater rings, chimneys, rocks, ores, trees and geysers, placed
//! as a REAL surface places them (#22 entry 1, #84): the game's own per-chunk
//! generator ([`super::generate`]), then the apply step.
//!
//! ## The stream, read from the game
//!
//! `oracle-vulcanus-real-surface-entities-default.seed123456.json` lists every
//! entity autoplacer a Vulcanus surface runs, read from the prototypes at
//! runtime. Sorted by (autoplace `order`, name), one random stream per chunk
//! serves the twelve groups of [`VULCANUS_GROUPS`], in that order. Every tile
//! but the two lavas is a candidate in every group, and spends one draw there
//! whatever its probability; every success of an off-grid prototype spends two
//! more.
//!
//! - **The rocks are two groups, not one.** `huge-volcanic-rock` and
//!   `huge-volcanic-rock-hot` share an `order`, and so do the two big ones. In
//!   each pair the tile lists split the ground between them (hot and cold), so
//!   the two never compete; and the huge pair rolls first, on its own draws. The
//!   older overlay rolled once per tile for all four.
//! - **No autoplacer names a control**, so no slider drops a group. A resource
//!   at size 0 has probability 0 and still spends its draws.
//!
//! ## Apply
//!
//! In queue order within a chunk, chunks in COLUMNS order (x outer), each
//! chunk's `cliff-vulcanus` cliffs first ([`LiveCliffs`]):
//!
//! - **A crater ring** ([`crater_segments`]) is one queued entity that becomes
//!   up to eight `crater-cliff` segments. Each is kept on its own draw (0.9)
//!   from a second stream seeded by the ring's position and the map seed, and
//!   then only if nothing stands in its oriented box. The ring appears if at
//!   least three segments are left (`CliffCraterPlacer`, 2.1.23).
//! - **Chimneys, rocks and trees** are dropped if their box meets a cliff, a
//!   crater segment, or another chimney, rock or tree.
//! - **Resources** collide only with each other. Each one also destroys the
//!   cliffs and crater segments it reaches. The game's data also lets them
//!   remove trees (`tree_removal_probability`), and that is left out: with it
//!   on or off, both captures replayed the same.
//! - **Demolishers are not modelled.** A real surface has them as soon as it
//!   is generated, and they crush some rocks and trees: 8 of 27,197 entities in
//!   the default capture, 42 of 38,634 in the moved one. With the territories
//!   switched off (`FMW_NO_DEMOLISHERS=1`) the game has every one of those.

use super::generate::{
    generate_chunk, Autoplacer, ChunkInputs, MapGenBox, Positioning, Queued, FIXED_ONE,
};
use super::nauvis::CliffApply;
use super::roll::{CHUNK, TILES_PER_CHUNK};
use crate::at::At;
use crate::cliffs::collision::{
    box_collide, box_tile_collides, get_aabb, FixedBox, RotationWord, NO_ROTATION,
};
use crate::cliffs::placement::TileCollision;
use crate::cliffs::standing::{LiveCliffs, QueuedCliff, StandingCliff};
use crate::eval::ctx::VulcanusResourceControls;
use crate::eval::math::{clamp, f32r, max2, min2, slider_rescale};
use crate::expressions::vulcanus_stack::VulcanusStack;
use crate::multioctave_noise::Prepared;
use crate::random_penalty::{random_penalty_batch, RandomPenaltyParams, RandomPenaltyPosition};
use crate::resources::vulcanus_catalog::{sulfuric_acid_geyser_probability, VulcanusResource};
use crate::resources::vulcanus_ore_roll::{ore_probability, VulcanusOreRoll};
use crate::rocks::catalog::ROCK_MAP_COLOR;
use crate::rocks::vulcanus_field::{rock_probabilities, vulcanus_decorative_knockout};
use crate::taus88::{seeded_state, taus88_next};
use crate::tiles::vulcanus_catalog::VulcanusTile;
use std::collections::BTreeMap;

pub const CRATER: usize = 0;
pub const CHIMNEY_TRUNCATED: usize = 1;
pub const CHIMNEY: usize = 2;
pub const CHIMNEY_FADED: usize = 3;
pub const CHIMNEY_COLD: usize = 4;
pub const CHIMNEY_SHORT: usize = 5;
pub const HUGE_ROCK: usize = 6;
pub const HUGE_ROCK_HOT: usize = 7;
pub const BIG_ROCK: usize = 8;
pub const BIG_ROCK_HOT: usize = 9;
pub const CALCITE: usize = 10;
pub const COAL: usize = 11;
pub const TUNGSTEN: usize = 12;
pub const TREE_FLAMING: usize = 13;
pub const TREE: usize = 14;
pub const GEYSER: usize = 15;
/// How many prototypes this module places.
pub const VULCANUS_ENTITY_COUNT: usize = 16;

/// The prototype names, by index: the generator's own sorted order.
pub const VULCANUS_ENTITY_NAMES: [&str; VULCANUS_ENTITY_COUNT] = [
    "crater-cliff",
    "vulcanus-chimney-truncated",
    "vulcanus-chimney",
    "vulcanus-chimney-faded",
    "vulcanus-chimney-cold",
    "vulcanus-chimney-short",
    "huge-volcanic-rock",
    "huge-volcanic-rock-hot",
    "big-volcanic-rock",
    "big-volcanic-rock-hot",
    "calcite",
    "coal",
    "tungsten-ore",
    "ashland-lichen-tree-flaming",
    "ashland-lichen-tree",
    "sulfuric-acid-geyser",
];

/// The groups in stream order, as prototype indices.
pub const VULCANUS_GROUPS: [&[usize]; 12] = [
    &[CRATER],
    &[CHIMNEY_TRUNCATED],
    &[CHIMNEY],
    &[CHIMNEY_FADED],
    &[CHIMNEY_COLD],
    &[CHIMNEY_SHORT],
    &[HUGE_ROCK, HUGE_ROCK_HOT],
    &[BIG_ROCK, BIG_ROCK_HOT],
    &[CALCITE, COAL, TUNGSTEN],
    &[TREE_FLAMING],
    &[TREE],
    &[GEYSER],
];

const fn off_grid(half_w: i64, half_h: i64) -> Autoplacer {
    Autoplacer {
        positioning: Positioning::OffGrid,
        map_gen_box: MapGenBox::centred(half_w, half_h),
    }
}

const fn resource(half: i64) -> Autoplacer {
    Autoplacer {
        positioning: Positioning::Resource,
        map_gen_box: MapGenBox::centred(half, half),
    }
}

const LICHEN_TREE: Autoplacer = Autoplacer {
    positioning: Positioning::OffGrid,
    map_gen_box: MapGenBox {
        left: -128,
        top: -153,
        right: 128,
        bottom: 102,
    },
};

/// Each prototype's positioning and box, in 1/256 tile, as the game reports
/// them. No Vulcanus prototype sets a map-gen box, so each one's collision box
/// is both.
pub const VULCANUS_AUTOPLACERS: [Autoplacer; VULCANUS_ENTITY_COUNT] = [
    off_grid(253, 125), // crater-cliff: 0.98828125 by 0.48828125
    off_grid(230, 179), // the truncated and short chimneys: 0.9 by 0.7
    off_grid(307, 307), // the three full chimneys: 1.2
    off_grid(307, 307),
    off_grid(307, 307),
    off_grid(230, 179),
    off_grid(384, 281), // the huge rocks: 1.5 by 1.1
    off_grid(384, 281),
    off_grid(192, 192), // the big rocks: 0.75
    off_grid(192, 192),
    resource(25), // the ores: 0.1
    resource(25),
    resource(25),
    LICHEN_TREE,
    LICHEN_TREE,
    resource(358), // the geyser: 1.4
];

/// Whether a prototype is one of the four resources, which collide only with
/// each other (the `resource` layer).
#[must_use]
pub const fn is_resource(proto: usize) -> bool {
    matches!(proto, CALCITE | COAL | TUNGSTEN | GEYSER)
}

/// Whether the tile is one of the four hot ones, the tile list of
/// `huge-volcanic-rock-hot` and `big-volcanic-rock-hot`. The cold rocks' list
/// is every other tile but the two lavas.
#[must_use]
pub const fn is_hot(tile: VulcanusTile) -> bool {
    matches!(
        tile,
        VulcanusTile::VolcanicCracksHot
            | VulcanusTile::VolcanicCracksWarm
            | VulcanusTile::VolcanicSmoothStoneWarm
            | VulcanusTile::VolcanicFoldsWarm
    )
}

/// Whether the tile's collision mask blocks an autoplacer: both lavas share a
/// layer with every one of the sixteen, and no other tile does. Asked of the
/// entities' own masks and lists, not of the cliff gate, which is a separate
/// rule that happens to agree (#369, `placement::vulcanus_tile_gates`).
#[must_use]
pub const fn blocks_entities(tile: VulcanusTile) -> bool {
    matches!(tile, VulcanusTile::Lava | VulcanusTile::LavaHot)
}

/// Whether `tile` lets `proto` compete there: not lava, and in its tile list
/// if it has one (the four rocks).
#[must_use]
pub const fn tile_allows(proto: usize, tile: VulcanusTile) -> bool {
    if blocks_entities(tile) {
        return false;
    }
    match proto {
        HUGE_ROCK | BIG_ROCK => !is_hot(tile),
        HUGE_ROCK_HOT | BIG_ROCK_HOT => is_hot(tile),
        _ => true,
    }
}

/// What the sixteen probabilities read at one tile, as the f32 values the
/// game's noise registers hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileInputs {
    aux: f32,
    moisture: f32,
    mountains: f32,
    ashlands: f32,
    basalts: f32,
    rock_noise: f32,
    patchy: f32,
    sulfur_region: f32,
    calcite: f32,
    coal: f32,
    tungsten: f32,
}

impl TileInputs {
    /// The tile the argmax picks at `at`, and the inputs, from one evaluation.
    #[must_use]
    pub fn with_tile(stack: &VulcanusStack<'_>, at: At) -> (VulcanusTile, Self) {
        let (t, r) = stack.tile_and_resource_fields_at(at);
        #[allow(clippy::cast_possible_truncation)]
        let inputs = Self {
            aux: t.aux as f32,
            moisture: t.moisture as f32,
            mountains: t.mountains_biome as f32,
            ashlands: t.ashlands_biome as f32,
            basalts: t.basalts_biome as f32,
            rock_noise: t.rock_noise as f32,
            patchy: r.sulfuric_acid_region_patchy as f32,
            sulfur_region: r.sulfuric_acid_region as f32,
            calcite: r.calcite_region as f32,
            coal: r.coal_region as f32,
            tungsten: r.tungsten_region as f32,
        };
        (crate::tiles::vulcanus_catalog::resolve_tile(&t), inputs)
    }
}

/// The [`TileInputs`] of a rectangle of chunks, as a correction pass resolves
/// its tiles (`tiles::vulcanus_correction::corrected_tiles_keeping`), so the
/// generator does not evaluate the biome and resource layers again.
pub struct KeptInputs {
    cx0: i32,
    cy0: i32,
    chunks_wide: i32,
    chunks_high: i32,
    inputs: Vec<Option<TileInputs>>,
}

impl KeptInputs {
    /// Room for chunks `cx0..=cx1` by `cy0..=cy1`.
    #[must_use]
    pub fn new((cx0, cx1): (i32, i32), (cy0, cy1): (i32, i32)) -> Self {
        let (chunks_wide, chunks_high) = (cx1 - cx0 + 1, cy1 - cy0 + 1);
        Self {
            cx0,
            cy0,
            chunks_wide,
            chunks_high,
            #[allow(clippy::cast_sign_loss)]
            inputs: vec![None; (chunks_wide * chunks_high * 1024) as usize],
        }
    }

    fn slot(&self, x: i32, y: i32) -> Option<usize> {
        let (i, j) = (x - self.cx0 * 32, y - self.cy0 * 32);
        #[allow(clippy::cast_sign_loss)]
        ((0..self.chunks_wide * 32).contains(&i) && (0..self.chunks_high * 32).contains(&j))
            .then(|| (j * self.chunks_wide * 32 + i) as usize)
    }

    /// Keep one tile's inputs, if it is inside the rectangle.
    pub fn put(&mut self, x: i32, y: i32, inputs: TileInputs) {
        if let Some(k) = self.slot(x, y) {
            self.inputs[k] = Some(inputs);
        }
    }

    /// The inputs at tile `(x, y)`, if the pass resolved it.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> Option<TileInputs> {
        self.slot(x, y).and_then(|k| self.inputs[k])
    }
}

/// `place_every_n{x_spacing = n, y_spacing = n, x_offset = 0, y_offset = 0}`
/// (`core/prototypes/noise-functions.lua`), as 1 or 0: a sparse skewed grid.
fn place_every_n(n: f64, x: f64, y: f64) -> f64 {
    let modulo = |a: f64| {
        let r = f32r(a % n);
        if r < 0.0 {
            f32r(r + n)
        } else {
            r
        }
    };
    let a = f32r(f32r(x + f32r(y * f32r(0.93819))) / f32r(1.41983));
    let b = f32r(f32r(f32r(x / f32r(4.187_583_9)) - y) * f32r(0.913_853_883));
    f64::from(u8::from(modulo(a) <= 1.0 && modulo(b) <= 1.0))
}

/// The noise expressions of the sixteen autoplacers for one surface.
pub struct VulcanusEntityFields<'a, 'b> {
    stack: &'a VulcanusStack<'b>,
    knockout: Prepared,
    controls: VulcanusResourceControls,
    kept: Option<&'a KeptInputs>,
}

impl<'a, 'b> VulcanusEntityFields<'a, 'b> {
    #[must_use]
    pub fn new(
        stack: &'a VulcanusStack<'b>,
        seed0: u32,
        controls: VulcanusResourceControls,
        kept: Option<&'a KeptInputs>,
    ) -> Self {
        Self {
            stack,
            knockout: vulcanus_decorative_knockout(seed0),
            controls,
            kept,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn inputs(&self, tx: i64, ty: i64) -> TileInputs {
        self.kept
            .and_then(|k| k.get(tx as i32, ty as i32))
            .unwrap_or_else(|| TileInputs::with_tile(self.stack, At::tile(tx as i32, ty as i32)).1)
    }

    /// The sixteen probabilities at tile `(tx, ty)`, whose
    /// `random_penalty_between(0, 1, 1)` is `rp01` and
    /// `random_penalty_between(0.9, 1, 1)` is `rp09`. One f32 operation per
    /// step, in the Lua's order (#521).
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn probabilities(
        &self,
        tx: i64,
        ty: i64,
        rp01: f64,
        rp09: f64,
    ) -> [f64; VULCANUS_ENTITY_COUNT] {
        self.probabilities_of(
            &self.inputs(tx, ty),
            At::tile(tx as i32, ty as i32),
            rp01,
            rp09,
        )
    }

    /// [`Self::probabilities`] from inputs already evaluated at `at`.
    fn probabilities_of(
        &self,
        t: &TileInputs,
        at: At,
        rp01: f64,
        rp09: f64,
    ) -> [f64; VULCANUS_ENTITY_COUNT] {
        let knockout = f64::from(self.knockout.eval_at(at));
        let (aux, moisture) = (f64::from(t.aux), f64::from(t.moisture));
        let noise = f64::from(t.rock_noise);
        let ashlands = f64::from(t.ashlands);
        let patchy = f64::from(t.patchy);
        let half_knockout = f32r(0.5 * knockout);

        let place = place_every_n(21.0, at.x(), at.y());
        let crater = if place == 0.0 {
            0.0
        } else {
            let sum = f32r(f32r(noise + f32r(0.5 * aux)) - f32r(0.5 * moisture));
            let biome = f32r(1.0 - max2(f64::from(t.basalts), ashlands));
            f32r(f32r(0.5 * sum) * biome)
        };

        let dry = f32r(f32r(1.2) * min2(aux, f32r(1.0 - moisture)));
        // `2 * (biome - 0.5) - offset + 1.2 * min(..) + rock_noise - 0.5 * knockout`
        let chimney = |biome: f32, offset: f64| {
            let b = f32r(2.0 * f32r(f64::from(biome) - 0.5));
            f32r(f32r(f32r(f32r(b - f32r(offset)) + dry) + noise) - half_knockout)
        };
        let main = chimney(t.mountains, 2.3);
        let truncated = max2(
            min2(f32r(0.05), chimney(t.mountains, 2.1)),
            min2(f32r(0.05), chimney(t.ashlands, 2.3)),
        );
        let when = |yes: bool| f64::from(u8::from(yes));
        let sulfuric = f32r(
            -rp01
                + f32r(
                    f32r(10.0 * min2(f32r(0.2), clamp(main, f32r(0.017), f32r(0.05))))
                        * when(patchy > 0.0),
                ),
        );
        let gated = |yes: bool| f32r(-rp01 + f32r(7.0 * min2(f32r(0.2), f32r(main * when(yes)))));
        let faded = gated(patchy < f32r(0.3));
        let cold = gated(patchy < f32r(0.01));

        let (huge, big) = rock_probabilities(aux, moisture, ashlands, noise, knockout);

        let wet = f32r(f32r(-1.5 + f32r(1.5 * moisture)) + f32r(0.5 * when(moisture > f32r(0.9))));
        let tree = min2(
            f32r(10.0 * f32r(ashlands - f32r(0.9))),
            f32r(f32r(wet - f32r(0.5 * aux)) + half_knockout),
        );

        let ore = |size: f64, region: f32| {
            if size > 0.0 {
                ore_probability(f64::from(region), rp09)
            } else {
                0.0
            }
        };
        let c = &self.controls;
        [
            crater,
            truncated,
            sulfuric,
            faded,
            cold,
            f32r(faded / 2.0),
            huge,
            huge,
            big,
            big,
            ore(c.calcite.size, t.calcite),
            ore(c.vulcanus_coal.size, t.coal),
            ore(c.tungsten_ore.size, t.tungsten),
            f32r(tree / 16.0),
            tree,
            if c.sulfuric_acid_geyser.size > 0.0 {
                sulfuric_acid_geyser_probability(patchy)
            } else {
                0.0
            },
        ]
    }

    /// The sixteen at `(x, y)` through the point kernel, which is what
    /// `calculate_tile_properties` runs, with both penalties at 1. Tests only.
    #[cfg(test)]
    pub(crate) fn probabilities_at_point(&self, x: f64, y: f64) -> [f64; VULCANUS_ENTITY_COUNT] {
        let at = At::point(x, y);
        self.probabilities_of(&TileInputs::with_tile(self.stack, at).1, at, 1.0, 1.0)
    }

    /// A resource's richness at richness slider 1 (the preview has no other):
    /// the ores' tie-break, and the amount the generator truncates.
    #[allow(clippy::cast_precision_loss)]
    fn richness(&self, proto: usize, tx: i64, ty: i64, rp09: f64) -> f64 {
        let t = self.inputs(tx, ty);
        let c = &self.controls;
        let (region, scale, size) = match proto {
            CALCITE => (t.calcite, 24_000.0, c.calcite.size),
            COAL => (t.coal, 18_000.0, c.vulcanus_coal.size),
            TUNGSTEN => (t.tungsten, 10_000.0, c.tungsten_ore.size),
            // `(region > 0) * random_penalty * 80000 * 40 * ..`: at least
            // thousands wherever the region is above 0.
            GEYSER => return f64::from(u8::from(t.sulfur_region > 0.0)) * 1000.0,
            _ => return 0.0,
        };
        let circle = self.stack.starting_circle(tx as f64, ty as f64);
        // `lerp(1, 0.06, clamp(0.5 + starting_circle, 0, 1))`.
        let k = clamp(f32r(0.5 + circle), 0.0, 1.0);
        let start = f32r(1.0 + f32r(k * f32r(f32r(0.06) - 1.0)));
        let v = f32r(f32r(f32r(f64::from(region) * rp09) * scale) * start);
        f32r(v / f64::from(slider_rescale(size, 2.0)))
    }
}

/// `random_penalty_between(0, 1, 1)` over one chunk's batch.
fn chunk_unit_penalties(cx: i64, cy: i64) -> Vec<f64> {
    #[allow(clippy::cast_precision_loss)]
    let positions: Vec<RandomPenaltyPosition> = (0..1024_i64)
        .map(|i| RandomPenaltyPosition {
            x: (cx * CHUNK + i % CHUNK) as f64,
            y: (cy * CHUNK + i / CHUNK) as f64,
        })
        .collect();
    random_penalty_batch(
        &positions,
        &[1.0; TILES_PER_CHUNK],
        &RandomPenaltyParams {
            seed: 1.0,
            amplitude: 1.0,
        },
    )
}

/// The tiles the generator reads, by world tile; `None` past the area the
/// caller corrected, which blocks every prototype.
pub type VulcanusTiles<'a> = &'a dyn Fn(i64, i64) -> Option<VulcanusTile>;

/// One chunk's generator inputs.
struct VulcanusChunkInputs<'a, 'b, 'c> {
    fields: &'a VulcanusEntityFields<'b, 'c>,
    tiles: VulcanusTiles<'a>,
    ore_roll: &'a VulcanusOreRoll,
    x0: i64,
    y0: i64,
    unit: Vec<f64>,
    probabilities: Vec<Option<[f64; VULCANUS_ENTITY_COUNT]>>,
}

impl ChunkInputs for VulcanusChunkInputs<'_, '_, '_> {
    fn candidate(&mut self, proto: usize, tx: i64, ty: i64) -> bool {
        (self.tiles)(tx, ty).is_some_and(|t| tile_allows(proto, t))
    }

    fn probability(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let i = ((ty - self.y0) * CHUNK + (tx - self.x0)) as usize;
        let (fields, unit, roll) = (self.fields, self.unit[i], self.ore_roll);
        self.probabilities[i]
            .get_or_insert_with(|| fields.probabilities(tx, ty, unit, roll.penalty(tx, ty)))[proto]
    }

    /// The amount is the richness truncated, and an amount of 0 places nothing.
    fn richness_positive(&mut self, proto: usize, tx: i64, ty: i64) -> bool {
        self.richness(proto, tx, ty) >= 1.0
    }

    fn richness(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        if is_resource(proto) {
            self.fields
                .richness(proto, tx, ty, self.ore_roll.penalty(tx, ty))
        } else {
            0.0
        }
    }

    fn tile_blocks(&mut self, _proto: usize, tx: i64, ty: i64) -> bool {
        (self.tiles)(tx, ty).is_none_or(blocks_entities)
    }
}

/// Each chunk's queue, in the order given.
#[must_use]
pub fn queue_chunks(
    fields: &VulcanusEntityFields<'_, '_>,
    tiles: VulcanusTiles<'_>,
    chunks: &[(i64, i64)],
) -> Vec<Vec<Queued>> {
    let ore_roll = VulcanusOreRoll::new();
    chunks
        .iter()
        .map(|&(cx, cy)| {
            let mut inputs = VulcanusChunkInputs {
                fields,
                tiles,
                ore_roll: &ore_roll,
                x0: cx * CHUNK,
                y0: cy * CHUNK,
                unit: chunk_unit_penalties(cx, cy),
                probabilities: vec![None; TILES_PER_CHUNK],
            };
            generate_chunk(cx, cy, &VULCANUS_GROUPS, &VULCANUS_AUTOPLACERS, &mut inputs)
        })
        .collect()
}

/// One of a crater ring's eight places for a segment: the `cliff_orientation`
/// it stands with, its offset from the ring's centre, and its collision box
/// and that box's rotation word. In 1/256 tile, as the running game held them
/// (`oracle-vulcanus-wouldcollide`, the `crater-cliff` calls).
struct CraterPlace {
    orientation: u8,
    offset: (i64, i64),
    bounds: [i64; 4],
    rotation: RotationWord,
}

const fn crater_place(
    orientation: u8,
    offset: (i64, i64),
    bounds: [i64; 4],
    rotation: RotationWord,
) -> CraterPlace {
    CraterPlace {
        orientation,
        offset,
        bounds,
        rotation,
    }
}

/// The eight, in the order the game draws for them: clockwise from the top.
const CRATER_PLACES: [CraterPlace; 8] = [
    crater_place(0, (0, -1267), [-1410, -573, 1410, 322], [0, 32769]),
    crater_place(8, (1267, -896), [-1157, -640, 1285, 512], [18918, 38782]),
    crater_place(1, (1792, 0), [-1022, -625, 971, 782], [32767, 0]),
    crater_place(9, (1267, 895), [-1159, -601, 1108, 550], [18918, 26754]),
    crater_place(2, (0, 1267), [-1410, -573, 1410, 322], [0, 32767]),
    crater_place(10, (-1267, 895), [-1221, -576, 1221, 576], [46618, 26754]),
    crater_place(3, (-1792, 0), [-971, -910, 1022, 497], [32769, 0]),
    crater_place(11, (-1267, -896), [-1157, -640, 1285, 512], [46618, 38782]),
];

/// `segment_probability` and `minimum_segments_to_place`
/// (`create_crater_placement_specification`).
const SEGMENT_PROBABILITY: f64 = 0.9f32 as f64;
const MINIMUM_SEGMENTS: usize = 3;

/// One `crater-cliff` segment on the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CraterSegment {
    /// Its position, in 1/256 tile.
    pub x: i64,
    pub y: i64,
    pub orientation: u8,
    bounds: FixedBox,
    rotation: RotationWord,
    aabb: FixedBox,
}

impl CraterSegment {
    fn new(place: &CraterPlace, x: i64, y: i64) -> Self {
        let b = place.bounds;
        #[allow(clippy::cast_possible_truncation)]
        let bounds = [
            (x + b[0]) as i32,
            (y + b[1]) as i32,
            (x + b[2]) as i32,
            (y + b[3]) as i32,
        ];
        Self {
            x,
            y,
            orientation: place.orientation,
            bounds,
            rotation: place.rotation,
            aabb: get_aabb(&bounds, place.rotation),
        }
    }

    fn meets(&self, other: &FixedBox, rotation: RotationWord) -> bool {
        box_collide(&self.bounds, self.rotation, other, rotation)
    }

    /// The tiles a map paints for it: those under its box's AABB, as a cliff's
    /// (`StandingCliff::footprint`). Returns (x0, x1, y0, y1), inclusive.
    #[must_use]
    pub fn footprint(&self) -> (i64, i64, i64, i64) {
        let a = self.aabb.map(i64::from);
        (
            a[0].div_euclid(FIXED_ONE),
            (a[2] - 1).div_euclid(FIXED_ONE),
            a[1].div_euclid(FIXED_ONE),
            (a[3] - 1).div_euclid(FIXED_ONE),
        )
    }
}

/// The segments of the ring centred at `(x, y)` (1/256 tile) that pass their
/// own draw, before any is tested for collision. `seed0` is the surface's map
/// seed.
fn crater_segments(seed0: u32, x: i64, y: i64) -> Vec<CraterSegment> {
    let h = y
        .wrapping_mul(0x36e9_98b7)
        .wrapping_add(x.wrapping_mul(0x430a_5d83));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let word = (h as u32) ^ seed0 ^ ((h >> 19) as u32);
    let mut state = seeded_state(word.max(0x155));
    CRATER_PLACES
        .iter()
        .filter(|_| {
            SEGMENT_PROBABILITY > f64::from(taus88_next(&mut state)) * 2.328_306_436_538_696_3e-10
        })
        .map(|p| CraterSegment::new(p, x + p.offset.0, y + p.offset.1))
        .collect()
}

/// One placed entity that is not a crater segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VulcanusPlaced {
    pub proto: usize,
    /// Its position, in 1/256 tile.
    pub x: i64,
    pub y: i64,
}

impl VulcanusPlaced {
    fn bounds(&self) -> [i64; 4] {
        Queued {
            proto: self.proto,
            x: self.x,
            y: self.y,
        }
        .bounds(&VULCANUS_AUTOPLACERS)
    }

    /// The colour a map paints a rock or a resource in. (The chimneys share
    /// the rocks' `map_color`; no view draws them or the trees yet.)
    #[must_use]
    pub const fn map_color(&self) -> [u8; 3] {
        match self.proto {
            CALCITE => VulcanusResource::Calcite.map_color(),
            COAL => VulcanusResource::Coal.map_color(),
            TUNGSTEN => VulcanusResource::TungstenOre.map_color(),
            GEYSER => VulcanusResource::SulfuricAcidGeyser.map_color(),
            _ => ROCK_MAP_COLOR,
        }
    }

    /// Whether it is one of the four rocks.
    #[must_use]
    pub const fn is_rock(&self) -> bool {
        matches!(self.proto, HUGE_ROCK..=BIG_ROCK_HOT)
    }

    /// Whether it is one of the four resources.
    #[must_use]
    pub const fn is_resource(&self) -> bool {
        is_resource(self.proto)
    }

    /// The tiles a map paints for it, `(x0, x1, y0, y1)` inclusive:
    /// `floor(left)` to `ceil(right) - 1` of its collision box on each axis,
    /// the rule every planet's entities use.
    #[must_use]
    pub fn footprint(&self) -> (i64, i64, i64, i64) {
        let [left, top, right, bottom] = self.bounds();
        (
            left.div_euclid(FIXED_ONE),
            (right - 1).div_euclid(FIXED_ONE),
            top.div_euclid(FIXED_ONE),
            (bottom - 1).div_euclid(FIXED_ONE),
        )
    }
}

/// How many chunks past the window a render generates and applies: an entity
/// or cliff of the next chunk can block one of the window's, and no box
/// reaches further than a crater ring's 8 tiles.
pub const VULCANUS_ENTITY_RING_CHUNKS: i64 = 1;

/// How far any chimney's, rock's or tree's box reaches from its position, and
/// any resource's, in 1/256 tile.
const MAX_REACH: i64 = 384;

/// Levers on the apply step. [`VulcanusApply::GAME`] is a real surface; every
/// other value is a control the tests use to show a rule matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VulcanusApply {
    pub cliffs: CliffApply,
    /// Place the crater rings.
    pub craters: bool,
    /// The resources destroy the crater segments they reach.
    pub crater_removal: bool,
}

impl VulcanusApply {
    pub const GAME: Self = Self {
        cliffs: CliffApply::GAME,
        craters: true,
        crater_removal: true,
    };
}

/// Everything standing once every chunk is applied.
pub struct VulcanusSurface {
    pub placed: Vec<VulcanusPlaced>,
    pub craters: Vec<CraterSegment>,
    pub cliffs: Vec<StandingCliff>,
}

type Buckets = BTreeMap<(i64, i64), Vec<usize>>;

/// The surface the apply step tests against.
struct Applying<'a> {
    seed0: u32,
    tiles: VulcanusTiles<'a>,
    rules: VulcanusApply,
    cliffs: Option<LiveCliffs>,
    craters: Vec<CraterSegment>,
    placed: Vec<VulcanusPlaced>,
    objects: Buckets,
    resources: Buckets,
}

/// The tiles a crater segment may not stand on. An unknown tile blocks.
struct Lava<'a>(VulcanusTiles<'a>);

impl TileCollision for Lava<'_> {
    fn collides(&self, x: i64, y: i64) -> bool {
        (self.0)(x, y).is_none_or(blocks_entities)
    }
}

fn fixed(b: [i64; 4]) -> FixedBox {
    #[allow(clippy::cast_possible_truncation)]
    b.map(|v| v as i32)
}

impl Applying<'_> {
    /// The entities of `buckets` whose position is close enough for their box
    /// to touch `b`.
    fn near<'s>(&'s self, buckets: &'s Buckets, b: [i64; 4]) -> impl Iterator<Item = usize> + 's {
        let lo = |v: i64| (v - MAX_REACH).div_euclid(FIXED_ONE);
        let hi = |v: i64| (v + MAX_REACH).div_euclid(FIXED_ONE);
        (lo(b[0])..=hi(b[2]))
            .flat_map(move |x| buckets.range((x, lo(b[1]))..=(x, hi(b[3]))))
            .flat_map(|(_, list)| list.iter().copied())
    }

    /// Whether a standing entity of `buckets` touches `b`.
    fn touches(&self, buckets: &Buckets, b: [i64; 4]) -> bool {
        self.near(buckets, b).any(|k| {
            let o = self.placed[k].bounds();
            b[0] <= o[2] && o[0] <= b[2] && b[1] <= o[3] && o[1] <= b[3]
        })
    }

    /// Whether a crater segment, chimney, rock or tree meets an oriented box.
    fn object_meets(&self, b: &FixedBox, rotation: RotationWord) -> bool {
        // One tile more: the AABB truncates the rotated corners.
        let a = get_aabb(b, rotation).map(i64::from);
        let wide = [a[0] - 256, a[1] - 256, a[2] + 256, a[3] + 256];
        self.craters.iter().any(|c| c.meets(b, rotation))
            || self
                .near(&self.objects, wide)
                .any(|k| box_collide(b, rotation, &fixed(self.placed[k].bounds()), NO_ROTATION))
    }

    /// `applyCliffs` for `chunk`.
    fn start_chunk(&mut self, chunk: (i64, i64)) {
        if let Some(mut cliffs) = self.cliffs.take() {
            cliffs.apply_chunk(chunk, &mut |b, rot| self.object_meets(b, rot));
            self.cliffs = Some(cliffs);
        }
    }

    fn place_crater(&mut self, x: i64, y: i64) {
        // Every segment is tested before any is created.
        let kept: Vec<CraterSegment> = crater_segments(self.seed0, x, y)
            .into_iter()
            .filter(|s| {
                !box_tile_collides(&s.bounds, s.rotation, &s.aabb, &Lava(self.tiles))
                    && !self.object_meets(&s.bounds, s.rotation)
                    && !self
                        .cliffs
                        .as_ref()
                        .is_some_and(|c| c.meets_oriented(&s.bounds, s.rotation))
            })
            .collect();
        if kept.len() >= MINIMUM_SEGMENTS {
            self.craters.extend(kept);
        }
    }

    fn apply(&mut self, q: &Queued) {
        if q.proto == CRATER {
            if self.rules.craters {
                self.place_crater(q.x, q.y);
            }
            return;
        }
        let entity = VulcanusPlaced {
            proto: q.proto,
            x: q.x,
            y: q.y,
        };
        let b = entity.bounds();
        let resource = entity.is_resource();
        let blocked = if resource {
            self.touches(&self.resources, b)
        } else {
            self.touches(&self.objects, b)
                || self.cliffs.as_ref().is_some_and(|c| c.meets(b))
                || self.craters.iter().any(|c| c.meets(&fixed(b), NO_ROTATION))
        };
        if blocked {
            return;
        }
        let buckets = if resource {
            &mut self.resources
        } else {
            &mut self.objects
        };
        buckets
            .entry((q.x.div_euclid(FIXED_ONE), q.y.div_euclid(FIXED_ONE)))
            .or_default()
            .push(self.placed.len());
        self.placed.push(entity);
        if resource {
            self.resource_setup(b);
        }
    }

    /// `ResourceEntity::postSetup`: what a new resource destroys, over its box
    /// widened outward to whole tiles.
    fn resource_setup(&mut self, b: [i64; 4]) {
        let down = |v: i64| v.div_euclid(FIXED_ONE) * FIXED_ONE;
        let up = |v: i64| (v + FIXED_ONE - 1).div_euclid(FIXED_ONE) * FIXED_ONE;
        let wide = [down(b[0]), down(b[1]), up(b[2]), up(b[3])];
        if self.rules.crater_removal {
            self.craters.retain(|c| !c.meets(&fixed(wide), NO_ROTATION));
        }
        if let Some(mut cliffs) = self.cliffs.take() {
            cliffs.remove_reached(b, &mut |cb, rot| self.object_meets(cb, rot));
            self.cliffs = Some(cliffs);
        }
    }
}

/// Apply `queues` (`queues[i]` is chunk `chunks[i]`'s) with `cliffs`, as a real
/// surface does.
#[must_use]
pub fn apply_chunks(
    queues: &[Vec<Queued>],
    chunks: &[(i64, i64)],
    cliffs: &[QueuedCliff],
    tiles: VulcanusTiles<'_>,
    seed0: u32,
    rules: VulcanusApply,
) -> VulcanusSurface {
    let mut surface = Applying {
        seed0,
        tiles,
        rules,
        cliffs: Some(LiveCliffs::new(cliffs, rules.cliffs)),
        craters: Vec::new(),
        placed: Vec::new(),
        objects: BTreeMap::new(),
        resources: BTreeMap::new(),
    };
    for (queue, &chunk) in queues.iter().zip(chunks) {
        surface.start_chunk(chunk);
        for q in queue {
            surface.apply(q);
        }
    }
    VulcanusSurface {
        placed: surface.placed,
        craters: surface.craters,
        cliffs: surface
            .cliffs
            .map_or_else(Vec::new, LiveCliffs::into_standing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_json::load;

    /// The eight segments' boxes and rotations against the game's own
    /// `wouldCollide` calls, where it was testing crater segments.
    #[test]
    fn the_crater_places_are_the_boxes_the_game_tested() {
        let f = load("test/fixtures/oracle-vulcanus-wouldcollide.seed123456.json");
        let mut calls = 0;
        for case in f.get("cases").as_array() {
            for c in case.get("calls").as_array() {
                if c.get("prototype").as_str() != "crater-cliff" {
                    continue;
                }
                calls += 1;
                #[allow(clippy::cast_possible_truncation)]
                let ints = |key: &str| {
                    c.get(key)
                        .as_f64_array()
                        .iter()
                        .map(|&v| v as i32)
                        .collect::<Vec<_>>()
                };
                let at = |key: &str| (c.get(key).as_f64() * 256.0) as i64;
                let orientation = c.get("orientation").as_f64();
                let place = CRATER_PLACES
                    .iter()
                    .find(|p| f64::from(p.orientation) == orientation)
                    .expect("one of the eight");
                let ours = CraterSegment::new(place, at("x"), at("y"));
                assert_eq!(ints("box"), ours.bounds, "orientation {orientation}");
                assert_eq!(ints("rotation"), place.rotation.map(i32::from));
                assert_eq!(ints("aabb"), ours.aabb, "orientation {orientation}");
            }
        }
        assert_eq!(calls, 69);
    }

    /// `place_every_n` keeps a sparse grid on both sides of zero.
    #[test]
    fn a_crater_ring_can_start_only_on_a_sparse_grid() {
        let on = |x0: i32| {
            (0..200)
                .flat_map(|j| (0..200).map(move |i| (x0 + i, x0 + j)))
                .filter(|&(x, y)| place_every_n(21.0, f64::from(x), f64::from(y)) > 0.0)
                .count()
        };
        assert_eq!((on(0), on(-200)), (94, 93), "about one tile in 21 * 21");
    }
}
