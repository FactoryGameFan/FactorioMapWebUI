//! The wells' tile rewrite (#586) against four real surfaces: the shipped
//! expected-outcome rule (`placement::aquilo_well_tiles`) run on the GAME's
//! own unrewritten tiles and wells, graded by tile name against the game's
//! rewritten ones.
//!
//! This grades the rule alone, on the game's inputs, so a miss here is the
//! rule's and not the terrain's or the placement's. The render's own grade
//! is `test/wasmAquiloRenderParity.spec.ts`.
//!
//! A child of `fixtures` so it can use that module's loaders.

use super::load_captured_at;
use crate::placement::aquilo_well_tiles::{rewritable, rewrite, WellTileRule, WELL_TILE_REWRITE};
use crate::test_json::Json;
use crate::tiles::aquilo_catalog::{AquiloTile, TILE_ORDER};
use std::collections::BTreeMap;

/// The four captures, `scripts/probes/aquilo-well-tile-rewrite`.
const SEEDS: [u32; 4] = [123_456, 2024, 31_337, 987_654];

fn by_name(name: &str) -> AquiloTile {
    *TILE_ORDER
        .iter()
        .find(|t| t.game_name() == name)
        .unwrap_or_else(|| panic!("{name} is not an Aquilo tile"))
}

/// One capture: the window, each well's tile, the unrewritten tiles around
/// every well, and the window's tiles the game rewrote, with the name it
/// shows.
struct Capture {
    window: (i64, i64, i64, i64),
    wells: Vec<(i64, i64)>,
    before: BTreeMap<(i64, i64), AquiloTile>,
    shipped: BTreeMap<(i64, i64), AquiloTile>,
}

fn capture(seed: u32) -> Capture {
    let path = format!("test/fixtures/oracle-aquilo-well-tile-rewrite.seed{seed}.json");
    let fx: Json = load_captured_at(&path, "2.1.23");
    assert_eq!(fx.get("mapSeed").as_f64(), f64::from(seed));
    let w = fx.get("window");
    let int = |j: &Json| j.as_f64() as i64;
    let window = (
        int(w.get("x0")),
        int(w.get("y0")),
        int(w.get("width")),
        int(w.get("height")),
    );
    let nb = int(fx.get("neighbourhood"));
    let legend: Vec<AquiloTile> = fx
        .get("legend")
        .as_array()
        .iter()
        .map(|n| by_name(n.as_str()))
        .collect();
    let decode =
        |s: &str| -> Vec<AquiloTile> { s.bytes().map(|c| legend[usize::from(c - b'a')]).collect() };
    let (mut wells, mut before, mut around) = (Vec::new(), BTreeMap::new(), BTreeMap::new());
    for e in fx.get("wells").as_array() {
        let e = e.as_array();
        let (tx, ty) = (e[1].as_f64().floor() as i64, e[2].as_f64().floor() as i64);
        wells.push((tx, ty));
        let (s, h) = (decode(e[3].as_str()), decode(e[4].as_str()));
        let side = 2 * nb + 1;
        assert_eq!(s.len() as i64, side * side);
        for dy in -nb..=nb {
            for dx in -nb..=nb {
                let i = ((dy + nb) * side + dx + nb) as usize;
                before.insert((tx + dx, ty + dy), s[i]);
                around.insert((tx + dx, ty + dy), h[i]);
            }
        }
    }
    let inside = |(x, y): (i64, i64)| {
        (window.0..window.0 + window.2).contains(&x) && (window.1..window.1 + window.3).contains(&y)
    };
    let mut shipped = BTreeMap::new();
    for r in fx.get("rewrite").as_array() {
        let r = r.as_array();
        let at = (r[0].as_f64() as i64, r[1].as_f64() as i64);
        let (from, to) = (by_name(r[2].as_str()), by_name(r[3].as_str()));
        // The two halves of the fixture agree: every rewritten tile lies in a
        // well's neighbourhood, with the same names there.
        assert_eq!(before.get(&at), Some(&from), "{seed}: {at:?}");
        assert_eq!(around.get(&at), Some(&to), "{seed}: {at:?}");
        // Only water changes, and only into the three tiles the explosions set.
        assert!(rewritable(from), "{seed}: {at:?} was {from:?}");
        assert!(
            matches!(
                to,
                AquiloTile::SnowLumpy | AquiloTile::SnowPatchy | AquiloTile::IceRough
            ),
            "{seed}: {at:?} became {to:?}"
        );
        shipped.insert(at, to);
    }
    // And every tile a neighbourhood shows rewritten in the window is listed.
    for (&at, &to) in &around {
        if inside(at) && before[&at] != to {
            assert_eq!(shipped.get(&at), Some(&to), "{seed}: {at:?} is not listed");
        }
    }
    Capture {
        window,
        wells,
        before,
        shipped,
    }
}

