//! Nauvis's rocks and trees (#16) against a REAL surface: the probability
//! fields at tier 1, the autoplacer facts the generator relies on, and every
//! fish, rock and tree replayed through the game's per-chunk generator and its
//! apply step.
//!
//! Ground truth is `oracle-nauvis-real-surface-trees.seed123456.json`
//! (`scripts/probes/nauvis-real-surface-entities`): every fish, rock and tree
//! on a generated surface over -512..511 at map seed 123456, with enemies,
//! cliffs and the six resources off, so nothing later in the stream takes a
//! graded entity's place.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::{count_exact_bits, load_captured_at};
use crate::at::At;
use crate::cliffs::catalog::{CliffControls, CliffSettings};
use crate::cliffs::fields::NauvisCliffFields;
use crate::cliffs::standing::StandingCliff;
use crate::distance_from_nearest_point::Point;
use crate::enemies::autoplace::NauvisEnemyFields;
use crate::enemies::catalog::DEFAULT_STARTING_AREA_RADIUS;
use crate::enemies::field::{EnemyBaseField, EnemyFieldParams};
use crate::expressions::nauvis_climate::{Aux, AuxParams};
use crate::expressions::nauvis_map_type::{NauvisElevation, NauvisOverrides};
use crate::expressions::nauvis_stack::{NauvisCtx, NauvisStack};
use crate::placement::generate::{Positioning, FIXED_ONE};
use crate::placement::nauvis::{
    apply_with_cliffs, collision_box, columns, nauvis_groups, placed_resources, queue_chunks, rows,
    Apply, CliffApply, NauvisEntityFields, NauvisGroups, NauvisPlaced, CRUDE_OIL, FIRST_ENEMY,
    FIRST_RESOURCE, FIRST_TREE, FISH, NAUVIS_AUTOPLACERS, NAUVIS_ENTITY_NAMES, NAUVIS_GROUPS,
    STONE,
};
use crate::placement::nauvis_cliffs::{nauvis_cliffs, NauvisCliffRules, ResourceTiles};
use crate::resources::nauvis_entities::{NauvisResourceFields, NauvisResourceInputs};
use crate::rocks::field::{NauvisRockFields, RockFieldParams};
use crate::test_json::Json;
use crate::tiles::nauvis_catalog::{NauvisTile, NauvisTileCatalog, TILE_ORDER};
use crate::tiles::nauvis_correction::{nauvis_corrected_tiles, NAUVIS_CORRECTION_MARGIN_CHUNKS};
use crate::tiles::nauvis_resolve::{is_water_tile, nauvis_tile};
use crate::trees::entities::{NauvisTreeProbabilities, NAUVIS_TREES};
use crate::trees::field::{TreeBase, TreeFieldParams, TreeFields};
use std::collections::BTreeSet;

/// The trees arm: fish, rocks and trees on a real surface.
pub(super) const TREES_FIXTURE: &str =
    "test/fixtures/oracle-nauvis-real-surface-trees.seed123456.json";

/// The default arm: every entity on the map a player gets.
pub(super) const DEFAULT_FIXTURE: &str =
    "test/fixtures/oracle-nauvis-real-surface-entities-default.seed123456.json";

/// Nauvis's surface seed is the map seed.
pub(super) const SEED: u32 = 123_456;

