//! What a correction pass evaluated, kept for whoever reads the same tiles
//! next: the entity generator of the same render, and the High render that
//! follows a Fast one.

/// The raw tile id, and the values the entity generator reads, of each tile of
/// a rectangle of chunks, filled as a correction pass reads its raw tiles.
///
/// Everything here is a pure function of the surface and the tile, so a kept
/// value and an evaluated one are the same bits. Nothing here says WHICH
/// surface: a caller that carries one from render to render must check that.
pub struct KeptTiles<V> {
    cx0: i32,
    cy0: i32,
    chunks_wide: i32,
    chunks_high: i32,
    /// `tiles::correction` ids, 0 where nothing was read.
    ids: Vec<u8>,
    /// `None` where nothing was read, and where a tile has no values to keep.
    values: Vec<Option<V>>,
}

impl<V: Copy> KeptTiles<V> {
    /// Room for chunks `cx0..=cx1` by `cy0..=cy1`.
    #[must_use]
    pub fn new((cx0, cx1): (i32, i32), (cy0, cy1): (i32, i32)) -> Self {
        let (chunks_wide, chunks_high) = (cx1 - cx0 + 1, cy1 - cy0 + 1);
        let tiles = (chunks_wide * chunks_high * 1024) as usize;
        Self {
            cx0,
            cy0,
            chunks_wide,
            chunks_high,
            ids: vec![0; tiles],
            values: vec![None; tiles],
        }
    }

    /// How much memory it takes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        size_of_val(&*self.ids) + size_of_val(&*self.values)
    }

    fn slot(&self, x: i32, y: i32) -> Option<usize> {
        let (i, j) = (x - self.cx0 * 32, y - self.cy0 * 32);
        ((0..self.chunks_wide * 32).contains(&i) && (0..self.chunks_high * 32).contains(&j))
            .then(|| (j * self.chunks_wide * 32 + i) as usize)
    }

    /// Whether tile `(x, y)` is inside the rectangle.
    #[must_use]
    pub fn holds(&self, x: i32, y: i32) -> bool {
        self.slot(x, y).is_some()
    }

    /// The values at tile `(x, y)`, if the pass read it and it has some.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> Option<V> {
        self.slot(x, y).and_then(|k| self.values[k])
    }

    /// The raw id of tile `(x, y)`: the kept one, or `evaluate()`'s, which is
    /// then kept with its values. Outside the rectangle nothing is kept.
    pub fn read(&mut self, x: i32, y: i32, evaluate: impl FnOnce() -> (u8, Option<V>)) -> u8 {
        let Some(k) = self.slot(x, y) else {
            return evaluate().0;
        };
        if self.ids[k] == 0 {
            (self.ids[k], self.values[k]) = evaluate();
        }
        self.ids[k]
    }

    /// Take over every tile `earlier` holds inside this rectangle. Both must
    /// be of the same surface.
    pub fn start_from(&mut self, earlier: &Self) {
        let width = (earlier.chunks_wide * 32) as usize;
        for (k, (&id, &value)) in earlier.ids.iter().zip(&earlier.values).enumerate() {
            let (x, y) = (
                earlier.cx0 * 32 + (k % width) as i32,
                earlier.cy0 * 32 + (k / width) as i32,
            );
            if let Some(to) = self.slot(x, y).filter(|_| id != 0) {
                (self.ids[to], self.values[to]) = (id, value);
            }
        }
    }
}
