//! Gleba's cliffs (#454) against a REAL surface: the cliff fields at tier 1,
//! then every cliff, plant, stromatolite and stone replayed through
//! placement, `applyCliffs` and the entity apply step.
//!
//! Ground truth is `oracle-gleba-real-surface-cliffs.seed123456.json`
//! (`FMW_ARM=cliffs scripts/probes/gleba-entities`): the surface over
//! -512..511 at map seed 123456 with only the pentapod nests off.
//!
//! **The whole 1024 window** (release build, 2026-11-27): 2,484 of 2,484
//! cliffs at the game's position and orientation and nothing else, and
//! 35,228 of 35,230 plants, stromatolites and stone with no extras. The two
//! misses are plants the game kept against stone's tree-removal roll
//! (`placement::gleba`). The gate replays three 128-tile windows.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::{count_exact_bits, load_captured_at};
use crate::at::At;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::gleba_fields::{GlebaCliffFields, GLEBA_CLIFF_RICHNESS};
use crate::cliffs::placement::CliffFields;
use crate::cliffs::standing::{CliffApply, Connections, StandingCliff};
use crate::expressions::gleba_nests::GlebaEnemyControls;
use crate::expressions::gleba_resources::GlebaStoneControls;
use crate::expressions::gleba_stack::{GlebaCtx, GlebaStack, CORRECTION_MARGIN_CHUNKS};
use crate::expressions::gleba_terrain::GlebaControls;
use crate::placement::gleba::{apply_with_cliffs, columns, queue_chunks, rows, Apply, GlebaPlaced};
use crate::placement::gleba_cliffs::{queued_gleba_cliffs, GlebaCliffControls};
use crate::test_json::Json;
use crate::tiles::gleba_catalog::GlebaTile;
use std::collections::BTreeSet;

/// The cliffs arm: everything but the nests.
pub(super) const CLIFFS_FIXTURE: &str =
    "test/fixtures/oracle-gleba-real-surface-cliffs.seed123456.json";

/// `123456 + crc32("gleba")`.
const SEED: u32 = 3_215_206_427;

/// The graph at the fixture's levers: every control at its default.
fn cliffs_stack() -> GlebaStack {
    GlebaStack::with_enemies(
        &GlebaCtx {
            seed0: SEED,
            controls: GlebaControls::default(),
        },
        &GlebaStoneControls::default(),
        1.0,
        &GlebaEnemyControls::off(),
    )
}

/// The cliff fields against `calculate_tile_properties`: an exact f32 count
/// per field at every one of 768 positions (512 anywhere, 256 where
/// `gleba_rockpools` is above 0). `cliffiness_basic` carries
/// `log2(cliff_richness)` at Gleba's 0.8, the first time the port has run it
/// anywhere but 1.
#[test]
fn gleba_cliff_fields_match_the_game() {
    let fixture = load_captured_at(CLIFFS_FIXTURE, "2.1.23");
    assert_eq!(fixture.get("surfaceSeed").as_f64(), f64::from(SEED));
    assert_eq!(
        fixture.get("cliffSettings").get("richness").as_f64(),
        GLEBA_CLIFF_RICHNESS
    );
    let positions = fixture.get("positions").as_array();
    assert_eq!(positions.len(), 768);
    let stack = cliffs_stack();
    let cliffs = GlebaCliffFields::new(&stack, SEED, GLEBA_CLIFF_RICHNESS);
    let xy: Vec<(f64, f64)> = positions
        .iter()
        .map(|p| {
            let a = p.as_array();
            (a[0].as_f64(), a[1].as_f64())
        })
        .collect();
    let fields = fixture.get("fields");
    let mut counts = Vec::new();
    let mut grade = |name: &str, got: Vec<f64>| {
        let n = count_exact_bits(&got, fields.get(name).as_array());
        eprintln!("gleba {name}: {n}");
        counts.push(n);
    };
    let terrain: Vec<_> = xy
        .iter()
        .map(|&(x, y)| stack.eval_at(At::point(x, y)))
        .collect();
    grade(
        "gleba_rockpools",
        terrain.iter().map(|t| t.rockpools).collect(),
    );
    grade(
        "cliffiness_basic",
        xy.iter()
            .map(|&(x, y)| cliffs.cliffiness_basic(x, y))
            .collect(),
    );
    let cliffiness: Vec<f64> = xy.iter().map(|&(x, y)| cliffs.cliffiness(x, y)).collect();
    // Non-vacuity: both terms of the max win somewhere in the pool.
    assert!(cliffiness.iter().any(|&c| c == f64::from(0.99f32)));
    assert!(cliffiness.iter().any(|&c| c != f64::from(0.99f32)));
    grade("gleba_cliffiness", cliffiness.clone());
    grade("cliffiness", cliffiness);
    grade(
        "cliff_elevation",
        xy.iter()
            .map(|&(x, y)| cliffs.cliff_elevation(x, y))
            .collect(),
    );
    grade("elevation", terrain.iter().map(|t| t.elevation).collect());
    assert_eq!(counts, vec![768; 6]);
}

