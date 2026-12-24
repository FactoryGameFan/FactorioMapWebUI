//! Fulgora's scrap, ruins, fulgurites, lightning attractors, rocks and cliffs,
//! placed as a REAL surface places them (#400): the game's own per-chunk
//! generator ([`super::generate`]), then the apply step.
//!
//! ## The stream, read from the game
//!
//! `oracle-fulgora-real-surface-entities-default.seed123456.json` lists every
//! entity autoplacer a Fulgora surface runs, read from the prototypes at
//! runtime. Sorted by (autoplace `order`, name) no two share an `order`, so
//! each of the thirteen is its own group ([`FULGORA_ENTITY_NAMES`]) and none
//! competes with another. One random stream per chunk serves them in turn.
//!
//! - **The oil ocean blocks all but the two sunk ruins.** Its four tiles hold
//!   the `water_tile` and `resource` layers. A blocked tile is no candidate and
//!   spends no draw; the sunk ruins' mask has neither layer, so they roll on
//!   every tile.
//! - **Scrap at size 0 still spends its draws.** Its probability is 0, so none
//!   is placed, but the sunk ruins and the rocks after it stand where the
//!   default map has them. Scrap is the only one of the thirteen with a control.
//!   Gleba's plants and nests are dropped at size 0; measured here, scrap is not.
//! - **The attractor stands at its tile's centre** (no `placeable-off-grid`,
//!   and a 3-tile box), so it spends no jitter draws.
//! - **Scrap needs a richness of at least 1.** Inside a vault the probability is
//!   above 0 even where `fulgora_structure_subnoise` is under -1 and makes the
//!   richness negative, and nothing is placed there.
//!
//! ## Apply
//!
//! In queue order within a chunk, chunks in COLUMNS order, each chunk's
//! `cliff-fulgora` cliffs first ([`LiveCliffs`]):
//!
//! - Every entity but scrap is dropped if its box meets a cliff or another
//!   entity that is not scrap.
//! - **Scrap** shares no layer with anything else here, so nothing blocks it.
//!   Each one destroys the cliffs it reaches.
//! - No tile blocks a cliff: `cliff-fulgora` may stand in the oil ocean.
//! - **Small fulgurites are not modelled.** A fulgurite's `created_effect`
//!   rolls twelve of them at 0.15 each from a generator the preview cannot
//!   know. No preview can say which stand, and they are not drawn. They block
//!   other fulgurites and now and then a rock, which is nearly every miss of the
//!   four 1024 x 1024 captures: 7 fulgurites missing and 35 extra, with 2 and 3
//!   rocks. The other 5 missing and 4 extra are cliffs, at three places of the
//!   check seed (`docs/noise/entity-generation-NOTES.md`).

use super::generate::{
    generate_chunk, Autoplacer, ChunkInputs, MapGenBox, Positioning, Queued, FIXED_ONE,
};
use super::roll::{CHUNK, TILES_PER_CHUNK};
use super::vulcanus::chunk_unit_penalties;
use crate::at::At;
use crate::cliffs::collision::{box_collide, get_aabb, FixedBox, RotationWord, NO_ROTATION};
use crate::cliffs::standing::{CliffApply, LiveCliffs, QueuedCliff, StandingCliff};
use crate::eval::math::{f32r, max, max2, min2};
use crate::expressions::fulgora_stack::{FulgoraStack, StackFields};
use crate::resources::fulgora_catalog::SCRAP_MAP_COLOR;
use crate::tiles::fulgora_catalog::FulgoraTile;
use core::cell::RefCell;
use std::collections::BTreeMap;

pub const FULGURITE: usize = 0;
pub const VAULT: usize = 1;
pub const ATTRACTOR: usize = 2;
pub const COLOSSAL: usize = 3;
pub const HUGE: usize = 4;
pub const BIG: usize = 5;
pub const STONEHENGE: usize = 6;
pub const MEDIUM: usize = 7;
pub const SMALL: usize = 8;
pub const SCRAP: usize = 9;
pub const SUNK_MEDIUM: usize = 10;
pub const SUNK_BIG: usize = 11;
pub const ROCK: usize = 12;
/// How many prototypes this module places.
pub const FULGORA_ENTITY_COUNT: usize = 13;

