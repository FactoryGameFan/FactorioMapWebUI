//! The noise machine's `^`, `%` and `clamp` at their edges, and the two powers
//! shipped maps reach: the cliff cutoff and the enemy spot density (#532).
//!
//! Ground truth is `oracle-noise-op-edges.json`
//! (`scripts/probes/noise-op-edges`), where every value is the hex of an f32 or
//! `nan`. Each test also scores the form the port had before, because an edge
//! both forms get right grades nothing.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::cliffs::fields::{CliffFieldParams, NauvisCliffFields};
use crate::enemies::catalog::{
    enemy_density, enemy_intensity, enemy_spot_quantity, enemy_spot_radius, EnemyControls,
};
use crate::enemies::field::{EnemyBaseField, EnemyFieldParams};
use crate::eval::math::{clamp, f32r, modulo, slider_to_linear};
use crate::fast_approx::{fast_cbrt, noise_machine_pow};
use crate::resources::nauvis_catalog::resource_by_name;
use crate::resources::resource_patches::{ResourcePatches, ResourcePatchesCtx};
use crate::test_json::Json;

fn load() -> Json {
    load_captured_at("test/fixtures/oracle-noise-op-edges.json", "2.1.28")
}

/// One captured f32. A NaN is `nan`, since its bit pattern means nothing.
fn value(bits: &Json) -> f32 {
    match bits.as_str() {
        "nan" => f32::NAN,
        hex => f32::from_bits(u32::from_str_radix(hex, 16).expect("hex f32 bits")),
    }
}

/// Bit-equal, so -0 is not +0, except that any NaN is the same NaN.
fn same(got: f32, want: f32) -> bool {
    got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan())
}

fn pairs(positions: &Json) -> Vec<(f64, f64)> {
    let at = |p: &Json| (p.as_array()[0].as_f64(), p.as_array()[1].as_f64());
    positions.as_array().iter().map(at).collect()
}

