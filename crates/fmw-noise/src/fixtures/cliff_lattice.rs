//! The cliff generator's own two registers, read out of a running game (#535).
//!
//! `EntityMapGenerationTask::computeInternal` evaluates the cliff program once
//! per chunk as a 9x9 GRID from the chunk's origin at step 4.
//! `calculate_tile_properties`, which every other cliff fixture here is made
//! of, evaluates points, and `basis_noise` has a kernel for each. So no
//! fixture could see which one the generator uses. This one can: it is the
//! registers themselves (`scripts/probes/cliff-lattice`, 2.1.28).
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::at::At;
use crate::cliffs::catalog::{CliffControls, CliffSettings};
use crate::cliffs::fields::{CliffFieldParams, NauvisCliffFields};
use crate::cliffs::fulgora_fields::FulgoraCliffFields;
use crate::cliffs::gleba_fields::GlebaCliffFields;
use crate::cliffs::placement::{CliffBands, CliffFields, CliffPlacement};
use crate::cliffs::vulcanus_fields::VulcanusCliffFields;
use crate::eval::ctx::EvalCtx;
use crate::eval::math::f32r;
use crate::expressions::fulgora_scrap::ScrapControls;
use crate::expressions::fulgora_shared::FulgoraCtx;
use crate::expressions::fulgora_stack::FulgoraStack;
use crate::expressions::gleba_stack::{GlebaCtx, GlebaStack};
use crate::expressions::gleba_terrain::GlebaControls;
use crate::expressions::vulcanus_stack::{VulcanusBase, VulcanusStack};
use crate::test_json::Json;
use core::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

const FIXTURE: &str = "test/fixtures/oracle-cliff-lattice.json";
/// Corners along one side of a chunk.
const N: usize = 9;

/// One chunk's two registers, in the game's order: row by row.
struct Chunk {
    origin: (i32, i32),
    elevation: Vec<f32>,
    cliffiness: Vec<f32>,
}

fn chunks(arm: &Json) -> Vec<Chunk> {
    let register = |c: &Json, name: &str| -> Vec<f32> {
        let out: Vec<f32> = c
            .get(name)
            .as_array()
            .iter()
            .map(|h| f32::from_bits(u32::from_str_radix(h.as_str(), 16).expect("hex bits")))
            .collect();
        assert_eq!(out.len(), N * N);
        out
    };
    #[allow(clippy::cast_possible_truncation)]
    arm.get("chunks")
        .as_array()
        .iter()
        .map(|c| Chunk {
            origin: (c.get("x0").as_f64() as i32, c.get("y0").as_f64() as i32),
            elevation: register(c, "elevation"),
            cliffiness: register(c, "cliffiness"),
        })
        .collect()
}

/// Corner `(i, j)` of a chunk as the generator's grid has it.
fn corner((cx, cy): (i32, i32), i: usize, j: usize) -> At {
    #[allow(clippy::cast_possible_truncation)]
    At::Grid {
        cx,
        cy,
        i: i as u32 * 4,
        r: j as u32 * 4,
    }
}

/// The game's registers as a [`CliffFields`], for a placement run on them.
struct Captured(HashMap<(i32, i32), Chunk>);

impl Captured {
    fn read(&self, at: At, elevation: bool) -> f64 {
        let At::Grid { cx, cy, i, r } = at else {
            panic!("the placement reads a grid")
        };
        let c = &self.0[&(cx, cy)];
        let k = (r / 4 * 9 + i / 4) as usize;
        f64::from(if elevation {
            c.elevation[k]
        } else {
            c.cliffiness[k]
        })
    }
}

impl CliffFields for Captured {
    fn cliff_elevation_at(&self, at: At) -> f64 {
        self.read(at, true)
    }
    fn cliffiness_at(&self, at: At) -> f64 {
        self.read(at, false)
    }
}

/// A port's fields read as points, which is what the port did before #535.
struct AsPoints<'a, F>(&'a F);

impl<F: CliffFields> CliffFields for AsPoints<'_, F> {
    fn cliff_elevation_at(&self, at: At) -> f64 {
        self.0.cliff_elevation(at.x(), at.y())
    }
    fn cliffiness_at(&self, at: At) -> f64 {
        self.0.cliffiness(at.x(), at.y())
    }
}

/// How one arm scores.
#[derive(Debug, PartialEq)]
struct Score {
    corners: usize,
    /// Corners where both registers are the game's bits, on the grid.
    grid: (usize, usize),
    /// The same as points.
    points: (usize, usize),
    /// Cells the game's registers place, and how many of the port's cells
    /// differ from those, on the grid and as points.
    cells: usize,
    cells_off: (usize, usize),
}

fn cells<F: CliffFields>(f: &F, bands: CliffBands, at: &[(i32, i32)]) -> BTreeSet<(i64, i64, u8)> {
    let placement = CliffPlacement::new(f, bands);
    #[allow(clippy::cast_possible_truncation)]
    at.iter()
        .flat_map(|&(x, y)| {
            let (x, y) = (f64::from(x), f64::from(y));
            placement.placed_cells(x, y, x + 32.0, y + 32.0)
        })
        .map(|c| (c.x as i64, c.y.floor() as i64, c.code))
        .collect()
}

