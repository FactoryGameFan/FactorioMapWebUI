//! Nauvis's fish, three rocks and twenty trees, placed as a REAL surface
//! places them (#16): the game's own per-chunk generator
//! ([`super::generate`]), then the apply step's entity-against-entity
//! collision, which the game's map preview skips.
//!
//! ## The stream, read from the game
//!
//! `oracle-nauvis-real-surface-trees.seed123456.json` lists every entity
//! autoplacer a Nauvis surface runs, read from the prototypes at runtime.
//! Sorted by (autoplace `order`, name) the way `prepareAutoplacers` sorts
//! them, a chunk's one random stream serves:
//!
//! | order | prototypes | positioning | map-gen box (1/256 tile) |
//! | --- | --- | --- | --- |
//! | `""` | `fish` | grid | +-192 square |
//! | `a[doodad]-a[rock]-a[huge]` | `huge-rock` | off grid | +-384 by +-281 |
//! | `a[doodad]-a[rock]-b[big]` | `big-rock`, `big-sand-rock` (one group) | off grid | see [`NAUVIS_AUTOPLACERS`] |
//! | `a[tree]-b[forest]-...` | fifteen forest trees, one group each | off grid | +-204 square |
//! | `a[tree]-d[dead]-...` | five dead and dry trees, one group each | off grid | +-153, dry-tree -102..102 by -204..51 |
//! | `b` | coal, copper-ore, iron-ore, stone (one group) | tile centre | not here yet |
//! | `b[enemy]-a[spawner]` | biter-spawner, spitter-spawner | grid | not here yet |
//! | `b[enemy]-b[worm]` | the four worms | off grid | not here yet |
//! | `c` | crude-oil, uranium-ore | tile centre | not here yet |
//!
//! This module runs the first twenty-four groups, which is everything that
//! comes before the resources: nothing a later group draws or places can move
//! them. The later groups are not run, so a chunk's queue here ends where the
//! game's resource group begins.
//!
//! **Fish spend draws, nothing else.** Fish's collision mask is
//! `ground_tile` with `colliding_with_tiles_only`, so it is a candidate only on
//! water and collides with no entity. Its probability is the constant 0.01. So
//! every water tile of a chunk spends one draw before the rocks start, and a
//! queued fish is always placed. Fish are `not-on-map`, so nothing paints them.
//!
//! **Every land tile spends one draw in every group**, whatever its
//! probability (a negative probability still wins an empty tile), plus two
//! jitter draws for each success. So where a tree's draws start depends on
//! every earlier group's successes, rocks included.
//!
//! ## Tile masks
//!
//! The rocks' and trees' `collision_mask` is `is_lower_object, is_object,
//! item, meltable, object, player, water_tile`. Every Nauvis land tile is
//! `ground_tile` alone, and both waters carry `doodad, floor, item, player,
//! resource, water_tile`, so a rock or tree is a candidate only on land, and
//! its whole map-gen box must cover land.
//!
//! ## Apply
//!
//! A real surface applies each chunk's queue in queue order, dropping an
//! entity whose map-gen box meets the collision box of one already placed on a
//! shared layer (`EntityMapGenerationTask::apply`, see
//! `docs/noise/entity-generation-NOTES.md`). Boxes that only touch collide,
//! as on Aquilo and Gleba. **Chunks apply in COLUMNS order** (x outer, y
//! inner), the order tile correction runs in, as Aquilo and Gleba do since
//! #590: rows order misplaces 6 of the 33,481 here, every one beside a chunk
//! corner ([`columns`]). A
//! tree's map-gen box (+-0.8) is twice its collision box (+-0.4); the rocks
//! declare the same box for both.
//!
//! ## What a real default map adds, not modelled yet
//!
//! On the map a player gets, later steps take trees and rocks away: the
//! cliffs, which a real surface applies before each chunk's entities and
//! which block them; the resources, whose `ResourceEntity::postSetup`
//! removes the trees under an ore within 1,024 tiles of spawn (Gleba's stone
//! does the same, `placement::gleba`); and a spawner or worm of a chunk
//! applied earlier, which blocks a later chunk's tree. Over the 1024 window
//! at seed 123456 this module's output has 926 fish, rocks and trees the
//! default map lacks (621 within 3.5 tiles of a cliff, 289 on an ore tile, 2
//! both, and 14 a few tiles from a cliff, ore, oil well or spawner) and lacks
//! 80 the default map has, against 32,555 matched
//! (`fixtures::nauvis_entities`).