/// The prototype names, by index: the generator's own sorted order.
pub const FULGORA_ENTITY_NAMES: [&str; FULGORA_ENTITY_COUNT] = [
    "fulgurite",
    "fulgoran-ruin-vault",
    "fulgoran-ruin-attractor",
    "fulgoran-ruin-colossal",
    "fulgoran-ruin-huge",
    "fulgoran-ruin-big",
    "fulgoran-ruin-stonehenge",
    "fulgoran-ruin-medium",
    "fulgoran-ruin-small",
    "scrap",
    "fulgora-sunk-ruin-medium-tall",
    "fulgora-sunk-ruin-big",
    "big-fulgora-rock",
];

/// The groups in stream order. Every prototype is alone in its own.
const GROUPS: [&[usize]; FULGORA_ENTITY_COUNT] = [
    &[FULGURITE],
    &[VAULT],
    &[ATTRACTOR],
    &[COLOSSAL],
    &[HUGE],
    &[BIG],
    &[STONEHENGE],
    &[MEDIUM],
    &[SMALL],
    &[SCRAP],
    &[SUNK_MEDIUM],
    &[SUNK_BIG],
    &[ROCK],
];

const fn off_grid(half_w: i64, half_h: i64) -> Autoplacer {
    Autoplacer {
        positioning: Positioning::OffGrid,
        map_gen_box: MapGenBox::centred(half_w, half_h),
    }
}

/// Each prototype's positioning and box, in 1/256 tile, as the game reports
/// them. None sets a map-gen box, so each one's collision box is both.
pub const FULGORA_AUTOPLACERS: [Autoplacer; FULGORA_ENTITY_COUNT] = [
    off_grid(256, 230),
    off_grid(1761, 1024),
    Autoplacer {
        positioning: Positioning::GridCentre,
        map_gen_box: MapGenBox::centred(309, 309),
    },
    off_grid(888, 680),
    off_grid(711, 596),
    off_grid(453, 381),
    off_grid(399, 337),
    off_grid(309, 220),
    off_grid(197, 174),
    Autoplacer {
        positioning: Positioning::Resource,
        map_gen_box: MapGenBox::centred(25, 25),
    },
    off_grid(256, 256),
    off_grid(640, 440),
    off_grid(192, 192),
];

/// Whether the tile's collision mask blocks `proto`: any oil ocean tile, for
/// all but the two sunk ruins.
#[must_use]
pub fn tile_blocks_entity(proto: usize, tile: FulgoraTile) -> bool {
    tile.is_ocean() && !matches!(proto, SUNK_MEDIUM | SUNK_BIG)
}

/// `place_every_n{x_spacing = 15, y_spacing = 15, x_offset = 1, y_offset = 1}`
/// (`core/prototypes/noise-functions.lua`), as 1 or 0.
fn place_every_fifteen(x: f64, y: f64) -> f64 {
    let (x, y) = (f32r(x + 1.0), f32r(y + 1.0));
    let modulo = |a: f64| {
        let r = f32r(a % 15.0);
        if r < 0.0 {
            f32r(r + 15.0)
        } else {
            r
        }
    };
    let a = f32r(f32r(x + f32r(y * f32r(0.93819))) / f32r(1.41983));
    let b = f32r(f32r(f32r(x / f32r(4.187_583_9)) - y) * f32r(0.913_853_883));
    f64::from(u8::from(modulo(a) <= 1.0 && modulo(b) <= 1.0))
}

/// What the generator reads at one tile, as the f32 values the game's noise
/// registers hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileInputs {
    /// The probabilities. The two sunk ruins' are without their
    /// `random_penalty` factor, which depends on the chunk.
    p: [f32; FULGORA_ENTITY_COUNT],
    /// Scrap's richness at richness slider 1 (the preview has no other).
    richness: f32,
}

