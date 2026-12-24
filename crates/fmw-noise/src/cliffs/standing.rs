//! The cliffs of a REAL surface as its chunks are applied: which ones stand,
//! and the obstacle each is to later entities.
//!
//! Shared by Gleba (#454, slice 5) and Nauvis (#16, slice 4): both planets'
//! cliffs use `create_cliff_data_specification` at scale 1, so they share
//! every orientation's box, and each chunk's cliffs stand before its
//! entities (`EntityMapGenerationTask::apply`: `applyCliffs`, then
//! `applyEntities`).

use std::collections::{BTreeMap, BTreeSet};

use crate::cliffs::catalog::{cliff_orientation_for_code, CHUNK_CELLS};
use crate::cliffs::collision::{
    box_collide, get_aabb, placed_box, rotation_word, FixedBox, RotationWord, NO_ROTATION,
};
use crate::cliffs::connections::{
    cell_centre, cell_index, connected_sides, destroy_end_checked, force_destroy_checked,
    is_cliff_connected, neighbour_key, on_chunk_border, ApplyCollision,
};
use crate::cliffs::placement::{CliffFields, CliffPlacement};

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

/// How a surface treats its cliffs as it applies its chunks.
/// [`CliffApply::GAME`] is a real surface; every other value is a control the
/// tests use to show that a rule matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliffApply {
    /// The cliffs block the entities they share a layer with.
    pub block: bool,
    /// The resources remove the cliffs they reach.
    pub removal: bool,
    /// A cliff trimmed by a destroy destroys itself on an entity.
    pub self_destroy: bool,
    /// `applyCliffs` destroys a cliff whose queued box meets an entity of
    /// an earlier chunk.
    pub entity_half: bool,
    /// Which sides `updateConnections` looks at.
    pub connections: Connections,
}

/// Which sides of a chunk's outer-ring cliffs `updateConnections` tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connections {
    /// The game: only a side whose neighbour cell is in a chunk that is
    /// already finished.
    FinishedChunks,
    /// Every side, once every chunk's cliffs are on the surface: the model
    /// this port used until #606.
    AfterEveryChunk,
    /// No side.
    Off,
}

impl CliffApply {
    /// What a real surface does.
    pub const GAME: Self = Self {
        block: true,
        removal: true,
        self_destroy: true,
        entity_half: true,
        connections: Connections::FinishedChunks,
    };
}

/// A cliff `generateCliffs` queued, not on the surface yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueuedCliff {
    /// Its cell centre and the orientation it was queued with, which is the
    /// one `applyCliffs`' collision test reads (#407).
    pub cliff: StandingCliff,
    /// Whether that orientation's box meets a blocking tile (the tile half
    /// of `Surface::wouldCollide`): it is created, then destroyed.
    pub blocked: bool,
}

/// The cliffs `placement` queues in chunks `cx` by `cy` (inclusive), each
/// with whether `test` rejects its orientation there.
#[must_use]
pub fn queue_cliffs<F: CliffFields>(
    placement: &CliffPlacement<'_, F>,
    test: &dyn ApplyCollision,
    (cx, cy): ((i64, i64), (i64, i64)),
) -> Vec<QueuedCliff> {
    #[allow(clippy::cast_precision_loss)]
    let edge = |c: i64| (c * 32) as f64;
    placement
        .placed_cells(edge(cx.0), edge(cy.0), edge(cx.1 + 1), edge(cy.1 + 1))
        .into_iter()
        .filter_map(|c| {
            let orientation = cliff_orientation_for_code(c.code)?;
            Some(QueuedCliff {
                cliff: StandingCliff {
                    x: c.x,
                    y: c.y,
                    orientation,
                },
                blocked: test.collides(orientation, c.x, c.y),
            })
        })
        .collect()
}

