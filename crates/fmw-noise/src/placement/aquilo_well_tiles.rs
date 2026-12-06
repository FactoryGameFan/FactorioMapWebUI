//! The tiles Aquilo's wells rewrite when they are created (#586), drawn as
//! their EXPECTED outcome.
//!
//! Each of the three wells (crude oil, lithium brine, fluorine vent) has the
//! same `created_effect` (`space-age/prototypes/entity/resources.lua`,
//! `create_tiles`, 2.1.23): two explosions at the well. The inner one sets
//! `snow-lumpy` within radius 1.5, with no randomness. The outer one is a
//! `cluster` of seven points at distance 2 plus up to 4 at random, each
//! setting `snow-patchy` within radius 1 and `ice-rough` within radius 2
//! (`explosions.lua`, `aquilo-tiles-inner-explosion` and `-outer-`). Every
//! `set-tile` skips tiles whose mask has `ground_tile` or `resource`, so only
//! the two oceans and `brash-ice` change.
//!
//! The cluster points come from the surface's own random generator, the one
//! Gleba's and Nauvis's tree removal also draws from, which a preview tile
//! cannot know. So this module draws what is likely, as tree removal does
//! (`docs/rust-wasm-port.md`, "the expected outcome"):
//!
//! - **The 3 x 3 block.** Every water tile in the well's own 3 x 3 becomes
//!   `snow-lumpy`. On the four calibration captures
//!   (`oracle-aquilo-well-tile-rewrite.seed*.json`) every one of the 1,297
//!   such tiles that only one well reaches did, and no water tile at a squared
//!   distance of 4 or more did. Where two wells are close, another well's
//!   outer cluster can get there first (66 of 636 at seed 123456).
//! - **The ring.** Outside the block, a water tile whose centre is at most
//!   `sqrt(10)` tiles from the well's tile centre (`dx^2 + dy^2 <= 10`)
//!   becomes `ice-rough`. Those are the rings whose pooled odds of changing
//!   are above one half (90%, 87%, 75%, 73% and 66% at a squared distance of
//!   4, 5, 8, 9 and 10; 49% at 13), and `ice-rough` is the most common result
//!   in each. The distance is straight-line between tile centres because the
//!   cluster's tiles are circles around points scattered in every direction,
//!   and the measured odds fall off that way around the well's own tile
//!   centre; a square (Chebyshev) ring scores worse on every seed.
//!
//! The rule reads the tiles BEFORE any rewrite: a tile one well's ring paints
//! is still water to the next well's block. The block wins over a ring.
//!
//! The wells themselves are placed from the unrewritten tiles, before this
//! runs: in one forced chunk request the game places the same entities with
//! the effect removed (`scripts/probes/aquilo-well-tile-rewrite`).

use super::aquilo::AquiloPlaced;
use super::generate::FIXED_ONE;
use crate::tiles::aquilo_catalog::AquiloTile;

/// What the rewrite paints, and how far. [`WELL_TILE_REWRITE`] is the rule
/// that ships; the tests also score the others as controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WellTileRule {
    /// The tile a water tile in the well's 3 x 3 becomes, or `None` to leave
    /// the block alone.
    pub block: Option<AquiloTile>,
    /// The tile a water tile in the ring becomes, and the ring's largest
    /// squared distance from the well's tile (`dx^2 + dy^2`, tile centres),
    /// or `None` for no ring.
    pub ring: Option<(AquiloTile, i64)>,
}

/// The expected outcome, calibrated on four seeds (see the module docs).
pub const WELL_TILE_REWRITE: WellTileRule = WellTileRule {
    block: Some(AquiloTile::SnowLumpy),
    ring: Some((AquiloTile::IceRough, 10)),
};

/// Whether a well's `set-tile` can change this tile: the two oceans and
/// `brash-ice`. Every other Aquilo tile carries `ground_tile`.
#[must_use]
pub fn rewritable(t: AquiloTile) -> bool {
    matches!(
        t,
        AquiloTile::AmmoniacalOcean | AquiloTile::AmmoniacalOcean2 | AquiloTile::BrashIce
    )
}

