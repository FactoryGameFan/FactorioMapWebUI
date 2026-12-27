//! A memo for expressions read more than once at one map-generation tile.
//!
//! Most of this port needs no memo: a layer runs top to bottom at one position
//! and keeps its intermediates in locals. Vulcanus outgrew that. Its tile
//! program reaches the biomes twice, the cracks seven times and the wobbles
//! seven times a tile, through layers that each ask for what they need, and
//! `multisample` reads the basalt lakes at four tiles, three of which are other
//! tiles' own readings. On the default map that made 9.7 million noise calls
//! for 2.6 million different ones.
//!
//! **It returns the value the expression computed there, bit for bit**, so a
//! memoized field and a recomputed one cannot differ. The key is the whole
//! [`At::Grid`], chunk included: column 32 of one chunk and column 0 of the
//! next are the same tile and may round differently (see [`crate::at`]).
//!
//! An [`At::Point`] is never kept. The spot candidates read whole layers at
//! points of their own, which do not repeat.

use crate::at::At;
use core::cell::Cell;

/// Columns and rows a chunk's programs reach: `At::shifted` allows 0 to 36.
const SIDE: usize = 37;

/// A value and the origin of the chunk it was computed for.
type Slot<V> = Option<((i32, i32), V)>;

/// One slot per column and row of a chunk, each holding the last chunk's value
/// there.
///
/// The key is the tile alone, so one memo is for one expression of one layer:
/// keep it a private field beside what `compute` reads, as every user does.
///
/// Slots carry their own chunk, so a caller that moves between chunks, as tile
/// correction does along a border, only loses the slots it overwrites.
pub struct GridMemo<V> {
    slots: Vec<Cell<Slot<V>>>,
}

impl<V: Copy> Default for GridMemo<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Copy> GridMemo<V> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: (0..SIDE * SIDE).map(|_| Cell::new(None)).collect(),
        }
    }

    /// The value at `at`: the kept one, or `compute()`, which is then kept.
    pub fn get(&self, at: At, compute: impl FnOnce() -> V) -> V {
        let At::Grid { cx, cy, i, r } = at else {
            return compute();
        };
        let (i, r) = (i as usize, r as usize);
        if i >= SIDE || r >= SIDE {
            return compute();
        }
        let slot = &self.slots[r * SIDE + i];
        if let Some((chunk, value)) = slot.get() {
            if chunk == (cx, cy) {
                return value;
            }
        }
        // Stored only once `compute` has returned, so a panic keeps nothing.
        let value = compute();
        slot.set(Some(((cx, cy), value)));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `at` through `memo`, counting the evaluations.
    fn read(memo: &GridMemo<f64>, calls: &Cell<u32>, at: At, value: f64) -> f64 {
        memo.get(at, || {
            calls.set(calls.get() + 1);
            value
        })
    }

    #[test]
    fn a_repeat_read_is_one_evaluation_and_each_part_of_the_key_counts() {
        let (memo, calls) = (GridMemo::new(), Cell::new(0));
        let at = |cx, cy, i, r| At::Grid { cx, cy, i, r };
        // Only the first and the repeat share a key; the others each differ
        // from it in one part.
        assert_eq!(read(&memo, &calls, at(0, 0, 3, 5), 1.0), 1.0);
        assert_eq!(read(&memo, &calls, at(0, 0, 3, 5), 2.0), 1.0);
        assert_eq!(calls.get(), 1);
        assert_eq!(read(&memo, &calls, at(0, 0, 5, 3), 3.0), 3.0);
        assert_eq!(read(&memo, &calls, at(32, 0, 3, 5), 4.0), 4.0);
        assert_eq!(read(&memo, &calls, at(0, 32, 3, 5), 5.0), 5.0);
        assert_eq!(calls.get(), 4);
    }

    /// The same world tile, read past one chunk's edge and inside the next.
    #[test]
    fn a_shifted_tile_is_not_the_next_chunks_tile() {
        let (memo, calls) = (GridMemo::new(), Cell::new(0));
        let past = At::tile(31, 0).shifted(1, 0);
        let next = At::tile(32, 0);
        assert_eq!(past.x(), next.x());
        assert_eq!(read(&memo, &calls, past, 1.0), 1.0);
        assert_eq!(read(&memo, &calls, next, 2.0), 2.0);
    }

    #[test]
    fn a_point_is_evaluated_every_time() {
        let (memo, calls) = (GridMemo::new(), Cell::new(0));
        assert_eq!(read(&memo, &calls, At::point(1.0, 2.0), 1.0), 1.0);
        assert_eq!(read(&memo, &calls, At::point(1.0, 2.0), 2.0), 2.0);
        assert_eq!(calls.get(), 2);
    }
}
