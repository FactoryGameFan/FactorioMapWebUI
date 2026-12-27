//! Fulgora's entities (#400) against REAL surfaces: the fields at tier 1, then
//! every scrap tile, ruin, fulgurite, attractor, rock and cliff replayed through
//! the generator and the apply step.
//!
//! Ground truth is
//! `oracle-fulgora-real-surface-entities-{default,moved,no-scrap,default-no-small}`
//! (`scripts/probes/fulgora-real-surface-entities`), captured at 2.1.28 and cut
//! to small windows. `fulgora_arms_whole_window` scores the 1024 x 1024 ones.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::at::At;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::fulgora_fields::FulgoraCliffFields;
use crate::cliffs::placement::CliffFields;
use crate::cliffs::standing::CliffApply;
use crate::expressions::fulgora_scrap::ScrapControls;
use crate::expressions::fulgora_shared::FulgoraCtx;
use crate::expressions::fulgora_stack::{FulgoraStack, CORRECTION_MARGIN_CHUNKS};
use crate::placement::fulgora::{
    apply_chunks, corrected_tiles_keeping, queue_chunks, tile_blocks_entity, FulgoraEntityFields,
    FulgoraPlaced, FulgoraSurface, KeptInputs, FULGORA_AUTOPLACERS, FULGORA_ENTITY_COUNT,
    FULGORA_ENTITY_NAMES, FULGORA_ENTITY_RING_CHUNKS, SCRAP, SUNK_BIG, SUNK_MEDIUM,
};
use crate::placement::fulgora_cliffs::{fulgora_cliffs, FulgoraCliffControls};
use crate::placement::generate::Positioning;
use crate::placement::nauvis::columns;
use crate::test_json::Json;
use crate::tiles::fulgora_catalog::NAME_ORDER;
use core::cell::RefCell;
use std::collections::BTreeSet;

const DEFAULT: &str = "test/fixtures/oracle-fulgora-real-surface-entities-default.seed123456.json";
const MOVED: &str = "test/fixtures/oracle-fulgora-real-surface-entities-moved.seed123456.json";
const NO_SCRAP: &str =
    "test/fixtures/oracle-fulgora-real-surface-entities-no-scrap.seed123456.json";
/// The check seed's map with the game's one random step switched off.
const NO_SMALL: &str =
    "test/fixtures/oracle-fulgora-real-surface-entities-default-no-small.seed314159265.json";
const VERSION: &str = "2.1.28";
/// The index the capture gives a `cliff-fulgora`, after the thirteen.
const CLIFF: usize = FULGORA_ENTITY_COUNT;

/// A control's frequency and size, as the capture read them back.
fn lever(fixture: &Json, name: &str) -> (f64, f64) {
    let c = fixture.get("controls").get(name);
    (c.get("frequency").as_f64(), c.get("size").as_f64())
}

fn stack_of(fixture: &Json) -> RefCell<FulgoraStack> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut ctx = FulgoraCtx::new(fixture.get("surfaceSeed").as_f64() as u32);
    (ctx.islands_frequency, ctx.islands_size) = lever(fixture, "fulgora_islands");
    let (frequency, size) = lever(fixture, "scrap");
    RefCell::new(FulgoraStack::with_host_trig(
        &ctx,
        &ScrapControls { frequency, size },
    ))
}

/// (prototype index, x, y, orientation or 0), positions in 1/256 tile.
type Entity = (usize, i64, i64, u8);

/// A square of tiles: (x0, y0, side).
type Window = (i64, i64, i64);

fn inside((_, x, y, _): Entity, (x0, y0, side): Window) -> bool {
    let (tx, ty) = (x.div_euclid(256), y.div_euclid(256));
    (x0..x0 + side).contains(&tx) && (y0..y0 + side).contains(&ty)
}