/// The cliffs of a surface that is applied chunk by chunk
/// (`EntityMapGenerationTask::apply`). For each chunk, in the order the
/// surface applies them:
///
/// 1. **`applyCliffs`** ([`LiveCliffs::apply_chunk`]). Every queued cliff of
///    the chunk is created. Then each one whose QUEUED box met a blocking
///    tile, or an entity an earlier chunk placed, is destroyed. Then each
///    cliff left on the chunk's outer ring runs `Cliff::updateConnections`,
///    which drops an end that no neighbour connects to.
/// 2. **`applyEntities`**. The cliffs standing now block entities with their
///    live box ([`LiveCliffs::meets`]), and a resource destroys every cliff
///    whose LIVE box its tile-widened box reaches
///    ([`LiveCliffs::remove_reached`], `ResourceEntity::postSetup`,
///    `cliff_removal_probability` 1).
/// 3. The chunk's status becomes 0x32, "generated".
///
/// **`updateConnections` skips a side whose neighbour chunk is not at status
/// 0x32 yet** (2.1.23, file 0x25a6c14: `cmpb $0x31, 0x1424(chunk)`, then
/// `jbe` to the next side), and `apply` writes that status as its last step
/// (0x198bffe). So a cliff keeps an end that points into a later chunk, even
/// if that chunk then puts no matching cliff there, and nothing comes back to
/// trim it: only the later chunk's own cliffs are tested, against this one.
/// Two chunks each repair their own copy of a shared edge
/// (`placement::fix_impossible_cells_sweep`), so they can disagree about it,
/// and then which of the two cliffs loses its end depends on the order. Until
/// #606 the port ran this pass once, over every chunk at the end, and
/// trimmed both.
///
/// Every destroy runs `onDestroy`'s cascade, and a neighbour that loses an
/// end and keeps a smaller box destroys itself when that box meets a
/// standing entity (`Cliff::destroyEnd`). A cascade reaches only cliffs that
/// exist, so an earlier chunk's destroy never trims a later chunk's cliff.
///
/// **At the edge of the chunks applied**, a chunk outside them counts as not
/// generated: a cliff there keeps its outward ends. In the game an earlier
/// neighbour could trim one, or a later one's cascade, so orientations in the
/// outermost cells are a guess, and callers keep a ring of chunks past what
/// they draw.
pub struct LiveCliffs {
    rules: CliffApply,
    /// Each chunk's queue, in the order `generateCliffs` fills it: y outer.
    waiting: BTreeMap<(i64, i64), Vec<Waiting>>,
    /// Every cliff on the surface: cell index to orientation.
    live: BTreeMap<(i64, i64), u8>,
    /// The chunks whose entities are all applied.
    finished: BTreeSet<(i64, i64)>,
    /// The chunk being applied.
    current: Option<(i64, i64)>,
    /// Every cell applied so far, for [`Connections::AfterEveryChunk`].
    applied: Vec<(i64, i64)>,
}

struct Waiting {
    cell: (i64, i64),
    queued: u8,
    blocked: bool,
}

/// The chunk a cell is in.
fn cell_chunk(k: (i64, i64)) -> (i64, i64) {
    let n = CHUNK_CELLS as i64;
    (k.0.div_euclid(n), k.1.div_euclid(n))
}

/// What a cliff's box is tested against on the surface: whether a standing
/// entity that shares a layer with a cliff meets this oriented box.
pub type EntityMeets<'a> = dyn FnMut(&FixedBox, RotationWord) -> bool + 'a;

/// An entity test for a surface with no entities on it.
pub fn no_entity(_: &FixedBox, _: RotationWord) -> bool {
    false
}

impl LiveCliffs {
    #[must_use]
    pub fn new(cliffs: &[QueuedCliff], rules: CliffApply) -> Self {
        let mut waiting: BTreeMap<(i64, i64), Vec<Waiting>> = BTreeMap::new();
        for c in cliffs {
            let cell = cell_index(c.cliff.x, c.cliff.y);
            waiting.entry(cell_chunk(cell)).or_default().push(Waiting {
                cell,
                queued: c.cliff.orientation,
                blocked: c.blocked,
            });
        }
        for queue in waiting.values_mut() {
            queue.sort_by_key(|w| (w.cell.1, w.cell.0));
        }
        Self {
            rules,
            waiting,
            live: BTreeMap::new(),
            finished: BTreeSet::new(),
            current: None,
            applied: Vec::new(),
        }
    }