/// The corrected tiles of a window's chunks plus `ring_chunks` on each side.
pub(super) struct Tiles {
    ox: i64,
    oy: i64,
    w: i64,
    h: i64,
    t: Vec<GlebaTile>,
}

impl Tiles {
    pub(super) fn new(stack: &GlebaStack, x: (i64, i64), y: (i64, i64), ring_chunks: i64) -> Self {
        let cx = (
            x.0.div_euclid(32) - ring_chunks,
            (x.1 - 1).div_euclid(32) + ring_chunks,
        );
        let cy = (
            y.0.div_euclid(32) - ring_chunks,
            (y.1 - 1).div_euclid(32) + ring_chunks,
        );
        let (ox, oy) = (cx.0 * 32, cy.0 * 32);
        let (w, h) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let t = stack.corrected_tiles(
            (ox as i32, oy as i32),
            (w as u32, h as u32),
            CORRECTION_MARGIN_CHUNKS,
        );
        Self { ox, oy, w, h, t }
    }

    pub(super) fn at(&self, tx: i64, ty: i64) -> Option<GlebaTile> {
        ((self.ox..self.ox + self.w).contains(&tx) && (self.oy..self.oy + self.h).contains(&ty))
            .then(|| self.t[((ty - self.oy) * self.w + (tx - self.ox)) as usize])
    }
}

/// A window's score: (cliffs exact, ours, game) by position and
/// orientation, and (entities matched, ours, game) by name and position.
type Score = ((usize, usize, usize), (usize, usize, usize));

/// How one replay applies the cliffs. [`Rules::GAME`] is a real surface;
/// every control changes one field.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rules {
    /// Destroy a cliff whose box meets a blocking tile.
    tile_half: bool,
    /// Apply the chunks in columns order rather than rows.
    columns: bool,
    apply: CliffApply,
}

impl Rules {
    pub(super) const GAME: Self = Self {
        tile_half: true,
        columns: true,
        apply: CliffApply::GAME,
    };

    const fn with(apply: CliffApply) -> Self {
        Self {
            apply,
            ..Self::GAME
        }
    }
}

/// Every entity and cliff over a window's chunks plus one ring, as the
/// render places them.
pub(super) fn replay(
    stack: &GlebaStack,
    seed0: u32,
    controls: &GlebaCliffControls,
    (x, y): ((i64, i64), (i64, i64)),
    rules: Rules,
) -> (Vec<GlebaPlaced>, Vec<StandingCliff>) {
    let ecx = (x.0.div_euclid(32) - 1, (x.1 - 1).div_euclid(32) + 1);
    let ecy = (y.0.div_euclid(32) - 1, (y.1 - 1).div_euclid(32) + 1);
    let tiles = Tiles::new(stack, x, y, 1);
    let at = |tx: i64, ty: i64| tiles.at(tx, ty);
    let mut queued = queued_gleba_cliffs(stack, seed0, controls, &at, ecx, ecy);
    if !rules.tile_half {
        for c in &mut queued {
            c.blocked = false;
        }
    }
    let chunks = if rules.columns {
        columns(ecx, ecy)
    } else {
        rows(ecx, ecy)
    };
    apply_with_cliffs(
        &queue_chunks(stack, &at, None, &chunks),
        &chunks,
        Apply::RealSurface,
        Some((&queued, rules.apply)),
    )
}