fn game(fixture: &Json, window: Window) -> BTreeSet<Entity> {
    let orientations: Vec<u8> = fixture
        .get("orientations")
        .as_array()
        .iter()
        .map(|o| {
            let k = CLIFF_ORIENTATION_NAMES
                .iter()
                .position(|n| *n == o.as_str())
                .expect("a known orientation");
            u8::try_from(k).expect("twenty orientations")
        })
        .collect();
    fixture
        .get("entities")
        .as_array()
        .iter()
        .map(|e| {
            let e = e.as_f64_array();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            (
                e[0] as usize,
                e[1] as i64,
                e[2] as i64,
                e.get(3).map_or(0, |&o| orientations[o as usize]),
            )
        })
        .filter(|&e| inside(e, window))
        .collect()
}

fn window_of(fixture: &Json) -> Window {
    let w = fixture.get("window");
    #[allow(clippy::cast_possible_truncation)]
    (
        w.get("x0").as_f64() as i64,
        w.get("y0").as_f64() as i64,
        w.get("width").as_f64() as i64,
    )
}

/// The surface over `window` and `ring` chunks around it.
fn replay(
    fixture: &Json,
    (x0, y0, side): Window,
    ring: i64,
    margin: i32,
    rules: CliffApply,
) -> FulgoraSurface {
    let stack = stack_of(fixture);
    let (scrap_frequency, _) = lever(fixture, "scrap");
    let (frequency, continuity) = lever(fixture, "fulgora_cliff");
    let cx = (
        x0.div_euclid(32) - ring,
        (x0 + side - 1).div_euclid(32) + ring,
    );
    let cy = (
        y0.div_euclid(32) - ring,
        (y0 + side - 1).div_euclid(32) + ring,
    );
    let (ox, oy) = (cx.0 * 32, cy.0 * 32);
    let (aw, ah) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
    #[allow(clippy::cast_possible_truncation)]
    let mut kept = KeptInputs::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tiles = corrected_tiles_keeping(
        &stack,
        scrap_frequency,
        (ox as i32, oy as i32),
        (aw as u32, ah as u32),
        margin,
        &mut kept,
    );
    let at = |x: i64, y: i64| {
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        ((ox..ox + aw).contains(&x) && (oy..oy + ah).contains(&y))
            .then(|| tiles[((y - oy) * aw + (x - ox)) as usize])
    };
    let fields = FulgoraEntityFields {
        stack: &stack,
        scrap_frequency,
        kept: Some(&kept),
    };
    let chunks = columns(cx, cy);
    let queues = queue_chunks(&fields, &at, &chunks);
    let controls = FulgoraCliffControls {
        frequency,
        continuity,
    };
    let cliffs = fulgora_cliffs(&stack, controls, (cx, cy));
    apply_chunks(&queues, &chunks, &cliffs, rules)
}

fn ours(s: &FulgoraSurface, window: Window) -> BTreeSet<Entity> {
    #[allow(clippy::cast_possible_truncation)]
    let cliffs = s.cliffs.iter().map(|c| {
        (
            CLIFF,
            (c.x * 256.0) as i64,
            (c.y * 256.0) as i64,
            c.orientation,
        )
    });
    s.placed
        .iter()
        .map(|p| (p.proto, p.x, p.y, 0))
        .chain(cliffs)
        .filter(|&e| inside(e, window))
        .collect()
}

