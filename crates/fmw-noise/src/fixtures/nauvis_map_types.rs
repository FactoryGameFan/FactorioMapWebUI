//! The Nauvis map types (#486) against REAL surfaces: Lakes, Island, the
//! built-in presets of the same names and Ribbon world.
//!
//! Ground truth is the five `oracle-nauvis-map-type-*.seed123456.json`
//! fixtures (`scripts/probes/nauvis-map-types`), each a fresh surface at map
//! seed 123456 holding every tile, cliff and entity of a 512 by 512 window and
//! eight noise fields at 1,024 positions. The two dropdown arms change
//! `elevation` alone; the two preset arms change everything a preset does.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::nauvis_cliffs::{game_cliffs, grade, our_cliffs, Score, DEFAULT};
use super::nauvis_entities::{game_entities, score, Replay, SEED};
use super::{count_exact_bits, load_captured_at};
use crate::at::At;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::expressions::nauvis_map_type::{NauvisElevation, NauvisOverrides};
use crate::expressions::nauvis_stack::NauvisCtx;
use crate::placement::nauvis::{GAME_KEPT_TREES, NAUVIS_ENTITY_NAMES};
use crate::test_json::Json;
use crate::tiles::nauvis_catalog::{NauvisTile, TILE_ORDER};
use crate::tiles::nauvis_correction::{nauvis_corrected_tiles, NAUVIS_CORRECTION_MARGIN_CHUNKS};
use crate::trees::entities::{NauvisTreeProbabilities, NAUVIS_TREES};
use crate::trees::field::TreeFields;
use std::collections::BTreeSet;

/// The captured arms, in the order every frozen table here uses.
const ARMS: [&str; 5] = ["lakes", "island", "lakes-preset", "island-preset", "ribbon"];

fn load_arm(arm: &str) -> Json {
    load_captured_at(
        &format!("test/fixtures/oracle-nauvis-map-type-{arm}.seed123456.json"),
        "2.1.28",
    )
}

/// The overrides a fixture's surface carried, read from the fixture itself, so
/// the arm graded is the arm captured.
fn overrides_of(fixture: &Json) -> NauvisOverrides {
    let p = fixture.get("properties");
    let names = |key: &str, basic: &str| {
        p.get_opt(key).is_some_and(|v| {
            assert_eq!(v.as_str(), basic, "{key}");
            true
        })
    };
    NauvisOverrides {
        elevation: match p.get("elevation").as_str() {
            "elevation_lakes" => NauvisElevation::Lakes,
            "elevation_island" => NauvisElevation::Island,
            other => panic!("unknown elevation {other}"),
        },
        moisture_basic: names("moisture", "moisture_basic"),
        aux_basic: names("aux", "aux_basic"),
        cliffiness_basic: names("cliffiness", "cliffiness_basic"),
        cliff_elevation_from_elevation: names("cliff_elevation", "cliff_elevation_from_elevation"),
        no_forest_paths: p.get_opt("trees_forest_path_cutout").is_some_and(|v| {
            assert!((v.as_f64() - 1.0).abs() < f64::EPSILON);
            true
        }),
    }
}

fn ctx_of(fixture: &Json) -> NauvisCtx {
    NauvisCtx {
        overrides: overrides_of(fixture),
        trees_size: fixture.get("controls").get("trees").get("size").as_f64(),
        ..NauvisCtx::defaults(SEED)
    }
}

/// A fixture's window, half-open on both axes.
fn window(fixture: &Json) -> ((i64, i64), (i64, i64)) {
    let w = fixture.get("window");
    #[allow(clippy::cast_possible_truncation)]
    let at = |k: &str| w.get(k).as_f64() as i64;
    (
        (at("x0"), at("x0") + at("width")),
        (at("y0"), at("y0") + at("height")),
    )
}

/// The game's tiles, row-major over the fixture's window.
fn game_tiles(fixture: &Json) -> Vec<NauvisTile> {
    let names: Vec<NauvisTile> = fixture
        .get("tileNames")
        .as_array()
        .iter()
        .map(|n| {
            *TILE_ORDER
                .iter()
                .find(|t| t.name() == n.as_str())
                .unwrap_or_else(|| panic!("{} is not a Nauvis tile", n.as_str()))
        })
        .collect();
    let alphabet: Vec<char> = fixture.get("alphabet").as_str().chars().collect();
    fixture
        .get("rows")
        .as_array()
        .iter()
        .flat_map(|r| r.as_str().chars().collect::<Vec<_>>())
        .map(|c| {
            names[alphabet
                .iter()
                .position(|a| *a == c)
                .expect("a known symbol")]
        })
        .collect()
}

