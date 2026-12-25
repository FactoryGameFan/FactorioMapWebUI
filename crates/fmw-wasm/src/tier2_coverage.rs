//! What the tier-2 sweeps actually contain (#367).
//!
//! A `checksum_*` export returns one fold per field. A fold says the values did
//! not move; it cannot say the window held anything worth folding. A
//! `probability` that is 0 at every position folds just as cleanly as a real
//! one, so a window that drifts off its ore, and is then re-recorded, stays
//! green while grading nothing. These tests count positions instead.
//!
//! They run natively, so they add nothing to `engine.wasm`. Each sweep's fold
//! must equal the frozen row that the WASM spec is checked against, which is
//! what ties a count here to that sweep. A window moved in the spec alone fails
//! here on the fold once the table is re-recorded, and a window moved in both
//! places fails on the count.
//!
//! **Read a moved count, do not adjust it.**

use super::native_parity::{field_names, frozen};
use super::{abi, checksum, favorability_of, render};
use fmw_noise::cliffs::catalog::{CliffControls, CliffSettings};
use fmw_noise::enemies::catalog::{EnemyControls, ENEMY_BASEMENT};
use fmw_noise::expressions::nauvis_stack::{NauvisCtx, NauvisParity, NauvisStack};
use fmw_noise::expressions::starting_spot_at_angle::AngleTrig;
use fmw_noise::expressions::vulcanus_stack::VulcanusParity;
use fmw_noise::expressions::{fulgora_scrap, fulgora_shared, fulgora_stack};
use fmw_noise::resources::resource_math::ResourceControlLevers;
use fmw_noise::rocks::catalog::RockControls;
use fmw_noise::tiles::fulgora_catalog::FulgoraTile;
use fmw_noise::tiles::nauvis_catalog::TILE_ORDER;
use fmw_noise::trees::catalog::TREE_SPECIES;
use fmw_noise::trees::field::{TreeBase, TreeFields};
use fmw_noise::{spot_candidates, spot_selection};
use std::collections::BTreeSet;

const NAUVIS_SPEC: &str = include_str!("../../../test/wasmNauvisParity.spec.ts");
const REQUEST_FIXTURE: &str = include_str!("../../../test/fixtures/wasm-request.v3.json");

/// A square sweep: `(x0, y0, step, n)`.
type Window = (f64, f64, f64, u32);

/// Every value of one field over `window`, rows outer, after checking that they
/// fold to the frozen row.
fn swept(
    (section, label, name): (&str, &str, &str),
    (x0, y0, step, n): Window,
    mut field: impl FnMut(f64, f64) -> f64,
) -> Vec<f64> {
    let mut values = Vec::with_capacity((n * n) as usize);
    let mut acc = 0u64;
    for j in 0..n {
        let y = y0 + f64::from(j) * step;
        for i in 0..n {
            let v = field(x0 + f64::from(i) * step, y);
            acc = checksum::fold_f64(acc, v);
            values.push(v);
        }
    }
    assert_eq!(
        acc,
        frozen(section, label, name),
        "{section}: {label} | {name}: this is not the sweep the spec folds"
    );
    values
}

fn count(values: &[f64], hit: impl Fn(f64) -> bool) -> usize {
    values.iter().filter(|v| hit(**v)).count()
}

fn distinct(values: &[f64]) -> BTreeSet<u64> {
    values.iter().map(|v| v.to_bits()).collect()
}

// ---------------------------------------------------------------------------
// Nauvis
// ---------------------------------------------------------------------------