/// Replay one window of the fixture and score it.
fn score_window(
    stack: &GlebaStack,
    fixture: &Json,
    (x, y): ((i64, i64), (i64, i64)),
    rules: Rules,
) -> Score {
    let inside = |ex: i64, ey: i64| {
        (x.0..x.1).contains(&ex.div_euclid(256)) && (y.0..y.1).contains(&ey.div_euclid(256))
    };
    let (placed, cliffs) = replay(stack, SEED, &GlebaCliffControls::default(), (x, y), rules);
    let ours: BTreeSet<(String, i64, i64)> = placed
        .iter()
        .map(|p| (p.entity.game_name().to_string(), p.x, p.y))
        .filter(|(_, ex, ey)| inside(*ex, *ey))
        .collect();

    let names = fixture.get("names").as_array();
    let orientations: Vec<u8> = fixture
        .get("orientations")
        .as_array()
        .iter()
        .map(|o| {
            CLIFF_ORIENTATION_NAMES
                .iter()
                .position(|n| *n == o.as_str())
                .expect("a known orientation") as u8
        })
        .collect();
    let mut game = BTreeSet::new();
    let mut game_cliffs = BTreeSet::new();
    for e in fixture.get("entities").as_array() {
        let e = e.as_array();
        let (n, ex, ey) = (
            names[e[0].as_f64() as usize].as_str(),
            e[1].as_f64() as i64,
            e[2].as_f64() as i64,
        );
        if !inside(ex, ey) {
            continue;
        }
        if n == "cliff-gleba" {
            game_cliffs.insert((ex, ey, orientations[e[3].as_f64() as usize]));
        } else {
            game.insert((n.to_string(), ex, ey));
        }
    }
    let our_cliffs: BTreeSet<(i64, i64, u8)> = cliffs
        .iter()
        .map(|c| ((c.x * 256.0) as i64, (c.y * 256.0) as i64, c.orientation))
        .filter(|&(cx, cy, _)| inside(cx, cy))
        .collect();
    (
        (
            our_cliffs.intersection(&game_cliffs).count(),
            our_cliffs.len(),
            game_cliffs.len(),
        ),
        (ours.intersection(&game).count(), ours.len(), game.len()),
    )
}

/// The three graded windows: around spawn (96 cliffs, where stone removes
/// plants and cliffs), the water-cane window (52 cliffs), and the densest
/// cliff field near the window's north-west (117 cliffs).
const WINDOWS: [((i64, i64), (i64, i64)); 3] = [
    ((-128, 0), (-64, 64)),
    ((64, 192), (-512, -384)),
    ((-384, -256), (-512, -384)),
];

/// **Placement, `applyCliffs` and the entity apply step place every cliff
/// the game did in all three windows, at its position and orientation, and
/// every plant, stromatolite and stone but one, with nothing extra.** The one
/// is the sunnycomb at (-62.75, 0.125) in the spawn window, which the game
/// kept against stone's tree-removal roll at odds of 0.002.
#[test]
fn gleba_cliffs_replay_the_real_surface() {
    let fixture = load_captured_at(CLIFFS_FIXTURE, "2.1.23");
    let stack = cliffs_stack();
    let got: Vec<Score> = WINDOWS
        .iter()
        .map(|&w| {
            let s = score_window(&stack, &fixture, w, Rules::GAME);
            eprintln!("gleba cliffs replay {w:?}: {s:?}");
            s
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ((96, 96, 96), (717, 717, 718)),
            ((52, 52, 52), (562, 562, 562)),
            ((117, 117, 117), (503, 503, 503)),
        ]
    );
}

