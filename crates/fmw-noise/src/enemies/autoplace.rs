//! Nauvis's two spawners and four worms: each one's autoplace probability as
//! the per-chunk generator reads it (#16, slice 2).
//!
//! Transcribed from `base/prototypes/entity/enemy-autoplace-utils.lua`,
//! `enemies.lua`, `turrets.lua` and `enemy_autoplace_base` in
//! `base/prototypes/noise-expressions.lua` (2.1.23):
//!
//! ```text
//! biter-spawner        = enemy_autoplace_base(0, 6)
//! spitter-spawner      = enemy_autoplace_base(0, 7)
//! small-worm-turret    = enemy_autoplace_base(0, 2) * (1 - no_enemies_mode)
//! medium-worm-turret   = enemy_autoplace_base(2, 3) * (1 - no_enemies_mode)
//! big-worm-turret      = enemy_autoplace_base(5, 4) * (1 - no_enemies_mode)
//! behemoth-worm-turret = enemy_autoplace_base(8, 5) * (1 - no_enemies_mode)
//!
//! enemy_autoplace_base(df, seed) = random_penalty{x = x + seed, y = y,
//!     source = min(enemy_base_probability
//!                  * max(0, 1 + 0.002 * df * (-312 * df - starting_area_radius + distance)),
//!                  0.25 + df * 0.05),
//!     amplitude = 0.1}
//! ```
//!
//! Every step is f32, in the Lua's order. `no_enemies_mode` is 0 on a map
//! made from the map-gen settings, so the worms' factor is exactly 1.
//!
//! **Each prototype is its own `random_penalty` batch.** In the per-chunk
//! generator the batch is the chunk's 1,024 tiles, row-major, at integer tile
//! corners, at `(x + seed, y)`: the layout Gleba's nests proved
//! (`expressions::gleba_nests::chunk_penalties`), with each prototype's own
//! `seed`. The op seeds once from the batch's first position, so the six
//! batches draw from six streams. A tile whose source is `<= 0` passes
//! through and spends no draw.
//!
//! **Only a positive value can place**, and a non-positive one spends no
//! penalty draw, so the generator needs the exact value only where the source
//! is above 0. [`ChunkEnemies`] skips the blob noise wherever the spot field
//! alone already holds the field below 0, and reports
//! [`NON_POSITIVE`] there.

use crate::eval::math::{f32r, max2, min2};
use crate::random_penalty::{random_penalty_batch, RandomPenaltyParams, RandomPenaltyPosition};

use super::field::EnemyBaseField;

/// The two spawners and four worms, in the order the generator serves them:
/// the spawner group (`b[enemy]-a[spawner]`), then the worm group
/// (`b[enemy]-b[worm]`), each sorted by name.
pub const NAUVIS_ENEMY_NAMES: [&str; 6] = [
    "biter-spawner",
    "spitter-spawner",
    "behemoth-worm-turret",
    "big-worm-turret",
    "medium-worm-turret",
    "small-worm-turret",
];

/// Each prototype's `enemy_autoplace_base(distance_factor, seed)` arguments,
/// in [`NAUVIS_ENEMY_NAMES`] order.
pub const ENEMY_AUTOPLACE_ARGS: [(f64, f64); 6] = [
    (0.0, 6.0),
    (0.0, 7.0),
    (8.0, 5.0),
    (5.0, 4.0),
    (2.0, 3.0),
    (0.0, 2.0),
];

/// What [`ChunkEnemies`] reports where the value is not above 0: a value that
/// never places and spends no penalty draw, which is all the generator reads
/// of it there.
pub const NON_POSITIVE: f64 = -1.0;

/// Below this the spot field holds `enemy_base_probability` under 0 whatever
/// the blob term adds. The blob term is `(three basis noises - 0.5) *
/// radius / 150 * ramp`, with output scales 1, 1 and 2, a radius under 45 and
/// a ramp of at most 1, so it stays far inside `[-10, 10]`.
const SPOT_FLOOR: f64 = -10.0;

/// `random_penalty`'s own parameters as `enemy_autoplace_base` passes them:
/// the op's `seed` defaults to 1, and the amplitude is the f32 0.1.
#[must_use]
pub fn enemy_penalty_params() -> RandomPenaltyParams {
    RandomPenaltyParams {
        seed: 1.0,
        amplitude: f32r(0.1),
    }
}

/// `random_penalty`'s source for `enemy_autoplace_base(df, _)`: `ebp` is
/// `enemy_base_probability`, `distance` the distance to the nearest starting
/// position, `radius` `starting_area_radius`.
#[must_use]
pub fn enemy_source(df: f64, ebp: f64, distance: f64, radius: f64) -> f64 {
    // -312 * df - starting_area_radius + distance, left to right.
    let t = f32r(f32r(f32r(-312.0 * df) - radius) + distance);
    // 1 + 0.002 * df * (...): the product (0.002 * df) first.
    let factor = max2(0.0, f32r(1.0 + f32r(f32r(f32r(0.002) * df) * t)));
    let cap = f32r(0.25 + f32r(df * f32r(0.05)));
    min2(f32r(ebp * factor), cap)
}