/// The cases of `test/wasmNauvisParity.spec.ts`, in its order.
fn nauvis_cases() -> Vec<(&'static str, NauvisCtx, Window)> {
    let default = || NauvisCtx::defaults(123_456);
    let near = (-213.3, -147.7, 7.3, 22);

    let mut every = default();
    every.water_level = 5.0;
    every.segmentation_multiplier = 2.0;
    every.moisture_frequency = 3.0;
    every.moisture_bias = 0.2;
    every.aux_frequency = 0.5;
    every.aux_bias = -0.15;
    every.temperature_frequency = 4.0;
    every.temperature_bias = 7.0;
    every.starting_area_moisture_size = 4.0;
    every.starting_area_moisture_frequency = 3.0;
    every.resource_controls = [ResourceControlLevers {
        frequency: 1.5,
        size: 2.0,
        richness: 3.0,
    }; 6];
    every.trees_frequency = 3.0;
    every.trees_size = 2.0;
    every.cliff_controls = CliffControls {
        frequency: 1.0 / 6.0,
        continuity: 2.0,
    };
    every.cliff_settings = CliffSettings {
        cliff_elevation_0: 10.0,
        cliff_elevation_interval: 40.0,
        richness: 2.0,
    };
    every.rock_controls = RockControls {
        frequency: 2.0,
        size: 3.0,
    };
    every.enemy_controls = EnemyControls {
        frequency: 3.0,
        size: 2.0,
    };

    let mut moved_spawn = default();
    let mut spawns = vec![moved_spawn.starting_positions[0]; 2];
    (spawns[0].x, spawns[0].y) = (512.0, -256.0);
    (spawns[1].x, spawns[1].y) = (-300.5, 96.25);
    moved_spawn.starting_positions = spawns;

    let mut wide_start = default();
    wide_start.starting_area_radius = 450.0;

    vec![
        ("default controls, near spawn", default(), near),
        (
            "default controls, far field",
            default(),
            (4801.3, -3902.7, 11.9, 22),
        ),
        ("every control moved, near spawn", every, near),
        (
            "default controls, wide north-west",
            default(),
            (-1798.7, 2201.3, 63.7, 22),
        ),
        (
            "default controls, wide south",
            default(),
            (301.3, -2498.7, 91.3, 22),
        ),
        (
            "default controls, moved spawn",
            moved_spawn,
            (301.7, -173.3, 6.7, 22),
        ),
        ("starting area 3 (radius 450), near spawn", wide_start, near),
    ]
}

/// A case added to the spec alone would otherwise never be counted.
#[test]
fn the_nauvis_cases_are_the_specs_cases() {
    let cases = &NAUVIS_SPEC[NAUVIS_SPEC.find("const CASES").expect("CASES")..];
    let cases = &cases[..cases.find("\n];").expect("block end")];
    let spec: Vec<&str> = cases
        .lines()
        .filter_map(|l| l.trim().strip_prefix("label: \"")?.strip_suffix("\","))
        .collect();
    let ours: Vec<&str> = nauvis_cases().iter().map(|c| c.0).collect();
    assert_eq!(ours, spec);
}

/// One named Nauvis field over every case.
fn nauvis_sweeps(name: &str) -> Vec<Vec<f64>> {
    let index = field_names(NAUVIS_SPEC)
        .iter()
        .position(|n| *n == name)
        .unwrap_or_else(|| panic!("the spec has no field {name}")) as u32;
    nauvis_cases()
        .iter()
        .map(|(label, ctx, window)| {
            let stack = NauvisStack::new(ctx);
            let tree_base = TreeBase::new(&ctx.tree_params());
            let trees = TreeFields::new(&tree_base);
            let parity = NauvisParity::new(&stack, ctx).with_trees(&trees);
            swept(("nauvis", label, name), *window, |x, y| {
                parity.field(index, x, y)
            })
        })
        .collect()
}

/// Hits per case for one field.
fn nauvis_hits(name: &str, hit: impl Fn(f64) -> bool) -> Vec<usize> {
    nauvis_sweeps(name).iter().map(|v| count(v, &hit)).collect()
}

/// The spec spells its names out, and the frozen table is keyed by them. If the
/// catalog is reordered and the table re-recorded, every row is filed under the
/// wrong name and nothing else says so.
#[test]
fn the_nauvis_tile_field_names_match_the_catalogs_order() {
    let names = field_names(NAUVIS_SPEC);
    let want: Vec<String> = TILE_ORDER
        .iter()
        .map(|t| format!("tile:{}", t.name()))
        .collect();
    assert_eq!(want.len(), 21);
    assert_eq!(names[16..37], want);
    assert_eq!(names[37], "resolvedTileIndex");
}

#[test]
fn the_nauvis_tree_field_names_match_the_catalogs_order() {
    let names = field_names(NAUVIS_SPEC);
    let base = NauvisParity::TREE_BASE as usize;
    assert_eq!(base, 57);
    assert_eq!(names[base], "tree:small_noise");
    let want: Vec<String> = TREE_SPECIES
        .iter()
        .map(|s| format!("tree:{}", s.name))
        .collect();
    assert_eq!(want.len(), 15);
    assert_eq!(names[base + 3..base + 18], want);
    assert_eq!(names[base + 18], "treeDensity");
    assert_eq!(names[base + 19], "cliffElevation");
}