/// The controls: each rule the replay depends on, removed alone, makes it
/// wrong.
///
/// - **The tile half of `wouldCollide`.** Without it cliffs stand on wetland
///   and the deep lake.
/// - **Stone removes cliffs.** Without it the cliffs a stone's tile reaches
///   stay.
/// - **Cliffs block entities.** Without it plants stand where the game's
///   cliffs are.
///
/// `updateConnections` and the entity half do not show in these windows.
/// `gleba_cliffs_match_with_the_sliders_moved` grades both.
///
/// With `block` off, plants stand in the cliffs, so the entity half destroys
/// cliffs in later chunks: that control loses cliffs as well.
#[test]
fn gleba_cliff_replay_controls() {
    let fixture = load_captured_at(CLIFFS_FIXTURE, "2.1.23");
    let stack = cliffs_stack();
    let game = CliffApply::GAME;
    let arms = [
        Rules {
            tile_half: false,
            ..Rules::GAME
        },
        Rules::with(CliffApply {
            removal: false,
            ..game
        }),
        Rules::with(CliffApply {
            block: false,
            ..game
        }),
    ];
    let mut got = Vec::new();
    for rules in arms {
        for &w in &WINDOWS {
            let s = score_window(&stack, &fixture, w, rules);
            eprintln!("gleba cliff control {rules:?} {w:?}: {s:?}");
            got.push(s);
        }
    }
    assert_eq!(
        got,
        vec![
            // No tile half: cliffs on wetland in the north-west window.
            ((96, 96, 96), (717, 717, 718)),
            ((52, 52, 52), (562, 562, 562)),
            ((115, 121, 117), (500, 500, 503)),
            // No stone removal: cliffs inside the spawn window's stone.
            ((94, 102, 96), (717, 717, 718)),
            ((52, 52, 52), (562, 562, 562)),
            ((117, 117, 117), (503, 503, 503)),
            // Cliffs do not block: plants where the cliffs are.
            ((92, 94, 96), (715, 740, 718)),
            ((52, 52, 52), (561, 567, 562)),
            ((117, 117, 117), (502, 518, 503)),
        ],
        "re-measure: these are frozen counts"
    );
}

/// Every rule removed or changed alone, for the measurements by hand.
fn controls() -> Vec<(&'static str, Rules)> {
    let game = CliffApply::GAME;
    vec![
        (
            "no tile half",
            Rules {
                tile_half: false,
                ..Rules::GAME
            },
        ),
        (
            "rows order",
            Rules {
                columns: false,
                ..Rules::GAME
            },
        ),
        (
            "no stone removal",
            Rules::with(CliffApply {
                removal: false,
                ..game
            }),
        ),
        (
            "no entity half",
            Rules::with(CliffApply {
                entity_half: false,
                ..game
            }),
        ),
        (
            "no self-destroy",
            Rules::with(CliffApply {
                self_destroy: false,
                ..game
            }),
        ),
        (
            "connections after every chunk",
            Rules::with(CliffApply {
                connections: Connections::AfterEveryChunk,
                ..game
            }),
        ),
        (
            "no connections",
            Rules::with(CliffApply {
                connections: Connections::Off,
                ..game
            }),
        ),
        (
            "cliffs do not block",
            Rules::with(CliffApply {
                block: false,
                ..game
            }),
        ),
    ]
}

/// The whole 1024 window. About 40 s in release; run by hand with
/// `cargo test --release -- --ignored gleba_cliffs_whole_window`.
#[test]
#[ignore = "a measurement: the whole window is too slow for the gate"]
fn gleba_cliffs_whole_window() {
    let fixture = load_captured_at(CLIFFS_FIXTURE, "2.1.23");
    let s = score_window(
        &cliffs_stack(),
        &fixture,
        ((-512, 512), (-512, 512)),
        Rules::GAME,
    );
    eprintln!("gleba cliffs whole window: {s:?}");
    assert_eq!(s, ((2484, 2484, 2484), (35228, 35228, 35230)));
    for (label, rules) in controls() {
        let c = score_window(&cliffs_stack(), &fixture, ((-512, 512), (-512, 512)), rules);
        eprintln!("gleba cliffs whole window, {label}: {c:?}");
    }
}