/// The tree and rock fields against `calculate_tile_properties` on the real
/// surface: an exact f32 count per field over every position.
///
/// The pool is weighted to where the fields are not flat: 512 positions
/// anywhere, then up to 64 where each rock and tree probability is above 0.
/// Only the point kernel is graded here; the grid kernel the generator reads
/// is graded by the placement replay.
#[test]
fn nauvis_tree_and_rock_fields_match_the_game() {
    let fixture = load_captured_at(TREES_FIXTURE, "2.1.23");
    assert_eq!(fixture.get("surfaceSeed").as_f64(), f64::from(SEED));
    let positions: Vec<At> = fixture
        .get("positions")
        .as_array()
        .iter()
        .map(|p| {
            let xy = p.as_array();
            At::point(xy[0].as_f64(), xy[1].as_f64())
        })
        .collect();
    let n = positions.len();
    let base = TreeBase::new(&TreeFieldParams::defaults(SEED));
    let fields = TreeFields::new(&base);
    let trees = NauvisTreeProbabilities::new(&fields);
    let rocks = NauvisRockFields::new(&RockFieldParams::defaults(SEED));
    let aux = Aux::new(&AuxParams {
        seed0: SEED,
        segmentation_multiplier: 1.0,
        frequency: 1.0,
        bias: 0.0,
        overrides: NauvisOverrides::default(),
    });
    let terms: Vec<_> = positions.iter().map(|&at| trees.terms_at(at)).collect();
    let tree_p: Vec<[f64; 20]> = positions
        .iter()
        .zip(&terms)
        .map(|(&at, t)| trees.all_from(t, at))
        .collect();
    let rock_p: Vec<_> = positions
        .iter()
        .map(|&at| rocks.probabilities_at(at))
        .collect();

    let want = fixture.get("fields");
    let mut graded = Vec::new();
    let mut grade = |name: &str, got: Vec<f64>| {
        let c = count_exact_bits(&got, want.get(name).as_array());
        eprintln!("nauvis {name}: {c} of {n}");
        graded.push((name.to_string(), c));
    };
    grade("temperature", terms.iter().map(|t| t.temperature).collect());
    grade("moisture", terms.iter().map(|t| t.moisture).collect());
    grade("aux", positions.iter().map(|&at| aux.eval_at(at)).collect());
    grade(
        "tree_small_noise",
        terms.iter().map(|t| t.small_noise).collect(),
    );
    grade(
        "trees_forest_path_cutout_faded",
        terms.iter().map(|t| t.cutout_faded).collect(),
    );
    grade(
        "rock_density",
        positions
            .iter()
            .map(|&at| rocks.rock_density_at(at))
            .collect(),
    );
    grade(
        "entity:big-rock:probability",
        rock_p.iter().map(|p| p.big).collect(),
    );
    grade(
        "entity:big-sand-rock:probability",
        rock_p.iter().map(|p| p.sand).collect(),
    );
    grade(
        "entity:huge-rock:probability",
        rock_p.iter().map(|p| p.huge).collect(),
    );
    for (k, name) in NAUVIS_TREES.iter().enumerate() {
        grade(
            &format!("entity:{name}:probability"),
            tree_p.iter().map(|p| p[k]).collect(),
        );
    }
    let misses: Vec<_> = graded.iter().filter(|(_, c)| *c != n).collect();
    assert!(misses.is_empty(), "{misses:?} of {n}");
    assert_eq!(n, 1873);

    // Non-vacuity: each probability is above 0 at some positions and not at
    // all of them, so an exact count is not a flat field matching a flat
    // field. Frozen per field, in fixture order.
    let positive = |v: Vec<f64>| v.iter().filter(|p| **p > 0.0).count();
    let mut counts = vec![
        positive(rock_p.iter().map(|p| p.big).collect()),
        positive(rock_p.iter().map(|p| p.sand).collect()),
        positive(rock_p.iter().map(|p| p.huge).collect()),
    ];
    for k in 0..NAUVIS_TREES.len() {
        counts.push(positive(tree_p.iter().map(|p| p[k]).collect()));
    }
    eprintln!("positive: {counts:?}");
    assert_eq!(counts, POSITIVE);
}

/// How many of the 1,873 positions each probability is above 0 at: big-rock,
/// big-sand-rock, huge-rock, then [`NAUVIS_TREES`] in order.
const POSITIVE: [usize; 23] = [
    188, 68, 150, 140, 66, 64, 206, 87, 142, 337, 76, 244, 67, 122, 10, 7, 77, 2, 565, 469, 151,
    865, 382,
];