/// Exact f32 counts over a fixture's 1,024 positions, in [`FIELDS`] order.
fn field_counts(r: &Replay, fixture: &Json) -> Vec<usize> {
    let fields = TreeFields::new(r.tree_base());
    let trees = NauvisTreeProbabilities::new(&fields);
    let stack = r.stack();
    let tree_01 = NAUVIS_TREES
        .iter()
        .position(|n| *n == "tree-01")
        .expect("tree-01");
    let eval = |name: &str, x: f64, y: f64| match name {
        "elevation" => stack.elevation_at(At::point(x, y)),
        "moisture" => stack.moisture.eval(x, y),
        "aux" => stack.aux.eval(x, y),
        "cliff_elevation" => r.cliff_fields().cliff_elevation(x, y),
        "cliffiness" => r.cliff_fields().cliffiness(x, y),
        "trees_forest_path_cutout_faded" => trees.terms_at(At::point(x, y)).cutout_faded,
        "entity:tree-01:probability" => {
            let at = At::point(x, y);
            trees.all_from(&trees.terms_at(at), at)[tree_01]
        }
        "entity:big-rock:probability" => r.rocks().probabilities_at(At::point(x, y)).big,
        other => panic!("unknown field {other}"),
    };
    let xy: Vec<(f64, f64)> = fixture
        .get("positions")
        .as_array()
        .iter()
        .map(|p| {
            let a = p.as_array();
            (a[0].as_f64(), a[1].as_f64())
        })
        .collect();
    assert_eq!(xy.len(), 1024);
    FIELDS
        .iter()
        .map(|&name| {
            let ours: Vec<f64> = xy.iter().map(|&(x, y)| eval(name, x, y)).collect();
            count_exact_bits(&ours, fixture.get("fields").get(name).as_array())
        })
        .collect()
}

const FIELDS: [&str; 8] = [
    "elevation",
    "moisture",
    "aux",
    "cliff_elevation",
    "cliffiness",
    "trees_forest_path_cutout_faded",
    "entity:tree-01:probability",
    "entity:big-rock:probability",
];

/// Every field at every position is the game's, bit for bit, on all five map
/// types. The first three name the climate and the elevation, the next two the
/// cliff lattice's inputs, the last three the forests and the rocks.
#[test]
fn the_map_type_fields_match_the_game() {
    for arm in ARMS {
        let fixture = load_arm(arm);
        assert_eq!(fixture.get("surfaceSeed").as_f64(), f64::from(SEED));
        let got = field_counts(&Replay::with_ctx(ctx_of(&fixture)), &fixture);
        assert_eq!(got, [1024; 8], "{arm}: {FIELDS:?}");
    }
}

/// Take away one override at a time and the fields that read it stop matching,
/// so each switch is graded and none is only assumed. In [`FIELDS`] order.
#[test]
fn each_map_type_override_moves_the_fields_that_read_it() {
    let fixture = load_arm("island-preset");
    let ctx = ctx_of(&fixture);
    let all = ctx.overrides;
    let without = [
        (
            "the Lakes elevation",
            NauvisOverrides {
                elevation: NauvisElevation::Lakes,
                ..all
            },
        ),
        (
            "the Nauvis elevation",
            NauvisOverrides {
                elevation: NauvisElevation::Nauvis,
                ..all
            },
        ),
        (
            "no moisture_basic",
            NauvisOverrides {
                moisture_basic: false,
                ..all
            },
        ),
        (
            "no aux_basic",
            NauvisOverrides {
                aux_basic: false,
                ..all
            },
        ),
        (
            "no cliffiness_basic",
            NauvisOverrides {
                cliffiness_basic: false,
                ..all
            },
        ),
        (
            "no cliff_elevation_from_elevation",
            NauvisOverrides {
                cliff_elevation_from_elevation: false,
                ..all
            },
        ),
        (
            "forest paths",
            NauvisOverrides {
                no_forest_paths: false,
                ..all
            },
        ),
    ];
    let got: Vec<Vec<usize>> = without
        .iter()
        .map(|&(name, overrides)| {
            let ctx = NauvisCtx {
                overrides,
                ..ctx.clone()
            };
            let counts = field_counts(&Replay::with_ctx(ctx), &fixture);
            eprintln!("{name}: {counts:?}");
            counts
        })
        .collect();
    assert_eq!(got, WITHOUT);
}

