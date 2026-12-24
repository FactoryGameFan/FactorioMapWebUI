//! Nauvis's six resources (#16, slice 3, and #584) against a REAL surface:
//! every fish, rock, tree, resource, spawner and worm replayed through the
//! game's per-chunk generator and its apply step, the resources' tree
//! removal included.
//!
//! Ground truth is `oracle-nauvis-real-surface-resources.seed123456.json`
//! (`FMW_ARM=resources scripts/probes/nauvis-real-surface-entities`): every
//! entity on a generated surface over -512..511 at map seed 123456, with the
//! cliffs off and everything else at its default; and
//! `oracle-nauvis-real-surface-oil.seed123456.json` (`FMW_ARM=oil`), the
//! same over -2048..-1025, the window of six that holds the most crude oil.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use super::nauvis_entities::{game_entities, score, total, Case, Replay};
use crate::placement::nauvis::{Apply, NauvisGroups, NAUVIS_ENTITY_NAMES};
use crate::resources::nauvis_entities::NAUVIS_RESOURCE_ENTITY_NAMES;
use std::collections::BTreeSet;

/// The resources arm: the cliffs off, everything else on.
pub(super) const RESOURCES_FIXTURE: &str =
    "test/fixtures/oracle-nauvis-real-surface-resources.seed123456.json";

/// The oil arm: the resources arm over -2048..-1025.
pub(super) const OIL_FIXTURE: &str = "test/fixtures/oracle-nauvis-real-surface-oil.seed123456.json";

/// What a real surface does with the resources arm's controls.
const GAME: Case = Case {
    groups: NauvisGroups::ALL,
    resources: true,
    ..Case::GAME
};

/// A whole 1024 window, in a release build: `FMW_OIL=1` grades the oil arm,
/// `FMW_RULE` picks a control (`no-removal`, `overlap`). Lists every
/// difference.
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_resources_whole_window() {
    let oil = std::env::var("FMW_OIL").is_ok();
    let fixture = load_captured_at(if oil { OIL_FIXTURE } else { RESOURCES_FIXTURE }, "2.1.23");
    let r = Replay::new();
    let x = if oil { (-2048, -1024) } else { (-512, 512) };
    let rule = match std::env::var("FMW_RULE").as_deref() {
        Ok("no-removal") => Apply::NoTreeRemoval,
        Ok("overlap") => Apply::TreeRemovalOverlap,
        _ => Apply::RealSurface,
    };
    let case = Case { rule, ..GAME };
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
    eprintln!("total {:?}", total(&ours, &game));
}

/// The tree removal's odds against the game's outcome, over the resources
/// arm's whole window (release; `FMW_RULE=overlap` for the touching
/// control): each tree some resource reached, by its odds of surviving every
/// resource that reached it, and whether the game kept it. The game keeps a
/// tree about as often as its odds say, which is what lets the expected
/// outcome stand in for a roll no preview can reproduce.
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_tree_removal_odds() {
    let fixture = load_captured_at(RESOURCES_FIXTURE, "2.1.23");
    let r = Replay::new();
    let x = (-512, 512);
    let rule = match std::env::var("FMW_RULE").as_deref() {
        Ok("overlap") => Apply::TreeRemovalOverlap,
        _ => Apply::RealSurface,
    };
    let all = r.place_with_odds(x, x, Case { rule, ..GAME });
    let game = game_entities(&fixture, x, x);
    // [kept, removed] by the game, per tenth of the odds.
    let mut table = [[0usize; 2]; 10];
    let mut expected_kept = 0.0;
    for (p, _, odds) in &all {
        if !p.is_tree() || *odds >= 1.0 {
            continue;
        }
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let b = ((odds * 10.0) as usize).min(9);
        let kept = game.contains(&(p.name().to_string(), p.x, p.y));
        table[b][usize::from(!kept)] += 1;
        if *odds < 0.5 {
            expected_kept += odds;
        }
    }
    for (b, [kept, removed]) in table.iter().enumerate() {
        eprintln!("odds 0.{b}: game kept {kept}, removed {removed}");
    }
    eprintln!("expected kept among the ones taken: {expected_kept:.1}");
    assert_eq!(
        table[..6],
        [[11, 208], [8, 34], [12, 24], [4, 12], [3, 1], [6, 6]]
    );
}

