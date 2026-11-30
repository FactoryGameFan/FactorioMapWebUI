//! Nauvis's fish, three rocks, twenty trees, two spawners, four worms and six
//! resources, placed as a REAL surface places them (#16, #584): the game's
//! own per-chunk generator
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
//! | `b` | coal, copper-ore, iron-ore, stone (one group) | tile centre | +-25 square |
//! | `b[enemy]-a[spawner]` | biter-spawner, spitter-spawner (one group) | grid, tile centre | +-947 by +-819 |
//! | `b[enemy]-b[worm]` | the four worms (one group) | off grid | see [`NAUVIS_AUTOPLACERS`] |
//! | `c` | crude-oil, uranium-ore (one group) | tile centre | oil +-358, uranium +-25 |
//!
//! **The resources** (#16, slice 3, and #584) read
//! [`crate::resources::nauvis_entities`]: each probability and richness at
//! the tile's integer corner, crude oil's `random_penalty` one batch per
//! chunk. Their autoplace names no control, so both resource groups run
//! whatever the resource controls are: at size 0 a resource's probability is
//! 0, and the group still draws one roll per land tile. A resource draws no
//! jitter, so the spawners and worms after the ores read the stream where
//! the ores' rolls end. A tie inside a group goes to the higher richness,
//! which would decide a tile two saturated ore patches share (no such tile
//! is in the graded windows). A resource is created only where its richness
//! truncates to an amount of at least 1 (measured: iron at (107, -17) rolls
//! a success with richness 0.38 and the game has no ore there).
//!
//! **The spawners and worms** (#16, slice 2) read
//! `enemy_autoplace_base`, one `random_penalty` batch per prototype per
//! chunk ([`crate::enemies::autoplace`]). A spawner is not
//! `placeable-off-grid` and its collision box is 5 tiles wide, so it stands
//! at its tile's centre ([`Positioning::GridCentre`]). Both spawners share
//! the `object` layers with the rocks and trees, so a tree applied earlier
//! blocks a spawner of its own chunk, and a spawner blocks a tree of a chunk
//! applied after it. Each placed spawner and worm occupies its collision box,
//! a tile smaller than its map-gen box on every side.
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
//! **Resources against everything else.** A resource's collision mask is the
//! `resource` layer alone, which no rock, tree, spawner or worm carries, so
//! a resource and an object never block each other at apply; resources
//! block resources (crude oil's 2.8-tile box keeps an ore off the eight
//! tiles around a well, and the reverse). What a resource does to a tree is
//! `ResourceEntity::postSetup`: within `tree_removal_max_distance` (1,024
//! tiles) of a starting position, each tree whose box meets the resource's
//! box widened to whole tiles (touching included) is destroyed by a roll
//! from a random generator the whole surface shares, which no preview can
//! reproduce. As on Gleba ([`super::gleba`]) this takes the expected
//! outcome: a tree goes once its odds of surviving every resource that
//! reached it fall below one half. A removed tree no longer blocks the
//! entities applied after it, which is how a spawner on an ore patch can
//! stand where a tree stood.
//!
//! **The cliffs** (#16, slice 4, [`super::nauvis_cliffs`]) stand before
//! each chunk's entities: a rock, tree, spawner or worm whose map-gen box
//! meets the oriented box of a cliff of its own chunk or an earlier one is
//! not placed. Fish (tiles only) and the resources (the `resource` layer,
//! which a cliff lacks) are never blocked by one. The entities destroy
//! cliffs in turn: a chunk's cliff whose queued box meets an entity of an
//! earlier chunk, and a standing cliff a resource reaches; a trimmed
//! neighbour that then meets an entity destroys itself ([`CliffApply`]).