/// Exact f32 counts of 1,024 for each control of
/// [`each_map_type_override_moves_the_fields_that_read_it`].
const WITHOUT: [[usize; 8]; 7] = [
    [317, 1024, 1024, 317, 1024, 1024, 1024, 1024],
    [0, 1024, 1024, 0, 1024, 1024, 1024, 1024],
    [1024, 0, 1024, 1024, 1024, 1024, 526, 933],
    [1024, 1024, 0, 1024, 1024, 1024, 1024, 1024],
    [1024, 1024, 1024, 1024, 0, 1024, 1024, 1024],
    [1024, 1024, 1024, 0, 1024, 1024, 1024, 1024],
    [1024, 1024, 1024, 1024, 1024, 0, 1019, 1024],
];

/// The graded windows, 128 tiles a side, one per arm of [`ARMS`]: each holds
/// water, land, ore and trees, and between them every layer.
const WINDOWS: [((i64, i64), (i64, i64)); 5] = [
    ((-192, -64), (64, 192)),
    ((-512, -384), (192, 320)),
    ((-192, -64), (64, 192)),
    ((-384, -256), (192, 320)),
    ((-192, -64), (320, 448)),
];

/// **On every map type the port places the game's tiles, cliffs, fish, rocks,
/// trees, resources, spawners and worms**, but for the trees the resources'
/// removal roll decided the other way. That roll draws from a generator the
/// whole surface shares, which no preview can reproduce
/// (`placement::nauvis`). Handed the trees the game kept, every window is
/// exact, so nothing else is wrong.
///
/// Over the whole 512 windows, tiles and cliffs are exact on all five, and the
/// entities are 8,193 of 8,195 (Lakes), 11,202 of 11,210 (Island), 12,630 of
/// 12,634 and 14,515 of 14,529 (the two presets) and 15,748 of 15,749 (Ribbon
/// world), all of them exact once handed the kept trees
/// (`nauvis_map_types_whole_window`, ignored).
#[test]
fn the_map_types_replay_the_real_surface() {
    let mut got = Vec::new();
    for (arm, (x, y)) in ARMS.into_iter().zip(WINDOWS) {
        let fixture = load_arm(arm);
        let r = Replay::with_ctx(ctx_of(&fixture));
        assert_eq!(tile_misses(&r, &fixture, x, y), 0, "{arm} tiles");
        got.push(grade(&r, &fixture, x, y, DEFAULT));
        keep_the_games_trees(&fixture);
        let (cliffs, entities) = grade(&r, &fixture, x, y, DEFAULT);
        GAME_KEPT_TREES.set(BTreeSet::new());
        for [m, o, g] in [cliffs, entities] {
            assert!(m == o && o == g, "{arm}: {cliffs:?} {entities:?}");
        }
    }
    eprintln!("{got:?}");
    assert_eq!(got, REPLAYED);
}

/// (cliffs exact, ours, game; entities matched, ours, game) per window of
/// [`the_map_types_replay_the_real_surface`], with the expected outcome of the
/// removal roll.
const REPLAYED: [Score; 5] = [
    ([0, 0, 0], [629, 629, 630]),
    ([8, 8, 8], [773, 773, 773]),
    ([143, 143, 143], [1073, 1073, 1075]),
    ([57, 57, 57], [1341, 1342, 1343]),
    ([27, 27, 27], [1049, 1049, 1049]),
];

/// The starting ore patches read the map's own elevation
/// (`starting_resources_lake_mask`): with `elevation_nauvis` under a Lakes
/// map's tiles, 388 of the window's 630 entities are missing.
#[test]
fn the_starting_ores_read_the_map_types_elevation() {
    let fixture = load_arm("lakes");
    let ctx = ctx_of(&fixture);
    let r = Replay::with_ctx(ctx.clone()).with_resource_elevation(&ctx, NauvisElevation::Nauvis);
    let (x, y) = WINDOWS[0];
    let (_, got) = grade(&r, &fixture, x, y, DEFAULT);
    assert_eq!(got, [242, 243, 630]);
}

