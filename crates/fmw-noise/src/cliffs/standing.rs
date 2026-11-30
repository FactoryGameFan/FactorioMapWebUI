//! A cliff a REAL surface keeps, and the obstacle it is to later entities.
//!
//! Shared by Gleba (#454, slice 5) and Nauvis (#16, slice 4): both planets'
//! cliffs use `create_cliff_data_specification` at scale 1, so they share
//! every orientation's box, and each chunk's cliffs stand before its
//! entities (`EntityMapGenerationTask::apply`: `applyCliffs`, then
//! `applyEntities`).

use std::collections::BTreeMap;

use crate::cliffs::collision::{
    box_collide, placed_box, rotation_word, FixedBox, RotationWord, NO_ROTATION,
};
use crate::cliffs::connections::{cell_centre, cell_index, force_destroy_checked};

/// Each orientation's oriented-box AABB relative to the cell centre, in
/// 1/256 tile (left, top, right, bottom), as `get_aabb` gives it at the cell
/// centred on (2, 2.5). `tests::the_footprint_table_is_the_geometry_at_the_reference_cell`
/// pins it; `test/wasmGlebaEntityParity.spec.ts` and
/// `test/wasmNauvisEntityParity.spec.ts` carry the same table.
pub const CLIFF_FOOTPRINT_AABB: [[i32; 4]; 20] = [
    [-512, -384, 512, 384],
    [-256, -512, 256, 512],
    [-512, -128, 512, 128],
    [-256, -512, 256, 512],
    [-896, -767, 256, 383],
    [-255, -767, 895, 383],
    [-257, -127, 639, 767],
    [-639, -128, 255, 766],
    [-895, -383, 255, 767],
    [-640, -767, 256, 127],
    [-255, -767, 639, 127],
    [-257, -383, 895, 767],
    [-768, -383, 0, 383],
    [-1, -383, 767, 383],
    [-1, -127, 639, 511],
    [-640, -128, 2, 512],
    [-255, -639, 511, 127],
    [-256, -127, 510, 639],
    [-511, -128, 255, 638],
    [-511, -639, 255, 127],
];

/// One cliff a real surface keeps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StandingCliff {
    pub x: f64,
    pub y: f64,
    pub orientation: u8,
}

impl StandingCliff {
    /// The chunk the cliff's position is in.
    #[must_use]
    pub fn chunk(&self) -> (i64, i64) {
        #[allow(clippy::cast_possible_truncation)]
        let (tx, ty) = (self.x.floor() as i64, self.y.floor() as i64);
        (tx.div_euclid(32), ty.div_euclid(32))
    }

    /// The oriented box and its rotation word.
    #[must_use]
    pub fn oriented(&self) -> (FixedBox, RotationWord) {
        (
            placed_box(self.orientation, self.x, self.y),
            rotation_word(self.orientation),
        )
    }

    /// The tiles a map paints for it: those under its orientation's box
    /// AABB, `floor` of the low edge to `ceil(high) - 1`, from
    /// [`CLIFF_FOOTPRINT_AABB`]. Returns (x0, x1, y0, y1).
    ///
    /// A drawing rule, not the collision geometry: the rotated box's AABB is
    /// rounded in fixed point at the cliff's absolute position, so it moves
    /// by a 1/256 tile from cell to cell and can cross a tile line. Painting
    /// from one fixed table keeps the picture the same for every cell, so a
    /// spec can draw the game's own cliffs by the same rule.
    #[must_use]
    pub fn footprint(&self) -> (i64, i64, i64, i64) {
        let o = CLIFF_FOOTPRINT_AABB[usize::from(self.orientation)];
        #[allow(clippy::cast_possible_truncation)]
        let (px, py) = ((self.x * 256.0) as i64, (self.y * 256.0) as i64);
        let f = |v: i64| v.div_euclid(256);
        (
            f(px + i64::from(o[0])),
            f(px + i64::from(o[2]) - 1),
            f(py + i64::from(o[1])),
            f(py + i64::from(o[3]) - 1),
        )
    }
}

/// Standing cliffs as obstacles to the entity apply step: an entity is
/// blocked by a cliff of its own chunk or an earlier one in columns order (a
/// later chunk's cliffs are not on the surface yet), whose oriented box meets
/// the entity's box. Which entities a cliff can block at all (a shared
/// collision layer) is the caller's to decide.
pub struct CliffObstacles {
    by_tile: BTreeMap<(i64, i64), Vec<StandingCliff>>,
}