#[test]
fn reproduces_the_games_pow_modulo_and_clamp_at_their_edges() {
    type Op = fn(f32, f32) -> f32;
    const THIRD: f32 = 1.0 / 3.0;
    fn rem(a: f64, b: f64) -> f32 {
        modulo(a, b) as f32
    }
    fn clamped(v: f32, lo: f64, hi: f64) -> f32 {
        clamp(f64::from(v), lo, hi) as f32
    }
    /// The two dividends of `place_every_n`, at `x` and `y` already offset.
    fn across(x: f32, y: f32) -> f64 {
        f64::from((x + y * 0.93819) / 1.41983)
    }
    fn down(x: f32, y: f32) -> f64 {
        f64::from((x / 4.187_584 - y) * 0.913_853_9)
    }
    // Every row of the fixture, in its order. `y` is only read where the
    // expression names it.
    let rows: [(&str, Op); 33] = [
        ("x ^ (-3)", |x, _| noise_machine_pow(x, -3.0)),
        ("x ^ (-2)", |x, _| noise_machine_pow(x, -2.0)),
        ("x ^ (-1)", |x, _| noise_machine_pow(x, -1.0)),
        ("x ^ 0", |x, _| noise_machine_pow(x, 0.0)),
        ("x ^ 3", |x, _| noise_machine_pow(x, 3.0)),
        ("x ^ 4", |x, _| noise_machine_pow(x, 4.0)),
        ("x ^ (-1.5)", |x, _| noise_machine_pow(x, -1.5)),
        ("x ^ (-0.5)", |x, _| noise_machine_pow(x, -0.5)),
        ("x ^ (1/3)", |x, _| fast_cbrt(x)),
        ("x ^ 0.5", |x, _| noise_machine_pow(x, 0.5)),
        ("x ^ 1.5", |x, _| noise_machine_pow(x, 1.5)),
        ("x ^ 2.5", |x, _| noise_machine_pow(x, 2.5)),
        ("((x - x) / -abs(y)) ^ (1/3)", |_, _| fast_cbrt(-0.0)),
        ("((x - x) / -abs(y)) ^ (-3)", |_, _| {
            noise_machine_pow(-0.0, -3.0)
        }),
        ("((x - x) / -abs(y)) ^ 3", |_, _| {
            noise_machine_pow(-0.0, 3.0)
        }),
        ("((x - x) / (x - x)) ^ (1/3)", |_, _| {
            noise_machine_pow(f32::NAN, THIRD)
        }),
        ("((x - x) / (x - x)) ^ 2", |_, _| {
            noise_machine_pow(f32::NAN, 2.0)
        }),
        ("x % 1", |x, _| rem(f64::from(x), 1.0)),
        ("(x * 8) % 1", |x, _| rem(f64::from(x * 8.0), 1.0)),
        ("x % y", |x, y| rem(f64::from(x), f64::from(y))),
        ("x % 0.1", |x, _| rem(f64::from(x), 0.1)),
        ("((x - x) / -abs(y)) % 3", |_, _| rem(-0.0, 3.0)),
        ("((x + 1) + (y + 1) * 0.93819) / 1.41983 % 15", |x, y| {
            rem(across(x + 1.0, y + 1.0), 15.0)
        }),
        (
            "((x + 1) / 4.1875839 - (y + 1)) * 0.913853883 % 15",
            |x, y| rem(down(x + 1.0, y + 1.0), 15.0),
        ),
        ("(x + y * 0.93819) / 1.41983 % 21", |x, y| {
            rem(across(x, y), 21.0)
        }),
        ("(x / 4.1875839 - y) * 0.913853883 % 21", |x, y| {
            rem(down(x, y), 21.0)
        }),
        ("clamp(x, 0, 1)", |x, _| clamped(x, 0.0, 1.0)),
        ("clamp(x, 1, -1)", |x, _| clamped(x, 1.0, -1.0)),
        ("clamp(((x - x) / (x - x)), 0, 1)", |_, _| {
            clamped(f32::NAN, 0.0, 1.0)
        }),
        ("clamp(((x - x) / (x - x)), -2, 3)", |_, _| {
            clamped(f32::NAN, -2.0, 3.0)
        }),
        ("clamp(((x - x) / -abs(y)), 0, 1)", |_, _| {
            clamped(-0.0, 0.0, 1.0)
        }),
        ("clamp(((x - x) / -abs(y)), -1, 0)", |_, _| {
            clamped(-0.0, -1.0, 0.0)
        }),
        ("clamp(((x - x) / -abs(y)), -1, 1)", |_, _| {
            clamped(-0.0, -1.0, 1.0)
        }),
    ];

    let fixture = load();
    let ops = fixture.get("ops");
    let positions = pairs(ops.get("positions"));
    assert_eq!(positions.len(), 297, "a regen cannot empty the loop");
    let captured = ops.get("rows").as_array();
    assert_eq!(captured.len(), rows.len(), "every row is graded");
    let mut wrong = Vec::new();
    for (row, (expression, op)) in captured.iter().zip(rows) {
        assert_eq!(row.get("expression").as_str(), expression, "row order");
        let bits = row.get("bits").as_array();
        assert_eq!(bits.len(), positions.len(), "{expression}");
        let exact = positions
            .iter()
            .zip(bits)
            .filter(|(&(x, y), want)| same(op(x as f32, y as f32), value(want)))
            .count();
        if exact != positions.len() {
            wrong.push((expression, exact));
        }
    }
    assert!(wrong.is_empty(), "rows that miss, of 297: {wrong:?}");

    // The control for `%`: a truncated remainder must miss where the dividend
    // is below 0, or the rows above do not reach the difference.
    let floored = captured[19].get("bits").as_array();
    let truncated = positions
        .iter()
        .zip(floored)
        .filter(|(&(x, y), want)| same((x % y) as f32, value(want)))
        .count();
    assert_eq!(truncated, 151, "a truncated `x % y`, of 297");
}

/// `cliff_cutoff`, on literal richnesses and on real maps with the richness and
/// continuity sliders moved.
#[test]
fn reproduces_the_games_cliff_cutoff_at_every_richness() {
    let ours = |richness: f64, continuity: f64| {
        let mut params = CliffFieldParams::defaults(123_456);
        params.settings.richness = richness;
        params.controls.continuity = continuity;
        NauvisCliffFields::new(&params).cliff_cutoff()
    };
    // The chain in f64, as the port had it until #532. `x * sqrt(x)` for its
    // libm power, so that the counts are the same on every host.
    let in_f64 = |richness: f64| {
        let gap = 0.5 - 0.5 * f64::from(slider_to_linear(richness, -1.0, 1.0));
        2.0 * gap * gap.sqrt()
    };

    let fixture = load();
    let literal = fixture.get("cliffCutoffs");
    let richnesses = literal.get("richness").as_f64_array();
    let bits = literal.get("bits").as_array();
    assert_eq!(richnesses.len(), 387, "a regen cannot empty the loop");
    assert_eq!(bits.len(), richnesses.len());
    let (mut exact, mut old, mut old_narrowed) = (0, 0, 0);
    for (&richness, want) in richnesses.iter().zip(bits) {
        let want = f64::from(value(want));
        exact += usize::from(ours(richness, 1.0) == want);
        old += usize::from(in_f64(richness) == want);
        old_narrowed += usize::from(f32r(in_f64(richness)) == want);
    }
    assert_eq!(exact, 387, "literal richnesses");
    // Exactly right only at richness 6, where the cutoff is 0.
    assert_eq!((old, old_narrowed), (1, 365), "the f64 chain");

    let maps = fixture.get("cliffMaps").as_array();
    assert_eq!(maps.len(), 14, "map count");
    for map in maps {
        let (richness, continuity) = (map.get("richness").as_f64(), map.get("continuity").as_f64());
        let got = ours(richness, continuity) as f32;
        assert!(
            same(got, value(map.get("cutoff"))),
            "richness {richness}, continuity {continuity}: {got}"
        );
    }
}

