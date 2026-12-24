//! Where an agricultural tower plants the most yumako or jellynut fruit on
//! an unedited Gleba surface (#581).
//!
//! The rules were measured in the game (2.1.23, about 170 test arenas, and
//! 144 of 144 cells on the real default surface; issue #581, research
//! comment of 2026-11-28), then graded here against real towers placed on
//! real surfaces (`scripts/probes/gleba-towers`,
//! `test/wasmGlebaTowerParity.spec.ts`):
//!
//! - **48 cells.** A tower works a 7 x 7 grid of 3 x 3-tile growth cells
//!   centred on its own cell, and never plants its own cell. The grid
//!   anchors on the tower's centre: a tower whose centre tile is `(tx, ty)`
//!   has cells over tiles `tx + 3k - 1 ..= tx + 3k + 1` on each axis, k =
//!   -3..=3. A 3 x 3 tower always sits on a tile centre, so every tile is a
//!   candidate spot.
//! - **Soil: all 9 tiles.** A cell plants a fruit only if all 9 of its tiles
//!   are that fruit's soil. On an unedited map only the natural soils exist.
//! - **Blocking: a +-0.95 square.** A cell is blocked when anything that
//!   collides with plants overlaps the square of half-width 0.95 tile
//!   (`growth_area_radius`) around the cell centre: a cliff, or an entity
//!   that shares a layer with the plant ([`blocks_cells`]). Stone's only
//!   layer is `resource`, which no plant carries, so it never blocks, and
//!   wild plants do not either: the tower harvests and replants them.
//!   Stromatolites and nests do block, but on an unedited surface they stand
//!   only where their whole box covers wetland or the deep lake (their masks
//!   hold `ground_tile`, which every land tile carries), and a cell whose 9
//!   tiles are soil holds its square strictly inside land, so there only the
//!   cliffs matter. `scripts/probes/gleba-tower-stone` measured each kind
//!   inside real planting cells (#607).
//! - **Where a tower stands.** Its collision box (+-1.2) covers the 3 x 3
//!   tiles around its centre tile, and its mask holds `water_tile`, so all
//!   nine must be land; no cliff's oriented box may meet the box. Nests and
//!   stromatolites cannot reach land, as above, and plants under it are
//!   cleared by the player.
//!
//! A tower keeps up with all 48 cells (about one action per 165 ticks
//! against 18,000 ticks of growth), so its fruit is its score times 50 per
//! 5 minutes.

use crate::cliffs::collision::{box_collide, get_aabb, FixedBox, RotationWord, NO_ROTATION};
use crate::expressions::gleba_stack::{GlebaStack, KeptInputs, CORRECTION_MARGIN_CHUNKS};
use crate::placement::gleba::{
    columns, layer, place_chunks_with_cliffs, tile_layers, GlebaEntity, GlebaPlaced, GlebaTiles,
};
use crate::placement::gleba_cliffs::{queued_gleba_cliffs, GlebaCliff, GlebaCliffControls};
use crate::tiles::gleba_catalog::GlebaTile;

/// Cells on each side of the tower's own: `radius = 3` in the Lua.
pub const TOWER_RADIUS_CELLS: i64 = 3;

/// A growth cell's side in tiles (`growth_grid_tile_size`).
pub const CELL_TILES: i64 = 3;

/// The cells a tower plants: 7 x 7 less its own.
pub const TOWER_CELLS: u32 = 48;

/// How far a tower's cells reach from its centre tile, in tiles: the last
/// cell centre is 9 tiles out and its tiles one more.
pub const REACH_TILES: i64 = TOWER_RADIUS_CELLS * CELL_TILES + 1;

/// Half the side of a cell's growth square, `growth_area_radius = 0.95`, in
/// 1/256 tile: 243.2, held as 243.
pub const GROWTH_HALF: i32 = 243;

/// Half the side of the tower's collision box, 1.2, in 1/256 tile: 307.2,
/// held as 307.
pub const TOWER_HALF: i32 = 307;

/// The tower's `collision_mask`, as far as Gleba's tiles carry its layers:
/// `item, object, player, water_tile, elevated_rail, is_object,
/// is_lower_object` (`space-age/prototypes/entity/entities.lua`).
pub const TOWER_LAYERS: u32 = layer::ITEM
    | layer::OBJECT
    | layer::PLAYER
    | layer::WATER_TILE
    | layer::IS_OBJECT
    | layer::IS_LOWER_OBJECT;

/// Fruit per harvest, for both fruits and every soil.
pub const FRUIT_PER_HARVEST: u32 = 50;