/// The autoplacer facts the generator relies on, against the prototypes as
/// the game reports them at runtime: every Nauvis entity autoplacer's
/// `order` (so the stream order, the later groups included), and for the
/// twenty-four placed here their positioning, both boxes, collision layers,
/// mask flags, control and tile restriction, and every tile's layers.
#[test]
fn nauvis_autoplacer_facts_match_the_game() {
    let fixture = load_captured_at(TREES_FIXTURE, "2.1.23");
    let autoplacers = fixture.get("autoplacers").as_array();
    let fact = |name: &str| {
        autoplacers
            .iter()
            .find(|a| a.get("name").as_str() == name)
            .unwrap_or_else(|| panic!("no autoplacer {name}"))
    };
    // The whole stream, sorted as `prepareAutoplacers` sorts it: (order,
    // name), bytewise. The resources, spawners and worms come after the
    // trees, so nothing they draw reaches the groups placed here.
    let mut orders: Vec<(String, String)> = autoplacers
        .iter()
        .map(|a| {
            (
                a.get("order").as_str().to_string(),
                a.get("name").as_str().to_string(),
            )
        })
        .collect();
    orders.sort();
    let names: Vec<&str> = orders.iter().map(|(_, n)| n.as_str()).collect();
    let mut want: Vec<&str> = NAUVIS_ENTITY_NAMES[..FIRST_ENEMY].to_vec();
    want.extend(&NAUVIS_ENTITY_NAMES[FIRST_RESOURCE..=STONE]);
    want.extend(&NAUVIS_ENTITY_NAMES[FIRST_ENEMY..FIRST_RESOURCE]);
    want.extend(&NAUVIS_ENTITY_NAMES[CRUDE_OIL..]);
    assert_eq!(names, want);
    // Our groups are the runs of equal `order`.
    let index = |name: &str| {
        NAUVIS_ENTITY_NAMES
            .iter()
            .position(|n| *n == name)
            .expect("a placed name")
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut last = "";
    for (order, name) in &orders {
        let k = index(name);
        match groups.last_mut() {
            Some(g) if last == order => g.push(k),
            _ => groups.push(vec![k]),
        }
        last = order;
    }
    let ours: Vec<Vec<usize>> = NAUVIS_GROUPS.iter().map(|g| g.to_vec()).collect();
    assert_eq!(groups, ours);
    // The six resources are on the `resource` layer alone, with no tile
    // restriction and no control (a size-0 resource control does not drop a
    // group), at the tile centre, with the same box for both.
    for (k, name) in NAUVIS_ENTITY_NAMES.iter().enumerate().skip(FIRST_RESOURCE) {
        let a = fact(name);
        assert_eq!(a.get("type").as_str(), "resource", "{name}");
        let order = if k < CRUDE_OIL { "b" } else { "c" };
        assert_eq!(a.get("order").as_str(), order, "{name}");
        assert_eq!(a.get("control").as_str(), "", "{name}");
        assert!(!a.get("offGrid").as_bool(), "{name}");
        assert_eq!(NAUVIS_AUTOPLACERS[k].positioning, Positioning::Resource);
        let layers: Vec<&str> = a
            .get("collisionLayers")
            .as_array()
            .iter()
            .map(Json::as_str)
            .collect();
        assert_eq!(layers, ["resource"], "{name}");
        assert_eq!(a.get("tileRestriction"), &Json::Obj(Vec::new()), "{name}");
        let fixed = |v: &Json| (v.as_f64() * FIXED_ONE as f64) as i64;
        let boxed = |key: &str| {
            let b = a.get(key).as_array();
            [fixed(&b[0]), fixed(&b[1]), fixed(&b[2]), fixed(&b[3])]
        };
        let (m, c) = (NAUVIS_AUTOPLACERS[k].map_gen_box, collision_box(k));
        assert_eq!(
            boxed("mapGenBox"),
            [m.left, m.top, m.right, m.bottom],
            "{name}"
        );
        assert_eq!(boxed("collisionBox"), [c.left, c.top, c.right, c.bottom]);
    }

    for (k, name) in NAUVIS_ENTITY_NAMES[..FIRST_RESOURCE].iter().enumerate() {
        let a = fact(name);
        let ap = NAUVIS_AUTOPLACERS[k];
        assert_eq!(
            a.get("offGrid").as_bool(),
            ap.positioning == Positioning::OffGrid,
            "{name}"
        );
        // A grid entity snaps by its collision box's width in tiles: even to
        // the tile corner (fish, 1.5 tiles, so 2), odd to the centre (the
        // spawners, 4.4 tiles, so 5).
        if ap.positioning != Positioning::OffGrid {
            let cb = a.get("collisionBox").as_array();
            let tiles = (cb[2].as_f64() - cb[0].as_f64()).ceil();
            let odd = tiles % 2.0 == 1.0;
            assert_eq!(ap.positioning == Positioning::GridCentre, odd, "{name}");
        }
        assert_ne!(a.get("type").as_str(), "resource", "{name}");
        let fixed = |v: &Json| (v.as_f64() * FIXED_ONE as f64) as i64;
        let boxed = |key: &str| {
            let b = a.get(key).as_array();
            [fixed(&b[0]), fixed(&b[1]), fixed(&b[2]), fixed(&b[3])]
        };
        let (m, c) = (ap.map_gen_box, collision_box(k));
        assert_eq!(
            boxed("mapGenBox"),
            [m.left, m.top, m.right, m.bottom],
            "{name}"
        );
        assert_eq!(
            boxed("collisionBox"),
            [c.left, c.top, c.right, c.bottom],
            "{name}"
        );
        assert_eq!(a.get("placementDensity").as_f64(), 1.0);
        // Lua writes an empty table as {}: no restriction.
        assert_eq!(a.get("tileRestriction"), &Json::Obj(Vec::new()), "{name}");
        let layers: Vec<&str> = a
            .get("collisionLayers")
            .as_array()
            .iter()
            .map(Json::as_str)
            .collect();
        let flags = a.get("maskFlags");
        assert!(!flags.get("notCollidingWithItself").as_bool());
        assert!(!flags.get("considerTileTransitions").as_bool());
        if k == FISH {
            assert_eq!(layers, ["ground_tile"]);
            assert!(flags.get("collidingWithTilesOnly").as_bool());
            assert_eq!(a.get("control").as_str(), "");
        } else {
            assert_eq!(
                layers,
                [
                    "is_lower_object",
                    "is_object",
                    "item",
                    "meltable",
                    "object",
                    "player",
                    "water_tile"
                ],
                "{name}"
            );
            assert!(!flags.get("collidingWithTilesOnly").as_bool());
            let control = if k < FIRST_TREE {
                "rocks"
            } else if k < FIRST_ENEMY {
                "trees"
            } else {
                "enemy-base"
            };
            assert_eq!(a.get("control").as_str(), control, "{name}");
        }
    }
    assert_eq!(nauvis_groups(NauvisGroups::ALL), NAUVIS_GROUPS);
    let none = NauvisGroups {
        rocks: false,
        trees: false,
        ores: false,
        enemies: false,
    };
    assert_eq!(nauvis_groups(none), [&[FISH][..]]);

    // The tiles: land is `ground_tile` alone, and both waters carry the
    // layers that block a rock or a tree and none that blocks a fish.
    let tiles = fixture.get("tiles");
    for t in TILE_ORDER {
        let layers: Vec<&str> = tiles
            .get(t.name())
            .as_array()
            .iter()
            .map(Json::as_str)
            .collect();
        if is_water_tile(t) {
            assert_eq!(
                layers,
                [
                    "doodad",
                    "floor",
                    "item",
                    "player",
                    "resource",
                    "water_tile"
                ],
                "{t:?}"
            );
        } else {
            assert_eq!(layers, ["ground_tile"], "{t:?}");
        }
    }
}

/// The game's entities in a window of a real-surface fixture: (name, x, y) in
/// 1/256 tile, for each entity whose tile is in `x` by `y` (half-open).
pub(super) fn game_entities(
    fixture: &Json,
    x: (i64, i64),
    y: (i64, i64),
) -> BTreeSet<(String, i64, i64)> {
    let names: Vec<String> = fixture
        .get("names")
        .as_array()
        .iter()
        .map(|n| n.as_str().to_string())
        .collect();
    fixture
        .get("entities")
        .as_array()
        .iter()
        .filter_map(|e| {
            let e = e.as_array();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (k, ex, ey) = (
                e[0].as_f64() as usize,
                e[1].as_f64() as i64,
                e[2].as_f64() as i64,
            );
            inside(ex, ey, x, y).then(|| (names[k].clone(), ex, ey))
        })
        .collect()
}

/// Whether a 1/256-tile position's tile is in `x` by `y` (half-open).
pub(super) fn inside(ex: i64, ey: i64, x: (i64, i64), y: (i64, i64)) -> bool {
    let (tx, ty) = (ex.div_euclid(256), ey.div_euclid(256));
    (x.0..x.1).contains(&tx) && (y.0..y.1).contains(&ty)
}

/// Everything one replay needs, built once.
pub(super) struct Replay {
    stack: NauvisStack,
    catalog: NauvisTileCatalog,
    base: TreeBase,
    rocks: NauvisRockFields,
    enemy: EnemyBaseField,
    resources: NauvisResourceFields,
    cliffs: NauvisCliffFields,
}

impl Replay {
    pub(super) fn new() -> Self {
        Self::with_ctx(NauvisCtx::defaults(SEED))
    }

    /// Everything a replay of the map `ctx` describes needs.
    pub(super) fn with_ctx(ctx: NauvisCtx) -> Self {
        Self {
            stack: NauvisStack::new(&ctx),
            catalog: NauvisTileCatalog::new(SEED),
            base: TreeBase::new(&ctx.tree_params()),
            rocks: NauvisRockFields::new(&ctx.rock_params()),
            enemy: EnemyBaseField::new(&EnemyFieldParams::defaults(SEED)),
            resources: NauvisResourceFields::new(&ctx.resource_inputs()),
            cliffs: NauvisCliffFields::new(&ctx.cliff_params()),
        }
    }

    /// This replay with its ore patches reading `elevation` instead, whatever
    /// the tiles read.
    pub(super) fn with_resource_elevation(mut self, ctx: &NauvisCtx, e: NauvisElevation) -> Self {
        self.resources = NauvisResourceFields::new(&NauvisResourceInputs {
            elevation: e,
            ..ctx.resource_inputs()
        });
        self
    }

    /// The tile stack.
    pub(super) fn stack(&self) -> &NauvisStack {
        &self.stack
    }

    /// The tile catalog.
    pub(super) fn catalog(&self) -> &NauvisTileCatalog {
        &self.catalog
    }

    /// The tree layer's inputs.
    pub(super) fn tree_base(&self) -> &TreeBase {
        &self.base
    }

    /// The rock fields.
    pub(super) fn rocks(&self) -> &NauvisRockFields {
        &self.rocks
    }

    /// The cliff fields.
    pub(super) fn cliff_fields(&self) -> &NauvisCliffFields {
        &self.cliffs
    }

    /// The enemy-base field, the default map's.
    pub(super) fn enemy(&self) -> &EnemyBaseField {
        &self.enemy
    }

    /// Every entity ever placed over a window, as [`Replay::place`] runs
    /// it, whose tile is in the window: whether it still stands, and its
    /// odds of surviving the resources' tree removal.
    pub(super) fn place_with_odds(
        &self,
        x: (i64, i64),
        y: (i64, i64),
        case: Case,
    ) -> Vec<(NauvisPlaced, bool, f64)> {
        self.place_all(x, y, case).0
    }

    /// [`Replay::place_with_odds`], and the cliffs kept over the same
    /// chunks when `case.cliffs` places them (every one, not only the
    /// window's).
    pub(super) fn place_all(
        &self,
        x: (i64, i64),
        y: (i64, i64),
        case: Case,
    ) -> (Vec<(NauvisPlaced, bool, f64)>, Vec<StandingCliff>) {
        let ring = case.ring;
        let cx = (x.0.div_euclid(32) - ring, (x.1 - 1).div_euclid(32) + ring);
        let cy = (y.0.div_euclid(32) - ring, (y.1 - 1).div_euclid(32) + ring);
        // The cliff cells are placed one chunk past the kept ones, on
        // corrected tiles there too.
        let tr = i64::from(case.cliffs.is_some()) * case.cliff_tile_ring;
        let (ox, oy) = ((cx.0 - tr) * 32, (cy.0 - tr) * 32);
        let (w, h) = (
            (cx.1 - cx.0 + 1 + 2 * tr) * 32,
            (cy.1 - cy.0 + 1 + 2 * tr) * 32,
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tiles: Vec<NauvisTile> = if case.raw {
            (oy..oy + h)
                .flat_map(|ty| (ox..ox + w).map(move |tx| (tx, ty)))
                .map(|(tx, ty)| {
                    nauvis_tile(&self.stack, &self.catalog, At::tile(tx as i32, ty as i32))
                })
                .collect()
        } else {
            nauvis_corrected_tiles(
                &self.stack,
                &self.catalog,
                (ox as i32, oy as i32),
                (w as u32, h as u32),
                NAUVIS_CORRECTION_MARGIN_CHUNKS,
            )
        };
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let at = |tx: i64, ty: i64| {
            ((ox..ox + w).contains(&tx) && (oy..oy + h).contains(&ty))
                .then(|| tiles[((ty - oy) * w + (tx - ox)) as usize])
        };
        let fields = TreeFields::new(&self.base);
        let trees = NauvisTreeProbabilities::new(&fields);
        let enemies = NauvisEnemyFields {
            field: &self.enemy,
            starting_area_radius: DEFAULT_STARTING_AREA_RADIUS,
        };
        let sources = NauvisEntityFields {
            trees: &trees,
            rocks: &self.rocks,
            exact: case.exact,
            climate: None,
            enemies: Some(&enemies),
            resources: case.resources.then_some(&self.resources),
        };
        let chunks = if case.rows {
            rows(cx, cy)
        } else {
            columns(cx, cy)
        };
        let groups: Vec<&[usize]> = nauvis_groups(case.groups)
            .into_iter()
            .filter(|g| !(case.no_fish && g[0] == FISH))
            .collect();
        let queues = queue_chunks(&sources, &at, &chunks, &groups);
        let cliffs = case.cliffs.map_or_else(Vec::new, |rules| {
            let resources = if rules.fold_removal {
                ResourceTiles::new(&placed_resources(&queues))
            } else {
                ResourceTiles::default()
            };
            nauvis_cliffs(
                &self.cliffs,
                &CliffControls::defaults(),
                &CliffSettings::defaults(),
                &at,
                &resources,
                (cx, cy),
                rules,
            )
        });
        let (placed, left) = apply_with_cliffs(
            &queues,
            &chunks,
            case.rule,
            &[Point { x: 0.0, y: 0.0 }],
            case.cliffs.map(|_| (&cliffs[..], case.cliff_apply)),
        );
        (
            placed
                .into_iter()
                .filter(|(p, _, _)| inside(p.x, p.y, x, y))
                .collect(),
            left,
        )
    }

    /// Our entities over a window: the window's chunks plus `case.ring`
    /// chunks on each side, generated and applied as `case` says. Returns
    /// (name, x, y) for each one still standing whose tile is in the window.
    pub(super) fn place(
        &self,
        x: (i64, i64),
        y: (i64, i64),
        case: Case,
    ) -> BTreeSet<(String, i64, i64)> {
        self.place_with_odds(x, y, case)
            .iter()
            .filter(|(_, alive, _)| *alive)
            .map(|(p, _, _)| (p.name().to_string(), p.x, p.y))
            .collect()
    }
}

/// How one replay is run. [`Case::GAME`] is what a real surface does with
/// the trees arm's controls; each control changes one thing.
#[derive(Clone, Copy)]
pub(super) struct Case {
    pub(super) ring: i64,
    pub(super) rule: Apply,
    pub(super) rows: bool,
    pub(super) raw: bool,
    pub(super) no_fish: bool,
    pub(super) exact: bool,
    /// The groups the arm's controls leave on.
    pub(super) groups: NauvisGroups,
    /// Whether the six resources are at their default controls. Off, every
    /// resource probability is 0, as with every resource at size 0: the
    /// trees and enemies arms.
    pub(super) resources: bool,
    /// The cliffs, under these rules; `None` for an arm with them off.
    pub(super) cliffs: Option<NauvisCliffRules>,
    /// How the entity apply step treats the cliffs.
    pub(super) cliff_apply: CliffApply,
    /// How many chunks past the entity chunks the tiles are corrected when
    /// the cliffs are on.
    pub(super) cliff_tile_ring: i64,
}

impl Case {
    /// The trees arm: the enemies off (the resource group runs, as it always
    /// does, but its rolls come after the trees).
    pub(super) const GAME: Self = Self {
        ring: 1,
        rule: Apply::RealSurface,
        rows: false,
        raw: false,
        no_fish: false,
        exact: false,
        groups: NauvisGroups {
            rocks: true,
            trees: true,
            ores: true,
            enemies: false,
        },
        resources: false,
        cliffs: None,
        cliff_apply: CliffApply::GAME,
        cliff_tile_ring: 1,
    };
}

/// (matched, ours, game) over every name.
pub(super) fn total(
    ours: &BTreeSet<(String, i64, i64)>,
    game: &BTreeSet<(String, i64, i64)>,
) -> [usize; 3] {
    [ours.intersection(game).count(), ours.len(), game.len()]
}

/// Per-name (name, matched, ours, game), and the total last.
pub(super) fn score(
    ours: &BTreeSet<(String, i64, i64)>,
    game: &BTreeSet<(String, i64, i64)>,
) -> Vec<(&'static str, usize, usize, usize)> {
    let mut out: Vec<_> = NAUVIS_ENTITY_NAMES
        .iter()
        .map(|&n| {
            let g: BTreeSet<_> = game.iter().filter(|t| t.0 == n).collect();
            let o: BTreeSet<_> = ours.iter().filter(|t| t.0 == n).collect();
            (n, g.intersection(&o).count(), o.len(), g.len())
        })
        .collect();
    let [m, o, g] = total(ours, game);
    out.push(("total", m, o, g));
    out
}

/// The three graded windows, 128 tiles a side. Each holds a chunk corner
/// where the two chunk orders disagree (the first three tree-07s at
/// (-480, -480); two big-rocks and a huge-rock at (-256, -96); a tree-03 at
/// (352, 320)), and between them every rock and the common trees.
const WINDOWS: [((i64, i64), (i64, i64)); 3] = [
    ((-512, -384), (-512, -384)),
    ((-320, -192), (-160, -32)),
    ((288, 416), (256, 384)),
];

/// **The game's per-chunk stream, on our corrected tiles, applied as a real
/// surface applies it, places every fish, rock and tree the game did in all
/// three windows, at the same 1/256-tile position, and nothing else.**
///
/// Over the whole 1024 window it is 33,481 of 33,481 with no extras
/// (`nauvis_trees_whole_window`, ignored, about 5 s in release).
#[test]
fn nauvis_trees_replay_the_real_surface() {
    let fixture = load_captured_at(TREES_FIXTURE, "2.1.23");
    let r = Replay::new();
    let got: Vec<[usize; 3]> = WINDOWS
        .iter()
        .map(|&(x, y)| total(&r.place(x, y, Case::GAME), &game_entities(&fixture, x, y)))
        .collect();
    assert_eq!(got, REPLAYED);
    for [m, o, g] in got {
        assert!(m == o && o == g);
    }
}

/// (matched, ours, game) per window for [`nauvis_trees_replay_the_real_surface`].
const REPLAYED: [[usize; 3]; 3] = [[1134, 1134, 1134], [182, 182, 182], [1096, 1096, 1096]];

/// Each control changes one rule and loses or gains entities, so each rule is
/// graded, not assumed. Each runs on one window where it shows (the full
/// table over all three windows is in `docs/rust-wasm-port.md`).
#[test]
fn nauvis_tree_replay_controls() {
    let fixture = load_captured_at(TREES_FIXTURE, "2.1.23");
    let r = Replay::new();
    let controls: [(Case, usize); 7] = [
        (
            Case {
                rows: true,
                ..Case::GAME
            },
            0,
        ),
        (
            Case {
                rule: Apply::StrictOverlap,
                ..Case::GAME
            },
            0,
        ),
        (
            Case {
                rule: Apply::MapGenBoxOccupied,
                ..Case::GAME
            },
            1,
        ),
        (
            Case {
                rule: Apply::Preview,
                ..Case::GAME
            },
            1,
        ),
        (
            Case {
                raw: true,
                ..Case::GAME
            },
            2,
        ),
        (
            Case {
                no_fish: true,
                ..Case::GAME
            },
            2,
        ),
        (
            Case {
                ring: 0,
                ..Case::GAME
            },
            1,
        ),
    ];
    let got: Vec<[usize; 3]> = controls
        .iter()
        .map(|&(case, k)| {
            let (x, y) = WINDOWS[k];
            total(&r.place(x, y, case), &game_entities(&fixture, x, y))
        })
        .collect();
    eprintln!("{got:?}");
    assert_eq!(got, CONTROLS);
}

/// (matched, ours, game) for each control of [`nauvis_tree_replay_controls`]:
/// rows order and strict overlap in the first window; a placed entity
/// holding its map-gen box, the preview's rule and no chunk ring in the
/// second; raw tiles and no fish group in the third.
const CONTROLS: [[usize; 3]; 7] = [
    [1131, 1134, 1134],
    [1134, 1135, 1134],
    [155, 160, 182],
    [182, 252, 182],
    [1059, 1098, 1096],
    [751, 1078, 1096],
    [176, 176, 182],
];

/// The generator's tree probabilities skip the noise of a tree that cannot
/// place ([`NauvisTreeProbabilities::placement_at`]). That must place exactly
/// what the exact path places: compared on the densest window, and at every
/// tile of it the positive values agree bit for bit.
#[test]
fn nauvis_tree_placement_agrees_with_the_exact_path() {
    let r = Replay::new();
    let (x, y) = WINDOWS[0];
    let exact = r.place(
        x,
        y,
        Case {
            exact: true,
            ..Case::GAME
        },
    );
    assert_eq!(exact, r.place(x, y, Case::GAME));
    let fields = TreeFields::new(&r.base);
    let trees = NauvisTreeProbabilities::new(&fields);
    let (mut positive, mut skipped) = (0, 0);
    for ty in y.0..y.1 {
        for tx in x.0..x.1 {
            #[allow(clippy::cast_possible_truncation)]
            let at = At::tile(tx as i32, ty as i32);
            let (a, b) = (trees.all_at(at), trees.placement_at(at));
            for k in 0..NAUVIS_TREES.len() {
                if a[k] > 0.0 {
                    positive += 1;
                    assert_eq!(a[k].to_bits(), b[k].to_bits(), "{k} at {tx}, {ty}");
                } else {
                    assert!(b[k] <= 0.0, "{k} at {tx}, {ty}");
                    skipped += usize::from(b[k] != a[k]);
                }
            }
        }
    }
    eprintln!("positive {positive}, skipped {skipped}");
    // Non-vacuity: both sides are well populated.
    assert!(
        positive > 10_000 && skipped > 100_000,
        "{positive} {skipped}"
    );
}

/// The whole 1024 window, in a release build. `FMW_DEFAULT=1` grades the same
/// replay against the default map instead, and lists every difference.
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_trees_whole_window() {
    let default = std::env::var("FMW_DEFAULT").is_ok();
    let fixture = load_captured_at(
        if default {
            DEFAULT_FIXTURE
        } else {
            TREES_FIXTURE
        },
        "2.1.23",
    );
    let r = Replay::new();
    let x = (-512, 512);
    let case = Case {
        rows: std::env::var("FMW_ROWS").is_ok(),
        ..Case::GAME
    };
    let ours = r.place(x, x, case);
    let game: BTreeSet<_> = game_entities(&fixture, x, x)
        .into_iter()
        .filter(|e| NAUVIS_ENTITY_NAMES.contains(&e.0.as_str()))
        .collect();
    for s in score(&ours, &game) {
        eprintln!("{s:?}");
    }
    for e in ours.difference(&game) {
        eprintln!(
            "ours only: {} {} {}",
            e.0,
            e.1 as f64 / 256.0,
            e.2 as f64 / 256.0
        );
    }
    for e in game.difference(&ours) {
        eprintln!(
            "game only: {} {} {}",
            e.0,
            e.1 as f64 / 256.0,
            e.2 as f64 / 256.0
        );
    }
    if !default && !case.rows {
        assert_eq!(total(&ours, &game), [33_481; 3]);
    }
}
