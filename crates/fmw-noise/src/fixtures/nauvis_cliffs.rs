//! Nauvis's cliffs (#16, slice 4) against a REAL surface: the two cliff
//! fields at tier 1, then every cliff, fish, rock and tree replayed through
//! placement, `applyCliffs` and the entity apply step.
//!
//! Ground truth is `oracle-nauvis-real-surface-cliffs.seed123456.json`
//! (`FMW_ARM=cliffs scripts/probes/nauvis-real-surface-entities`): the
//! surface over -512..511 at map seed 123456 with the enemies and the six
//! resources off and the cliffs on; and the default arm, the map a player
//! gets.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::nauvis_entities::{game_entities, inside, score, total, Case, Replay, DEFAULT_FIXTURE};
use super::{count_exact_bits, load_captured_at};
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::standing::{Connections, StandingCliff};
use crate::placement::nauvis::{NauvisGroups, NAUVIS_ENTITY_NAMES};
use crate::placement::nauvis_cliffs::NauvisCliffRules;
use crate::test_json::Json;
use std::collections::BTreeSet;

/// The cliffs arm: fish, rocks, trees and cliffs.
pub(super) const CLIFFS_FIXTURE: &str =
    "test/fixtures/oracle-nauvis-real-surface-cliffs.seed123456.json";

/// The far arm: the default map over -2048..-1025, past the resources' tree
/// removal distance.
pub(super) const FAR_FIXTURE: &str = "test/fixtures/oracle-nauvis-real-surface-far.seed123456.json";

/// The game's cliff rules.
pub(super) const RULES: NauvisCliffRules = NauvisCliffRules {
    tile_half: true,
    fold_removal: false,
};

/// What a real surface does with the cliffs arm's controls.
const GAME: Case = Case {
    cliffs: Some(RULES),
    ..Case::GAME
};

/// What a real surface does with the default arm's controls.
pub(super) const DEFAULT: Case = Case {
    groups: NauvisGroups::ALL,
    resources: true,
    ..GAME
};

/// The cliff fields against `calculate_tile_properties`: an exact f32 count
/// per field at every one of 1,536 positions (512 anywhere within 600
/// tiles, 512 corners of the cliff lattice in the window, 512 corners where
/// the gate is open).
#[test]
fn nauvis_cliff_fields_match_the_game() {
    let fixture = load_captured_at(CLIFFS_FIXTURE, "2.1.23");
    let r = Replay::new();
    let f = r.cliff_fields();
    let xy: Vec<(f64, f64)> = fixture
        .get("positions")
        .as_array()
        .iter()
        .map(|p| {
            let a = p.as_array();
            (a[0].as_f64(), a[1].as_f64())
        })
        .collect();
    assert_eq!(xy.len(), 1536);
    let fields = fixture.get("fields");
    let elevation: Vec<f64> = xy.iter().map(|&(x, y)| f.cliff_elevation(x, y)).collect();
    let cliffiness: Vec<f64> = xy.iter().map(|&(x, y)| f.cliffiness(x, y)).collect();
    let got = [
        count_exact_bits(&elevation, fields.get("cliff_elevation").as_array()),
        count_exact_bits(&cliffiness, fields.get("cliffiness").as_array()),
    ];
    eprintln!("nauvis cliff fields: {got:?}");
    // Non-vacuity: the gate is open at some positions and shut at others.
    let open = cliffiness.iter().filter(|&&c| c > 0.0).count();
    assert!((512..1536).contains(&open), "{open}");
    assert_eq!(got, [1536, 1536]);
}

/// The game's cliffs in a window: (x, y, orientation) in 1/256 tile.
pub(super) fn game_cliffs(
    fixture: &Json,
    x: (i64, i64),
    y: (i64, i64),
) -> BTreeSet<(i64, i64, u8)> {
    let names = fixture.get("names").as_array();
    let cliff = names
        .iter()
        .position(|n| n.as_str() == "cliff")
        .expect("the arm lists cliffs");
    let orientations: Vec<u8> = fixture
        .get("orientations")
        .as_array()
        .iter()
        .map(|o| {
            #[allow(clippy::cast_possible_truncation)]
            let k = CLIFF_ORIENTATION_NAMES
                .iter()
                .position(|n| *n == o.as_str())
                .expect("a known orientation") as u8;
            k
        })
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
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            (k == cliff && inside(ex, ey, x, y))
                .then(|| (ex, ey, orientations[e[3].as_f64() as usize]))
        })
        .collect()
}

/// Our cliffs in a window, as [`game_cliffs`].
pub(super) fn our_cliffs(
    cliffs: &[StandingCliff],
    x: (i64, i64),
    y: (i64, i64),
) -> BTreeSet<(i64, i64, u8)> {
    cliffs
        .iter()
        .map(|c| {
            #[allow(clippy::cast_possible_truncation)]
            let p = ((c.x * 256.0) as i64, (c.y * 256.0) as i64, c.orientation);
            p
        })
        .filter(|&(ex, ey, _)| inside(ex, ey, x, y))
        .collect()
}