/// How many tiles of a 128 window differ from the game's.
fn tile_misses(r: &Replay, fixture: &Json, x: (i64, i64), y: (i64, i64)) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (ours, w) = (
        nauvis_corrected_tiles(
            r.stack(),
            r.catalog(),
            (x.0 as i32, y.0 as i32),
            ((x.1 - x.0) as u32, (y.1 - y.0) as u32),
            NAUVIS_CORRECTION_MARGIN_CHUNKS,
        ),
        (x.1 - x.0) as usize,
    );
    let game = game_tiles(fixture);
    let (fx, fy) = window(fixture);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (dx, dy, fw) = (
        (x.0 - fx.0) as usize,
        (y.0 - fy.0) as usize,
        (fx.1 - fx.0) as usize,
    );
    ours.iter()
        .enumerate()
        .filter(|(k, t)| **t != game[(dy + k / w) * fw + dx + k % w])
        .count()
}

/// Hand the replays on this thread the trees `fixture`'s surface kept.
fn keep_the_games_trees(fixture: &Json) {
    let (x, y) = window(fixture);
    let trees = game_entities(fixture, x, y)
        .into_iter()
        .filter(|e| NAUVIS_TREES.contains(&e.0.as_str()))
        .map(|e| (e.1, e.2))
        .collect();
    GAME_KEPT_TREES.set(trees);
}

/// Every arm's whole window, listing each difference (release).
/// `FMW_ARM` picks one arm, and `FMW_KEEP=1` hands it the trees the game kept.
#[test]
#[ignore = "the whole windows: run by hand in release"]
fn nauvis_map_types_whole_window() {
    let only = std::env::var("FMW_ARM").ok();
    for arm in ARMS {
        if only.as_deref().is_some_and(|o| o != arm) {
            continue;
        }
        let fixture = load_arm(arm);
        let r = Replay::with_ctx(ctx_of(&fixture));
        eprintln!("== {arm}: fields {:?}", field_counts(&r, &fixture));
        let (x, y) = window(&fixture);
        eprintln!("tiles wrong: {}", tile_misses(&r, &fixture, x, y));
        if std::env::var("FMW_KEEP").is_ok() {
            keep_the_games_trees(&fixture);
        }
        let (placed, cliffs) = r.place_all(x, y, DEFAULT);
        let ours: BTreeSet<(String, i64, i64)> = placed
            .iter()
            .filter(|(_, alive, _)| *alive)
            .map(|(p, _, _)| (p.name().to_string(), p.x, p.y))
            .collect();
        let game: BTreeSet<_> = game_entities(&fixture, x, y)
            .into_iter()
            .filter(|e| NAUVIS_ENTITY_NAMES.contains(&e.0.as_str()))
            .collect();
        for s in score(&ours, &game) {
            eprintln!("{s:?}");
        }
        for (side, e) in ours
            .difference(&game)
            .map(|e| ("ours", e))
            .chain(game.difference(&ours).map(|e| ("game", e)))
        {
            let odds = placed
                .iter()
                .find(|(p, _, _)| (p.name(), p.x, p.y) == (e.0.as_str(), e.1, e.2))
                .map(|(_, _, o)| *o);
            #[allow(clippy::cast_precision_loss)]
            let (ex, ey) = (e.1 as f64 / 256.0, e.2 as f64 / 256.0);
            eprintln!("{side} only: {} {ex} {ey} (survival odds {odds:?})", e.0);
        }
        let (oc, gc) = (our_cliffs(&cliffs, x, y), game_cliffs(&fixture, x, y));
        for (side, c) in oc
            .difference(&gc)
            .map(|c| ("ours", c))
            .chain(gc.difference(&oc).map(|c| ("game", c)))
        {
            #[allow(clippy::cast_precision_loss)]
            let (ex, ey) = (c.0 as f64 / 256.0, c.1 as f64 / 256.0);
            let name = CLIFF_ORIENTATION_NAMES[usize::from(c.2)];
            eprintln!("{side} only: cliff {ex} {ey} {name}");
        }
        eprintln!(
            "cliffs {:?}",
            [oc.intersection(&gc).count(), oc.len(), gc.len()]
        );
    }
}