/// Each game resource's amount against our richness at its tile, over a
/// whole window (release; `FMW_OIL=1` for the oil arm). Every amount is at
/// least 1, and every one but one is `floor(richness)` (9,287 and 12,822 before
/// #261). The one is iron at (-1283, -1487) in the oil arm: 665 on the ground
/// against a richness of 666.00037, which the game's own
/// `entity:iron-ore:richness` returns there too, so the unit went missing after
/// the richness was read. An amount truncates the richness, and an ore whose
/// richness is below 1 has none (iron at (107, -17)).
#[test]
#[ignore = "the whole window: run by hand in release"]
fn nauvis_resource_amounts() {
    use crate::distance_from_nearest_point::Point;
    use crate::resources::nauvis_entities::{NauvisResourceFields, NauvisResourceInputs};
    use crate::resources::resource_math::ResourceControlLevers;
    let oil = std::env::var("FMW_OIL").is_ok();
    let fixture = load_captured_at(if oil { OIL_FIXTURE } else { RESOURCES_FIXTURE }, "2.1.23");
    let f = NauvisResourceFields::new(&NauvisResourceInputs {
        seed0: 123_456,
        controls: [ResourceControlLevers::defaults(); 6],
        starting_positions: vec![Point { x: 0.0, y: 0.0 }],
        segmentation_multiplier: 1.0,
        water_level: 0.0,
        elevation: crate::expressions::nauvis_map_type::NauvisElevation::Nauvis,
    });
    let names: Vec<String> = fixture
        .get("names")
        .as_array()
        .iter()
        .map(|n| n.as_str().to_string())
        .collect();
    let (mut count, mut floor, mut least) = (0usize, 0usize, f64::INFINITY);
    for e in fixture.get("entities").as_array() {
        let e = e.as_array();
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let name = &names[e[0].as_f64() as usize];
        let Some(k) = NAUVIS_RESOURCE_ENTITY_NAMES.iter().position(|n| n == name) else {
            continue;
        };
        let (tx, ty) = (
            (e[1].as_f64() / 256.0).floor(),
            (e[2].as_f64() / 256.0).floor(),
        );
        let amount = e[3].as_f64();
        count += 1;
        floor += usize::from(amount == f.richness(k, tx, ty).floor());
        least = least.min(amount);
    }
    eprintln!("{floor} of {count} amounts are floor(richness); the least is {least}");
    assert!(least >= 1.0);
    if oil {
        assert_eq!((floor, count), (12_822, 12_823));
    } else {
        assert_eq!((floor, count), (9_344, 9_344));
        // The ore the game did not create: its richness, 0.38, is below 1.
        let r = f.richness(2, 107.0, -17.0);
        assert!(r > 0.0 && r < 1.0, "{r}");
    }
}