impl TileInputs {
    /// The inputs at `at` from one evaluation of the stack, with
    /// `control:scrap:frequency` for scrap's richness. One f32 operation per
    /// step, in the Lua's order (#521).
    #[must_use]
    pub fn new(at: At, f: &StackFields, scrap_frequency: f64) -> Self {
        let (natural, artificial) = (f.masks.natural, f.masks.artificial);
        let e = &f.elevation;
        let r = &f.ruins;
        // `fulgora_decorative_machine_density`.
        let density = max(&[
            r.tile_ruin_walls,
            f32r(r.tile_ruin_conduit * 2.0),
            f32r(r.tile_ruin_machinery * 3.0),
        ]);
        // `fulgora_rock` is an f32 in the game; the elevation chain hands on the
        // unrounded sum (#535).
        let rock_noise = f32r(e.rock);
        let vaults = f.cells.vaults_and_starting_vault;
        let mesa = f.cells.mesa;

        let fulgurite = min2(
            f32r(0.1),
            f32r(natural * max2(0.0, f32r(f32r(-e.scrap_medium - rock_noise) - f32r(0.8)))),
        );
        let spots = min2(
            f.cells.spots,
            f32r(f32r(1.0 - f.shared.starting_vault_cone) / 2.0),
        );
        let vault = if spots < f32r(0.015) {
            min2(vaults, 1.0 - f.shared.starting_mask)
        } else {
            0.0
        };
        // `a * fulgora_artificial_mask + k * (density - cut)`.
        let built = |a: f64, k: f64, cut: f64| {
            f32r(f32r(f32r(a) * artificial) + f32r(f32r(k) * f32r(density - cut)))
        };
        let distance = f32r(f32r(f32r(at.x() * at.x()) + f32r(at.y() * at.y())).sqrt());
        let attractor = f32r(
            min2(place_every_fifteen(at.x(), at.y()), built(0.1, 0.2, 1.5))
                + max2(0.0, f32r(10.0 * f32r(1.5 - distance))),
        );
        // `fulgora_artificial_mask + 0.2 * fulgora_mesa * max(0, fulgora_scrap_medium)`.
        let scattered = f32r(artificial + f32r(f32r(f32r(0.2) * mesa) * max2(0.0, e.scrap_medium)));
        let sparse = f32r(f32r(0.1) * natural);
        let medium = f32r(
            f32r(f32r(0.0001) * sparse)
                + f32r(
                    f32r(f32r(0.001) + f32r(f32r(0.006) * f32r(density - f32r(0.3)))) * scattered,
                ),
        );
        let small = f32r(
            f32r(f32r(0.0005) * f32r(sparse + mesa))
                + f32r(
                    f32r(f32r(0.005) + f32r(f32r(0.005) * f32r(density - f32r(0.1)))) * scattered,
                ),
        );
        let sunk = min2(
            f32r(0.008),
            f32r(
                f32r(f32r(e.oil_mask * -min2(0.0, f32r(e.elevation - 10.0))) / 80.0)
                    * max2(f32r(e.scrap_medium - 1.0), 0.0),
            ),
        );
        // `0.3 * 1 - 2.4 + fulgora_rock - 0.5 * fulgora_mix_oil + 0.7 * fulgora_basis_oil`.
        let rocky = f32r(
            f32r(f32r(f32r(f32r(0.3) - f32r(2.4)) + rock_noise) - f32r(0.5 * e.mix_oil))
                + f32r(f32r(0.7) * e.basis_oil),
        );
        let rock =
            f32r(f32r(f32r(1.0 - e.oil_mask) * f32r(natural + mesa)) * min2(f32r(0.05), rocky));

        let lean = f32r(7.0 / f32r(6.0 + scrap_frequency));
        let richness = f32r(
            f32r(f32r(1.0 + f.roads.structure_subnoise) * 1000.0) * f32r(lean + 100.0 * vaults),
        );
        let p = [
            fulgurite,
            vault,
            attractor,
            built(0.0001, 0.001, 4.0),
            built(0.0001, 0.002, 3.0),
            built(0.0001, 0.003, 2.0),
            built(0.0005, 0.004, 1.5),
            medium,
            small,
            f.scrap.probability,
            sunk,
            sunk,
            rock,
        ];
        #[allow(clippy::cast_possible_truncation)]
        Self {
            p: p.map(|v| v as f32),
            richness: richness as f32,
        }
    }

    /// `proto`'s probability where `random_penalty_between(0, 1, 1)` is
    /// `penalty`.
    #[must_use]
    pub fn probability(&self, proto: usize, penalty: f64) -> f64 {
        let p = f64::from(self.p[proto]);
        match proto {
            SUNK_MEDIUM => f32r(p * f32r(penalty - 0.5)),
            SUNK_BIG => f32r(p * f32r(penalty - f32r(0.4))),
            _ => p,
        }
    }
}

/// The [`TileInputs`] of a rectangle of chunks, kept as a correction pass
/// resolves its tiles ([`corrected_tiles_keeping`]), so the generator does not
/// evaluate the stack again.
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

    fn get(&self, x: i32, y: i32) -> Option<TileInputs> {
        self.slot(x, y).and_then(|k| self.inputs[k])
    }
}