/// `cliffiness_basic` at the continuity slider a capture was made with. It
/// reads the committed cliffs arm (size 1) unless `FMW_CLIFF_CHECK` names (by
/// absolute path) a scratch capture made with `FMW_ARM=cliffs
/// FMW_CLIFF_SIZE=<size> FMW_OUT=<file>`; the size comes from the capture.
#[test]
#[ignore = "a check by hand against a scratch capture"]
fn gleba_cliffiness_at_a_moved_slider() {
    use crate::eval::math::f32r;
    let fixture = std::env::var("FMW_CLIFF_CHECK").map_or_else(
        |_| load_captured_at(CLIFFS_FIXTURE, "2.1.23"),
        |path| crate::test_json::parse(&std::fs::read_to_string(path).expect("the capture")),
    );
    let control = fixture.get("controls").get("gleba_cliff");
    let size = control.get("size").as_f64();
    let positions = fixture.get("positions").as_array();
    let want = fixture.get("fields").get("cliffiness_basic").as_array();
    let stack = cliffs_stack();
    let score = |label: &str, richness: f64| {
        let f = GlebaCliffFields::new(&stack, SEED, richness);
        let got: Vec<f64> = positions
            .iter()
            .map(|p| {
                let a = p.as_array();
                f.cliffiness_basic(a[0].as_f64(), a[1].as_f64())
            })
            .collect();
        let n = count_exact_bits(&got, want);
        eprintln!("size {size}, richness {label}: {n} of {}", want.len());
        n
    };
    score("size", size);
    score("0.8", GLEBA_CLIFF_RICHNESS);
    let shipped = score("0.8 * size", f32r(GLEBA_CLIFF_RICHNESS * size));
    assert_eq!(shipped, want.len());
}

/// One arm of a capture of cliffs: a moved `gleba_cliff` control and the
/// cliffs the game kept.
struct Arm {
    name: String,
    seed: u32,
    controls: GlebaCliffControls,
    window: ((i64, i64), (i64, i64)),
    game: BTreeSet<(i64, i64, u8)>,
}

/// The arms of a parsed capture: `oracle-gleba-cliff-controls.json`, or the
/// tower fixture. The first writes a `window` as `[x0, y0, x1, y1)`; the
/// second as `x0`, `y0` and `side`, with cliffs from a ring around it as well.
/// The tower fixture's `placed` arm has cliffs a script put there, so it is
/// left out.
fn arms(fixture: &Json) -> Vec<Arm> {
    fixture
        .get("arms")
        .as_array()
        .iter()
        .filter(|a| a.get("name").as_str() != "placed")
        .map(|a| {
            let control = |k: &str| {
                a.get("controls")
                    .get_opt("gleba_cliff")
                    .map_or(1.0, |c: &Json| c.get(k).as_f64())
            };
            let window = a.get("window");
            let [x0, y0, x1, y1] = if matches!(window, Json::Obj(_)) {
                let at = |k: &str| window.get(k).as_f64() as i64;
                let side = at("side");
                [at("x0"), at("y0"), at("x0") + side, at("y0") + side]
            } else {
                let w = window.as_f64_array();
                [0, 1, 2, 3].map(|i: usize| w[i] as i64)
            };
            let window = ((x0, x1), (y0, y1));
            let game = a.get("cliffs").as_array().iter().map(|c| {
                let c = c.as_array();
                let o = CLIFF_ORIENTATION_NAMES
                    .iter()
                    .position(|n| *n == c[2].as_str())
                    .expect("a known orientation");
                let at = |v: &Json| (v.as_f64() * 256.0) as i64;
                (at(&c[0]), at(&c[1]), o as u8)
            });
            Arm {
                name: a.get("name").as_str().to_string(),
                seed: a.get("surfaceSeed").as_f64() as u32,
                controls: GlebaCliffControls {
                    frequency: control("frequency"),
                    continuity: control("size"),
                },
                window,
                game: game.filter(|k| in_window(k, window)).collect(),
            }
        })
        .collect()
}

fn in_window(k: &(i64, i64, u8), (x, y): ((i64, i64), (i64, i64))) -> bool {
    (x.0..x.1).contains(&k.0.div_euclid(256)) && (y.0..y.1).contains(&k.1.div_euclid(256))
}

/// (exact, ours, game) cliffs of `arm` by position and orientation, and every
/// cliff only one side has.
fn score_arm(arm: &Arm, rules: Rules) -> ((usize, usize, usize), Vec<String>) {
    let stack = GlebaStack::new(&GlebaCtx {
        seed0: arm.seed,
        controls: GlebaControls::default(),
    });
    let (_, cliffs) = replay(&stack, arm.seed, &arm.controls, arm.window, rules);
    let ours: BTreeSet<(i64, i64, u8)> = cliffs
        .iter()
        .map(|c| ((c.x * 256.0) as i64, (c.y * 256.0) as i64, c.orientation))
        .filter(|k| in_window(k, arm.window))
        .collect();
    let misses = ours
        .symmetric_difference(&arm.game)
        .map(|k| {
            format!(
                "{} ({}, {}) {}",
                if ours.contains(k) { "ours" } else { "game" },
                k.0 as f64 / 256.0,
                k.1 as f64 / 256.0,
                CLIFF_ORIENTATION_NAMES[usize::from(k.2)]
            )
        })
        .collect();
    let exact = ours.intersection(&arm.game).count();
    ((exact, ours.len(), arm.game.len()), misses)
}

