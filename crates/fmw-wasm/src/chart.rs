//! The order the game's map draws a chunk's entities in.
//!
//! `Chart::chartChunkInternal` (2.1.28, 0x2392ea0) has no layers. It walks the
//! chunk's 16 by 16 grid of 2-tile cells column by column, and draws each entity,
//! cliffs included, at the first cell that lists it. A cell lists every entity
//! whose box touches it. So where two footprints share a tile, the one whose
//! first cell comes later is on top. Inside one cell the list runs from the
//! newest entity to the oldest, so the oldest is on top. An entity that reaches
//! into a second chunk is drawn there again, at its first cell of that chunk,
//! and a chunk draws its own tiles only. Enemies are the one exception: they are
//! put aside and drawn after all the rest
//! (`ChartingInterface::renderAllDeferredEntities`).
//!
//! `scripts/probes/chart-draw-order/` has the game's own charts.

use crate::abi::Request;
use fmw_noise::cliffs::standing::StandingCliff;

/// How a map draws one entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// Painted over, in this colour.
    Solid([u8; 3]),
    /// Blended toward this colour at `alpha / 256`, rounding down.
    Blend([u8; 3], u8),
    /// Blended toward this colour at `alpha / 255`, rounding down.
    BlendUnit([u8; 3], u8),
    /// Painted over, after everything that is not an enemy.
    Enemy([u8; 3]),
}

/// One entity to draw.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    /// The chunk that created it.
    chunk: (i64, i64),
    /// `(x0, x1, y0, y1)`, inclusive.
    tiles: (i64, i64, i64, i64),
    ink: Ink,
    ore: bool,
}

impl Mark {
    pub fn cliff(cliff: &StandingCliff, ink: Ink) -> Self {
        Self {
            chunk: cliff.chunk(),
            tiles: cliff.footprint(),
            ink,
            ore: false,
        }
    }

    /// `position` is in 1/256 tile.
    pub fn entity(position: (i64, i64), tiles: (i64, i64, i64, i64), ink: Ink) -> Self {
        let chunk = |v: i64| v.div_euclid(256 * CHUNK);
        Self {
            chunk: (chunk(position.0), chunk(position.1)),
            tiles,
            ink,
            ore: false,
        }
    }

    /// Mark it as a solid ore (`map_grid`, which a pumped resource turns off).
    ///
    /// The game's map leaves an ore out of every other cell, so a patch shows as
    /// a checkerboard. The app fills the gaps, but there the ore goes under
    /// everything else, because the game shows whatever else is on the tile.
    pub fn ore(mut self, ore: bool) -> Self {
        self.ore = ore;
        self
    }
}

const CHUNK: i64 = 32;

/// Draw `marks` over the window, in the chart's order. A chunk's marks come in
/// the order the game creates them, its cliffs first. One tile per pixel, on a
/// whole-tile origin.
pub fn draw(req: &Request, out: &mut [u8], marks: Vec<Mark>) {
    let origin = (req.origin_x as i64, req.origin_y as i64);
    draw_window(
        origin,
        (i64::from(req.width), i64::from(req.height)),
        out,
        marks,
    );
}

fn draw_window((x0, y0): (i64, i64), (w, h): (i64, i64), out: &mut [u8], mut marks: Vec<Mark>) {
    // The game applies chunks in columns order, and a cell's list has its newest
    // entity in front.
    marks.reverse();
    marks.sort_by_key(|m| core::cmp::Reverse(m.chunk));
    let (x1, y1) = (x0 + w - 1, y0 + h - 1);
    // (chunk, not a left-out ore, enemy, cell, index)
    let mut order = Vec::with_capacity(marks.len());
    for (i, mark) in marks.iter().enumerate() {
        let (fx0, fx1, fy0, fy1) = mark.tiles;
        let (wx0, wx1, wy0, wy1) = (fx0.max(x0), fx1.min(x1), fy0.max(y0), fy1.min(y1));
        if wx0 > wx1 || wy0 > wy1 {
            continue;
        }
        let enemy = matches!(mark.ink, Ink::Enemy(_));
        for cy in wy0.div_euclid(CHUNK)..=wy1.div_euclid(CHUNK) {
            for cx in wx0.div_euclid(CHUNK)..=wx1.div_euclid(CHUNK) {
                let cell = (
                    fx0.max(cx * CHUNK).div_euclid(2),
                    fy0.max(cy * CHUNK).div_euclid(2),
                );
                let left_out = mark.ore && (cell.0 + cell.1) % 2 == 0;
                order.push(((cx, cy), !left_out, enemy, cell, i));
            }
        }
    }
    order.sort_unstable();
    for ((cx, cy), _, _, _, i) in order {
        let Mark { tiles, ink, .. } = marks[i];
        let (fx0, fx1, fy0, fy1) = tiles;
        let (left, top) = (cx * CHUNK, cy * CHUNK);
        for ty in fy0.max(y0).max(top)..=fy1.min(y1).min(top + CHUNK - 1) {
            for tx in fx0.max(x0).max(left)..=fx1.min(x1).min(left + CHUNK - 1) {
                let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
                ink.apply(&mut out[o..o + 3]);
            }
        }
    }
}

