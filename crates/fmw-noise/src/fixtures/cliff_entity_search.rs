//! Which entities a cliff's tilted box meets, against the running game (#84):
//! `oracle-cliff-entity-search` puts one cliff at a time on an empty surface
//! and tries a calcite on every tile near it and a rock against every tile
//! line near it (`scripts/probes/cliff-entity-search`).

use super::load_captured_at;
use crate::cliffs::catalog::CLIFF_ORIENTATION_NAMES;
use crate::cliffs::collision::{
    box_collide, entity_boxes_meet, placed_box, rotation_word, FixedBox, RotationWord, NO_ROTATION,
};

type Test = fn(&FixedBox, RotationWord, &FixedBox, RotationWord) -> bool;

/// (resource tiles wrong, tiles the game counts, rock rows wrong, rocks the
/// game counts, rocks counted wrong) over the whole fixture.
fn score(meet: Test) -> [i64; 5] {
    let f = load_captured_at("test/fixtures/oracle-cliff-entity-search.json", "2.1.28");
    let half = f.get("rockHalf").as_f64();
    let mut out = [0; 5];
    for case in f.get("cases").as_array() {
        let (x, y) = (case.get("x").as_f64(), case.get("y").as_f64());
        let name = case.get("orientation").as_str();
        let id = CLIFF_ORIENTATION_NAMES
            .iter()
            .position(|n| *n == name)
            .expect("a known orientation");
        #[allow(clippy::cast_possible_truncation)]
        let id = id as u8;
        let (cliff, rot) = (placed_box(id, x, y), rotation_word(id));
        #[allow(clippy::cast_possible_truncation)]
        let (tx, ty) = (x.floor() as i32, y.floor() as i32);

        let mut bits = case.get("resource").as_str().bytes();
        for dy in -6..=6 {
            for dx in -6..=6 {
                // The calcite's own box, 0.1 round the tile's centre, widened
                // to the whole tile.
                let (l, t) = ((tx + dx) * 256, (ty + dy) * 256);
                let ours = meet(&cliff, rot, &[l, t, l + 256, t + 256], NO_ROTATION);
                let game = bits.next() == Some(b'1');
                out[0] += i64::from(ours != game);
                out[1] += i64::from(game);
            }
        }

        let mut rows = case.get("rock").as_str().split(',');
        for axis in 0..2 {
            let (own, other) = if axis == 0 { (x, y) } else { (y, x) };
            for line in -4..=4 {
                for off in -1..=1 {
                    for side in [-1.0, 1.0] {
                        let near =
                            (own.floor() + f64::from(line)) * 256.0 + f64::from(off) + side * half;
                        let ours = (-32..=32)
                            .filter(|&slide| {
                                let far = (other + f64::from(slide) / 8.0) * 256.0;
                                let (cx, cy) = if axis == 0 { (near, far) } else { (far, near) };
                                #[allow(clippy::cast_possible_truncation)]
                                let rock =
                                    [cx - half, cy - half, cx + half, cy + half].map(|v| v as i32);
                                meet(&rock, NO_ROTATION, &cliff, rot)
                            })
                            .count();
                        let game: i64 = rows.next().expect("a row").parse().expect("a count");
                        #[allow(clippy::cast_possible_wrap)]
                        let ours = ours as i64;
                        out[2] += i64::from(ours != game);
                        out[3] += game;
                        out[4] += (ours - game).abs();
                    }
                }
            }
        }
        assert!(bits.next().is_none() && rows.next().is_none());
    }
    out
}

/// Every answer is the game's. Without the shared 2 by 2 tile cell
/// ([`entity_boxes_meet`]) the exact box test alone counts boxes that the
/// game's search never reaches.
#[test]
fn a_cliff_meets_only_entities_in_a_cell_it_covers() {
    assert_eq!(score(entity_boxes_meet), [0, 1142, 0, 138_420, 0]);
    assert_eq!(score(box_collide), [10, 1142, 66, 138_420, 136]);
}