/// The enemy field is a `max` over a basement of -1000, so a window no cone
/// reaches folds the basement. "Well above" rather than "not equal", because
/// two small terms move a basement position by a fraction.
#[test]
fn the_nauvis_enemy_sweep_reaches_spots() {
    let near_a_spot = nauvis_hits("enemyBaseField", |v| v > ENEMY_BASEMENT + 100.0);
    let has_a_base = nauvis_hits("enemyProbability", |v| v > 0.0);
    assert_eq!(
        [near_a_spot, has_a_base],
        [[331, 412, 484, 389, 386, 0, 331], [0, 48, 19, 56, 32, 0, 0]]
    );
}

/// `cliffiness` is 0 or 10 and nothing else, and most of a Nauvis window has no
/// rocks at all.
#[test]
fn the_nauvis_cliff_gate_answers_both_ways_and_the_sweep_has_rocks() {
    let cliffy = nauvis_hits("cliffiness", |v| v == 10.0);
    let bare = nauvis_hits("cliffiness", |v| v == 0.0);
    for (c, b) in cliffy.iter().zip(&bare) {
        assert_eq!(c + b, 22 * 22, "the gate gave a third answer");
    }
    let rocks = nauvis_hits("rockDensity", |v| v > 0.0);
    assert_eq!(
        [cliffy, rocks],
        [[0, 59, 60, 59, 149, 0, 0], [12, 9, 22, 18, 6, 5, 12]]
    );
}

#[test]
fn the_nauvis_sweep_has_trees() {
    assert_eq!(
        nauvis_hits("treeDensity", |v| v > 0.0),
        [114, 133, 143, 125, 87, 325, 114]
    );
}

/// The index crosses the ABI as an `f64`, and a wrong widening folds to some
/// number just as well as a right one.
#[test]
fn the_nauvis_resolved_tile_is_an_index_into_the_catalog() {
    let mut kinds = Vec::new();
    for values in nauvis_sweeps("resolvedTileIndex") {
        for v in &values {
            assert!(
                v.fract() == 0.0 && (0.0..21.0).contains(v),
                "{v} is not a tile index"
            );
        }
        kinds.push(distinct(&values).len());
    }
    assert_eq!(kinds, [4, 7, 4, 18, 20, 8, 4]);
}

/// Ore is sparse against a 22 x 22 sweep, so the wide windows exist to reach
/// all six resources. Per resource, summed over the cases.
#[test]
fn every_nauvis_resource_is_drawn_somewhere_in_the_sweep() {
    let drawn = [
        "iron-ore",
        "copper-ore",
        "coal",
        "stone",
        "crude-oil",
        "uranium-ore",
    ]
    .map(|r| {
        nauvis_hits(&format!("resource:{r}:probability"), |v| v > 0.0)
            .iter()
            .sum::<usize>()
    });
    assert_eq!(drawn, [9, 3, 5, 4, 4, 1]);
}

// ---------------------------------------------------------------------------
// Vulcanus
// ---------------------------------------------------------------------------

const VULCANUS_SPAWN: (&str, Window) = (
    "default sliders, spawn window",
    (-397.5, -361.25, 29.75, 26),
);
const VULCANUS_FAR: (&str, Window) = ("default sliders, far window", (-2413.5, 1728.25, 61.25, 26));

/// One Vulcanus field at the default sliders. The committed request fixture has
/// the spec's own seed and sliders, and the bearings V8 computed for them.
fn vulcanus_sweep(index: u32, name: &str, (label, window): (&str, Window)) -> Vec<f64> {
    let bytes: Vec<u8> = REQUEST_FIXTURE
        .split("\"vulcanus\": {")
        .nth(1)
        .and_then(|a| a.split("\"bytes\": [").nth(1))
        .and_then(|t| t.split(']').next())
        .expect("the fixture has a vulcanus arm with bytes")
        .split(',')
        .map(|t| t.trim().parse().expect("a byte"))
        .collect();
    let req = abi::decode(&bytes).expect("decodes");
    let abi::Params::Vulcanus(p) = req.params else {
        panic!("vulcanus block")
    };
    let ctx = render::vulcanus_ctx(req.seed0, &p);
    let base = render::vulcanus_base(&ctx, &p);
    let biomes = render::vulcanus_biomes(&base, &p);
    let stack = render::vulcanus_stack(&base, &biomes, &p);
    let parity = VulcanusParity::new(&stack, req.seed0);
    swept(("vulcanus", label, name), window, |x, y| {
        parity.field(index, x, y)
    })
}