/// Three maps where the cutoff's last bits decide a corner of the cliff grid:
/// the game keeps it, and the old f64 cutoff dropped it.
#[test]
fn the_cliff_gate_agrees_with_the_game_where_the_cutoff_decides() {
    let fixture = load();
    let cases = fixture.get("cliffDeciding").as_array();
    assert_eq!(cases.len(), 3, "case count");
    for case in cases {
        let seed = case.get("seed").as_f64() as u32;
        let mut params = CliffFieldParams::defaults(seed);
        params.controls.continuity = case.get("continuity").as_f64();
        let fields = NauvisCliffFields::new(&params);
        let (x, y) = (case.get("x").as_f64(), case.get("y").as_f64());
        for (i, want) in case.get("bits").as_array().iter().enumerate() {
            let (cx, cy) = (
                x + (i % 9) as f64 * 4.0 - 16.0,
                y + (i / 9) as f64 * 4.0 - 16.0,
            );
            let got = fields.cliffiness(cx, cy) as f32;
            assert!(same(got, value(want)), "seed {seed} at ({cx}, {cy}): {got}");
        }
        // The corner sits on the cutoff itself, which is why its bits matter.
        assert_eq!(fields.main_cliffiness(x, y), fields.cliff_cutoff());
    }
}

/// The density as the port had it until #532: f64, rounded once at the end.
fn density_in_f64(distance: f64, c: &EnemyControls) -> f64 {
    let intensity = distance.clamp(0.0, 2400.0) / 325.0;
    let r = c.size.sqrt() * (15.0 + 4.0 * intensity);
    // `r * r * r` rather than a libm cube, so the counts hold on every host.
    let quantity = (std::f64::consts::PI / 90.0) * (r * r * r);
    f32r(quantity * ((1e-5 + 3e-6 * intensity) * c.frequency))
}

/// `density_expression` of `enemy_base_probability` over the size and frequency
/// sliders, twelve maps of 200 positions.
#[test]
fn reproduces_the_games_enemy_spot_density_with_both_sliders_moved() {
    let fixture = load();
    let densities = fixture.get("enemyDensities");
    let positions = pairs(densities.get("positions"));
    let cases = densities.get("cases").as_array();
    assert_eq!((positions.len(), cases.len()), (200, 12));
    let mut old = 0;
    for case in cases {
        let controls = EnemyControls {
            frequency: case.get("frequency").as_f64(),
            size: case.get("size").as_f64(),
        };
        let field = EnemyBaseField::new(&EnemyFieldParams {
            controls,
            ..EnemyFieldParams::defaults(123_456)
        });
        let mut exact = 0;
        for (&(x, y), want) in positions.iter().zip(case.get("bits").as_array()) {
            let (d, want) = (field.distance(x, y), f64::from(value(want)));
            exact += usize::from(enemy_density(d, &controls) == want);
            old += usize::from(density_in_f64(d, &controls) == want);
        }
        assert_eq!(exact, 200, "{controls:?}");
    }
    assert_eq!(old, 545, "the f64 density, of 2,400");
}