use super::generate::{generate_chunk, Autoplacer, ChunkInputs, MapGenBox, Positioning, Queued};
use super::roll::{CHUNK, TILES_PER_CHUNK};
use crate::at::At;
use crate::cliffs::collision::{box_collide, FixedBox, RotationWord, NO_ROTATION};
use crate::cliffs::standing::{LiveCliffs, QueuedCliff, StandingCliff};
use crate::distance_from_nearest_point::Point;
use crate::enemies::autoplace::{ChunkEnemies, NauvisEnemyFields, NAUVIS_ENEMY_NAMES};
use crate::resources::nauvis_entities::{
    tree_removal_chance, ChunkResources, NauvisResourceFields, NAUVIS_RESOURCE_ENTITY_NAMES,
};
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
/// `biter-spawner`, the first enemy; the six follow in
/// [`NAUVIS_ENEMY_NAMES`] order.
pub const FIRST_ENEMY: usize = FIRST_TREE + NAUVIS_TREES.len();
/// `biter-spawner`.
pub const BITER_SPAWNER: usize = FIRST_ENEMY;
/// `spitter-spawner`.
pub const SPITTER_SPAWNER: usize = FIRST_ENEMY + 1;
/// `behemoth-worm-turret`, the first worm.
pub const FIRST_WORM: usize = FIRST_ENEMY + 2;
/// `coal`, the first resource; the six follow in
/// [`NAUVIS_RESOURCE_ENTITY_NAMES`] order.
///
/// **The resources' autoplace names no control** (read at runtime: `control`
/// is nil), so a resource control at size 0 does not drop a resource group;
/// it only makes the probability 0, and every land tile still spends one
/// roll. Measured: the spawners and worms of the enemies arm (every resource
/// at size 0) stand at the default map's positions, which they could not if
/// the ores' group had spent no rolls there.
pub const FIRST_RESOURCE: usize = FIRST_ENEMY + NAUVIS_ENEMY_NAMES.len();
/// `coal`.
pub const COAL: usize = FIRST_RESOURCE;
/// `stone`, the last ore of the `b` group.
pub const STONE: usize = FIRST_RESOURCE + 3;
/// `crude-oil`.
pub const CRUDE_OIL: usize = FIRST_RESOURCE + 4;
/// `uranium-ore`.
pub const URANIUM_ORE: usize = FIRST_RESOURCE + 5;
/// How many prototypes this module places.
pub const NAUVIS_ENTITY_COUNT: usize = FIRST_RESOURCE + NAUVIS_RESOURCE_ENTITY_NAMES.len();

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
    "biter-spawner",
    "spitter-spawner",
    "behemoth-worm-turret",
    "big-worm-turret",
    "medium-worm-turret",
    "small-worm-turret",
    "coal",
    "copper-ore",
    "iron-ore",
    "stone",
    "crude-oil",
    "uranium-ore",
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

/// A spawner's: 3.69921875 by 3.19921875 is 947 by 819 / 256.
const SPAWNER: Autoplacer = Autoplacer {
    positioning: Positioning::GridCentre,
    map_gen_box: MapGenBox::centred(947, 819),
};
/// The big and behemoth worms': 2.3984375 by 2.19921875.
const BIG_WORM: Autoplacer = off_grid(-614, -563, 614, 563);
/// An ore's and uranium's: `collision_box` +-0.1, 25.6 / 256 truncated.
const ORE: Autoplacer = Autoplacer {
    positioning: Positioning::Resource,
    map_gen_box: MapGenBox::centred(25, 25),
};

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
    SPAWNER,
    SPAWNER,
    BIG_WORM,
    BIG_WORM,
    off_grid(-537, -512, 537, 512), // medium-worm-turret: 2.09765625 by 2
    off_grid(-486, -460, 486, 460), // small-worm-turret: 1.8984375 by 1.796875
    ORE,
    ORE,
    ORE,
    ORE,
    // crude-oil: +-1.4, 358.4 / 256 truncated.
    Autoplacer {
        positioning: Positioning::Resource,
        map_gen_box: MapGenBox::centred(358, 358),
    },
    ORE,
];

