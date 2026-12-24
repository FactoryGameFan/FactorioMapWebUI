//! The agricultural-tower rules (#581) against real towers on real Gleba
//! surfaces.
//!
//! Ground truth is `oracle-gleba-towers.json` (`scripts/probes/gleba-towers`):
//! three arms (map seed 123456 at defaults, map seed 2026 at defaults, and
//! 123456 with the `gleba_cliff` control at frequency 2 and size 2), each
//! with every natural soil tile and cliff around the window -512..511, and
//! towers the game ran for 30,000 ticks with the cells each one planted.
//!
//! The gate here applies [`tower_grid`] to the GAME's own soil and cliffs,
//! so it grades the rules alone, apart from the terrain and cliff ports:
//! every one of each tower's 48 cells, planted or not. The engine's own
//! surface is graded against the same towers in
//! `test/wasmGlebaTowerParity.spec.ts`, through the shipped module.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::standing::StandingCliff;
use crate::expressions::gleba_stack::{GlebaCtx, GlebaStack};
use crate::expressions::gleba_terrain::GlebaControls;
use crate::placement::gleba::{collision_box, GlebaPlaced, GLEBA_ENTITIES};
use crate::placement::gleba_cliffs::GlebaCliffControls;
use crate::placement::gleba_towers::{
    surface_tower_grid, tower_grid, TowerGrid, CELL_TILES, TOWER_RADIUS_CELLS,
};
use crate::test_json::Json;
use crate::tiles::gleba_catalog::GlebaTile;
use std::collections::{BTreeMap, BTreeSet};

const FIXTURE: &str = "test/fixtures/oracle-gleba-towers.json";

/// One arm: the game's soil per fruit, its cliffs, its towers.
struct Arm {
    name: String,
    seed0: u32,
    cliff: GlebaCliffControls,
    soil: [BTreeSet<(i64, i64)>; 2],
    cliffs: Vec<StandingCliff>,
    towers: Vec<Tower>,
}

struct Tower {
    x: i64,
    y: i64,
    kind: String,
    /// 0 for yumako, 1 for jellynut: which of `TowerGrid`'s fruits.
    fruit: usize,
    /// The 7 x 7 grid, rows first: what the game planted.
    planted: Vec<bool>,
}

/// The natural soil tiles listed under `soil`, per fruit.
#[allow(clippy::cast_possible_truncation)]
fn soil(json: &Json) -> [BTreeSet<(i64, i64)>; 2] {
    ["yumako", "jellynut"].map(|key| {
        let mut out = BTreeSet::new();
        for run in json.get("soil").get(key).as_array() {
            let r = run.as_f64_array();
            for x in r[1] as i64..=r[2] as i64 {
                out.insert((x, r[0] as i64));
            }
        }
        out
    })
}