/// One window's score: (cliffs exact, ours, game) by position and
/// orientation, and (entities matched, ours, game) by name and position.
pub(super) type Score = ([usize; 3], [usize; 3]);

/// Replay one window under `case` against `fixture`.
pub(super) fn grade(r: &Replay, fixture: &Json, x: (i64, i64), y: (i64, i64), case: Case) -> Score {
    let (placed, cliffs) = r.place_all(x, y, case);
    let ours: BTreeSet<(String, i64, i64)> = placed
        .iter()
        .filter(|(_, alive, _)| *alive)
        .map(|(p, _, _)| (p.name().to_string(), p.x, p.y))
        .collect();
    let game: BTreeSet<_> = game_entities(fixture, x, y)
        .into_iter()
        .filter(|e| NAUVIS_ENTITY_NAMES.contains(&e.0.as_str()))
        .collect();
    let (oc, gc) = (our_cliffs(&cliffs, x, y), game_cliffs(fixture, x, y));
    (
        [oc.intersection(&gc).count(), oc.len(), gc.len()],
        total(&ours, &game),
    )
}

/// The whole 1024 window, in a release build: `FMW_DEFAULT=1` grades the
/// default arm. Lists every difference.
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_cliffs_whole_window() {
    let far = std::env::var("FMW_FAR").is_ok();
    let default = far || std::env::var("FMW_DEFAULT").is_ok();
    let fixture = load_captured_at(
        if far {
            FAR_FIXTURE
        } else if default {
            DEFAULT_FIXTURE
        } else {
            CLIFFS_FIXTURE
        },
        "2.1.23",
    );
    let r = Replay::new();
    let x = if far { (-2048, -1024) } else { (-512, 512) };
    let mut case = if default { DEFAULT } else { GAME };
    if let Ok(ring) = std::env::var("FMW_TILE_RING") {
        case.cliff_tile_ring = ring.parse().expect("a ring");
    }
    match std::env::var("FMW_RULE").as_deref() {
        Ok("fold") => {
            case.cliffs = Some(NauvisCliffRules {
                fold_removal: true,
                ..RULES
            });
            case.cliff_apply.removal = false;
        }
        Ok("no-self-destroy") => case.cliff_apply.self_destroy = false,
        Ok("no-entity-half") => case.cliff_apply.entity_half = false,
        Ok("no-removal") => case.cliff_apply.removal = false,
        Ok("no-block") => case.cliff_apply.block = false,
        Ok("no-tile-half") => {
            case.cliffs = Some(NauvisCliffRules {
                tile_half: false,
                ..RULES
            });
        }
        Ok("no-connections") => {
            case.cliff_apply.connections = Connections::Off;
        }
        Ok("connections-last") => {
            case.cliff_apply.connections = Connections::AfterEveryChunk;
        }
        Ok(other) => panic!("unknown FMW_RULE {other}"),
        Err(_) => (),
    }
    let (placed, cliffs) = r.place_all(x, x, case);
    let ours: BTreeSet<(String, i64, i64)> = placed
        .iter()
        .filter(|(_, alive, _)| *alive)
        .map(|(p, _, _)| (p.name().to_string(), p.x, p.y))
        .collect();
    let game: BTreeSet<_> = game_entities(&fixture, x, x)
        .into_iter()
        .filter(|e| NAUVIS_ENTITY_NAMES.contains(&e.0.as_str()))
        .collect();
    for s in score(&ours, &game) {
        eprintln!("{s:?}");
    }
    let (oc, gc) = (our_cliffs(&cliffs, x, x), game_cliffs(&fixture, x, x));
    for c in oc.difference(&gc) {
        eprintln!(
            "ours only: cliff {} {} {}",
            c.0 as f64 / 256.0,
            c.1 as f64 / 256.0,
            CLIFF_ORIENTATION_NAMES[usize::from(c.2)]
        );
    }
    for c in gc.difference(&oc) {
        eprintln!(
            "game only: cliff {} {} {}",
            c.0 as f64 / 256.0,
            c.1 as f64 / 256.0,
            CLIFF_ORIENTATION_NAMES[usize::from(c.2)]
        );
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
        // The odds of a tree we placed and the resources' removal took.
        let odds = placed
            .iter()
            .find(|(p, _, _)| (p.name(), p.x, p.y) == (e.0.as_str(), e.1, e.2))
            .map(|(_, _, o)| *o);
        eprintln!(
            "game only: {} {} {} (ours removed at odds {odds:?})",
            e.0,
            e.1 as f64 / 256.0,
            e.2 as f64 / 256.0
        );
    }
    eprintln!(
        "cliffs {:?}, entities {:?}",
        [oc.intersection(&gc).count(), oc.len(), gc.len()],
        total(&ours, &game)
    );
}