/// The farthest a rule can reach from a well's tile, on either axis.
#[must_use]
pub fn reach(rule: &WellTileRule) -> i64 {
    let ring = rule.ring.map_or(0, |(_, d2)| {
        let mut r = 0;
        while (r + 1) * (r + 1) <= d2 {
            r += 1;
        }
        r
    });
    ring.max(i64::from(rule.block.is_some()))
}

/// A well's own tile, from its position in 1/256 tile.
#[must_use]
pub fn well_tile(p: &AquiloPlaced) -> (i64, i64) {
    (p.x.div_euclid(FIXED_ONE), p.y.div_euclid(FIXED_ONE))
}

/// The tiles the wells at `wells` (each well's own tile) rewrite under
/// `rule`, read from `before` (the tiles with no rewrite; `None` is a tile
/// the caller does not hold, which is left alone). Returned in paint order:
/// every ring first, then every block, so where two entries share a tile the
/// later one is what the map shows.
#[must_use]
pub fn rewrite(
    rule: &WellTileRule,
    wells: &[(i64, i64)],
    before: &dyn Fn(i64, i64) -> Option<AquiloTile>,
) -> Vec<((i64, i64), AquiloTile)> {
    let mut out = Vec::new();
    let mut paint = |tile: AquiloTile, inside: &dyn Fn(i64, i64) -> bool| {
        let r = reach(rule);
        for &(wx, wy) in wells {
            for dy in -r..=r {
                for dx in -r..=r {
                    if !inside(dx, dy) {
                        continue;
                    }
                    let (x, y) = (wx + dx, wy + dy);
                    if before(x, y).is_some_and(rewritable) {
                        out.push(((x, y), tile));
                    }
                }
            }
        }
    };
    let block = |dx: i64, dy: i64| dx.abs() <= 1 && dy.abs() <= 1;
    if let Some((tile, d2)) = rule.ring {
        paint(tile, &|dx, dy| !block(dx, dy) && dx * dx + dy * dy <= d2);
    }
    if let Some(tile) = rule.block {
        paint(tile, &block);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One well on open ocean: the block is 9 `snow-lumpy`, the ring is the
    /// 28 tiles at a squared distance of 4 to 10, and nothing else changes.
    #[test]
    fn one_well_on_open_ocean_paints_the_block_and_the_ring() {
        let ocean = |_: i64, _: i64| Some(AquiloTile::AmmoniacalOcean);
        let out = rewrite(&WELL_TILE_REWRITE, &[(10, -4)], &ocean);
        let lumpy = out
            .iter()
            .filter(|(_, t)| *t == AquiloTile::SnowLumpy)
            .count();
        let rough = out
            .iter()
            .filter(|(_, t)| *t == AquiloTile::IceRough)
            .count();
        assert_eq!((lumpy, rough), (9, 28));
        // The ring's edge: (3, 1) is in, (3, 2) and (2, 3) are not.
        assert!(out.iter().any(|&((x, y), _)| (x, y) == (13, -3)));
        assert!(!out.iter().any(|&((x, y), _)| (x, y) == (13, -2)));
        assert!(!out.iter().any(|&((x, y), _)| (x, y) == (12, -1)));
        assert_eq!(reach(&WELL_TILE_REWRITE), 3);
    }

    /// Land is never rewritten, and a tile the caller does not hold is left
    /// alone; the block wins over a ring painted earlier.
    #[test]
    fn land_and_unknown_tiles_stay_and_the_block_wins() {
        let land = |_: i64, _: i64| Some(AquiloTile::SnowFlat);
        assert!(rewrite(&WELL_TILE_REWRITE, &[(0, 0)], &land).is_empty());
        let none = |_: i64, _: i64| None;
        assert!(rewrite(&WELL_TILE_REWRITE, &[(0, 0)], &none).is_empty());
        // Two wells 3 apart: (2, 0) is in the first's ring and the second's block.
        let ice = |_: i64, _: i64| Some(AquiloTile::BrashIce);
        let out = rewrite(&WELL_TILE_REWRITE, &[(0, 0), (3, 0)], &ice);
        let last = out
            .iter()
            .rev()
            .find(|&&(at, _)| at == (2, 0))
            .map(|&(_, t)| t);
        assert_eq!(last, Some(AquiloTile::SnowLumpy));
    }
}
