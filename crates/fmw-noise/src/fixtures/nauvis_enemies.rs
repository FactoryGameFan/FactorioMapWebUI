//! Nauvis's spawners and worms (#16, slice 2) against a REAL surface: the
//! enemy fields at tier 1, then every fish, rock, tree, spawner and worm
//! replayed through the game's per-chunk generator and its apply step.
//!
//! Ground truth is `oracle-nauvis-real-surface-enemies.seed123456.json`
//! (`FMW_ARM=enemies scripts/probes/nauvis-real-surface-entities`): every fish,
//! rock, tree, spawner and worm on a generated surface over -512..511 at map
//! seed 123456, with the cliffs and the six resources off.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::nauvis_entities::{game_entities, score, total, Case, Replay, DEFAULT_FIXTURE};
use super::{count_exact_bits, load_captured_at};
use crate::enemies::autoplace::{enemy_source, ENEMY_AUTOPLACE_ARGS, NAUVIS_ENEMY_NAMES};
use crate::enemies::catalog::DEFAULT_STARTING_AREA_RADIUS;
use crate::eval::math::f32r;
use crate::placement::nauvis::{Apply, NauvisGroups, NAUVIS_ENTITY_NAMES};
use crate::test_json::Json;
use std::collections::BTreeSet;

/// The enemies arm: the cliffs and resources off, everything else on.
pub(super) const ENEMIES_FIXTURE: &str =
    "test/fixtures/oracle-nauvis-real-surface-enemies.seed123456.json";

/// Nauvis's surface seed is the map seed.
const SEED: u32 = 123_456;

/// What a real surface does with the enemies arm's controls.
const GAME: Case = Case {
    groups: NauvisGroups::ALL,
    ..Case::GAME
};

/// The fixture's f32 bits of `name` at position `i`, widened.
fn want(fields: &Json, name: &str, i: usize) -> f64 {
    let bits = u32::from_str_radix(fields.get(name).as_array()[i].as_str(), 16).expect("hex");
    f64::from(f32::from_bits(bits))
}

/// The enemy fields against `calculate_tile_properties`: an exact f32 count
/// of `distance` and `enemy_base_probability` at all 1,088 positions (512
/// within 600 tiles, 128 there where the field is above 0, 128 each past
/// 600, 1,700 and 2,700 tiles, 64 where the medium worm's probability is
/// above 0).
///
/// The six probabilities read `random_penalty`, whose batch
/// `calculate_tile_properties` forms in a way nobody has measured, so each is
/// graded exactly only where its source is `<= 0`, where the penalty passes it
/// through: that grades each worm's `distance_factor` term, which multiplies
/// a negative field past its distance. Where the source is above 0 the
/// game's value must lie in `(source - 0.1, source]`, the penalty's range;
/// those are counted, and the real-surface replay grades the batch itself.
#[test]
fn nauvis_enemy_fields_match_the_game() {
    let fixture = load_captured_at(ENEMIES_FIXTURE, "2.1.23");
    assert_eq!(fixture.get("surfaceSeed").as_f64(), f64::from(SEED));
    let xy: Vec<(f64, f64)> = fixture
        .get("positions")
        .as_array()
        .iter()
        .map(|p| {
            let a = p.as_array();
            (a[0].as_f64(), a[1].as_f64())
        })
        .collect();
    let n = xy.len();
    assert_eq!(n, 1088);
    let r = Replay::new();
    let field = r.enemy();
    let fields = fixture.get("fields");
    let distance: Vec<f64> = xy.iter().map(|&(x, y)| field.distance(x, y)).collect();
    let ebp: Vec<f64> = xy.iter().map(|&(x, y)| field.field(x, y)).collect();
    assert_eq!(
        count_exact_bits(&distance, fields.get("distance").as_array()),
        n
    );
    assert_eq!(
        count_exact_bits(&ebp, fields.get("enemy_base_probability").as_array()),
        n
    );

    // Per prototype: (exact where the source is <= 0, of how many; within
    // the penalty's range where it is above 0, of how many).
    let mut got = Vec::new();
    for (p, name) in NAUVIS_ENEMY_NAMES.iter().enumerate() {
        let key = format!("entity:{name}:probability");
        let df = ENEMY_AUTOPLACE_ARGS[p].0;
        let (mut exact, mut through, mut within, mut penalised) = (0, 0, 0, 0);
        for i in 0..n {
            let s = enemy_source(df, ebp[i], distance[i], DEFAULT_STARTING_AREA_RADIUS);
            let g = want(fields, &key, i);
            if s > 0.0 {
                penalised += 1;
                within += usize::from(g <= s && g > s - f32r(0.1));
            } else {
                through += 1;
                exact += usize::from(f64::from(s as f32).to_bits() == g.to_bits());
            }
        }
        got.push([exact, through, within, penalised]);
    }
    eprintln!("{got:?}");
    for [exact, through, within, penalised] in &got {
        assert_eq!((exact, within), (through, penalised));
    }
    assert_eq!(got, ENEMY_FIELD_COUNTS);
}

/// For [`nauvis_enemy_fields_match_the_game`], per prototype in
/// [`NAUVIS_ENEMY_NAMES`] order: [exact, passed through, within the
/// penalty's range, penalised]. Frozen so a field that went flat (every
/// source `<= 0`) cannot pass.
const ENEMY_FIELD_COUNTS: [[usize; 4]; 6] = [
    [852, 852, 236, 236],
    [852, 852, 236, 236],
    [1009, 1009, 79, 79],
    [989, 989, 99, 99],
    [920, 920, 168, 168],
    [852, 852, 236, 236],
];