use super::generate::{generate_chunk, Autoplacer, ChunkInputs, MapGenBox, Positioning, Queued};
use super::roll::{CHUNK, TILES_PER_CHUNK};
use crate::at::At;
use crate::rocks::field::{NauvisRockFields, RockProbabilities};
use crate::tiles::nauvis_catalog::NauvisTile;
use crate::tiles::nauvis_correction::KeptClimate;
use crate::tiles::nauvis_resolve::is_water_tile;
use crate::trees::entities::{NauvisTreeProbabilities, NAUVIS_TREES};
use std::collections::BTreeMap;

/// The fish's index in [`NAUVIS_ENTITY_NAMES`].
pub const FISH: usize = 0;
/// `huge-rock`.
pub const HUGE_ROCK: usize = 1;
/// `big-rock`.
pub const BIG_ROCK: usize = 2;
/// `big-sand-rock`.
pub const BIG_SAND_ROCK: usize = 3;
/// The first tree; the twenty follow in [`NAUVIS_TREES`] order.
pub const FIRST_TREE: usize = 4;
/// How many prototypes this module places.
pub const NAUVIS_ENTITY_COUNT: usize = FIRST_TREE + NAUVIS_TREES.len();

/// The prototype names, by index.
pub const NAUVIS_ENTITY_NAMES: [&str; NAUVIS_ENTITY_COUNT] = [
    "fish",
    "huge-rock",
    "big-rock",
    "big-sand-rock",
    "tree-05",
    "tree-04",
    "tree-01",
    "tree-07",
    "tree-02",
    "tree-03",
    "tree-08",
    "tree-02-red",
    "tree-09",
    "tree-09-brown",
    "tree-08-brown",
    "tree-06",
    "tree-09-red",
    "tree-08-red",
    "tree-06-brown",
    "dead-tree-desert",
    "dead-dry-hairy-tree",
    "dry-hairy-tree",
    "dead-grey-trunk",
    "dry-tree",
];

const fn off_grid(left: i64, top: i64, right: i64, bottom: i64) -> Autoplacer {
    Autoplacer {
        positioning: Positioning::OffGrid,
        map_gen_box: MapGenBox {
            left,
            top,
            right,
            bottom,
        },
    }
}

/// A forest tree's map-gen box: 0.796875 is 204 / 256.
const FOREST: Autoplacer = off_grid(-204, -204, 204, 204);
/// A dead tree's: 0.59765625 is 153 / 256, the same as its collision box.
const DEAD: Autoplacer = off_grid(-153, -153, 153, 153);

/// Each prototype's positioning and map-gen box, as the game reports them,
/// each edge times 256 truncated toward zero.
pub const NAUVIS_AUTOPLACERS: [Autoplacer; NAUVIS_ENTITY_COUNT] = [
    Autoplacer {
        positioning: Positioning::Grid,
        map_gen_box: MapGenBox::centred(192, 192),
    },
    off_grid(-384, -281, 384, 281), // huge-rock: 1.5 by 1.09765625
    off_grid(-256, -230, 256, 256), // big-rock: -1, -0.8984375, 1, 1
    off_grid(-192, -192, 192, 192), // big-sand-rock: 0.75
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    DEAD,
    DEAD,
    DEAD,
    DEAD,
    off_grid(-102, -204, 102, 51), // dry-tree
];

/// The box a placed entity occupies: its collision box. A forest tree's is
/// +-0.3984375 (102 / 256), half its map-gen box; every other prototype here
/// declares the same box for both.
#[must_use]
pub fn collision_box(proto: usize) -> MapGenBox {
    if (FIRST_TREE..FIRST_TREE + 15).contains(&proto) {
        MapGenBox::centred(102, 102)
    } else {
        NAUVIS_AUTOPLACERS[proto].map_gen_box
    }
}

/// How far any placed collision box reaches from its position, in 1/256 tile.
const MAX_REACH: i64 = 384;

/// The groups in stream order, as prototype indices.
pub const NAUVIS_GROUPS: [&[usize]; 23] = [
    &[FISH],
    &[HUGE_ROCK],
    &[BIG_ROCK, BIG_SAND_ROCK],
    &[4],
    &[5],
    &[6],
    &[7],
    &[8],
    &[9],
    &[10],
    &[11],
    &[12],
    &[13],
    &[14],
    &[15],
    &[16],
    &[17],
    &[18],
    &[19],
    &[20],
    &[21],
    &[22],
    &[23],
];

/// The groups the generator runs: a group whose autoplace control (`rocks`
/// or `trees`) is at size 0 is dropped and spends no draws. Fish has no
/// control, so it always runs.
#[must_use]
pub fn nauvis_groups(rocks: bool, trees: bool) -> Vec<&'static [usize]> {
    NAUVIS_GROUPS
        .iter()
        .copied()
        .filter(|g| match g[0] {
            FISH => true,
            HUGE_ROCK | BIG_ROCK => rocks,
            _ => trees,
        })
        .collect()
}