/// The cliffs listed under `cliffs`.
#[allow(clippy::cast_possible_truncation)]
fn cliffs(json: &Json) -> Vec<StandingCliff> {
    json.get("cliffs")
        .as_array()
        .iter()
        .map(|c| {
            let c = c.as_array();
            let name = c[2].as_str();
            let orientation = CLIFF_ORIENTATION_NAMES
                .iter()
                .position(|n| *n == name)
                .unwrap_or_else(|| panic!("unknown cliff orientation {name}"));
            StandingCliff {
                x: c[0].as_f64(),
                y: c[1].as_f64(),
                orientation: orientation as u8,
            }
        })
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn arms() -> Vec<Arm> {
    let fixture = load_captured_at(FIXTURE, "2.1.23");
    fixture
        .get("arms")
        .as_array()
        .iter()
        .map(|a| {
            let control = |k: &str| {
                a.get("controls")
                    .get_opt("gleba_cliff")
                    .map_or(1.0, |c: &Json| c.get(k).as_f64())
            };
            Arm {
                name: a.get("name").as_str().to_owned(),
                seed0: a.get("surfaceSeed").as_f64() as u32,
                cliff: GlebaCliffControls {
                    frequency: control("frequency"),
                    continuity: control("size"),
                },
                soil: soil(a),
                cliffs: cliffs(a),
                towers: a
                    .get("towers")
                    .as_array()
                    .iter()
                    .map(|t| Tower {
                        x: t.get("x").as_f64() as i64,
                        y: t.get("y").as_f64() as i64,
                        kind: t.get("kind").as_str().to_owned(),
                        fruit: usize::from(t.get("fruit").as_str() == "jellynut"),
                        planted: t
                            .get("planted")
                            .as_str()
                            .chars()
                            .map(|c| c == '1')
                            .collect(),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The game's ground as `tower_grid` reads it: each fruit's soil where the
/// fixture lists it, and a land tile everywhere else, so only the cells are
/// meaningful (the fixture holds no other tiles).
fn ground(soil: &[BTreeSet<(i64, i64)>; 2]) -> impl Fn(i64, i64) -> Option<GlebaTile> + '_ {
    move |x, y| {
        Some(if soil[0].contains(&(x, y)) {
            GlebaTile::NaturalYumakoSoil
        } else if soil[1].contains(&(x, y)) {
            GlebaTile::NaturalJellynutSoil
        } else {
            GlebaTile::LowlandCreamCauliflower
        })
    }
}

/// Each tower's 48 cells under `grid`, against what the game planted:
/// `[cells that agree, cells, planted cells, all-soil cells left unplanted]`.
/// The last is how much blocking the arm grades.
fn grade_towers(arm: &Arm, grid_at: impl Fn(&Tower) -> TowerGrid) -> [u32; 4] {
    let k = TOWER_RADIUS_CELLS;
    let (mut agree, mut cells, mut planted, mut held) = (0, 0, 0, 0);
    for t in &arm.towers {
        let f = t.fruit;
        let grid = grid_at(t);
        let mut n = 0;
        for ky in -k..=k {
            for kx in -k..=k {
                let game = t.planted[n];
                n += 1;
                if (kx, ky) == (0, 0) {
                    assert!(
                        !game,
                        "{} tower ({}, {}) planted its own cell",
                        arm.name, t.x, t.y
                    );
                    continue;
                }
                let (cx, cy) = (t.x + CELL_TILES * kx, t.y + CELL_TILES * ky);
                let ours = grid.cell_plants[f][grid.index(cx, cy)];
                cells += 1;
                planted += u32::from(game);
                held += u32::from(!game && grid.cell_soil[f][grid.index(cx, cy)]);
                if ours == game {
                    agree += 1;
                } else {
                    eprintln!(
                        "{} {} tower ({}, {}) cell ({kx}, {ky}): game {game}, rule {ours}",
                        arm.name, t.kind, t.x, t.y
                    );
                }
            }
        }
    }
    [agree, cells, planted, held]
}

/// The rules on the game's own soil and cliffs plant exactly the cells each
/// real tower planted, in every arm: soil on all 9 tiles, the +-0.95 growth
/// square against each cliff's oriented box, the 7 x 7 grid anchored on the
/// tower's tile, and never the tower's own cell.
#[test]
fn the_rules_on_the_games_ground_plant_what_the_towers_planted() {
    let mut got = Vec::new();
    for arm in arms() {
        let tiles = ground(&arm.soil);
        let s = grade_towers(&arm, |t| {
            let r = CELL_TILES * TOWER_RADIUS_CELLS;
            tower_grid(
                &tiles,
                &[],
                &arm.cliffs,
                (t.x - r, t.y - r),
                (2 * r + 1, 2 * r + 1),
            )
        });
        got.push((arm.name.clone(), arm.towers.len(), s));
    }
    eprintln!("tower rules on the game's ground: {got:?}");
    let frozen: Vec<(String, usize, [u32; 4])> = FROZEN_RULES
        .iter()
        .map(|&(n, towers, s)| (n.to_owned(), towers, s))
        .collect();
    assert_eq!(got, frozen, "re-measure: these are frozen counts");
}

/// `(arm, towers, [cells that agree, cells, planted, all-soil unplanted])`.
const FROZEN_RULES: [(&str, usize, [u32; 4]); 4] = [
    ("default", 26, [1248, 1248, 322, 0]),
    ("seed2", 26, [1248, 1248, 269, 0]),
    ("cliffs", 26, [1248, 1248, 322, 0]),
    ("placed", 13, [624, 624, 180, 78]),
];

/// Real towers with stone, and things known to block, placed by script in
/// their planting cells (#607, `scripts/probes/gleba-tower-stone`, 2.1.28).
const STONE_FIXTURE: &str = "test/fixtures/oracle-gleba-tower-stone.json";

/// Stone in a planting cell, or beside it, does not stop the tower planting
/// it, and the things that do block still do. The finder's own cell rule gets
/// every stone, stromatolite and nest the game had around the towers, and
/// must plant exactly the cells the game planted.
///
/// No natural stone comes near a planting cell, so this is the only gate that
/// sees "stone blocks cells". The chests are the capture's own control: the
/// finder does not know player buildings, so their cells are checked for
/// being unplanted in the game and not graded.
#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn stone_in_a_planting_cell_does_not_block_it() {
    let fixture = load_captured_at(STONE_FIXTURE, "2.1.28");
    let mut placed = Vec::new();
    for o in fixture.get("objects").as_array() {
        let o = o.as_array();
        let name = o[0].as_str();
        if name == "wooden-chest" {
            continue;
        }
        let proto = GLEBA_ENTITIES
            .iter()
            .position(|e| e.game_name() == name)
            .unwrap_or_else(|| panic!("unknown entity {name}"));
        let (x, y) = (
            (o[1].as_f64() * 256.0) as i64,
            (o[2].as_f64() * 256.0) as i64,
        );
        let b = collision_box(proto);
        placed.push(GlebaPlaced {
            entity: GLEBA_ENTITIES[proto],
            x,
            y,
            bounds: [x + b.left, y + b.top, x + b.right, y + b.bottom],
        });
    }
    let (soil, cliffs) = (soil(&fixture), cliffs(&fixture));
    let tiles = ground(&soil);
    let r = CELL_TILES * TOWER_RADIUS_CELLS;
    // Per case: [cells, planted by the game, planted by the finder].
    let mut got: BTreeMap<&str, [u32; 3]> = BTreeMap::new();
    for t in fixture.get("towers").as_array() {
        let (x, y) = (t.get("x").as_f64() as i64, t.get("y").as_f64() as i64);
        let f = usize::from(t.get("fruit").as_str() == "jellynut");
        let side = 2 * r + 1;
        let grid = tower_grid(&tiles, &placed, &cliffs, (x - r, y - r), (side, side));
        for (k, game) in t.get("planted").as_str().chars().enumerate() {
            let game = game == '1';
            let (i, j) = (k as i64 % 7 - 3, k as i64 / 7 - 3);
            if (i, j) == (0, 0) {
                assert!(!game, "tower ({x}, {y}) planted its own cell");
                continue;
            }
            let case = t
                .get("cases")
                .get_opt(&k.to_string())
                .map_or("not a planting cell", Json::as_str);
            let ours = grid.cell_plants[f][grid.index(x + CELL_TILES * i, y + CELL_TILES * j)];
            if case != "chest" {
                assert_eq!(ours, game, "{case}: tower ({x}, {y}) cell ({i}, {j})");
            }
            let n = got.entry(case).or_default();
            n[0] += 1;
            n[1] += u32::from(game);
            n[2] += u32::from(ours);
        }
    }
    let got: Vec<_> = got.into_iter().collect();
    assert_eq!(got, FROZEN_STONE, "re-measure: these are frozen counts");
}

/// `(case, [cells, planted by the game, planted by the finder])`.
const FROZEN_STONE: [(&str, [u32; 3]); 11] = [
    ("chest", [25, 0, 25]),
    ("nest", [25, 0, 0]),
    ("not a planting cell", [328, 0, 0]),
    ("stone-all", [25, 25, 25]),
    ("stone-centre", [25, 25, 25]),
    ("stone-corner", [25, 25, 25]),
    ("stone-edge", [25, 25, 25]),
    ("stromatolite", [25, 0, 0]),
    ("stromatolite-clear", [24, 24, 24]),
    ("stromatolite-graze", [24, 0, 0]),
    ("untouched", [25, 25, 25]),
];

/// The engine's own surface over the whole window against the rules on the
/// game's ground: every cell centre's all-soil and planting flags, per
/// fruit, and how many soil cells a cliff blocks. Measured 2026-12-04: in the
/// three natural arms the two agree at every cell centre (yumako 2,661,
/// 2,176 and 2,661 all-soil cells, jellynut 1,733, 1,282 and 1,733), and no
/// natural cliff blocks a single one. The `placed` arm is skipped: the engine
/// does not place the script's cliffs. About 20 s in release; run by hand with
/// `cargo test --release -p fmw-noise -- --ignored gleba_towers_whole_window`.
#[test]
#[ignore = "a measurement: the whole window is too slow for the gate"]
fn gleba_towers_whole_window() {
    for arm in arms().into_iter().filter(|a| a.name != "placed") {
        let tiles = ground(&arm.soil);
        let (x0, side) = (-512 + 9, 1024 - 18);
        let rule = tower_grid(&tiles, &[], &arm.cliffs, (x0, x0), (side, side));
        let stack = GlebaStack::new(&GlebaCtx {
            seed0: arm.seed0,
            controls: GlebaControls::default(),
        });
        let ours = surface_tower_grid(
            &stack,
            arm.seed0,
            &arm.cliff,
            (x0, x0),
            (side, side),
            1,
            false,
        );
        for f in 0..2 {
            let count = |g: &TowerGrid, pick: &dyn Fn(&TowerGrid, usize) -> bool| {
                (0..g.cell_soil[f].len()).filter(|&i| pick(g, i)).count()
            };
            let soil = |g: &TowerGrid, i: usize| g.cell_soil[f][i];
            let plants = |g: &TowerGrid, i: usize| g.cell_plants[f][i];
            let blocked = |g: &TowerGrid, i: usize| g.cell_soil[f][i] && !g.cell_plants[f][i];
            let differ = |a: &[bool], b: &[bool]| a.iter().zip(b).filter(|(x, y)| x != y).count();
            eprintln!(
                "{} fruit {f}: soil cells game {} ours {} differ {}; planting game {} ours {} differ {}; blocked game {} ours {}",
                arm.name,
                count(&rule, &soil),
                count(&ours, &soil),
                differ(&rule.cell_soil[f], &ours.cell_soil[f]),
                count(&rule, &plants),
                count(&ours, &plants),
                differ(&rule.cell_plants[f], &ours.cell_plants[f]),
                count(&rule, &blocked),
                count(&ours, &blocked),
            );
            assert_eq!(
                rule.cell_soil[f], ours.cell_soil[f],
                "{} fruit {f}",
                arm.name
            );
            assert_eq!(
                rule.cell_plants[f], ours.cell_plants[f],
                "{} fruit {f}",
                arm.name
            );
        }
    }
}