/// The two fruits a tower can farm on an unedited map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fruit {
    Yumako,
    Jellynut,
}

impl Fruit {
    /// Both, in output order.
    pub const ALL: [Self; 2] = [Self::Yumako, Self::Jellynut];

    /// Whether `tile` is this fruit's soil. Only the natural soils exist on
    /// an unedited map; the artificial and overgrowth ones are placed by the
    /// player and count the same.
    #[must_use]
    pub fn is_soil(self, tile: GlebaTile) -> bool {
        match self {
            Self::Yumako => tile == GlebaTile::NaturalYumakoSoil,
            Self::Jellynut => tile == GlebaTile::NaturalJellynutSoil,
        }
    }
}

/// The towers of a window, one entry per tile, rows first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TowerGrid {
    pub x0: i64,
    pub y0: i64,
    pub width: i64,
    pub height: i64,
    /// Whether a tower can stand with its centre on the tile.
    pub stand: Vec<bool>,
    /// Per fruit: the cells a tower centred on the tile plants, 0 where it
    /// cannot stand.
    pub score: [Vec<u8>; 2],
    /// Per fruit: whether a cell CENTRED on the tile plants (all 9 tiles
    /// soil, square unblocked).
    pub cell_plants: [Vec<bool>; 2],
    /// Per fruit: whether all 9 tiles of a cell centred on the tile are
    /// soil, whatever blocks it.
    pub cell_soil: [Vec<bool>; 2],
}

impl TowerGrid {
    /// The index of tile `(tx, ty)`, which must be in the window.
    #[must_use]
    pub fn index(&self, tx: i64, ty: i64) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let i = ((ty - self.y0) * self.width + (tx - self.x0)) as usize;
        i
    }
}

/// A box of `half` around the centre of tile `(tx, ty)`, in 1/256 tile.
#[allow(clippy::cast_possible_truncation)]
fn square(tx: i64, ty: i64, half: i32) -> FixedBox {
    let (cx, cy) = ((tx * 256 + 128) as i32, (ty * 256 + 128) as i32);
    [cx - half, cy - half, cx + half, cy + half]
}

/// Tiles in an area, rows first, with a lookup that is `false` outside.
struct Area {
    x0: i64,
    y0: i64,
    w: i64,
    h: i64,
    v: Vec<bool>,
}

impl Area {
    fn new(x0: i64, y0: i64, w: i64, h: i64) -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = (w * h) as usize;
        Self {
            x0,
            y0,
            w,
            h,
            v: vec![false; n],
        }
    }

    fn slot(&self, tx: i64, ty: i64) -> Option<usize> {
        let (x, y) = (tx - self.x0, ty - self.y0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        ((0..self.w).contains(&x) && (0..self.h).contains(&y)).then(|| (y * self.w + x) as usize)
    }

    fn get(&self, tx: i64, ty: i64) -> bool {
        self.slot(tx, ty).is_some_and(|i| self.v[i])
    }

    fn set(&mut self, tx: i64, ty: i64, value: bool) {
        if let Some(i) = self.slot(tx, ty) {
            self.v[i] = value;
        }
    }
}

/// Whether `entity` blocks a planting cell its box reaches: it collides with
/// the plants a tower plants (both fruits carry one mask), and is not itself
/// a plant, which the tower harvests.
#[must_use]
pub fn blocks_cells(entity: GlebaEntity) -> bool {
    !entity.is_plant() && entity.layers() & GlebaEntity::YumakoTree.layers() != 0
}

/// Mark every tile of `area` whose box of `half` around its centre one of
/// the oriented `boxes` meets. A box's AABB bounds the candidates; the exact
/// test is `BoundingBox::collide`, touching included.
fn mark_hits(area: &mut Area, boxes: impl Iterator<Item = (FixedBox, RotationWord)>, half: i32) {
    let half = i64::from(half);
    for (b, rot) in boxes {
        let a = get_aabb(&b, rot);
        // A tile's box is [256 t + 128 - half, 256 t + 128 + half].
        let lo = |edge: i32| (i64::from(edge) - 128 - half).div_euclid(256);
        let hi = |edge: i32| (i64::from(edge) - 128 + half).div_euclid(256);
        for ty in lo(a[1]).max(area.y0)..=hi(a[3]).min(area.y0 + area.h - 1) {
            for tx in lo(a[0]).max(area.x0)..=hi(a[2]).min(area.x0 + area.w - 1) {
                #[allow(clippy::cast_possible_truncation)]
                if box_collide(&b, rot, &square(tx, ty, half as i32), NO_ROTATION) {
                    area.set(tx, ty, true);
                }
            }
        }
    }
}