/// Whether a prototype is a rock or a tree, the ones that collide with each
/// other and with water. Fish is the only other.
#[must_use]
pub fn is_object(proto: usize) -> bool {
    proto != FISH
}

/// Whether a tile's collision mask blocks the prototype. Rocks and trees
/// collide with water (`item`, `player`, `water_tile`); fish, whose mask is
/// `ground_tile`, with land.
#[must_use]
pub fn tile_blocks(proto: usize, tile: NauvisTile) -> bool {
    is_water_tile(tile) == is_object(proto)
}

/// One placed entity: its prototype, its position and its collision box,
/// both in 1/256 tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NauvisPlaced {
    pub proto: usize,
    pub x: i64,
    pub y: i64,
    pub bounds: [i64; 4],
}

impl NauvisPlaced {
    /// The prototype's name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        NAUVIS_ENTITY_NAMES[self.proto]
    }

    /// Whether it is one of the twenty trees.
    #[must_use]
    pub fn is_tree(&self) -> bool {
        self.proto >= FIRST_TREE
    }

    /// Whether it is one of the three rocks.
    #[must_use]
    pub fn is_rock(&self) -> bool {
        (HUGE_ROCK..FIRST_TREE).contains(&self.proto)
    }

    /// The tiles a map paints for it, `(x0, x1, y0, y1)` inclusive:
    /// `floor(left)` to `ceil(right) - 1` of its collision box on each axis,
    /// so an edge exactly on a tile line does not take the tile past it. The
    /// drawing rule Aquilo's and Gleba's entities use.
    #[must_use]
    pub fn footprint(&self) -> (i64, i64, i64, i64) {
        let [left, top, right, bottom] = self.bounds;
        let one = super::generate::FIXED_ONE;
        (
            left.div_euclid(one),
            (right - 1).div_euclid(one),
            top.div_euclid(one),
            (bottom - 1).div_euclid(one),
        )
    }
}

/// How many chunks past the window a render generates and applies: an
/// entity of the next chunk can block one of the window's, and a box reaches
/// at most 1.5 tiles past its position. Measured: with one ring the whole
/// 1024 window and the three graded 128 windows replay exactly; with none,
/// one graded window loses 6 of 182 entities (`fixtures`).
pub const NAUVIS_ENTITY_RING_CHUNKS: i64 = 1;

/// The tiles the generator reads, by world tile; `None` past the area the
/// caller corrected, which blocks every prototype.
pub type NauvisTiles<'a> = &'a dyn Fn(i64, i64) -> Option<NauvisTile>;

/// The fields the generator reads.
pub struct NauvisEntityFields<'a> {
    pub trees: &'a NauvisTreeProbabilities<'a>,
    pub rocks: &'a NauvisRockFields,
    /// Evaluate every tree probability exactly
    /// ([`NauvisTreeProbabilities::all_at`]) rather than only the ones that
    /// can place ([`NauvisTreeProbabilities::placement_at`]). The two place
    /// the same entities; a control.
    pub exact: bool,
    /// The climate the tile pass already read at each land tile, if kept
    /// (`tiles::nauvis_correction::KeptClimate`). The fields read it rather
    /// than evaluating `moisture_nauvis` and `aux_nauvis` again; the values,
    /// and so the entities, are the same.
    pub climate: Option<&'a KeptClimate>,
}

/// One chunk's generator inputs: the corrected tiles, and the probabilities at
/// each tile's integer corner on the chunk grid, evaluated once per tile (and
/// only if some prototype asks) and shared by the prototypes.
pub struct NauvisChunkInputs<'a> {
    fields: &'a NauvisEntityFields<'a>,
    tiles: NauvisTiles<'a>,
    x0: i64,
    y0: i64,
    rocks: Vec<Option<RockProbabilities>>,
    trees: Vec<Option<[f64; 20]>>,
}

impl<'a> NauvisChunkInputs<'a> {
    #[must_use]
    pub fn new(
        fields: &'a NauvisEntityFields<'a>,
        tiles: NauvisTiles<'a>,
        cx: i64,
        cy: i64,
    ) -> Self {
        Self {
            fields,
            tiles,
            x0: cx * CHUNK,
            y0: cy * CHUNK,
            rocks: vec![None; TILES_PER_CHUNK],
            trees: vec![None; TILES_PER_CHUNK],
        }
    }

    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    fn index(&self, tx: i64, ty: i64) -> usize {
        ((ty - self.y0) * CHUNK + (tx - self.x0)) as usize
    }