const CONTROLS_FIXTURE: &str = "test/fixtures/oracle-gleba-cliff-controls.json";

/// **With the cliff sliders moved, and at a second seed, every cliff of the
/// window is the game's, by position and orientation (#606).** The
/// `frequency` and `seed2-both` windows hold cliffs the port had wrong when it
/// ran `updateConnections` once after every chunk and had no entity half; each
/// of those two rules, undone alone, is wrong again here.
#[test]
fn gleba_cliffs_match_with_the_sliders_moved() {
    let arms = arms(&load_captured_at(CONTROLS_FIXTURE, "2.1.23"));
    let run = |rules: Rules| -> Vec<(String, (usize, usize, usize))> {
        arms.iter()
            .map(|arm| {
                let (score, misses) = score_arm(arm, rules);
                eprintln!("gleba cliff sliders, {}: {score:?} {misses:?}", arm.name);
                (arm.name.clone(), score)
            })
            .collect()
    };
    for (name, (exact, ours, game)) in run(Rules::GAME) {
        assert!(game > 30, "{name}: a window with too few cliffs");
        assert_eq!((exact, ours), (game, game), "{name}");
    }
    let undone = [
        CliffApply {
            connections: Connections::AfterEveryChunk,
            ..CliffApply::GAME
        },
        CliffApply {
            connections: Connections::Off,
            ..CliffApply::GAME
        },
        CliffApply {
            entity_half: false,
            ..CliffApply::GAME
        },
    ];
    for apply in undone {
        let wrong = run(Rules::with(apply))
            .iter()
            .any(|(_, (exact, ours, game))| exact != game || ours != game);
        assert!(wrong, "{apply:?} should not match the game");
    }
}

const TOWERS_FIXTURE: &str = "test/fixtures/oracle-gleba-towers.json";

/// The tower fixture reads as the cliff arms `gleba_cliff_arms_whole_window`
/// scores. That test is run by hand, so nothing showed that it could not read
/// this file from the day it was written (#606). The counts are the game's
/// cliffs in the window, without the fixture's ring.
#[test]
fn the_tower_fixture_reads_as_cliff_arms() {
    let arms = arms(&load_captured_at(TOWERS_FIXTURE, "2.1.23"));
    let got: Vec<_> = arms
        .iter()
        .map(|a| (a.name.as_str(), a.window, a.game.len()))
        .collect();
    let whole = ((-512, 512), (-512, 512));
    assert_eq!(
        got,
        [
            ("default", whole, 2484),
            ("seed2", whole, 2862),
            ("cliffs", whole, 5140),
        ]
    );
}

/// The arms of any capture in that shape, over their whole windows, by hand:
/// `FMW_ARMS=<absolute path> cargo test --release -p fmw-noise --lib -- --ignored
/// --nocapture gleba_cliff_arms_whole_window`. It reads the tower fixture
/// when `FMW_ARMS` is unset. `FMW_CONTROLS=1` scores every control too.
#[test]
#[ignore = "a measurement: whole windows, by hand"]
fn gleba_cliff_arms_whole_window() {
    let fixture = std::env::var("FMW_ARMS").map_or_else(
        |_| load_captured_at(TOWERS_FIXTURE, "2.1.23"),
        |path| crate::test_json::parse(&std::fs::read_to_string(path).expect("the capture")),
    );
    let mut rules = vec![("the game's rules", Rules::GAME)];
    if std::env::var_os("FMW_CONTROLS").is_some() {
        rules.extend(controls());
    }
    for arm in arms(&fixture) {
        for &(label, r) in &rules {
            let (score, misses) = score_arm(&arm, r);
            eprintln!("{}, {label}: {score:?}", arm.name);
            if label == "the game's rules" {
                assert!(misses.is_empty(), "{}: {misses:?}", arm.name);
            }
        }
    }
}