/// The enemy scalars at four distances of a default map, and that every one of
/// them is flat past 2,400 tiles. A sweep placed beyond that grades the clamp in
/// `enemy_intensity` and nothing else, which is worth knowing before choosing a
/// tier-2 window.
#[test]
fn every_enemy_distance_scalar_matches_the_game_and_saturates_at_2400_tiles() {
    let c = EnemyControls::defaults();
    let fixture = load();
    let scalars = fixture.get("enemyScalars");
    let distances = scalars.get("distance").as_f64_array();
    assert_eq!(distances, [0.0, 325.0, 1000.0, 2400.0]);
    type Scalar = fn(f64, &EnemyControls) -> f64;
    let graded: [(&str, Scalar); 3] = [
        ("radius", enemy_spot_radius),
        ("quantity", enemy_spot_quantity),
        ("density", enemy_density),
    ];
    for (name, scalar) in graded {
        for (&d, want) in distances.iter().zip(scalars.get(name).as_array()) {
            assert_eq!(scalar(d, &c), f64::from(value(want)), "{name} at {d}");
        }
        for d in [3000.0, 6000.0, 1e9] {
            assert_eq!(scalar(d, &c), scalar(2400.0, &c), "{name} at {d}");
        }
        // Not flat below it, or the line above would be vacuous.
        assert_ne!(scalar(2390.0, &c), scalar(2400.0, &c), "{name}");
    }
    assert_eq!(enemy_intensity(1e9), enemy_intensity(2400.0));
}

/// Eight maps where the density's last bits decide whether a region holds one
/// more base. The game's own field says which count is right, so this grades
/// the whole chain and not only the formula.
#[test]
fn the_enemy_field_agrees_with_the_game_where_the_density_decides_a_base() {
    let fixture = load();
    let cases = fixture.get("enemyDeciding").as_array();
    assert_eq!(cases.len(), 8, "case count");
    for case in cases {
        let seed = case.get("seed").as_f64() as u32;
        let field = EnemyBaseField::new(&EnemyFieldParams {
            controls: EnemyControls {
                frequency: case.get("frequency").as_f64(),
                size: case.get("size").as_f64(),
            },
            ..EnemyFieldParams::defaults(seed)
        });
        let (x, y) = (case.get("x").as_f64(), case.get("y").as_f64());
        let bits = case.get("bits").as_array();
        assert_eq!(bits.len(), 169, "seed {seed}");
        let exact = (0..169)
            .filter(|&i| {
                let (tx, ty) = (
                    x + (i % 13) as f64 * 3.0 - 18.0,
                    y + (i / 13) as f64 * 3.0 - 18.0,
                );
                same(field.field(tx, ty) as f32, value(&bits[i]))
            })
            .count();
        assert_eq!(exact, 169, "seed {seed}");
    }
}

/// Eight ore patches that exist, or do not, by whether the squared candidate
/// spacing is an f32 (#535). The spacing is `32 * sqrt(2)`, so a candidate can
/// be exactly that far from another: `d^2` is 2048, and the threshold is just
/// under it in f32 and just over it in f64. The f64 form had all eight wrong.
#[test]
fn the_ore_patches_agree_with_the_game_where_the_spacing_ties() {
    let fixture = load_captured_at("test/fixtures/oracle-ore-patch-spacing.json", "2.1.28");
    let cases = fixture.get("cases").as_array();
    assert_eq!(cases.len(), 8, "case count");
    for case in cases {
        let name = case.get("resource").as_str();
        let seed = case.get("seed").as_f64() as u32;
        let params = resource_by_name(name).expect("a catalog resource");
        let mut ctx = ResourcePatchesCtx::defaults(seed);
        ctx.controls.frequency = case.get("frequency").as_f64();
        ctx.controls.size = case.get("size").as_f64();
        ctx.regular_skip_span = 6;
        ctx.regular_skip_offset = params.patch_set_index;
        ctx.starting_skip_span = 4;
        ctx.starting_skip_offset = params.patch_set_index;
        let patches = ResourcePatches::new(params, &ctx);
        let (x, y) = (case.get("x").as_f64(), case.get("y").as_f64());
        let bits = case.get("bits").as_array();
        assert_eq!(bits.len(), 169, "{name} at seed {seed}");
        let exact = (0..169)
            .filter(|&i| {
                let (tx, ty) = (
                    x + (i % 13) as f64 * 3.0 - 18.0,
                    y + (i / 13) as f64 * 3.0 - 18.0,
                );
                same(patches.field(tx, ty) as f32, value(&bits[i]))
            })
            .count();
        eprintln!("{name} seed {seed}: {exact}");
        assert_eq!(exact, 169, "{name} at seed {seed}");
        // The centre is under a cone only where the f32 threshold keeps the patch.
        let there = patches.regular().spot_field_at(x, y) > patches.regular().basement();
        let kept = case.get("kept").as_bool();
        assert_eq!(there, kept, "{name} at seed {seed}");
    }
}