impl Ink {
    fn apply(self, px: &mut [u8]) {
        let mut mix = |color: [u8; 3], a: u32, unit: u32| {
            for (p, c) in px.iter_mut().zip(color) {
                #[allow(clippy::cast_possible_truncation)]
                let v = ((u32::from(*p) * (unit - a) + u32::from(c) * a) / unit) as u8;
                *p = v;
            }
        };
        match self {
            Self::Solid(c) | Self::Enemy(c) => px.copy_from_slice(&c),
            Self::Blend(c, a) => mix(c, u32::from(a), 256),
            Self::BlendUnit(c, a) => mix(c, u32::from(a), 255),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [u8; 3] = [1, 0, 0];
    const B: [u8; 3] = [2, 0, 0];

    /// A mark created in chunk (0, 0).
    fn mark(tiles: (i64, i64, i64, i64), ink: Ink) -> Mark {
        Mark::entity((0, 0), tiles, ink)
    }

    /// What shows at `at`, of `marks` in creation order.
    fn shown(marks: Vec<Mark>, at: (i64, i64)) -> u8 {
        let mut out = vec![0u8; 4];
        draw_window(at, (1, 1), &mut out, marks);
        out[0]
    }

    /// `B` starts in a later column and an earlier row. Row by row, `A` would win.
    #[test]
    fn a_later_column_is_on_top_whatever_the_age() {
        let a = mark((0, 3, 10, 13), Ink::Solid(A));
        let b = mark((2, 3, 0, 13), Ink::Solid(B));
        assert_eq!(shown(vec![a, b], (3, 12)), 2);
        assert_eq!(shown(vec![b, a], (3, 12)), 2);
    }

    #[test]
    fn inside_one_cell_the_oldest_is_on_top() {
        let a = mark((0, 3, 0, 3), Ink::Solid(A));
        let b = mark((1, 3, 1, 3), Ink::Solid(B));
        assert_eq!(shown(vec![a, b], (2, 2)), 1);
        assert_eq!(shown(vec![b, a], (2, 2)), 2);
    }

    /// Both reach into chunk (1, 0), where they start in the same cell.
    #[test]
    fn each_chunk_orders_the_entities_that_cross_into_it_again() {
        let a = mark((28, 35, 0, 1), Ink::Solid(A));
        let b = mark((30, 35, 0, 1), Ink::Solid(B));
        assert_eq!(shown(vec![a, b], (31, 0)), 2);
        assert_eq!(shown(vec![a, b], (32, 0)), 1);
    }

    #[test]
    fn an_enemy_is_on_top_of_everything() {
        let enemy = mark((0, 9, 0, 9), Ink::Enemy(A));
        let b = mark((8, 9, 8, 9), Ink::Solid(B));
        assert_eq!(shown(vec![enemy, b], (9, 9)), 1);
    }

    /// Cell (4, 4) is one the map leaves an ore out of, and (5, 4) is not.
    #[test]
    fn a_filled_in_ore_lies_under_everything() {
        let a = mark((0, 11, 0, 11), Ink::Solid(A));
        let ore = |x: i64| mark((x, x, 8, 8), Ink::Solid(B)).ore(true);
        assert_eq!(shown(vec![a, ore(8)], (8, 8)), 1);
        assert_eq!(shown(vec![a, ore(10)], (10, 8)), 2);
        assert_eq!(shown(vec![ore(8)], (8, 8)), 2);
    }
}