/// The towers of the window `x0, y0, width, height` (tiles), on `tiles` and
/// among the entities `placed` and the `cliffs`.
///
/// `tiles` must cover the window and [`REACH_TILES`] around it, and `placed`
/// and `cliffs` everything whose box can reach that far (a cliff's box
/// reaches 3.5 tiles from its position). Only the cells read `placed`: the
/// module header says why none of it can stop a tower standing. A tile
/// `tiles` does not know is neither soil nor land.
#[must_use]
pub fn tower_grid(
    tiles: GlebaTiles<'_>,
    placed: &[GlebaPlaced],
    cliffs: &[GlebaCliff],
    (x0, y0): (i64, i64),
    (width, height): (i64, i64),
) -> TowerGrid {
    let r = REACH_TILES;
    // The cell centres a window tower reads: the window and 9 tiles around.
    let cr = r - 1;
    let (cx0, cy0, cw, ch) = (x0 - cr, y0 - cr, width + 2 * cr, height + 2 * cr);

    // Soil per fruit over the window and its reach.
    let mut soil = [
        Area::new(x0 - r, y0 - r, width + 2 * r, height + 2 * r),
        Area::new(x0 - r, y0 - r, width + 2 * r, height + 2 * r),
    ];
    for ty in y0 - r..y0 + height + r {
        for tx in x0 - r..x0 + width + r {
            if let Some(t) = tiles(tx, ty) {
                for (f, fruit) in Fruit::ALL.into_iter().enumerate() {
                    soil[f].set(tx, ty, fruit.is_soil(t));
                }
            }
        }
    }

    // Cells: all 9 tiles soil, and the growth square free of whatever blocks.
    let mut blocked = Area::new(cx0, cy0, cw, ch);
    mark_hits(
        &mut blocked,
        cliffs.iter().map(GlebaCliff::oriented),
        GROWTH_HALF,
    );
    #[allow(clippy::cast_possible_truncation)]
    let obstacles = placed
        .iter()
        .filter(|p| blocks_cells(p.entity))
        .map(|p| (p.bounds.map(|v| v as i32), NO_ROTATION));
    mark_hits(&mut blocked, obstacles, GROWTH_HALF);
    let mut cell_soil = [Area::new(cx0, cy0, cw, ch), Area::new(cx0, cy0, cw, ch)];
    let mut cell_plants = [Area::new(cx0, cy0, cw, ch), Area::new(cx0, cy0, cw, ch)];
    for f in 0..2 {
        for ty in cy0..cy0 + ch {
            for tx in cx0..cx0 + cw {
                let all = (-1..=1).all(|dy| (-1..=1).all(|dx| soil[f].get(tx + dx, ty + dy)));
                cell_soil[f].set(tx, ty, all);
                cell_plants[f].set(tx, ty, all && !blocked.get(tx, ty));
            }
        }
    }

    // Where a tower stands: nine land tiles, and no cliff on its box.
    let mut on_cliff = Area::new(x0, y0, width, height);
    mark_hits(
        &mut on_cliff,
        cliffs.iter().map(GlebaCliff::oriented),
        TOWER_HALF,
    );
    let land = |tx: i64, ty: i64| tiles(tx, ty).is_some_and(|t| tile_layers(t) & TOWER_LAYERS == 0);

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = (width * height) as usize;
    let mut grid = TowerGrid {
        x0,
        y0,
        width,
        height,
        stand: vec![false; n],
        score: [vec![0; n], vec![0; n]],
        cell_plants: [vec![false; n], vec![false; n]],
        cell_soil: [vec![false; n], vec![false; n]],
    };
    let k = TOWER_RADIUS_CELLS;
    for ty in y0..y0 + height {
        for tx in x0..x0 + width {
            let i = grid.index(tx, ty);
            for f in 0..2 {
                grid.cell_plants[f][i] = cell_plants[f].get(tx, ty);
                grid.cell_soil[f][i] = cell_soil[f].get(tx, ty);
            }
            let stand = !on_cliff.get(tx, ty)
                && (-1..=1).all(|dy| (-1..=1).all(|dx| land(tx + dx, ty + dy)));
            grid.stand[i] = stand;
            if !stand {
                continue;
            }
            for f in 0..2 {
                let mut score = 0u8;
                for ky in -k..=k {
                    for kx in -k..=k {
                        if (kx, ky) != (0, 0)
                            && cell_plants[f].get(tx + CELL_TILES * kx, ty + CELL_TILES * ky)
                        {
                            score += 1;
                        }
                    }
                }
                grid.score[f][i] = score;
            }
        }
    }
    grid
}