/// `FulgoraStack::corrected_tiles`, keeping what the entity generator reads at
/// every tile the pass resolves inside `keep`'s chunks. The tiles are the same.
pub fn corrected_tiles_keeping(
    stack: &RefCell<FulgoraStack>,
    scrap_frequency: f64,
    origin: (i32, i32),
    size: (u32, u32),
    margin_chunks: i32,
    keep: &mut KeptInputs,
) -> Vec<FulgoraTile> {
    let mut stack = stack.borrow_mut();
    stack.corrected_tiles_with(origin, size, margin_chunks, &mut |stack, x, y| {
        let at = At::tile(x, y);
        let Some(slot) = keep.slot(x, y) else {
            return stack.tile_at(at);
        };
        let f = stack.eval_at(at);
        keep.inputs[slot] = Some(TileInputs::new(at, &f, scrap_frequency));
        f.tile()
    })
}

/// The noise fields of the thirteen autoplacers for one surface.
pub struct FulgoraEntityFields<'a> {
    pub stack: &'a RefCell<FulgoraStack>,
    /// `control:scrap:frequency`, for scrap's richness.
    pub scrap_frequency: f64,
    pub kept: Option<&'a KeptInputs>,
}

impl FulgoraEntityFields<'_> {
    fn inputs(&self, tx: i64, ty: i64) -> TileInputs {
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = (tx as i32, ty as i32);
        self.kept
            .and_then(|k| k.get(x, y))
            .unwrap_or_else(|| self.inputs_at(At::tile(x, y)))
    }

    /// The inputs at any position, evaluated afresh.
    #[must_use]
    pub fn inputs_at(&self, at: At) -> TileInputs {
        let f = self.stack.borrow_mut().eval_at(at);
        TileInputs::new(at, &f, self.scrap_frequency)
    }
}

/// The tiles the generator reads, by world tile; `None` past the area the
/// caller corrected, which blocks every prototype.
pub type FulgoraTiles<'a> = &'a dyn Fn(i64, i64) -> Option<FulgoraTile>;

/// One chunk's generator inputs.
struct FulgoraChunkInputs<'a, 'b> {
    fields: &'a FulgoraEntityFields<'b>,
    tiles: FulgoraTiles<'a>,
    x0: i64,
    y0: i64,
    unit: Vec<f64>,
    inputs: Vec<Option<TileInputs>>,
}

impl FulgoraChunkInputs<'_, '_> {
    /// The tile's index in the chunk, and its inputs.
    fn at(&mut self, tx: i64, ty: i64) -> (usize, TileInputs) {
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let i = ((ty - self.y0) * CHUNK + (tx - self.x0)) as usize;
        let fields = self.fields;
        (
            i,
            *self.inputs[i].get_or_insert_with(|| fields.inputs(tx, ty)),
        )
    }
}

impl ChunkInputs for FulgoraChunkInputs<'_, '_> {
    fn probability(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        let (i, inputs) = self.at(tx, ty);
        inputs.probability(proto, self.unit[i])
    }

    /// The amount is the richness truncated, and an amount of 0 places nothing.
    fn richness_positive(&mut self, _proto: usize, tx: i64, ty: i64) -> bool {
        self.at(tx, ty).1.richness >= 1.0
    }

    fn tile_blocks(&mut self, proto: usize, tx: i64, ty: i64) -> bool {
        (self.tiles)(tx, ty).is_none_or(|t| tile_blocks_entity(proto, t))
    }
}

/// Each chunk's queue, in the order given.
#[must_use]
pub fn queue_chunks(
    fields: &FulgoraEntityFields<'_>,
    tiles: FulgoraTiles<'_>,
    chunks: &[(i64, i64)],
) -> Vec<Vec<Queued>> {
    chunks
        .iter()
        .map(|&(cx, cy)| {
            let mut inputs = FulgoraChunkInputs {
                fields,
                tiles,
                x0: cx * CHUNK,
                y0: cy * CHUNK,
                unit: chunk_unit_penalties(cx, cy),
                inputs: vec![None; TILES_PER_CHUNK],
            };
            generate_chunk(cx, cy, &GROUPS, &FULGORA_AUTOPLACERS, &mut inputs)
        })
        .collect()
}

/// One entity standing on the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FulgoraPlaced {
    pub proto: usize,
    /// Its position, in 1/256 tile.
    pub x: i64,
    pub y: i64,
}

impl FulgoraPlaced {
    fn bounds(&self) -> [i64; 4] {
        Queued {
            proto: self.proto,
            x: self.x,
            y: self.y,
        }
        .bounds(&FULGORA_AUTOPLACERS)
    }