/// Tiles of the window whose name differs from the game's rewritten surface
/// when `rule` paints on the game's unrewritten tiles: (wrong by name, wrong
/// by map colour). Ice-rough and ice-smooth share a colour.
fn errors(c: &Capture, rule: &WellTileRule) -> (usize, usize) {
    let lookup = |x: i64, y: i64| c.before.get(&(x, y)).copied();
    let mut ours: BTreeMap<(i64, i64), AquiloTile> = BTreeMap::new();
    for (at, t) in rewrite(rule, &c.wells, &lookup) {
        ours.insert(at, t);
    }
    let (x0, y0, w, h) = c.window;
    let inside = |&(x, y): &(i64, i64)| (x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y);
    let mut tiles: Vec<(i64, i64)> = c.shipped.keys().chain(ours.keys()).copied().collect();
    tiles.sort_unstable();
    tiles.dedup();
    let (mut names, mut colours) = (0, 0);
    for at in tiles.iter().filter(|a| inside(a)) {
        let want = c.shipped.get(at).or_else(|| c.before.get(at)).copied();
        let got = ours.get(at).or_else(|| c.before.get(at)).copied();
        if want != got {
            names += 1;
            colours += usize::from(want.map(AquiloTile::color) != got.map(AquiloTile::color));
        }
    }
    (names, colours)
}

const NONE: WellTileRule = WellTileRule {
    block: None,
    ring: None,
};
const BLOCK_ONLY: WellTileRule = WellTileRule {
    block: Some(AquiloTile::SnowLumpy),
    ring: None,
};

/// **The three arms Eric's scope names, per seed: tiles of the 1024 window
/// whose name differs from the map a player gets.** (a) no rewrite, (b) the
/// 3 x 3 block only, (c) the block and the ring, the rule that ships. (c)
/// beats (b) on every seed, which is the condition it shipped on.
///
/// | seed | rewritten | (a) | (b) | (c) |
/// | ---: | ---: | ---: | ---: | ---: |
/// | 123456 | 2,756 | 2,756 | 2,186 | 1,493 |
/// | 2024 | 3,030 | 3,030 | 2,395 | 1,708 |
/// | 31337 | 2,588 | 2,588 | 2,054 | 1,450 |
/// | 987654 | 1,741 | 1,741 | 1,380 | 1,004 |
///
/// The ring was calibrated on these same four captures, so (c) is an
/// in-sample score. Leaving any one seed out of the calibration picks the
/// same rings and the same tile, so each seed is also scored by a rule it
/// did not shape.
#[test]
fn the_rule_against_four_real_surfaces() {
    let mut rows = Vec::new();
    for seed in SEEDS {
        let c = capture(seed);
        let arm = |r: &WellTileRule| errors(&c, r).0;
        rows.push((
            seed,
            c.shipped.len(),
            arm(&NONE),
            arm(&BLOCK_ONLY),
            arm(&WELL_TILE_REWRITE),
        ));
    }
    eprintln!("aquilo well tiles (seed, rewritten, none, block, shipped): {rows:?}");
    assert_eq!(
        rows,
        [
            (123_456, 2756, 2756, 2186, 1493),
            (2024, 3030, 3030, 2395, 1708),
            (31_337, 2588, 2588, 2054, 1450),
            (987_654, 1741, 1741, 1380, 1004),
        ]
    );
    for (seed, _, none, block, shipped) in rows {
        assert!(shipped < block && block < none, "seed {seed}");
    }
}

/// **Each part of the rule is load-bearing on every seed.** One part changed
/// at a time, each must score worse than the rule that ships, by name. The
/// ice-smooth ring is the one a picture cannot see (it shares ice-rough's
/// colour), so it is scored by colour too, where it must tie.
#[test]
fn every_part_of_the_rule_is_load_bearing() {
    let with_ring = |tile: AquiloTile, d2: i64| WellTileRule {
        ring: Some((tile, d2)),
        ..WELL_TILE_REWRITE
    };
    let controls: [(&str, WellTileRule); 6] = [
        (
            "no block",
            WellTileRule {
                block: None,
                ..WELL_TILE_REWRITE
            },
        ),
        (
            "block snow-patchy",
            WellTileRule {
                block: Some(AquiloTile::SnowPatchy),
                ..WELL_TILE_REWRITE
            },
        ),
        ("ring snow-patchy", with_ring(AquiloTile::SnowPatchy, 10)),
        ("ring ice-smooth", with_ring(AquiloTile::IceSmooth, 10)),
        ("ring to 9", with_ring(AquiloTile::IceRough, 9)),
        ("ring to 13", with_ring(AquiloTile::IceRough, 13)),
    ];
    let mut table = Vec::new();
    for seed in SEEDS {
        let c = capture(seed);
        let shipped = errors(&c, &WELL_TILE_REWRITE);
        let row: Vec<(usize, usize)> = controls.iter().map(|(_, r)| errors(&c, r)).collect();
        for ((label, _), got) in controls.iter().zip(&row) {
            assert!(
                got.0 > shipped.0,
                "seed {seed}: {label} {got:?} against {shipped:?}"
            );
        }
        // The ice-smooth ring: worse by name, identical by colour.
        assert_eq!(row[3].1, shipped.1, "seed {seed}");
        table.push((seed, shipped.0, row.iter().map(|r| r.0).collect::<Vec<_>>()));
    }
    eprintln!("aquilo well tile controls (seed, shipped, [no block, block patchy, ring patchy, ring smooth, ring 9, ring 13]): {table:?}");
    // By name, frozen.
    assert_eq!(
        table,
        [
            (123_456, 1493, vec![2037, 2046, 2162, 2554, 1542, 1556]),
            (2024, 1708, vec![2322, 2324, 2381, 2818, 1775, 1774]),
            (31_337, 1450, vec![1979, 1983, 2069, 2418, 1535, 1519]),
            (987_654, 1004, vec![1345, 1358, 1406, 1632, 1040, 1050]),
        ]
    );
}