/// The graded windows, 128 tiles a side, each around a base: spawners with
/// worms beside them, so the worm group's rolls follow the spawners' and a
/// worm is tested against the spawners already placed.
const WINDOWS: [((i64, i64), (i64, i64)); 3] = [
    ((-512, -384), (256, 384)),
    ((288, 416), (-416, -288)),
    ((32, 160), (320, 448)),
];

/// The enemies only, of a set of (name, x, y).
fn enemies(set: &BTreeSet<(String, i64, i64)>) -> BTreeSet<(String, i64, i64)> {
    set.iter()
        .filter(|e| NAUVIS_ENEMY_NAMES.contains(&e.0.as_str()))
        .cloned()
        .collect()
}

/// (enemies matched, ours, game; everything matched, ours, game) for one
/// window under `case`.
fn grade(fixture: &Json, r: &Replay, k: usize, case: Case) -> [usize; 6] {
    let (x, y) = WINDOWS[k];
    let ours = r.place(x, y, case);
    let game = game_entities(fixture, x, y);
    let [em, eo, eg] = total(&enemies(&ours), &enemies(&game));
    let [m, o, g] = total(&ours, &game);
    [em, eo, eg, m, o, g]
}

/// **The game's per-chunk stream, on our corrected tiles, applied as a real
/// surface applies it, places every spawner and worm the game did in all
/// three windows, at the same 1/256-tile position, and every fish, rock and
/// tree, and nothing else.**
///
/// Over the whole 1024 window it is 33,572 of 33,572 with no extras, 91 of
/// them spawners and worms (`nauvis_enemies_whole_window`, ignored, about
/// 5 s in release).
#[test]
fn nauvis_enemies_replay_the_real_surface() {
    let fixture = load_captured_at(ENEMIES_FIXTURE, "2.1.23");
    let r = Replay::new();
    let got: Vec<[usize; 6]> = (0..WINDOWS.len())
        .map(|k| grade(&fixture, &r, k, GAME))
        .collect();
    eprintln!("{got:?}");
    assert_eq!(got, REPLAYED);
    for [em, eo, eg, m, o, g] in &got {
        assert!(em == eo && eo == eg && m == o && o == g);
    }
}

/// [enemies matched, ours, game, all matched, ours, game] per window for
/// [`nauvis_enemies_replay_the_real_surface`].
const REPLAYED: [[usize; 6]; 3] = [
    [14, 14, 14, 481, 481, 481],
    [11, 11, 11, 487, 487, 487],
    [16, 16, 16, 176, 176, 176],
];

/// Each control changes one rule and loses or gains spawners or worms, so
/// each rule is graded, not assumed.
#[test]
fn nauvis_enemy_replay_controls() {
    let fixture = load_captured_at(ENEMIES_FIXTURE, "2.1.23");
    let r = Replay::new();
    let controls: [(Case, usize); 3] = [
        // The resource group spends no rolls.
        (
            Case {
                groups: NauvisGroups {
                    ores: false,
                    ..NauvisGroups::ALL
                },
                ..GAME
            },
            0,
        ),
        // A placed entity occupies its map-gen box.
        (
            Case {
                rule: Apply::MapGenBoxOccupied,
                ..GAME
            },
            0,
        ),
        // The preview's rule: no apply step.
        (
            Case {
                rule: Apply::Preview,
                ..GAME
            },
            0,
        ),
    ];
    let got: Vec<[usize; 6]> = controls
        .iter()
        .map(|&(case, k)| grade(&fixture, &r, k, case))
        .collect();
    eprintln!("{got:?}");
    assert_eq!(got, CONTROLS);
}

/// For each control of [`nauvis_enemy_replay_controls`], in order, as
/// [enemies matched, ours, game, all matched, ours, game]: with no resource
/// rolls 1 of 14 enemies stand where the game's do (16 placed); with a
/// placed entity holding its map-gen box 9 of 14 (and 370 of 481 overall);
/// with no apply step all 14 are there among 140, and 836 entities in all.
const CONTROLS: [[usize; 6]; 3] = [
    [1, 16, 14, 468, 483, 481],
    [9, 9, 14, 370, 381, 481],
    [14, 140, 14, 481, 836, 481],
];

/// The whole 1024 window, in a release build. `FMW_DEFAULT=1` grades the same
/// replay against the default map instead; `FMW_NO_ORES=1` drops the
/// resource group's rolls. Lists every difference.
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_enemies_whole_window() {
    let default = std::env::var("FMW_DEFAULT").is_ok();
    let fixture = load_captured_at(
        if default {
            DEFAULT_FIXTURE
        } else {
            ENEMIES_FIXTURE
        },
        "2.1.23",
    );
    let r = Replay::new();
    let x = (-512, 512);
    let case = Case {
        groups: NauvisGroups {
            ores: std::env::var("FMW_NO_ORES").is_err(),
            ..NauvisGroups::ALL
        },
        ..GAME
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
    let t = total(&ours, &game);
    eprintln!("total {t:?}");
    if !default && case.groups.ores {
        assert_eq!(t, [33_572; 3]);
        assert_eq!(total(&enemies(&ours), &enemies(&game)), [91; 3]);
    }
}
