//! Vulcanus's entities (#22 entry 1, #84) against two REAL surfaces: the
//! fields at tier 1, then every crater ring, chimney, rock, ore, tree, geyser
//! and cliff replayed through the generator and the apply step.
//!
//! Ground truth is `oracle-vulcanus-real-surface-entities-{default,moved}`
//! (`scripts/probes/vulcanus-real-surface-entities`), captured at 2.1.28.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::standing::CliffApply;
use crate::cliffs::vulcanus_fields::VulcanusCliffFields;
use crate::eval::ctx::{EvalCtx, ResourceLevers, VulcanusResourceControls};
use crate::expressions::vulcanus_stack::{VulcanusBase, VulcanusStack};
use crate::placement::nauvis::columns;
use crate::placement::vulcanus::{
    apply_chunks, queue_chunks, tile_allows, KeptInputs, VulcanusApply, VulcanusEntityFields,
    VulcanusSurface, BIG_ROCK_HOT, CHIMNEY_TRUNCATED, CRATER, GEYSER, HUGE_ROCK, TREE,
    VULCANUS_AUTOPLACERS, VULCANUS_ENTITY_COUNT, VULCANUS_ENTITY_NAMES,
    VULCANUS_ENTITY_RING_CHUNKS, VULCANUS_GROUPS,
};
use crate::placement::vulcanus_cliffs::vulcanus_cliffs;
use crate::test_json::Json;
use crate::tiles::vulcanus_catalog::{VulcanusTile, TILE_ORDER};
use crate::tiles::vulcanus_correction::{
    corrected_tiles, corrected_tiles_keeping, CORRECTION_MARGIN_CHUNKS,
};
use std::collections::BTreeSet;

const ORE_TILES: &str = "test/fixtures/oracle-vulcanus-real-surface-ore-tiles.seed123456.json";
const DEFAULT: &str = "test/fixtures/oracle-vulcanus-real-surface-entities-default.seed123456.json";
const MOVED: &str = "test/fixtures/oracle-vulcanus-real-surface-entities-moved.seed123456.json";
const VERSION: &str = "2.1.28";
/// The index the capture gives a `cliff-vulcanus`, after the sixteen.
const CLIFF: usize = VULCANUS_ENTITY_COUNT;

fn ctx_of(fixture: &Json) -> EvalCtx {
    let controls = fixture.get("controls");
    let lever = |name: &str| {
        let c = controls.get(name);
        ResourceLevers {
            frequency: c.get("frequency").as_f64(),
            size: c.get("size").as_f64(),
        }
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut ctx = EvalCtx::new(fixture.get("surfaceSeed").as_f64() as u32);
    ctx.vulcanus_resource_controls = VulcanusResourceControls {
        tungsten_ore: lever("tungsten_ore"),
        vulcanus_coal: lever("vulcanus_coal"),
        calcite: lever("calcite"),
        sulfuric_acid_geyser: lever("sulfuric_acid_geyser"),
    };
    let volcanism = lever("vulcanus_volcanism");
    ctx.vulcanus_volcanism_frequency = volcanism.frequency;
    ctx.vulcanus_volcanism_size = volcanism.size;
    ctx
}

fn with_stack<R>(fixture: &Json, f: impl FnOnce(&EvalCtx, &VulcanusStack<'_>) -> R) -> R {
    let ctx = ctx_of(fixture);
    let base = VulcanusBase::with_host_trig(&ctx);
    let biomes = base.biomes_with_host_trig();
    f(&ctx, &VulcanusStack::with_host_trig(&base, &biomes))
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
    window: Window,
    ring: i64,
    margin: i32,
    rules: VulcanusApply,
) -> VulcanusSurface {
    with_stack(fixture, |ctx, stack| {
        let (x0, y0, side) = window;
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
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (origin, size) = ((ox as i32, oy as i32), (aw as u32, ah as u32));
        #[allow(clippy::cast_possible_truncation)]
        let mut kept = KeptInputs::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32));
        let tiles = corrected_tiles_keeping(stack, origin, size, margin, &mut kept);
        let at = |x: i64, y: i64| -> Option<VulcanusTile> {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            ((ox..ox + aw).contains(&x) && (oy..oy + ah).contains(&y))
                .then(|| tiles[((y - oy) * aw + (x - ox)) as usize])
        };
        let fields = VulcanusEntityFields::new(
            stack,
            ctx.seed0,
            ctx.vulcanus_resource_controls,
            Some(&kept),
        );
        let chunks = columns(cx, cy);
        let queues = queue_chunks(&fields, &at, &chunks);
        let cliffs = vulcanus_cliffs(&VulcanusCliffFields::new(stack, ctx.seed0), &at, (cx, cy));
        apply_chunks(&queues, &chunks, &cliffs, &at, ctx.seed0, rules)
    })
}