/// The box a placed entity occupies: its collision box. A forest tree's is
/// +-0.3984375 (102 / 256), half its map-gen box; each spawner's and worm's
/// is a tile smaller than its map-gen box on every side; the rocks, the dead
/// trees and the resources declare the same box for both.
#[must_use]
pub fn collision_box(proto: usize) -> MapGenBox {
    match proto {
        p if (FIRST_TREE..FIRST_TREE + 15).contains(&p) => MapGenBox::centred(102, 102),
        // 2.19921875 square.
        BITER_SPAWNER | SPITTER_SPAWNER => MapGenBox::centred(563, 563),
        // The behemoth and big worms: 1.3984375 by 1.19921875.
        p if p == FIRST_WORM || p == FIRST_WORM + 1 => MapGenBox::centred(358, 307),
        // The medium worm: 1.09765625 by 1.
        p if p == FIRST_WORM + 2 => MapGenBox::centred(281, 256),
        // The small worm: 0.8984375 by 0.796875.
        p if p == FIRST_WORM + 3 => MapGenBox::centred(230, 204),
        _ => NAUVIS_AUTOPLACERS[proto].map_gen_box,
    }
}

/// How far a placed rock's or tree's collision box reaches from its
/// position, in 1/256 tile.
const MAX_REACH: i64 = 384;
/// How far a placed spawner's or worm's reaches. They are bucketed apart, so
/// the many rock and tree tests do not widen their search for them.
const ENEMY_REACH: i64 = 563;
/// How far a placed resource's reaches: crude oil's +-1.4. The resources are
/// bucketed apart too, as they share no layer with anything else.
const RESOURCE_REACH: i64 = 358;
/// The same under [`Apply::MapGenBoxOccupied`], where a placed spawner holds
/// its map-gen box (3.69921875 tiles). The rocks' and trees' map-gen boxes
/// stay inside [`MAX_REACH`].
const ENEMY_MAP_GEN_REACH: i64 = 947;

/// The groups in stream order, as prototype indices.
pub const NAUVIS_GROUPS: [&[usize]; 27] = [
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
    &[COAL, COAL + 1, COAL + 2, STONE],
    &[BITER_SPAWNER, SPITTER_SPAWNER],
    &[FIRST_WORM, FIRST_WORM + 1, FIRST_WORM + 2, FIRST_WORM + 3],
    &[CRUDE_OIL, URANIUM_ORE],
];

/// Which groups the generator runs. A group whose autoplace control is at
/// size 0 is dropped and spends no draws: `rocks` and `trees` for theirs,
/// `enemies` for `enemy-base`. Fish and the resources have no control, so a
/// real surface always runs them; `ores` false is a control that drops both
/// resource groups anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NauvisGroups {
    pub rocks: bool,
    pub trees: bool,
    pub ores: bool,
    pub enemies: bool,
}

impl NauvisGroups {
    /// Every group: the map a player gets.
    pub const ALL: Self = Self {
        rocks: true,
        trees: true,
        ores: true,
        enemies: true,
    };
}

/// The groups `on` runs, in stream order.
#[must_use]
pub fn nauvis_groups(on: NauvisGroups) -> Vec<&'static [usize]> {
    NAUVIS_GROUPS
        .iter()
        .copied()
        .filter(|g| match g[0] {
            FISH => true,
            HUGE_ROCK | BIG_ROCK => on.rocks,
            p if p >= FIRST_RESOURCE => on.ores,
            p if p >= FIRST_ENEMY => on.enemies,
            _ => on.trees,
        })
        .collect()
}

/// Whether a prototype is a rock, a tree, a spawner or a worm, the ones that
/// collide with each other (the `object` layers) and with water.
#[must_use]
pub fn is_object(proto: usize) -> bool {
    proto != FISH && !is_resource(proto)
}

/// Whether a prototype is one of the six resources, which collide only with
/// each other (the `resource` layer).
#[must_use]
pub fn is_resource(proto: usize) -> bool {
    (FIRST_RESOURCE..NAUVIS_ENTITY_COUNT).contains(&proto)
}