/// One graded window: its fixture, its x and y ranges (half-open), and
/// what a real surface does with that fixture's controls.
type Window = (&'static str, (i64, i64), (i64, i64), Case);

/// The graded windows, 128 tiles a side.
///
/// 0. The cliffs arm's densest cliff window, by (450, -60).
/// 1. The default map's coal patch by (-490, -430): the only place in the
///    1024 window where a resource removes cliffs, and the one cliff, at
///    (-494, -445.5), that a trimmed box's self-destroy takes, on a tree.
///    Its other trees are the resources' tree-removal roll.
/// 2. The far arm by (-1700, -1990): a big worm of an earlier chunk kills
///    a later chunk's queued cliffs (`applyCliffs`' entity half), and a
///    second big worm stands where they would have been.
/// 3. The far arm by (-1374, -1145): the same, with a medium worm.
const WINDOWS: [Window; 4] = [
    (CLIFFS_FIXTURE, (384, 512), (-128, 0), GAME),
    (DEFAULT_FIXTURE, (-512, -384), (-512, -384), DEFAULT),
    (FAR_FIXTURE, (-1792, -1664), (-2048, -1920), DEFAULT),
    (FAR_FIXTURE, (-1408, -1280), (-1152, -1024), DEFAULT),
];

/// Window `k` of [`WINDOWS`] under `case`.
fn grade_window(r: &Replay, k: usize, case: Case) -> Score {
    let (path, x, y, _) = WINDOWS[k];
    grade(r, &load_captured_at(path, "2.1.23"), x, y, case)
}

/// **Placement, `applyCliffs` and the entity apply step place every cliff
/// the game did in all four windows, at its position and orientation, and
/// every fish, rock, tree, resource, spawner and worm, with nothing
/// extra**, but for the trees the resources' tree-removal roll decided the
/// other way in the coal window (the roll draws from a generator the whole
/// surface shares, which no preview can reproduce; `placement::nauvis`).
///
/// Over the whole windows: the cliffs arm 1,077 of 1,077 cliffs and 32,909
/// of 32,909 entities; the default map 1,067 of 1,067 cliffs and 41,915 of
/// 41,947 entities, 6 of ours extra, every one of the 32 the roll or beside
/// it; the far arm 776 of 776 cliffs and 48,199 of 48,199 entities
/// (`nauvis_cliffs_whole_window`, ignored).
#[test]
fn nauvis_cliffs_replay_the_real_surface() {
    let r = Replay::new();
    let got: Vec<Score> = (0..WINDOWS.len())
        .map(|k| grade_window(&r, k, WINDOWS[k].3))
        .collect();
    eprintln!("{got:?}");
    assert_eq!(got, REPLAYED);
    for ([m, o, g], _) in &got {
        assert!(m == o && o == g);
    }
}

/// (cliffs exact, ours, game; entities matched, ours, game) per window of
/// [`nauvis_cliffs_replay_the_real_surface`].
const REPLAYED: [Score; 4] = [
    ([66, 66, 66], [1075, 1075, 1075]),
    ([12, 12, 12], [1597, 1600, 1608]),
    ([21, 21, 21], [374, 374, 374]),
    ([27, 27, 27], [1990, 1990, 1990]),
];

/// Each control changes one rule, so each rule is graded, not assumed.
#[test]
fn nauvis_cliff_replay_controls() {
    let r = Replay::new();
    let with = |k: usize, f: &dyn Fn(&mut Case)| {
        let mut c = WINDOWS[k].3;
        f(&mut c);
        grade_window(&r, k, c)
    };
    let got = vec![
        // Cliffs block nothing: trees stand on them.
        with(0, &|c| c.cliff_apply.block = false),
        // No resource removes a cliff.
        with(1, &|c| c.cliff_apply.removal = false),
        // A trimmed cliff never destroys itself.
        with(1, &|c| c.cliff_apply.self_destroy = false),
        // The removal folded into `applyCliffs` with the queued box, as
        // Gleba's stone.
        with(1, &|c| {
            c.cliffs = Some(NauvisCliffRules {
                fold_removal: true,
                ..RULES
            });
            c.cliff_apply.removal = false;
        }),
        // `applyCliffs` tests no entity.
        with(2, &|c| c.cliff_apply.entity_half = false),
        with(3, &|c| c.cliff_apply.entity_half = false),
    ];
    eprintln!("{got:?}");
    assert_eq!(got, CONTROLS);
}

/// For each control of [`nauvis_cliff_replay_controls`], in order.
const CONTROLS: [Score; 6] = [
    ([52, 55, 66], [1069, 1105, 1075]),
    ([10, 22, 12], [1597, 1600, 1608]),
    ([11, 13, 12], [1597, 1600, 1608]),
    ([11, 13, 12], [1593, 1601, 1608]),
    ([20, 24, 21], [373, 373, 374]),
    ([26, 29, 27], [1989, 1989, 1990]),
];