/// [`tower_grid`] on the surface the game generates: the corrected tiles
/// over the window's chunks and `ring_chunks` around them, and the cliffs a
/// real surface keeps there.
///
/// Every entity is placed, because stone and an earlier chunk's plants, nests
/// and stromatolites each remove cliffs, and [`tower_grid`] decides which of
/// them block a cell. `keep_inputs` keeps the correction's inputs for the
/// entity pass, which is faster but holds memory per chunk; the caller
/// decides by window size.
#[must_use]
pub fn surface_tower_grid(
    stack: &GlebaStack,
    seed0: u32,
    controls: &GlebaCliffControls,
    (x0, y0): (i64, i64),
    (width, height): (i64, i64),
    ring_chunks: i64,
    keep_inputs: bool,
) -> TowerGrid {
    let cx = (
        x0.div_euclid(32) - ring_chunks,
        (x0 + width - 1).div_euclid(32) + ring_chunks,
    );
    let cy = (
        y0.div_euclid(32) - ring_chunks,
        (y0 + height - 1).div_euclid(32) + ring_chunks,
    );
    let (ox, oy) = (cx.0 * 32, cy.0 * 32);
    let (aw, ah) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
    #[allow(clippy::cast_possible_truncation)]
    let mut kept = keep_inputs
        .then(|| KeptInputs::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32)));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tiles = stack.corrected_tiles_keeping(
        (ox as i32, oy as i32),
        (aw as u32, ah as u32),
        CORRECTION_MARGIN_CHUNKS,
        kept.as_mut(),
    );
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let at = |tx: i64, ty: i64| {
        ((ox..ox + aw).contains(&tx) && (oy..oy + ah).contains(&ty))
            .then(|| tiles[((ty - oy) * aw + (tx - ox)) as usize])
    };
    let queued = queued_gleba_cliffs(stack, seed0, controls, &at, cx, cy);
    let (placed, cliffs) =
        place_chunks_with_cliffs(stack, &at, kept.as_ref(), &columns(cx, cy), &queued);
    tower_grid(&at, &placed, &cliffs, (x0, y0), (width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiles::gleba_catalog::GlebaTile as T;

    /// A surface of `base` with `soil` painted on the listed tiles.
    fn surface(base: T, painted: &[(i64, i64, T)]) -> impl Fn(i64, i64) -> Option<T> + '_ {
        move |x, y| {
            Some(
                painted
                    .iter()
                    .rev()
                    .find(|p| (p.0, p.1) == (x, y))
                    .map_or(base, |p| p.2),
            )
        }
    }

    /// Paint a rectangle of tiles, inclusive.
    fn rect(x0: i64, y0: i64, x1: i64, y1: i64, t: T) -> Vec<(i64, i64, T)> {
        (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y, t)))
            .collect()
    }

    fn one(tiles: GlebaTiles<'_>, cliffs: &[GlebaCliff], tx: i64, ty: i64) -> TowerGrid {
        tower_grid(tiles, &[], cliffs, (tx, ty), (1, 1))
    }

    /// All-soil ground plants every cell but the tower's own: 48, and only
    /// for the fruit the soil belongs to.
    #[test]
    fn all_soil_plants_forty_eight_cells() {
        let s = surface(T::NaturalYumakoSoil, &[]);
        let g = one(&s, &[], 5, -7);
        assert!(g.stand[0]);
        assert_eq!((g.score[0][0], g.score[1][0]), (48, 0));
        let s = surface(T::NaturalJellynutSoil, &[]);
        assert_eq!(one(&s, &[], 5, -7).score[1][0], 48);
    }

    /// The tower's own cell is never planted: soil there alone scores 0.
    #[test]
    fn the_own_cell_never_counts() {
        let soil = rect(-1, -1, 1, 1, T::NaturalYumakoSoil);
        let s = surface(T::MidlandYellowCrust, &soil);
        let g = one(&s, &[], 0, 0);
        assert!(g.cell_plants[0][0], "the own cell is all soil");
        assert_eq!(g.score[0][0], 0);
    }

    /// The cells anchor on the tower's centre tile: the cell one step east
    /// covers tiles tx+2 ..= tx+4. Soil there scores 1 for that tower and 0
    /// for the towers one tile either side.
    #[test]
    fn the_cells_anchor_on_the_tower_tile() {
        let soil = rect(2, -1, 4, 1, T::NaturalYumakoSoil);
        let s = surface(T::MidlandYellowCrust, &soil);
        let g = tower_grid(&s, &[], &[], (-1, 0), (3, 1));
        assert_eq!(g.score[0], vec![0, 1, 0]);
    }

    /// One wrong tile in a cell's 3 x 3 loses the cell; the centre alone is
    /// not enough.
    #[test]
    fn a_cell_needs_all_nine_tiles() {
        let mut painted = rect(2, -1, 4, 1, T::NaturalYumakoSoil);
        painted.push((4, 1, T::MidlandYellowCrust));
        let s = surface(T::MidlandYellowCrust, &painted);
        assert_eq!(one(&s, &[], 0, 0).score[0][0], 0);
        let centre = [(3, 0, T::NaturalYumakoSoil)];
        let s = surface(T::MidlandYellowCrust, &centre);
        assert_eq!(one(&s, &[], 0, 0).score[0][0], 0);
    }

    /// A tower stands only on nine land tiles: one wetland or deep-lake tile
    /// under its box rules the spot out.
    #[test]
    fn a_tower_stands_only_on_land() {
        for water in [T::WetlandYumako, T::GlebaDeepLake] {
            let painted = [(1, 1, water)];
            let s = surface(T::NaturalYumakoSoil, &painted);
            let g = tower_grid(&s, &[], &[], (0, 0), (3, 3));
            // Towers at (0..=2, 0..=2) all cover (1, 1).
            assert!(g.stand.iter().all(|s| !s), "{water:?}");
            assert!(g.score[0].iter().all(|&v| v == 0));
            let g = one(&s, &[], 3, 3);
            assert!(g.stand[0], "{water:?} two tiles off");
        }
    }

    /// A straight cliff blocks the cells whose +-0.95 square its box meets,
    /// and the tower spots its box meets.
    #[test]
    fn a_cliff_blocks_cells_and_spots() {
        let s = surface(T::NaturalYumakoSoil, &[]);
        // west-to-east, box +-2 by +-1.5 around (0, 9.5) ... (tiles -2..1,
        // 8..10): meets the squares of the cells centred on (-3, 9) and
        // (0, 9) for the tower at (0, 0), and no other.
        let cliff = GlebaCliff {
            x: 0.0,
            y: 9.5,
            orientation: 0,
        };
        let g = one(&s, &[cliff], 0, 0);
        assert_eq!(g.score[0][0], 46);
        assert!(g.stand[0]);
        let g = one(&s, &[cliff], 0, 8);
        assert!(!g.stand[0]);
    }

    /// A corner cliff blocks by its 45-degree rectangle, not by the AABB the
    /// rectangle sits in. Every corner orientation has cells whose square
    /// meets the AABB and misses the rectangle; none of them is blocked.
    #[test]
    fn a_corner_cliff_blocks_by_its_oriented_box() {
        let mut spared = 0;
        for orientation in 4..20u8 {
            let cliff = GlebaCliff {
                x: 2.0,
                y: 2.5,
                orientation,
            };
            let (b, rot) = cliff.oriented();
            let aabb = get_aabb(&b, rot);
            let mut area = Area::new(-6, -6, 16, 16);
            mark_hits(&mut area, [cliff.oriented()].into_iter(), GROWTH_HALF);
            let mut hit = 0;
            for ty in -6..10 {
                for tx in -6..10 {
                    let sq = square(tx, ty, GROWTH_HALF);
                    let oriented = box_collide(&b, rot, &sq, NO_ROTATION);
                    assert_eq!(area.get(tx, ty), oriented, "{orientation} at ({tx}, {ty})");
                    hit += usize::from(oriented);
                    if !oriented && box_collide(&aabb, NO_ROTATION, &sq, NO_ROTATION) {
                        spared += 1;
                    }
                }
            }
            assert!(hit > 0, "{orientation} blocks nothing");
        }
        assert!(spared > 0, "no cell tells the AABB from the rectangle");
    }

    /// The growth area is a square: a cliff that meets only a square's
    /// corner blocks the cell, though that corner is further than 0.95 from
    /// the centre.
    #[test]
    fn the_growth_area_is_a_square() {
        // north-to-south, box +-1 by +-2, so its top-left corner is at
        // (1.40625, 2.40625). The square around (0.5, 1.5), the centre of
        // tile (0, 1), reaches (1.45, 2.45).
        let cliff = GlebaCliff {
            x: 2.40625,
            y: 4.40625,
            orientation: 1,
        };
        let mut area = Area::new(0, 1, 1, 1);
        mark_hits(&mut area, [cliff.oriented()].into_iter(), GROWTH_HALF);
        assert!(area.get(0, 1), "the square's corner is reached");
        assert!((0.90625f64).hypot(0.90625) > 0.95, "a circle would not be");
    }
}