/// Whether a tile's collision mask blocks the prototype. Rocks, trees,
/// spawners and worms collide with water (`item`, `player`, `water_tile`),
/// and the resources with its `resource` layer; fish, whose mask is
/// `ground_tile`, with land.
#[must_use]
pub fn tile_blocks(proto: usize, tile: NauvisTile) -> bool {
    is_water_tile(tile) == (proto != FISH)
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
        (FIRST_TREE..FIRST_ENEMY).contains(&self.proto)
    }

    /// Whether it is one of the three rocks.
    #[must_use]
    pub fn is_rock(&self) -> bool {
        (HUGE_ROCK..FIRST_TREE).contains(&self.proto)
    }

    /// Whether it is a spawner or a worm.
    #[must_use]
    pub fn is_enemy(&self) -> bool {
        (FIRST_ENEMY..FIRST_RESOURCE).contains(&self.proto)
    }

    /// Whether it is one of the six resources.
    #[must_use]
    pub fn is_resource(&self) -> bool {
        is_resource(self.proto)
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
    /// The enemy fields, read only when the enemy groups run.
    pub enemies: Option<&'a NauvisEnemyFields<'a>>,
    /// The resource fields. `None` reads every resource's probability as 0,
    /// which is what a real surface computes with every resource at size 0:
    /// the resource groups still draw their rolls and place nothing.
    pub resources: Option<&'a NauvisResourceFields>,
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
    /// The six enemy probabilities at every tile, one batch each, made the
    /// first time a spawner or worm asks.
    enemies: Option<ChunkEnemies>,
    /// The six resource fields over the chunk, made the first time a
    /// resource asks.
    resources: Option<ChunkResources<'a>>,
    cx: i64,
    cy: i64,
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
            enemies: None,
            resources: None,
            cx,
            cy,
        }
    }

    /// Resource `proto`'s probability at tile `(tx, ty)`.
    fn resource_probability(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        let Some(fields) = self.fields.resources else {
            return 0.0;
        };
        let (cx, cy) = (self.cx, self.cy);
        self.resources
            .get_or_insert_with(|| fields.chunk(cx, cy))
            .probability(proto - FIRST_RESOURCE, tx, ty)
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
            p if p >= FIRST_RESOURCE => self.resource_probability(p, tx, ty),
            p if p >= FIRST_ENEMY => {
                let (fields, cx, cy) = (self.fields.enemies, self.cx, self.cy);
                let e = self.enemies.get_or_insert_with(|| {
                    ChunkEnemies::new(fields.expect("the enemy fields"), cx, cy)
                });
                e.probability[p - FIRST_ENEMY][i]
            }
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

    /// A resource is placed only where its richness is above 0.
    fn richness_positive(&mut self, proto: usize, tx: i64, ty: i64) -> bool {
        self.richness(proto, tx, ty) >= 1.0
    }

    /// A resource's richness (read only to break a probability tie, and to
    /// check a successful roll); 0 for the rest, which set none.
    fn richness(&mut self, proto: usize, tx: i64, ty: i64) -> f64 {
        match self.fields.resources {
            #[allow(clippy::cast_precision_loss)]
            Some(f) if is_resource(proto) => {
                f.richness(proto - FIRST_RESOURCE, tx as f64, ty as f64)
            }
            _ => 0.0,
        }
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
    /// [`Apply::RealSurface`] without the resources' tree removal. A control.
    NoTreeRemoval,
    /// [`Apply::RealSurface`] with a resource's tree search requiring a real
    /// overlap, so a tree whose box only touches the searched tiles is not
    /// found. A control.
    TreeRemovalOverlap,
}

/// The surface the apply step tests against: every placed entity, bucketed
/// by the tile its position is on.
struct Surface<'a> {
    rule: Apply,
    /// The cliffs standing before each chunk's entities, which the
    /// resources can still remove.
    cliffs: Option<LiveCliffs>,
    /// How the resources remove cliffs.
    cliff_rules: CliffApply,
    /// The chunk whose queue is being applied.
    chunk: (i64, i64),
    /// The starting positions the resources' tree removal measures from.
    starts: &'a [Point],
    placed: Vec<NauvisPlaced>,
    /// Whether each placed entity is still there (a resource can remove a
    /// tree).
    alive: Vec<bool>,
    /// Each placed tree's odds of surviving the resources' rolls so far.
    survival: Vec<f64>,
    buckets: BTreeMap<(i64, i64), Vec<usize>>,
    /// The spawners and worms, bucketed apart: their boxes reach
    /// [`ENEMY_REACH`].
    enemy_buckets: BTreeMap<(i64, i64), Vec<usize>>,
    /// The resources, bucketed apart: they collide only with each other.
    resource_buckets: BTreeMap<(i64, i64), Vec<usize>>,
}