fn score<F: CliffFields>(f: &F, bands: CliffBands, chunks: Vec<Chunk>) -> Score {
    let points = AsPoints(f);
    #[allow(clippy::cast_possible_truncation)]
    let exact = |f: &dyn CliffFields| {
        let mut n = (0, 0);
        for c in &chunks {
            for k in 0..N * N {
                let at = corner(c.origin, k % N, k / N);
                n.0 += usize::from(f.cliff_elevation_at(at) as f32 == c.elevation[k]);
                n.1 += usize::from(f.cliffiness_at(at) as f32 == c.cliffiness[k]);
            }
        }
        n
    };
    let (on_grid, as_points) = (exact(f), exact(&points));
    let origins: Vec<(i32, i32)> = chunks.iter().map(|c| c.origin).collect();
    let corners = chunks.len() * N * N;
    let game = Captured(chunks.into_iter().map(|c| (c.origin, c)).collect());
    let want = cells(&game, bands, &origins);
    let off = |got: BTreeSet<(i64, i64, u8)>| got.symmetric_difference(&want).count();
    Score {
        corners,
        grid: on_grid,
        points: as_points,
        cells: want.len(),
        cells_off: (
            off(cells(f, bands, &origins)),
            off(cells(&points, bands, &origins)),
        ),
    }
}

fn score_arm(arm: &Json) -> Score {
    let lever = |name: &str| {
        arm.get("controls").get_opt(name).map_or((1.0, 1.0), |c| {
            (c.get("frequency").as_f64(), c.get("size").as_f64())
        })
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let seed = arm.get("surfaceSeed").as_f64() as u32;
    let settings = arm.get("cliffSettings");
    let setting = |k: &str| settings.get(k).as_f64();
    let bands = |frequency: f64| CliffBands {
        elevation0: setting("cliff_elevation_0"),
        interval: setting("cliff_elevation_interval") / frequency,
        smoothing: setting("cliff_smoothing"),
        ..CliffBands::default()
    };
    let chunks = chunks(arm);
    match arm.get("planet").as_str() {
        "nauvis" => {
            let (water, cliff) = (lever("water"), lever("nauvis_cliff"));
            let f = NauvisCliffFields::new(&CliffFieldParams {
                controls: CliffControls {
                    frequency: cliff.0,
                    continuity: cliff.1,
                },
                settings: CliffSettings::defaults(),
                segmentation_multiplier: water.0,
                // The game's own steps, each rounded.
                water_level: f32r(10.0 * f32r(water.1.log2())),
                ..CliffFieldParams::defaults(seed)
            });
            score(&f, bands(cliff.0), chunks)
        }
        "vulcanus" => {
            let mut ctx = EvalCtx::new(seed);
            (
                ctx.vulcanus_volcanism_frequency,
                ctx.vulcanus_volcanism_size,
            ) = lever("vulcanus_volcanism");
            let base = VulcanusBase::with_host_trig(&ctx);
            let biomes = base.biomes_with_host_trig();
            let stack = VulcanusStack::with_host_trig(&base, &biomes);
            score(&VulcanusCliffFields::new(&stack, seed), bands(1.0), chunks)
        }
        "fulgora" => {
            let mut ctx = FulgoraCtx::new(seed);
            (ctx.islands_frequency, ctx.islands_size) = lever("fulgora_islands");
            let cliff = lever("fulgora_cliff");
            let stack = RefCell::new(FulgoraStack::with_host_trig(
                &ctx,
                &ScrapControls {
                    frequency: 1.0,
                    size: 1.0,
                },
            ));
            score(
                &FulgoraCliffFields::new(&stack, cliff.1),
                bands(cliff.0),
                chunks,
            )
        }
        "gleba" => {
            let (water, cliff) = (lever("gleba_water"), lever("gleba_cliff"));
            let stack = GlebaStack::new(&GlebaCtx {
                seed0: seed,
                controls: GlebaControls {
                    water_frequency: water.0,
                    water_size: water.1,
                    ..GlebaControls::default()
                },
            });
            let richness = f32r(setting("richness") * cliff.1);
            score(
                &GlebaCliffFields::new(&stack, seed, richness),
                bands(cliff.0),
                chunks,
            )
        }
        p => panic!("no cliffs on {p}"),
    }
}

/// **Every corner of both registers matches on the grid, and so does every
/// cell; read as points, no chunk places the game's cliffs.** Two chunks an
/// arm, each picked because the two differ there, at the default sliders and
/// at moved ones.
#[test]
fn the_cliff_generator_reads_the_grid() {
    let fixture = load_captured_at(FIXTURE, "2.1.28");
    let arms = fixture.get("arms").as_array();
    assert_eq!(arms.len(), 8);
    for arm in arms {
        let name = arm.get("name").as_str();
        let s = score_arm(arm);
        eprintln!("{name}: {s:?}");
        assert_eq!(s.corners, 162, "{name}");
        assert_eq!(s.grid, (162, 162), "{name} on the grid");
        assert!(s.cells > 0, "{name} has cliffs");
        assert_eq!(s.cells_off.0, 0, "{name} cells on the grid");
        assert!(s.cells_off.1 > 0, "{name} cells as points");
    }
}

/// `FMW_LATTICE=<file>[,<file>..] cargo test --release --lib -- --ignored
/// --nocapture cliff_lattice_whole_windows`, against captures of one arm each
/// (`FMW_ARM=<arm> FMW_OUT=<file>` for the probe).
#[test]
#[ignore = "a check by hand against scratch captures"]
fn cliff_lattice_whole_windows() {
    for path in std::env::var("FMW_LATTICE")
        .expect("FMW_LATTICE")
        .split(',')
    {
        let arm = crate::test_json::parse(&std::fs::read_to_string(path).expect("the capture"));
        eprintln!("{}: {:?}", arm.get("name").as_str(), score_arm(&arm));
    }
}