    /// The prototype's `map_color`, and its alpha of 255. The attractor's and
    /// the sunk ruins' are the game's defaults for their type.
    #[must_use]
    pub const fn map_color(&self) -> ([u8; 3], u8) {
        match self.proto {
            FULGURITE => ([194, 41, 116], 64),
            VAULT => ([255, 255, 255], 128),
            ATTRACTOR => ([0, 96, 145], 255),
            COLOSSAL => ([130, 130, 130], 128),
            HUGE => ([125, 125, 125], 128),
            BIG | STONEHENGE => ([120, 120, 120], 128),
            MEDIUM => ([115, 115, 115], 128),
            SMALL => ([110, 110, 110], 128),
            SCRAP => (SCRAP_MAP_COLOR, 255),
            _ => ([129, 105, 78], 255),
        }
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
/// reaches further than a vault's 7 tiles.
pub const FULGORA_ENTITY_RING_CHUNKS: i64 = 1;

/// How far any entity's box reaches from its position, in 1/256 tile.
const MAX_REACH: i64 = 1761;

/// Everything standing once every chunk is applied.
pub struct FulgoraSurface {
    /// In the order they were placed.
    pub placed: Vec<FulgoraPlaced>,
    pub cliffs: Vec<StandingCliff>,
}

/// The entities a new one is tested against: all but scrap, by tile.
#[derive(Default)]
struct Objects(BTreeMap<(i64, i64), Vec<[i64; 4]>>);

impl Objects {
    fn put(&mut self, e: &FulgoraPlaced) {
        self.0
            .entry((e.x.div_euclid(FIXED_ONE), e.y.div_euclid(FIXED_ONE)))
            .or_default()
            .push(e.bounds());
    }

    /// The boxes whose position is close enough for them to touch `b`.
    fn near(&self, b: [i64; 4]) -> impl Iterator<Item = &[i64; 4]> {
        let lo = |v: i64| (v - MAX_REACH).div_euclid(FIXED_ONE);
        let hi = |v: i64| (v + MAX_REACH).div_euclid(FIXED_ONE);
        (lo(b[0])..=hi(b[2]))
            .flat_map(move |x| self.0.range((x, lo(b[1]))..=(x, hi(b[3]))))
            .flat_map(|(_, list)| list)
    }

    /// Whether one touches `b`. Boxes that only share an edge touch.
    fn touches(&self, b: [i64; 4]) -> bool {
        self.near(b)
            .any(|o| b[0] <= o[2] && o[0] <= b[2] && b[1] <= o[3] && o[1] <= b[3])
    }

    /// Whether one meets a cliff's oriented box.
    fn meets(&self, b: &FixedBox, rotation: RotationWord) -> bool {
        // One tile more: the AABB truncates the rotated corners.
        let a = get_aabb(b, rotation).map(i64::from);
        self.near([a[0] - 256, a[1] - 256, a[2] + 256, a[3] + 256])
            .any(|o| {
                #[allow(clippy::cast_possible_truncation)]
                let o: FixedBox = o.map(|v| v as i32);
                box_collide(b, rotation, &o, NO_ROTATION)
            })
    }
}

/// Apply `queues` (`queues[i]` is chunk `chunks[i]`'s) with `cliffs`, as a real
/// surface does. `rules` is [`CliffApply::GAME`] but in a control.
#[must_use]
pub fn apply_chunks(
    queues: &[Vec<Queued>],
    chunks: &[(i64, i64)],
    cliffs: &[QueuedCliff],
    rules: CliffApply,
) -> FulgoraSurface {
    let mut cliffs = LiveCliffs::new(cliffs, rules);
    let mut objects = Objects::default();
    let mut placed = Vec::new();
    for (queue, &chunk) in queues.iter().zip(chunks) {
        cliffs.apply_chunk(chunk, &mut |b, rot| objects.meets(b, rot));
        for q in queue {
            let e = FulgoraPlaced {
                proto: q.proto,
                x: q.x,
                y: q.y,
            };
            let b = e.bounds();
            if e.proto == SCRAP {
                cliffs.remove_reached(b, &mut |cb, rot| objects.meets(cb, rot));
            } else if objects.touches(b) || cliffs.meets(b) {
                continue;
            } else {
                objects.put(&e);
            }
            placed.push(e);
        }
    }
    FulgoraSurface {
        placed,
        cliffs: cliffs.into_standing(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The attractors' grid is sparse on both sides of zero.
    #[test]
    fn an_attractor_can_stand_only_on_a_sparse_grid() {
        let on = |x0: i32| {
            (0..150)
                .flat_map(|j| (0..150).map(move |i| (x0 + i, x0 + j)))
                .filter(|&(x, y)| place_every_fifteen(f64::from(x), f64::from(y)) > 0.0)
                .count()
        };
        assert!((80..=120).contains(&on(0)) && (80..=120).contains(&on(-150)));
    }
}