/// One prototype's `random_penalty` over one chunk: the batch of the chunk's
/// 1,024 tiles, row-major from the top-left tile, at `(x + seed, y)`.
/// `source[i]` is the source at tile `i` (`dy * 32 + dx`).
///
/// # Panics
///
/// If `source` does not hold 1,024 values.
#[must_use]
pub fn enemy_chunk_penalties(cx: i64, cy: i64, seed: f64, source: &[f64]) -> Vec<f64> {
    assert_eq!(source.len(), 1024, "one source per tile of the chunk");
    #[allow(clippy::cast_precision_loss)]
    let positions: Vec<RandomPenaltyPosition> = (0..1024_i64)
        .map(|i| RandomPenaltyPosition {
            x: (cx * 32 + i % 32) as f64 + seed,
            y: (cy * 32 + i / 32) as f64,
        })
        .collect();
    random_penalty_batch(&positions, source, &enemy_penalty_params())
}

/// The inputs the enemy sources read.
pub struct NauvisEnemyFields<'a> {
    pub field: &'a EnemyBaseField,
    /// `starting_area_radius`, the f32 the request carries.
    pub starting_area_radius: f64,
}

/// All six probabilities over one chunk, `[prototype][tile]` in
/// [`NAUVIS_ENEMY_NAMES`] order, tile `dy * 32 + dx`. A value that cannot
/// place reads [`NON_POSITIVE`] wherever the exact value was not needed.
pub struct ChunkEnemies {
    pub probability: [Vec<f64>; 6],
}

impl ChunkEnemies {
    /// Evaluate the chunk at `(cx, cy)`.
    #[must_use]
    pub fn new(fields: &NauvisEnemyFields<'_>, cx: i64, cy: i64) -> Self {
        let mut sources: [Vec<f64>; 6] = Default::default();
        for s in &mut sources {
            *s = vec![NON_POSITIVE; 1024];
        }
        let mut any = false;
        for i in 0..1024_i64 {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = ((cx * 32 + i % 32) as f64, (cy * 32 + i / 32) as f64);
            // A spot field this low leaves the field, and so every source,
            // below 0: a source <= 0 neither places nor draws.
            let spot = fields.field.spot_field(x, y);
            if spot < SPOT_FLOOR {
                continue;
            }
            let ebp = fields.field.field_with_spot(x, y, spot);
            if ebp <= 0.0 {
                // Every factor is >= 0, so every source is <= 0 too.
                continue;
            }
            let d = fields.field.distance(x, y);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let k = i as usize;
            for (p, &(df, _)) in ENEMY_AUTOPLACE_ARGS.iter().enumerate() {
                let s = enemy_source(df, ebp, d, fields.starting_area_radius);
                if s > 0.0 {
                    sources[p][k] = s;
                    any = true;
                }
            }
        }
        if any {
            for (p, &(_, seed)) in ENEMY_AUTOPLACE_ARGS.iter().enumerate() {
                if sources[p].iter().any(|&s| s > 0.0) {
                    sources[p] = enemy_chunk_penalties(cx, cy, seed, &sources[p]);
                }
            }
        }
        // `* (1 - no_enemies_mode)` on the worms is `* 1`, exact.
        Self {
            probability: sources,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At `distance_factor` 0 the source is `min(ebp, 0.25)`, as on Gleba.
    #[test]
    fn a_zero_distance_factor_reads_the_field_capped_at_a_quarter() {
        for ebp in [-1000.0, -0.5, 0.0, 0.01, 0.2, 0.3] {
            assert_eq!(
                enemy_source(0.0, f32r(ebp), 100.0, 150.0),
                min2(f32r(ebp), 0.25)
            );
        }
    }

    /// The medium worm's factor is 0 until about 524 tiles from spawn at the
    /// default starting area, and its cap is 0.35.
    #[test]
    fn the_medium_worm_waits_for_distance() {
        assert_eq!(enemy_source(2.0, 0.2, 500.0, 150.0), 0.0);
        assert!(enemy_source(2.0, 0.2, 600.0, 150.0) > 0.0);
        assert_eq!(enemy_source(2.0, 1.0, 2000.0, 150.0), f32r(0.35));
    }

    /// A non-positive source passes through its batch unchanged.
    #[test]
    fn a_non_positive_source_passes_through() {
        let mut source = vec![NON_POSITIVE; 1024];
        source[7] = 0.2;
        let rp = enemy_chunk_penalties(3, -2, 6.0, &source);
        assert_eq!(rp[0], NON_POSITIVE);
        assert!(rp[7] <= 0.2 && rp[7] > 0.2 - f32r(0.1));
    }
}