/// One graded window: its fixture, then its x and y ranges (half-open).
type Window = (&'static str, (i64, i64), (i64, i64));

/// The graded windows, 128 tiles a side, as (fixture, x, y).
///
/// From the resources arm: iron's edge at (107, -17), where a roll placed
/// an ore whose richness, 0.38, gives no amount; two wells at (-494, -121)
/// and (-499, -112) and the trees around them; the iron patch at
/// (-355, 323), whose removed trees leave room for spawners; eight wells by
/// (480, 480); and the coal patch by (-490, -430), about 650 tiles out,
/// where the removal's distance falloff puts a tree's odds near one half.
/// From the oil arm: fourteen wells by (-1722, -1720) among big and
/// behemoth worms; nine by (-1345, -1775); and uranium by (-1220, -1220).
const WINDOWS: [Window; 8] = [
    (RESOURCES_FIXTURE, (64, 192), (-80, 48)),
    (RESOURCES_FIXTURE, (-512, -384), (-192, -64)),
    (RESOURCES_FIXTURE, (-416, -288), (256, 384)),
    (RESOURCES_FIXTURE, (384, 512), (384, 512)),
    (RESOURCES_FIXTURE, (-512, -384), (-512, -384)),
    (OIL_FIXTURE, (-1792, -1664), (-1792, -1664)),
    (OIL_FIXTURE, (-1408, -1280), (-1792, -1664)),
    (OIL_FIXTURE, (-1280, -1152), (-1280, -1152)),
];

/// The resources only, of a set of (name, x, y).
fn resources(set: &BTreeSet<(String, i64, i64)>) -> BTreeSet<(String, i64, i64)> {
    set.iter()
        .filter(|e| NAUVIS_RESOURCE_ENTITY_NAMES.contains(&e.0.as_str()))
        .cloned()
        .collect()
}

/// (resources matched, ours, game; everything matched, ours, game) for
/// window `k` under `case`.
fn grade(r: &Replay, k: usize, case: Case) -> [usize; 6] {
    let (path, x, y) = WINDOWS[k];
    let fixture = load_captured_at(path, "2.1.23");
    let ours = r.place(x, y, case);
    let game = game_entities(&fixture, x, y);
    let [rm, ro, rg] = total(&resources(&ours), &resources(&game));
    let [m, o, g] = total(&ours, &game);
    [rm, ro, rg, m, o, g]
}

/// **The game's per-chunk stream, on our corrected tiles, applied as a real
/// surface applies it, places every resource the game did in all eight
/// windows, at the same position, and nothing else.** Every other entity
/// too, but for the trees the resources' tree removal decided with the
/// surface's shared roll the other way, and what those moved: none in the
/// oil arm's windows, past the removal distance.
///
/// Over the whole windows: the resources arm 9,217 of 9,217 resources and
/// 42,469 of the game's 42,509 entities with 9 of ours extra; the oil arm
/// all 48,749 (`nauvis_resources_whole_window`, ignored).
#[test]
fn nauvis_resources_replay_the_real_surface() {
    let r = Replay::new();
    let got: Vec<[usize; 6]> = (0..WINDOWS.len()).map(|k| grade(&r, k, GAME)).collect();
    eprintln!("{got:?}");
    assert_eq!(got, REPLAYED);
    for [rm, ro, rg, ..] in &got {
        assert!(rm == ro && ro == rg);
    }
}

/// [resources matched, ours, game, all matched, ours, game] per window for
/// [`nauvis_resources_replay_the_real_surface`].
const REPLAYED: [[usize; 6]; 8] = [
    [713, 713, 713, 1138, 1138, 1138],
    [2, 2, 2, 536, 536, 538],
    [1524, 1524, 1524, 2160, 2163, 2172],
    [8, 8, 8, 835, 835, 835],
    [579, 579, 579, 1614, 1620, 1632],
    [62, 62, 62, 969, 969, 969],
    [9, 9, 9, 411, 411, 411],
    [865, 865, 865, 2614, 2614, 2614],
];

/// Each control changes one rule, so each rule is graded, not assumed.
#[test]
fn nauvis_resource_replay_controls() {
    let r = Replay::new();
    let controls: [(Case, usize); 3] = [
        // No tree removal: the trees on the ores stay.
        (
            Case {
                rule: Apply::NoTreeRemoval,
                ..GAME
            },
            2,
        ),
        // The preview's rule: no apply step, so wells overlap wells.
        (
            Case {
                rule: Apply::Preview,
                ..GAME
            },
            5,
        ),
        // Every resource probability 0, as at size 0.
        (
            Case {
                resources: false,
                ..GAME
            },
            0,
        ),
    ];
    let got: Vec<[usize; 6]> = controls
        .iter()
        .map(|&(case, k)| grade(&r, k, case))
        .collect();
    eprintln!("{got:?}");
    assert_eq!(got, CONTROLS);
}

/// For each control of [`nauvis_resource_replay_controls`], in order, as
/// [resources matched, ours, game, all matched, ours, game]: with no tree
/// removal, 100 trees stand on the iron patch at (-355, 323) that the game
/// removed; with no apply step, 4 wells overlap other wells among the
/// fourteen; with every resource at probability 0 there is no ore, and the
/// trees an ore would remove stand.
///
/// The touching rule of the tree search ([`Apply::TreeRemovalOverlap`],
/// measured on Gleba) changes nothing in any window here: no Nauvis tree's
/// box only touches a resource's searched tiles. It stays a gap on Nauvis.
const CONTROLS: [[usize; 6]; 3] = [
    [1524, 1524, 1524, 2168, 2268, 2172],
    [62, 66, 62, 969, 4900, 969],
    [0, 0, 713, 425, 426, 1138],
];