impl<'a> Surface<'a> {
    fn new(rule: Apply, starts: &'a [Point]) -> Self {
        Self {
            rule,
            cliffs: None,
            cliff_rules: CliffApply::GAME,
            chunk: (0, 0),
            starts,
            placed: Vec::new(),
            alive: Vec::new(),
            survival: Vec::new(),
            buckets: BTreeMap::new(),
            enemy_buckets: BTreeMap::new(),
            resource_buckets: BTreeMap::new(),
        }
    }

    fn collides(&self, b: [i64; 4]) -> bool {
        if self.rule == Apply::Preview {
            return false;
        }
        let enemy_reach = if self.rule == Apply::MapGenBoxOccupied {
            ENEMY_MAP_GEN_REACH
        } else {
            ENEMY_REACH
        };
        self.collides_in(&self.buckets, MAX_REACH, b)
            || (!self.enemy_buckets.is_empty()
                && self.collides_in(&self.enemy_buckets, enemy_reach, b))
    }

    fn collides_in(
        &self,
        buckets: &BTreeMap<(i64, i64), Vec<usize>>,
        reach: i64,
        b: [i64; 4],
    ) -> bool {
        let edge = i64::from(self.rule == Apply::StrictOverlap);
        let one = super::generate::FIXED_ONE;
        let (x0, x1) = (
            (b[0] - reach).div_euclid(one),
            (b[2] + reach).div_euclid(one),
        );
        let (y0, y1) = (
            (b[1] - reach).div_euclid(one),
            (b[3] + reach).div_euclid(one),
        );
        for by in y0..=y1 {
            for bx in x0..=x1 {
                let Some(list) = buckets.get(&(bx, by)) else {
                    continue;
                };
                for &k in list {
                    let o = self.placed[k].bounds;
                    if self.alive[k]
                        && b[0] + edge <= o[2]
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
        let resource = is_resource(q.proto);
        // The new entity is tested with its map-gen box, and occupies its
        // collision box once placed. Fish collides with no entity; a
        // resource only with the resources.
        if object && self.collides(q.bounds(&NAUVIS_AUTOPLACERS)) {
            return;
        }
        if object
            && self.rule != Apply::Preview
            && self.cliff_rules.block
            && self
                .cliffs
                .as_ref()
                .is_some_and(|c| c.meets(q.bounds(&NAUVIS_AUTOPLACERS)))
        {
            return;
        }
        if resource
            && self.rule != Apply::Preview
            && self.collides_in(
                &self.resource_buckets,
                RESOURCE_REACH,
                q.bounds(&NAUVIS_AUTOPLACERS),
            )
        {
            return;
        }
        let c = if self.rule == Apply::MapGenBoxOccupied {
            NAUVIS_AUTOPLACERS[q.proto].map_gen_box
        } else {
            collision_box(q.proto)
        };
        let bounds = [q.x + c.left, q.y + c.top, q.x + c.right, q.y + c.bottom];
        if object || resource {
            let one = super::generate::FIXED_ONE;
            let key = (q.x.div_euclid(one), q.y.div_euclid(one));
            let buckets = if resource {
                &mut self.resource_buckets
            } else if q.proto >= FIRST_ENEMY {
                &mut self.enemy_buckets
            } else {
                &mut self.buckets
            };
            buckets.entry(key).or_default().push(self.placed.len());
        }
        self.placed.push(NauvisPlaced {
            proto: q.proto,
            x: q.x,
            y: q.y,
            bounds,
        });
        self.alive.push(true);
        self.survival.push(1.0);
        if resource {
            self.remove_trees(q.proto, q.x, q.y, bounds);
            if self.cliff_rules.removal {
                self.remove_cliffs(bounds);
            }
        }
    }

    /// A resource's cliff removal (`ResourceEntity::postSetup`,
    /// `cliff_removal_probability` 1): every standing cliff whose live
    /// oriented box meets the resource's collision box widened outward to
    /// whole tiles is destroyed, and a neighbour trimmed by that destroys
    /// itself when its smaller box meets a rock, tree, spawner or worm
    /// standing now (`Cliff::destroyEnd`).
    fn remove_cliffs(&mut self, bounds: [i64; 4]) {
        let Some(mut cliffs) = self.cliffs.take() else {
            return;
        };
        let one = super::generate::FIXED_ONE;
        let b = [
            bounds[0].div_euclid(one) * one,
            bounds[1].div_euclid(one) * one,
            (bounds[2] + one - 1).div_euclid(one) * one,
            (bounds[3] + one - 1).div_euclid(one) * one,
        ];
        let self_destroy = self.cliff_rules.self_destroy;
        cliffs.remove_reached(b, self_destroy, &mut |cb, rot| self.object_meets(cb, rot));
        self.cliffs = Some(cliffs);
    }

    /// Move to `chunk`'s queue: its cliffs are created first
    /// (`applyCliffs`), and one whose queued box meets an entity an earlier
    /// chunk placed is destroyed.
    fn start_chunk(&mut self, chunk: (i64, i64)) {
        self.chunk = chunk;
        let Some(mut cliffs) = self.cliffs.take() else {
            return;
        };
        let r = self.cliff_rules;
        cliffs.apply_chunk(chunk, r.entity_half, r.self_destroy, &mut |cb, rot| {
            self.object_meets(cb, rot)
        });
        self.cliffs = Some(cliffs);
    }

    /// Whether a standing rock, tree, spawner or worm's collision box meets
    /// an oriented box.
    fn object_meets(&self, cb: &FixedBox, rot: RotationWord) -> bool {
        let aabb = crate::cliffs::collision::get_aabb(cb, rot);
        let a = [
            i64::from(aabb[0]),
            i64::from(aabb[1]),
            i64::from(aabb[2]),
            i64::from(aabb[3]),
        ];
        let one = super::generate::FIXED_ONE;
        for (buckets, reach) in [
            (&self.buckets, MAX_REACH),
            (&self.enemy_buckets, ENEMY_REACH),
        ] {
            // One tile more on each side: the AABB truncates the rotated
            // corners, so the box can reach a unit past it.
            let (x0, x1) = (
                (a[0] - reach - one).div_euclid(one),
                (a[2] + reach + one).div_euclid(one),
            );
            let (y0, y1) = (
                (a[1] - reach - one).div_euclid(one),
                (a[3] + reach + one).div_euclid(one),
            );
            for by in y0..=y1 {
                for bx in x0..=x1 {
                    let Some(list) = buckets.get(&(bx, by)) else {
                        continue;
                    };
                    for &k in list {
                        if !self.alive[k] {
                            continue;
                        }
                        let o = self.placed[k].bounds;
                        #[allow(clippy::cast_possible_truncation)]
                        let eb: FixedBox = [o[0] as i32, o[1] as i32, o[2] as i32, o[3] as i32];
                        if box_collide(cb, rot, &eb, NO_ROTATION) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// A resource's tree removal (`ResourceEntity::postSetup`): every tree
    /// whose box meets the resource's collision box widened outward to whole
    /// tiles, touching included, rolls once against the surface's own random
    /// generator, and is destroyed on a hit. That generator is shared by the
    /// whole surface, so a roll depends on every draw before it in the whole
    /// generation, which a preview cannot know. So this is the expected
    /// outcome instead: each roll multiplies the tree's odds of surviving,
    /// and it goes when they fall below one half (as Gleba's stone,
    /// [`super::gleba`]).
    fn remove_trees(&mut self, proto: usize, x: i64, y: i64, bounds: [i64; 4]) {
        let edge = match self.rule {
            Apply::RealSurface | Apply::MapGenBoxOccupied => 0,
            Apply::TreeRemovalOverlap => 1,
            Apply::StrictOverlap | Apply::Preview | Apply::NoTreeRemoval => return,
        };
        let p = tree_removal_chance(proto - FIRST_RESOURCE, x, y, self.starts);
        if p <= 0.0 {
            return;
        }
        let one = super::generate::FIXED_ONE;
        // The collision box widened outward to whole tiles: an ore's own
        // tile, crude oil's 3 by 3.
        let b = [
            bounds[0].div_euclid(one) * one,
            bounds[1].div_euclid(one) * one,
            (bounds[2] + one - 1).div_euclid(one) * one,
            (bounds[3] + one - 1).div_euclid(one) * one,
        ];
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
                    let o = self.placed[k];
                    // A tree already gone keeps multiplying its odds, so
                    // they stay the odds of surviving every resource that
                    // reached it; it cannot come back.
                    if o.is_tree()
                        && b[0] + edge <= o.bounds[2]
                        && o.bounds[0] + edge <= b[2]
                        && b[1] + edge <= o.bounds[3]
                        && o.bounds[1] + edge <= b[3]
                    {
                        self.survival[k] *= 1.0 - p;
                        if self.survival[k] < 0.5 {
                            self.alive[k] = false;
                        }
                    }
                }
            }
        }
    }
}

/// Each chunk's queue, in the order given, running `groups`.
///
/// The queue does not depend on the apply step, so the resources a real
/// surface places can be read from it before the cliffs, which the
/// resources remove ([`placed_resources`]).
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
/// real surface does, with the resources' tree removal measured from
/// `starts`. Returns every entity still standing, in apply order.
#[must_use]
pub fn place_chunks(
    fields: &NauvisEntityFields<'_>,
    tiles: NauvisTiles<'_>,
    chunks: &[(i64, i64)],
    groups: &[&[usize]],
    starts: &[Point],
) -> Vec<NauvisPlaced> {
    apply(
        &queue_chunks(fields, tiles, chunks, groups),
        Apply::RealSurface,
        starts,
    )
}

/// How the entity apply step treats the cliffs standing on the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliffApply {
    /// The cliffs block rocks, trees, spawners and worms.
    pub block: bool,
    /// The resources remove the cliffs they reach.
    pub removal: bool,
    /// A cliff trimmed by a destroy destroys itself on an entity.
    pub self_destroy: bool,
    /// `applyCliffs` destroys a cliff whose queued box meets an entity of
    /// an earlier chunk.
    pub entity_half: bool,
}

impl CliffApply {
    /// What a real surface does.
    pub const GAME: Self = Self {
        block: true,
        removal: true,
        self_destroy: true,
        entity_half: true,
    };
}

/// Apply queues with `cliffs` standing, each from the start of its own
/// chunk in columns order: they block the rocks, trees, spawners and worms
/// of that chunk and later ones, and the resources remove them as `rules`
/// says. Returns every entity still standing, in apply order, and the
/// cliffs left.
#[must_use]
pub fn place_chunks_with_cliffs(
    queues: &[Vec<Queued>],
    chunks: &[(i64, i64)],
    starts: &[Point],
    cliffs: &[QueuedCliff],
    rules: CliffApply,
) -> (Vec<NauvisPlaced>, Vec<StandingCliff>) {
    let (placed, left) = apply_with_cliffs(
        queues,
        chunks,
        Apply::RealSurface,
        starts,
        Some((cliffs, rules)),
    );
    (
        placed
            .into_iter()
            .filter_map(|(p, alive, _)| alive.then_some(p))
            .collect(),
        left,
    )
}

/// The resources a real surface places from `queues`: they collide only
/// with each other, so nothing else in the queue or on the surface moves
/// them, cliffs included.
#[must_use]
pub fn placed_resources(queues: &[Vec<Queued>]) -> Vec<NauvisPlaced> {
    let mut surface = Surface::new(Apply::RealSurface, &[]);
    for q in queues.iter().flatten().filter(|q| is_resource(q.proto)) {
        surface.apply(q);
    }
    surface.placed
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

/// Apply queues in order under `rule`, with the resources' tree removal
/// measured from `starts`. Returns every entity still standing, in apply
/// order.
#[must_use]
pub fn apply(queues: &[Vec<Queued>], rule: Apply, starts: &[Point]) -> Vec<NauvisPlaced> {
    apply_with_odds(queues, rule, starts)
        .into_iter()
        .filter_map(|(p, alive, _)| alive.then_some(p))
        .collect()
}

/// [`apply`], keeping every entity ever placed, each with whether it still
/// stands and its odds of having survived the resources' tree removal (1
/// for anything no resource reached).
#[must_use]
pub fn apply_with_odds(
    queues: &[Vec<Queued>],
    rule: Apply,
    starts: &[Point],
) -> Vec<(NauvisPlaced, bool, f64)> {
    apply_with_cliffs(queues, &[], rule, starts, None).0
}

/// [`apply_with_odds`] with the cliffs standing: `chunks[i]` is the chunk
/// `queues[i]` belongs to.
#[must_use]
pub fn apply_with_cliffs(
    queues: &[Vec<Queued>],
    chunks: &[(i64, i64)],
    rule: Apply,
    starts: &[Point],
    cliffs: Option<(&[QueuedCliff], CliffApply)>,
) -> (Vec<(NauvisPlaced, bool, f64)>, Vec<StandingCliff>) {
    let mut surface = Surface::new(rule, starts);
    if let Some((c, rules)) = cliffs {
        surface.cliffs = Some(LiveCliffs::new(c));
        surface.cliff_rules = rules;
    }
    for (i, queue) in queues.iter().enumerate() {
        surface.start_chunk(chunks.get(i).copied().unwrap_or((0, 0)));
        for q in queue {
            surface.apply(q);
        }
    }
    let Surface {
        placed,
        alive,
        survival,
        cliffs,
        ..
    } = surface;
    (
        placed
            .into_iter()
            .zip(alive)
            .zip(survival)
            .map(|((p, a), s)| (p, a, s))
            .collect(),
        cliffs.map_or_else(Vec::new, |c| c.standing()),
    )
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
        assert_eq!(
            &NAUVIS_ENTITY_NAMES[FIRST_TREE..FIRST_ENEMY],
            &NAUVIS_TREES[..]
        );
        assert_eq!(
            &NAUVIS_ENTITY_NAMES[FIRST_ENEMY..FIRST_RESOURCE],
            &NAUVIS_ENEMY_NAMES[..]
        );
        assert_eq!(
            &NAUVIS_ENTITY_NAMES[FIRST_RESOURCE..],
            &NAUVIS_RESOURCE_ENTITY_NAMES[..]
        );
        assert_eq!(NAUVIS_GROUPS.len(), 7 + NAUVIS_TREES.len());
    }

    /// Touching boxes collide; boxes a 1/256 tile apart do not. A forest tree
    /// is tested with its map-gen box and occupies its collision box.
    #[test]
    fn touching_boxes_collide() {
        let mut s = Surface::new(Apply::RealSurface, &[]);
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