    #[allow(clippy::cast_possible_truncation)]
    fn at(tx: i64, ty: i64) -> At {
        At::tile(tx as i32, ty as i32)
    }

    #[allow(clippy::cast_possible_truncation)]
    fn kept(kept: Option<&KeptClimate>, tx: i64, ty: i64) -> Option<(f64, f64)> {
        kept.and_then(|k| k.get(tx as i32, ty as i32))
    }
}

impl ChunkInputs for NauvisChunkInputs<'_> {
    fn probability(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        let i = self.index(tx, ty);
        match proto {
            FISH => f64::from(0.01f32),
            HUGE_ROCK | BIG_ROCK | BIG_SAND_ROCK => {
                let (rocks, kept) = (self.fields.rocks, self.fields.climate);
                let p = *self.rocks[i].get_or_insert_with(|| {
                    rocks.probabilities_with(Self::at(tx, ty), Self::kept(kept, tx, ty))
                });
                match proto {
                    HUGE_ROCK => p.huge,
                    BIG_ROCK => p.big,
                    _ => p.sand,
                }
            }
            _ => {
                let (trees, exact, kept) =
                    (self.fields.trees, self.fields.exact, self.fields.climate);
                self.trees[i].get_or_insert_with(|| {
                    if exact {
                        trees.all_at(Self::at(tx, ty))
                    } else {
                        let moisture = Self::kept(kept, tx, ty).map(|(m, _)| m);
                        trees.placement_with(Self::at(tx, ty), moisture)
                    }
                })[proto - FIRST_TREE]
            }
        }
    }

    fn richness_positive(&mut self, _proto: usize, _tx: i64, _ty: i64) -> bool {
        true
    }

    fn tile_blocks(&mut self, proto: usize, tx: i64, ty: i64) -> bool {
        match (self.tiles)(tx, ty) {
            Some(t) => tile_blocks(proto, t),
            None => true,
        }
    }
}

/// How the queue is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    /// What a real surface does: an entity whose map-gen box meets (touches
    /// included) a placed one's collision box is dropped.
    RealSurface,
    /// The same, but boxes that only touch do not collide. A control.
    StrictOverlap,
    /// A placed entity occupies its map-gen box, not its collision box. A
    /// control: a forest tree's map-gen box is twice its collision box.
    MapGenBoxOccupied,
    /// Every queued entity is kept, as the game's map preview draws them.
    Preview,
}

/// The surface the apply step tests against: every placed rock and tree,
/// bucketed by the tile its position is on.
struct Surface {
    rule: Apply,
    placed: Vec<NauvisPlaced>,
    buckets: BTreeMap<(i64, i64), Vec<usize>>,
}