    /// Every cliff still standing, in cell order, once every chunk is
    /// applied.
    #[must_use]
    pub fn into_standing(mut self) -> Vec<StandingCliff> {
        if self.rules.connections == Connections::AfterEveryChunk {
            let n = CHUNK_CELLS as i64;
            let mut cells = std::mem::take(&mut self.applied);
            cells.sort_by_key(|&(cx, cy)| (cy.div_euclid(n), cx.div_euclid(n), cy, cx));
            self.update_connections(&cells, &mut no_entity);
        }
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

    /// Destroy the cliff in cell `k`, with the cascade and each trimmed
    /// neighbour's self-destroy against what `entity_meets` reports.
    fn destroy(&mut self, k: (i64, i64), entity_meets: &mut EntityMeets<'_>) {
        let self_destroy = self.rules.self_destroy;
        force_destroy_checked(&mut self.live, k, &mut |k, orientation| {
            self_destroy && meets_at(k, orientation, entity_meets)
        });
    }

    /// `applyCliffs` for `chunk`, the next chunk the surface applies. The
    /// chunk before it is finished.
    pub fn apply_chunk(&mut self, chunk: (i64, i64), entity_meets: &mut EntityMeets<'_>) {
        if let Some(last) = self.current.replace(chunk) {
            self.finished.insert(last);
        }
        let queue = self.waiting.remove(&chunk).unwrap_or_default();
        // Every cliff is tested before any is destroyed, so a cascade cannot
        // change a test.
        let entity_half = self.rules.entity_half;
        let hits: Vec<(i64, i64)> = queue
            .iter()
            .filter(|w| w.blocked || (entity_half && meets_at(w.cell, w.queued, entity_meets)))
            .map(|w| w.cell)
            .collect();
        self.live.extend(queue.iter().map(|w| (w.cell, w.queued)));
        for k in hits {
            self.destroy(k, entity_meets);
        }
        let cells: Vec<(i64, i64)> = queue.iter().map(|w| w.cell).collect();
        match self.rules.connections {
            Connections::FinishedChunks => self.update_connections(&cells, entity_meets),
            Connections::AfterEveryChunk => self.applied.extend(cells),
            Connections::Off => (),
        }
    }

    /// `Cliff::updateConnections` on every cliff of `cells` that still stands
    /// and is on its chunk's outer ring. The sides are read once and the
    /// orientation compared again for each (`cliffs::connections`).
    fn update_connections(&mut self, cells: &[(i64, i64)], entity_meets: &mut EntityMeets<'_>) {
        let self_destroy = self.rules.self_destroy;
        for &k in cells {
            let Some(&entry) = self.live.get(&k) else {
                continue;
            };
            let (x, y) = cell_centre(k.0, k.1);
            if !on_chunk_border(x, y) {
                continue;
            }
            for side in connected_sides(entry) {
                let nk = neighbour_key(k, side);
                if self.rules.connections == Connections::FinishedChunks
                    && !self.finished.contains(&cell_chunk(nk))
                {
                    continue;
                }
                let Some(&mine) = self.live.get(&k) else {
                    break;
                };
                if !self
                    .live
                    .get(&nk)
                    .is_some_and(|&theirs| is_cliff_connected(side, mine, theirs))
                {
                    destroy_end_checked(&mut self.live, k, side, &mut |k, orientation| {
                        self_destroy && meets_at(k, orientation, entity_meets)
                    });
                }
            }
        }
    }

    /// Whether a cliff on the surface has an oriented box that meets box `b`
    /// of an entity it shares a layer with.
    #[must_use]
    pub fn meets(&self, b: [i64; 4]) -> bool {
        #[allow(clippy::cast_possible_truncation)]
        let eb: FixedBox = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
        self.meets_within(b, &eb, NO_ROTATION)
    }

    /// [`Self::meets`] for an oriented box: a segment of Vulcanus's crater
    /// rings (`placement::vulcanus`).
    #[must_use]
    pub fn meets_oriented(&self, b: &FixedBox, rotation: RotationWord) -> bool {
        self.meets_within(get_aabb(b, rotation).map(i64::from), b, rotation)
    }

    fn meets_within(&self, aabb: [i64; 4], b: &FixedBox, rotation: RotationWord) -> bool {
        self.rules.block
            && self.near(aabb).into_iter().any(|(_, c)| {
                let (cb, rot) = c.oriented();
                box_collide(&cb, rot, b, rotation)
            })
    }

    /// A resource with collision box `bounds` (1/256 tile) was placed:
    /// destroy every cliff the box, widened outward to whole tiles, reaches.
    pub fn remove_reached(&mut self, bounds: [i64; 4], entity_meets: &mut EntityMeets<'_>) {
        if !self.rules.removal {
            return;
        }
        let down = |v: i64| v.div_euclid(256) * 256;
        let up = |v: i64| (v + 255).div_euclid(256) * 256;
        let b = [
            down(bounds[0]),
            down(bounds[1]),
            up(bounds[2]),
            up(bounds[3]),
        ];
        #[allow(clippy::cast_possible_truncation)]
        let sb: FixedBox = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
        let reached: Vec<(i64, i64)> = self
            .near(b)
            .into_iter()
            .filter(|(_, c)| {
                let (cb, rot) = c.oriented();
                box_collide(&cb, rot, &sb, NO_ROTATION)
            })
            .map(|(k, _)| k)
            .collect();
        for k in reached {
            self.destroy(k, entity_meets);
        }
    }
}

/// Whether `entity_meets` reports an entity in the box of a cliff of
/// `orientation` in cell `k`.
fn meets_at(k: (i64, i64), orientation: u8, entity_meets: &mut EntityMeets<'_>) -> bool {
    let (x, y) = cell_centre(k.0, k.1);
    entity_meets(&placed_box(orientation, x, y), rotation_word(orientation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;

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