fn ours(s: &VulcanusSurface, window: Window) -> BTreeSet<Entity> {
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
        .chain(s.craters.iter().map(|c| (CRATER, c.x, c.y, c.orientation)))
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
    rules: VulcanusApply,
) -> (Vec<(&'static str, usize, usize)>, usize) {
    let want = game(fixture, window);
    let got = ours(
        &replay(
            fixture,
            window,
            VULCANUS_ENTITY_RING_CHUNKS,
            CORRECTION_MARGIN_CHUNKS,
            rules,
        ),
        window,
    );
    let mut out = Vec::new();
    for proto in 0..=CLIFF {
        let of = |a: &BTreeSet<Entity>, b: &BTreeSet<Entity>| {
            a.difference(b).filter(|e| e.0 == proto).count()
        };
        let (missing, surplus) = (of(&want, &got), of(&got, &want));
        if missing + surplus > 0 {
            let name = VULCANUS_ENTITY_NAMES
                .get(proto)
                .unwrap_or(&"cliff-vulcanus");
            out.push((*name, missing, surplus));
        }
    }
    (out, want.intersection(&got).count())
}

/// The windows of each capture `cargo test` replays. Between them they hold
/// every prototype but the flaming tree, a crater ring that ores cut down,
/// tungsten edges whose hot tiles decide which rocks compete, and in the small
/// one the cliff at (174, 342.5), which a calcite touches but does not find
/// (`cliffs::collision::entity_boxes_meet`).
const DEFAULT_WINDOWS: &[Window] = &[(384, 0, 128), (320, -448, 128), (160, 320, 32)];
const MOVED_WINDOWS: &[Window] = &[(-1856, -704, 128), (-1792, -1280, 128)];

/// Every entity stands where the game's does, with none missing and none
/// extra: 2,933 in the default arm's windows and 3,671 in the moved arm's.
#[test]
fn vulcanus_entities_replay_the_real_surface() {
    for (path, windows, matched) in [
        (DEFAULT, DEFAULT_WINDOWS, &[638, 2071, 224][..]),
        (MOVED, MOVED_WINDOWS, &[921, 2750][..]),
    ] {
        let f = load_captured_at(path, VERSION);
        assert_eq!(windows.len(), matched.len());
        for (&window, &matched) in windows.iter().zip(matched) {
            assert_eq!(
                misses(&f, window, VulcanusApply::GAME),
                (vec![], matched),
                "{path} {window:?}"
            );
        }
    }
}

/// Each apply rule on its own is needed: without it the same windows miss.
#[test]
fn vulcanus_replay_controls() {
    let f = load_captured_at(DEFAULT, VERSION);
    let window = DEFAULT_WINDOWS[0];
    let run = |rules| misses(&f, window, rules);
    assert_eq!(
        run(VulcanusApply {
            craters: false,
            ..VulcanusApply::GAME
        }),
        (
            vec![
                ("crater-cliff", 3, 0),
                ("vulcanus-chimney-cold", 0, 1),
                ("huge-volcanic-rock", 0, 1),
                ("big-volcanic-rock", 1, 4),
            ],
            634
        ),
        "the crater rings block the rocks"
    );
    assert_eq!(
        run(VulcanusApply {
            crater_removal: false,
            ..VulcanusApply::GAME
        }),
        (vec![("crater-cliff", 0, 2)], 638),
        "the resources destroy crater segments"
    );
    assert_eq!(
        run(VulcanusApply {
            cliffs: CliffApply {
                block: false,
                ..CliffApply::GAME
            },
            ..VulcanusApply::GAME
        }),
        (
            vec![
                ("vulcanus-chimney-truncated", 0, 1),
                ("vulcanus-chimney-faded", 0, 2),
                ("huge-volcanic-rock", 0, 4),
                ("big-volcanic-rock", 3, 9),
                ("cliff-vulcanus", 8, 3),
            ],
            627
        ),
        "the cliffs block the rocks"
    );
}

/// Both whole windows, about 25 seconds in release and minutes in debug:
///
/// `cargo test --release -p fmw-noise --lib vulcanus_entities_whole -- --ignored`
///
/// Every rock, chimney and tree we have and the game does not was crushed by a
/// demolisher: with `FMW_NO_DEMOLISHERS=1` the capture has all of them, and
/// nothing is missing or extra in either window.
#[test]
#[ignore = "about 25 s in release, minutes in debug"]
fn vulcanus_entities_whole_windows() {
    for (path, want) in [
        (
            DEFAULT,
            (
                vec![
                    ("huge-volcanic-rock", 0, 2),
                    ("big-volcanic-rock", 0, 1),
                    ("ashland-lichen-tree-flaming", 0, 2),
                    ("ashland-lichen-tree", 0, 3),
                ],
                27_191,
            ),
        ),
        (
            MOVED,
            (
                vec![
                    ("huge-volcanic-rock", 0, 1),
                    ("big-volcanic-rock", 0, 15),
                    ("big-volcanic-rock-hot", 0, 2),
                    ("ashland-lichen-tree-flaming", 0, 2),
                    ("ashland-lichen-tree", 0, 22),
                ],
                38_592,
            ),
        ),
    ] {
        let f = load_captured_at(path, VERSION);
        assert_eq!(
            misses(&f, window_of(&f), VulcanusApply::GAME),
            want,
            "{path}"
        );
    }
}

/// The generator's table is the game's own: names, groups and boxes, read from
/// the prototypes at runtime, sorted as the generator sorts them.
#[test]
fn the_vulcanus_table_is_the_games_own() {
    let f = load_captured_at(DEFAULT, VERSION);
    let game = f.get("autoplacers").as_array();
    assert_eq!(game.len(), VULCANUS_ENTITY_COUNT);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut last = None;
    for (k, a) in game.iter().enumerate() {
        assert_eq!(a.get("name").as_str(), VULCANUS_ENTITY_NAMES[k]);
        let order = a.get("order").as_str();
        if last != Some(order) {
            groups.push(Vec::new());
        }
        last = Some(order);
        groups.last_mut().expect("a group").push(k);

        let box_of = |key: &str| {
            let b = a.get(key).as_f64_array();
            #[allow(clippy::cast_possible_truncation)]
            [0, 1, 2, 3].map(|i| (b[i] * 256.0) as i64)
        };
        assert_eq!(box_of("collisionBox"), box_of("mapGenBox"));
        let m = VULCANUS_AUTOPLACERS[k].map_gen_box;
        assert_eq!(box_of("mapGenBox"), [m.left, m.top, m.right, m.bottom]);
        assert_eq!(a.get("control").as_str(), "", "no control drops a group");
    }
    assert_eq!(groups, VULCANUS_GROUPS.map(<[usize]>::to_vec));

    // Which tiles each may stand on: its own list, and never lava.
    for (k, a) in game.iter().enumerate() {
        // Lua writes an empty list as an empty object.
        let list = match a.get("tileRestriction") {
            Json::Arr(list) => list.as_slice(),
            _ => &[],
        };
        for t in TILE_ORDER {
            let listed = list.is_empty() || list.iter().any(|n| n.as_str() == t.name());
            let lava = matches!(t, VulcanusTile::Lava | VulcanusTile::LavaHot);
            assert_eq!(tile_allows(k, t), listed && !lava, "{k} {}", t.name());
        }
    }
}

/// Six probabilities against `calculate_tile_properties`, an exact f32 count
/// over every captured position, and how many of them are above 0.
#[test]
fn vulcanus_entity_fields_match_the_game() {
    const FIELDS: [(&str, usize); 6] = [
        ("crater_cliff", CRATER),
        ("vulcanus_chimney_truncated", CHIMNEY_TRUNCATED),
        ("vulcanus_rock_huge", HUGE_ROCK),
        ("vulcanus_rock_big", BIG_ROCK_HOT),
        ("vulcanus_tree", TREE),
        ("vulcanus_sulfuric_acid_geyser_probability", GEYSER),
    ];
    for (path, positions, above_zero) in [
        (DEFAULT, 390, [6, 66, 44, 90, 38, 32]),
        (MOVED, 399, [15, 65, 38, 83, 34, 39]),
    ] {
        let f = load_captured_at(path, VERSION);
        let (exact, positive) = with_stack(&f, |ctx, stack| {
            let fields =
                VulcanusEntityFields::new(stack, ctx.seed0, ctx.vulcanus_resource_controls, None);
            let (mut exact, mut positive) = ([0; 6], [0; 6]);
            for (i, p) in f.get("positions").as_array().iter().enumerate() {
                let p = p.as_f64_array();
                let v = fields.probabilities_at_point(p[0], p[1]);
                for (k, (name, proto)) in FIELDS.iter().enumerate() {
                    let hex = f.get("fields").get(name).as_array()[i].as_str();
                    let want = f32::from_bits(u32::from_str_radix(hex, 16).expect("f32 bits"));
                    exact[k] += usize::from(f64::from(want) == v[*proto]);
                    positive[k] += usize::from(want > 0.0);
                }
            }
            (exact, positive)
        });
        assert_eq!(exact, [positions; 6], "{path}");
        assert_eq!(positive, above_zero, "{path}");
    }
}

/// The ground at the edge of a tungsten patch, where `vulcanus_metal_tile` is
/// the ore's own probability and so holds its `random_penalty` draw: every
/// tile of two 64 x 64 windows is the game's. With the draw taken as 1, 154
/// and 207 of the 4,096 come out wrong.
#[test]
fn vulcanus_ground_at_an_ore_edge_matches_the_real_surface() {
    let f = load_captured_at(ORE_TILES, VERSION);
    for case in f.get("cases").as_array() {
        #[allow(clippy::cast_possible_truncation)]
        let at = |key: &str| case.get(key).as_f64() as i32;
        let names = case.get("tileNames").as_array();
        let want: Vec<&str> = case
            .get("rows")
            .as_array()
            .iter()
            .flat_map(|row| row.as_str().bytes())
            .map(|b| names[usize::from(b - 65)].as_str())
            .collect();
        assert_eq!(want.len(), 64 * 64);
        let wrong = with_stack(case, |_, stack| {
            corrected_tiles(
                stack,
                (at("x0"), at("y0")),
                (64, 64),
                CORRECTION_MARGIN_CHUNKS,
            )
            .iter()
            .zip(&want)
            .filter(|(ours, want)| ours.name() != **want)
            .count()
        });
        assert_eq!(wrong, 0, "{}", case.get("arm").as_str());
    }
}