impl CliffObstacles {
    #[must_use]
    pub fn new(cliffs: &[StandingCliff]) -> Self {
        let mut by_tile: BTreeMap<(i64, i64), Vec<StandingCliff>> = BTreeMap::new();
        for c in cliffs {
            #[allow(clippy::cast_possible_truncation)]
            by_tile
                .entry((c.x.floor() as i64, c.y.floor() as i64))
                .or_default()
                .push(*c);
        }
        Self { by_tile }
    }

    /// Whether a standing cliff's oriented box meets the box `b` (1/256
    /// tile) of an entity of `chunk`.
    #[must_use]
    pub fn meets(&self, b: [i64; 4], chunk: (i64, i64)) -> bool {
        #[allow(clippy::cast_possible_truncation)]
        let eb: FixedBox = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
        // A cliff's box reaches 3.5 tiles from its position
        // (`CLIFF_FOOTPRINT_AABB`: 896/256 at the most), so a cliff that can
        // meet the entity's box has its position's tile within four tiles of
        // that box's edges.
        let (tx0, tx1) = (b[0].div_euclid(256) - 4, b[2].div_euclid(256) + 4);
        let (ty0, ty1) = (b[1].div_euclid(256) - 4, b[3].div_euclid(256) + 4);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let Some(list) = self.by_tile.get(&(tx, ty)) else {
                    continue;
                };
                for c in list {
                    // Tuples compare x first, then y: columns order (#589).
                    if c.chunk() > chunk {
                        continue;
                    }
                    let (cb, rot) = c.oriented();
                    if box_collide(&cb, rot, &eb, NO_ROTATION) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// A cliff standing before any entity, and the orientation it was queued
/// with, which `applyCliffs`' collision test reads (#407).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueuedCliff {
    pub cliff: StandingCliff,
    pub queued: u8,
}

/// Cliffs on a surface whose entities are being applied chunk by chunk in
/// columns order (Nauvis, #16 slice 4): each chunk's cliffs are created
/// before its entities, and the entities can still destroy them.
///
/// - **`applyCliffs`' entity half** ([`LiveCliffs::apply_chunk`]): a cliff
///   whose QUEUED box meets an entity an earlier chunk placed is created and
///   then destroyed (`Surface::wouldCollide`).
/// - **Blocking** ([`LiveCliffs::meets`]): a cliff of the entity's own chunk
///   or an earlier one, with its live box.
/// - **A resource's `ResourceEntity::postSetup`**
///   ([`LiveCliffs::remove_reached`]): every existing cliff whose LIVE
///   oriented box its tile-widened box reaches goes
///   (`cliff_removal_probability` 1).
///
/// Every destroy runs `onDestroy`'s cascade, and a neighbour that loses an
/// end and keeps a smaller box destroys itself when that box meets a
/// standing entity (`Cliff::destroyEnd`). A cascade that reaches a cliff of a
/// later chunk trims it at once, where the game trims it when that chunk is
/// created; the two agree on every graded window.
pub struct LiveCliffs {
    /// Cell index to orientation.
    live: BTreeMap<(i64, i64), u8>,
    /// Cell index to queued orientation.
    queued: BTreeMap<(i64, i64), u8>,
    /// The chunk whose entities are being applied.
    chunk: (i64, i64),
}

/// The chunk a cell's centre is in.
fn cell_chunk(k: (i64, i64)) -> (i64, i64) {
    let (x, y) = cell_centre(k.0, k.1);
    #[allow(clippy::cast_possible_truncation)]
    let (tx, ty) = (x.floor() as i64, y.floor() as i64);
    (tx.div_euclid(32), ty.div_euclid(32))
}

impl LiveCliffs {
    #[must_use]
    pub fn new(cliffs: &[QueuedCliff]) -> Self {
        let key = |c: &QueuedCliff| cell_index(c.cliff.x, c.cliff.y);
        Self {
            live: cliffs
                .iter()
                .map(|c| (key(c), c.cliff.orientation))
                .collect(),
            queued: cliffs.iter().map(|c| (key(c), c.queued)).collect(),
            chunk: (i64::MIN, i64::MIN),
        }
    }

    /// Every cliff still standing, in cell order.
    #[must_use]
    pub fn standing(&self) -> Vec<StandingCliff> {
        self.live
            .iter()
            .map(|(&(cx, cy), &orientation)| {
                let (x, y) = cell_centre(cx, cy);
                StandingCliff { x, y, orientation }
            })
            .collect()
    }

    /// The cells whose cliff can meet box `b` (1/256 tile): a cliff's box
    /// reaches 3.5 tiles from its centre, so its centre is within 4 tiles of
    /// `b`, and cell `i` is centred at `4 i + 2` (`4 j + 2.5`).
    fn near(&self, b: [i64; 4]) -> Vec<((i64, i64), StandingCliff)> {
        let cell = |v: i64, centre: i64| (v - centre).div_euclid(1024);
        let (i0, i1) = (cell(b[0] - 1024, 512), cell(b[2] + 1024, 512) + 1);
        let (j0, j1) = (cell(b[1] - 1024, 640), cell(b[3] + 1024, 640) + 1);
        let mut out = Vec::new();
        for i in i0..=i1 {
            for (&k, &orientation) in self.live.range((i, j0)..=(i, j1)) {
                let (x, y) = cell_centre(k.0, k.1);
                out.push((k, StandingCliff { x, y, orientation }));
            }
        }
        out
    }

    /// Destroy the cliff in cell `k`, with the cascade and, when
    /// `self_destroy`, each trimmed neighbour's self-destroy against what
    /// `entity_meets` reports. Only a cliff that exists already (its chunk at
    /// or before the current one) tests itself.
    fn destroy(
        &mut self,
        k: (i64, i64),
        self_destroy: bool,
        entity_meets: &mut dyn FnMut(&FixedBox, RotationWord) -> bool,
    ) {
        let chunk = self.chunk;
        force_destroy_checked(&mut self.live, k, &mut |k, orientation| {
            self_destroy && cell_chunk(k) <= chunk && {
                let (x, y) = cell_centre(k.0, k.1);
                let (cb, rot) = (placed_box(orientation, x, y), rotation_word(orientation));
                entity_meets(&cb, rot)
            }
        });
    }

    /// `applyCliffs` for `chunk`, the next chunk in columns order: every
    /// cliff of the chunk is tested with its QUEUED box against the entities
    /// standing (`entity_meets`), and once all are tested, the hits are
    /// destroyed. With `entity_half` false this only moves to the chunk.
    pub fn apply_chunk(
        &mut self,
        chunk: (i64, i64),
        entity_half: bool,
        self_destroy: bool,
        entity_meets: &mut dyn FnMut(&FixedBox, RotationWord) -> bool,
    ) {
        self.chunk = chunk;
        if !entity_half {
            return;
        }
        let hits: Vec<(i64, i64)> = self
            .live
            .keys()
            .copied()
            .filter(|&k| cell_chunk(k) == chunk)
            .filter(|k| {
                let o = self.queued[k];
                let (x, y) = cell_centre(k.0, k.1);
                entity_meets(&placed_box(o, x, y), rotation_word(o))
            })
            .collect();
        for k in hits {
            if self.live.contains_key(&k) {
                self.destroy(k, self_destroy, entity_meets);
            }
        }
    }

    /// Whether a cliff standing for the current chunk's entities has an
    /// oriented box that meets box `b`.
    #[must_use]
    pub fn meets(&self, b: [i64; 4]) -> bool {
        #[allow(clippy::cast_possible_truncation)]
        let eb: FixedBox = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
        self.near(b).into_iter().any(|(_, c)| {
            if c.chunk() > self.chunk {
                return false;
            }
            let (cb, rot) = c.oriented();
            box_collide(&cb, rot, &eb, NO_ROTATION)
        })
    }

    /// A resource of the current chunk placed with tile-widened box `b`:
    /// destroy every existing cliff it reaches. Returns how many it reached.
    pub fn remove_reached(
        &mut self,
        b: [i64; 4],
        self_destroy: bool,
        entity_meets: &mut dyn FnMut(&FixedBox, RotationWord) -> bool,
    ) -> usize {
        #[allow(clippy::cast_possible_truncation)]
        let sb: FixedBox = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
        let reached: Vec<(i64, i64)> = self
            .near(b)
            .into_iter()
            .filter(|(_, c)| {
                if c.chunk() > self.chunk {
                    return false;
                }
                let (cb, rot) = c.oriented();
                box_collide(&cb, rot, &sb, NO_ROTATION)
            })
            .map(|(k, _)| k)
            .collect();
        for &k in &reached {
            if self.live.contains_key(&k) {
                self.destroy(k, self_destroy, entity_meets);
            }
        }
        reached.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
    use crate::cliffs::collision::get_aabb;

    /// The footprint table is the oriented boxes' AABBs at the reference
    /// cell (2, 2.5), so it describes the real geometry there.
    #[test]
    fn the_footprint_table_is_the_geometry_at_the_reference_cell() {
        for (o, name) in CLIFF_ORIENTATION_NAMES.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation)]
            let c = StandingCliff {
                x: 2.0,
                y: 2.5,
                orientation: o as u8,
            };
            let (b, rot) = c.oriented();
            let a = get_aabb(&b, rot);
            assert_eq!(
                [a[0] - 512, a[1] - 640, a[2] - 512, a[3] - 640],
                CLIFF_FOOTPRINT_AABB[o],
                "{name}"
            );
        }
    }
}