/// `(name, missing, surplus)` of every prototype that is not a clean match,
/// and how many entities matched in all.
#[allow(clippy::type_complexity)]
fn misses(
    fixture: &Json,
    window: Window,
    rules: CliffApply,
) -> (Vec<(&'static str, usize, usize)>, usize) {
    let want = game(fixture, window);
    let got = ours(
        &replay(
            fixture,
            window,
            FULGORA_ENTITY_RING_CHUNKS,
            CORRECTION_MARGIN_CHUNKS,
            rules,
        ),
        window,
    );
    if std::env::var("FMW_LIST").is_ok() {
        for (tag, a, b) in [("missing", &want, &got), ("surplus", &got, &want)] {
            for e in a.difference(b) {
                #[allow(clippy::cast_precision_loss)]
                let (x, y) = (e.1 as f64 / 256.0, e.2 as f64 / 256.0);
                println!("{tag} {} {x} {y} {}", e.0, e.3);
            }
        }
    }
    let mut out = Vec::new();
    for proto in 0..=CLIFF {
        let of = |a: &BTreeSet<Entity>, b: &BTreeSet<Entity>| {
            a.difference(b).filter(|e| e.0 == proto).count()
        };
        let (missing, surplus) = (of(&want, &got), of(&got, &want));
        if missing + surplus > 0 {
            let name = FULGORA_ENTITY_NAMES.get(proto).unwrap_or(&"cliff-fulgora");
            out.push((*name, missing, surplus));
        }
    }
    (out, want.intersection(&got).count())
}

/// Score whole captures by hand, one path or several split by commas:
///
/// `FMW_ARMS=<paths> cargo test --release -p fmw-noise --lib fulgora_arms -- --ignored --nocapture`
#[test]
#[ignore = "reads FMW_ARMS"]
fn fulgora_arms_whole_window() {
    for path in std::env::var("FMW_ARMS").expect("FMW_ARMS").split(',') {
        let f = crate::test_json::parse(&std::fs::read_to_string(path).expect("a capture"));
        println!(
            "{path}\n  fields (name, exact, above 0): {:?}",
            field_counts(&f)
        );
        println!("  {:?}", misses(&f, window_of(&f), CliffApply::GAME));
    }
}

/// Each captured field: its name, how many positions match exactly, and how
/// many are above 0.
fn field_counts(f: &Json) -> Vec<(String, usize, usize)> {
    let stack = stack_of(f);
    let (scrap_frequency, _) = lever(f, "scrap");
    let fields = FulgoraEntityFields {
        stack: &stack,
        scrap_frequency,
        kept: None,
    };
    let cliffs = FulgoraCliffFields::new(&stack, lever(f, "fulgora_cliff").1);
    let positions = f.get("positions").as_array();
    let count = |name: &str, eval: &dyn Fn(f64, f64) -> f64| {
        let (mut exact, mut positive) = (0, 0);
        for (p, hex) in positions.iter().zip(f.get("fields").get(name).as_array()) {
            let p = p.as_f64_array();
            let want = f32::from_bits(u32::from_str_radix(hex.as_str(), 16).expect("f32 bits"));
            let got = eval(p[0], p[1]);
            if f64::from(want) != got && std::env::var("FMW_LIST").is_ok() {
                println!("{name} at {p:?}: game {want:e}, ours {got:e}");
            }
            exact += usize::from(f64::from(want) == got);
            positive += usize::from(want > 0.0);
        }
        (name.to_string(), exact, positive)
    };
    let mut out: Vec<_> = (0..FULGORA_ENTITY_COUNT)
        .filter(|&p| p != SUNK_MEDIUM && p != SUNK_BIG)
        .map(|p| {
            count(
                &format!("entity:{}:probability", FULGORA_ENTITY_NAMES[p]),
                &|x, y| fields.inputs_at(At::point(x, y)).probability(p, 1.0),
            )
        })
        .collect();
    out.push(count("fulgora_cliffiness", &|x, y| cliffs.cliffiness(x, y)));
    out
}

/// Every entity and cliff of three windows, position for position: the default
/// map near spawn, all three controls moved far from it, and scrap at size 0,
/// where the scrap group must still spend its draws.
#[test]
fn fulgora_entities_match_the_real_surface() {
    for (path, count) in [(DEFAULT, 945), (MOVED, 366), (NO_SCRAP, 196)] {
        let f = load_captured_at(path, VERSION);
        assert_eq!(
            misses(&f, window_of(&f), CliffApply::GAME),
            (vec![], count),
            "{path}"
        );
    }
}

/// The place where the check seed's map once had one cliff missing and three
/// extra (#400), captured with the fulgurite's `created_effect` removed.
///
/// With the effect on, a small fulgurite at (-5.85, 31.5) destroyed the cliff at
/// (-6, 34.5) in that capture. It comes from the map's shared random stream, so
/// no preview can know it: the cliff stood in 22 of 24 other histories of the
/// same map. With the effect off, everything here must match.
#[test]
fn fulgora_matches_where_a_small_fulgurite_took_a_cliff() {
    let f = load_captured_at(NO_SMALL, VERSION);
    let window = window_of(&f);
    let want = game(&f, window);
    for (x, y, orientation) in [
        (-6.0, 30.5, "west-to-south"),
        (-6.0, 34.5, "north-to-east"),
        (-2.0, 34.5, "west-to-none"),
    ] {
        assert!(
            want.iter().any(|&(proto, ex, ey, o)| {
                #[allow(clippy::cast_precision_loss)]
                let at = (ex as f64 / 256.0, ey as f64 / 256.0);
                proto == CLIFF && at == (x, y) && CLIFF_ORIENTATION_NAMES[o as usize] == orientation
            }),
            "the window must hold {orientation} at ({x}, {y})"
        );
    }
    assert_eq!(misses(&f, window, CliffApply::GAME), (vec![], 35));
}

/// The generator's table is the game's own: names, order, boxes, positioning
/// and map colours, read from the prototypes at runtime.
#[test]
fn the_fulgora_table_is_the_games_own() {
    let f = load_captured_at(DEFAULT, VERSION);
    let game = f.get("autoplacers").as_array();
    assert_eq!(game.len(), FULGORA_ENTITY_COUNT);
    let mut orders = BTreeSet::new();
    for (k, a) in game.iter().enumerate() {
        assert_eq!(a.get("name").as_str(), FULGORA_ENTITY_NAMES[k]);
        assert!(orders.insert(a.get("order").as_str()), "a group of its own");
        let box_of = |key: &str| {
            let b = a.get(key).as_f64_array();
            #[allow(clippy::cast_possible_truncation)]
            [0, 1, 2, 3].map(|i| (b[i] * 256.0) as i64)
        };
        let ours = FULGORA_AUTOPLACERS[k];
        let m = ours.map_gen_box;
        assert_eq!(box_of("collisionBox"), box_of("mapGenBox"));
        assert_eq!(box_of("mapGenBox"), [m.left, m.top, m.right, m.bottom]);
        assert_eq!(
            a.get("offGrid").as_bool(),
            matches!(ours.positioning, Positioning::OffGrid)
        );
        assert_eq!(
            a.get("control").as_str(),
            if k == SCRAP { "scrap" } else { "" }
        );
        // The oil ocean carries `water_tile` and `resource`.
        let blocked = a
            .get("collisionLayers")
            .as_array()
            .iter()
            .any(|l| matches!(l.as_str(), "water_tile" | "resource"));
        for t in NAME_ORDER {
            assert_eq!(tile_blocks_entity(k, t), blocked && t.is_ocean());
        }
        let placed = FulgoraPlaced {
            proto: k,
            x: 0,
            y: 0,
        };
        assert_eq!(a.get("mapColor").as_u8_array(), placed.map_color().0);
    }
}

/// Eleven probabilities and the cliffiness against `calculate_tile_properties`:
/// how many of each capture's positions are exact, and how many are above 0.
///
/// The one scrap miss is negative in the game and clamped to 0 here.
#[test]
fn fulgora_entity_fields_match_the_game() {
    for (path, exact, above_zero) in [
        (
            DEFAULT,
            [468, 468, 468, 468, 468, 468, 468, 468, 468, 468, 468, 468],
            [32, 4, 16, 53, 77, 122, 172, 319, 377, 50, 33, 367],
        ),
        (
            MOVED,
            [471, 471, 471, 471, 471, 471, 471, 471, 471, 470, 471, 471],
            [33, 7, 16, 53, 83, 129, 190, 325, 385, 71, 32, 375],
        ),
    ] {
        let counts = field_counts(&load_captured_at(path, VERSION));
        let of = |g: fn(&(String, usize, usize)) -> usize| counts.iter().map(g).collect::<Vec<_>>();
        assert_eq!(of(|c| c.1), exact, "{path}");
        assert_eq!(of(|c| c.2), above_zero, "{path}");
    }
}