/// Away from spawn `startingArea` is 0 everywhere and the four starting ore
/// fields never rise above 0, so only this window grades them.
#[test]
fn the_vulcanus_spawn_window_reaches_the_starting_area() {
    let area = vulcanus_sweep(9, "startingArea", VULCANUS_SPAWN);
    assert!(area.iter().all(|v| (0.0..=1.0).contains(v)));
    let at_0_and_1 = [count(&area, |v| v == 0.0), count(&area, |v| v == 1.0)];
    let ore_above_0 = [
        (34, "startingTungsten"),
        (35, "startingCoal"),
        (36, "startingCalcite"),
        (37, "startingSulfur"),
    ]
    .map(|(i, name)| count(&vulcanus_sweep(i, name, VULCANUS_SPAWN), |v| v > 0.0));
    assert_eq!((at_0_and_1, ore_above_0), ([222, 171], [1, 4, 2, 6]));
}

#[test]
fn both_vulcanus_windows_place_every_tile() {
    let kinds = [VULCANUS_SPAWN, VULCANUS_FAR]
        .map(|w| distinct(&vulcanus_sweep(73, "resolvedTile", w)).len());
    assert_eq!(kinds, [19, 19]);
}

// ---------------------------------------------------------------------------
// Fulgora and the spot selection primitive
// ---------------------------------------------------------------------------

/// Land, shallow and deep, at the default sliders of
/// `test/wasmFulgoraParity.spec.ts`.
#[test]
fn the_fulgora_sweep_reaches_land_shallow_and_deep() {
    let ctx = fulgora_shared::FulgoraCtx {
        seed0: 2_967_702_466,
        islands_frequency: 1.0,
        islands_size: 1.0,
    };
    // The trig V8 hands the module, as bits.
    let trig = |sin, cos| AngleTrig::new(f64::from_bits(sin), f64::from_bits(cos));
    let mut stack = fulgora_stack::FulgoraStack::new(
        &ctx,
        &fulgora_scrap::ScrapControls::default(),
        trig(0xbfd8_03dd_1d12_3eec, 0x3fed_a967_ce0f_c3d1),
        trig(0x3fd8_03dd_1d13_8d52, 0xbfed_a967_ce0f_8021),
    );
    let ocean = swept(
        ("fulgora", "default sliders", "oceanTile"),
        (-613.5, 428.25, 7.3, 26),
        |x, y| match stack.eval(x, y).tile().folded() {
            FulgoraTile::Shallow => 1.0,
            FulgoraTile::Deep => 2.0,
            _ => 0.0,
        },
    );
    assert_eq!(
        [0.0, 1.0, 2.0].map(|c| count(&ocean, |v| v == c)),
        [217, 328, 131]
    );
}

/// `CASES[2]` of the selection block in `test/wasmPrimitiveParity.spec.ts`. A
/// hard target shrinks the last spot it keeps, and that is the only route from
/// `select_spots` to `fast_cbrt`.
#[test]
fn the_hard_target_selection_case_shrinks_a_cone() {
    let (density, quantity) = (0.005_960_464_477_539_062_5, 10_000.0);
    let spots = spot_selection::select_spots(
        &spot_candidates::SpotRegionKey {
            seed0: 0,
            seed1: 9104,
            region_x: 0,
            region_y: 0,
        },
        &spot_selection::SpotSelectParams {
            region_size: 2048,
            candidate_spot_count: 6,
            spacing: 0.001,
            skip_span: 1,
            skip_offset: 0,
            hard_region_target_quantity: true,
            density: &|_, _| density,
            quantity: &|_, _| quantity,
            favorability: &favorability_of(0),
            quantity_batch: None,
        },
    );
    let fold = spots.iter().fold(0u64, |acc, s| {
        [s.x as f64, s.y as f64, s.quantity, s.cone_scale]
            .into_iter()
            .fold(acc, checksum::fold_f64)
    });
    assert_eq!(
        fold,
        frozen(
            "primitives:primitive",
            "selection seed1=9104 spacing=0.001 hard=1 fav=0",
            "checksum_spot_selection"
        ),
        "this is not the case the spec folds"
    );
    let shrunk = spots
        .iter()
        .filter(|s| s.cone_scale > 0.0 && s.cone_scale < 1.0)
        .count();
    assert_eq!((spots.len(), shrunk), (3, 1));
}