impl Surface {
    fn collides(&self, b: [i64; 4]) -> bool {
        if self.rule == Apply::Preview {
            return false;
        }
        let edge = i64::from(self.rule == Apply::StrictOverlap);
        let one = super::generate::FIXED_ONE;
        let (x0, x1) = (
            (b[0] - MAX_REACH).div_euclid(one),
            (b[2] + MAX_REACH).div_euclid(one),
        );
        let (y0, y1) = (
            (b[1] - MAX_REACH).div_euclid(one),
            (b[3] + MAX_REACH).div_euclid(one),
        );
        for by in y0..=y1 {
            for bx in x0..=x1 {
                let Some(list) = self.buckets.get(&(bx, by)) else {
                    continue;
                };
                for &k in list {
                    let o = self.placed[k].bounds;
                    if b[0] + edge <= o[2]
                        && o[0] + edge <= b[2]
                        && b[1] + edge <= o[3]
                        && o[1] + edge <= b[3]
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn apply(&mut self, q: &Queued) {
        let object = is_object(q.proto);
        // The new entity is tested with its map-gen box, and occupies its
        // collision box once placed. Fish collides with no entity.
        if object && self.collides(q.bounds(&NAUVIS_AUTOPLACERS)) {
            return;
        }
        let c = if self.rule == Apply::MapGenBoxOccupied {
            NAUVIS_AUTOPLACERS[q.proto].map_gen_box
        } else {
            collision_box(q.proto)
        };
        let bounds = [q.x + c.left, q.y + c.top, q.x + c.right, q.y + c.bottom];
        if object {
            let one = super::generate::FIXED_ONE;
            let key = (q.x.div_euclid(one), q.y.div_euclid(one));
            self.buckets.entry(key).or_default().push(self.placed.len());
        }
        self.placed.push(NauvisPlaced {
            proto: q.proto,
            x: q.x,
            y: q.y,
            bounds,
        });
    }
}

/// Each chunk's queue, in the order given, running `groups`.
#[must_use]
pub fn queue_chunks(
    fields: &NauvisEntityFields<'_>,
    tiles: NauvisTiles<'_>,
    chunks: &[(i64, i64)],
    groups: &[&[usize]],
) -> Vec<Vec<Queued>> {
    chunks
        .iter()
        .map(|&(cx, cy)| {
            let mut inputs = NauvisChunkInputs::new(fields, tiles, cx, cy);
            generate_chunk(cx, cy, groups, &NAUVIS_AUTOPLACERS, &mut inputs)
        })
        .collect()
}

/// Generate and apply `chunks` in the order given, running `groups`, as a
/// real surface does. Returns every entity placed, in apply order.
#[must_use]
pub fn place_chunks(
    fields: &NauvisEntityFields<'_>,
    tiles: NauvisTiles<'_>,
    chunks: &[(i64, i64)],
    groups: &[&[usize]],
) -> Vec<NauvisPlaced> {
    apply(
        &queue_chunks(fields, tiles, chunks, groups),
        Apply::RealSurface,
    )
}

/// The chunks from `(cx0, cy0)` to `(cx1, cy1)` inclusive in the order a real
/// Nauvis surface applies them: COLUMNS, x outer and y inner.
///
/// Measured on the whole 1024 window of the trees arm: columns places all
/// 33,481 fish, rocks and trees at the game's positions; rows order places
/// 33,474 and puts 6 elsewhere, every one of them beside a chunk corner, where
/// an entity of a diagonal neighbour is applied first under one order and
/// second under the other. Tile correction runs in the same columns order
/// (`docs/noise/tile-correction-NOTES.md`).
#[must_use]
pub fn columns(cx: (i64, i64), cy: (i64, i64)) -> Vec<(i64, i64)> {
    (cx.0..=cx.1)
        .flat_map(|x| (cy.0..=cy.1).map(move |y| (x, y)))
        .collect()
}

/// [`columns`] transposed: y outer, x inner. A control.
#[must_use]
pub fn rows(cx: (i64, i64), cy: (i64, i64)) -> Vec<(i64, i64)> {
    (cy.0..=cy.1)
        .flat_map(|y| (cx.0..=cx.1).map(move |x| (x, y)))
        .collect()
}

/// Apply queues in order under `rule`. Returns every entity kept, in apply
/// order.
#[must_use]
pub fn apply(queues: &[Vec<Queued>], rule: Apply) -> Vec<NauvisPlaced> {
    let mut surface = Surface {
        rule,
        placed: Vec::new(),
        buckets: BTreeMap::new(),
    };
    for queue in queues {
        for q in queue {
            surface.apply(q);
        }
    }
    surface.placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiles::nauvis_catalog::TILE_ORDER;

    /// Rocks and trees stand on land, fish on water.
    #[test]
    fn rocks_and_trees_stand_on_land_and_fish_on_water() {
        for t in TILE_ORDER {
            let water = is_water_tile(t);
            assert_eq!(tile_blocks(FISH, t), !water, "{t:?}");
            for proto in HUGE_ROCK..NAUVIS_ENTITY_COUNT {
                assert_eq!(tile_blocks(proto, t), water, "{t:?}");
            }
        }
    }

    /// The tree names follow [`NAUVIS_TREES`].
    #[test]
    fn the_tree_names_are_the_tree_table() {
        assert_eq!(&NAUVIS_ENTITY_NAMES[FIRST_TREE..], &NAUVIS_TREES[..]);
        assert_eq!(NAUVIS_GROUPS.len(), 3 + NAUVIS_TREES.len());
    }

    /// Touching boxes collide; boxes a 1/256 tile apart do not. A forest tree
    /// is tested with its map-gen box and occupies its collision box.
    #[test]
    fn touching_boxes_collide() {
        let mut s = Surface {
            rule: Apply::RealSurface,
            placed: Vec::new(),
            buckets: BTreeMap::new(),
        };
        s.apply(&Queued {
            proto: FIRST_TREE,
            x: 0,
            y: 0,
        });
        // A second forest tree 306/256 to the right: its map-gen box's left
        // edge (306 - 204 = 102) touches the first one's collision box.
        assert!(s.collides([102, -204, 510, 204]));
        assert!(!s.collides([103, -204, 511, 204]));
        // Fish is placed but blocks nothing.
        s.apply(&Queued {
            proto: FISH,
            x: 10 * 256,
            y: 0,
        });
        assert!(!s.collides([10 * 256 - 10, -10, 10 * 256 + 10, 10]));
        assert_eq!(s.placed.len(), 2);
    }
}
