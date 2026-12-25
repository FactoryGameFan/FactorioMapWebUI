//! Factorio's `spot_noise` spot-selection phase, ported from
//! `src/noise/spotSelection.ts`. See `docs/noise/spot-noise-NOTES.md`,
//! "Spot selection - SOLVED".
//!
//! Sits on top of the candidate RNG in [`crate::spot_candidates`] and turns a
//! region's infinite candidate stream into the finite list of spots the game
//! renders. Verified against Factorio 2.1.11 across 55 probe configurations:
//!
//! 1. **Dart throw.** Walk candidates in generation order. A candidate is
//!    accepted if its squared distance to every previously accepted spot is at
//!    least a threshold that starts at `spacing^2` and is multiplied by 15/16
//!    on every rejection. The walk ends when
//!    `candidate_spot_count * skip_span` spots have been accepted.
//! 2. **Skip.** The expression keeps accepted spots `skip_offset`,
//!    `skip_offset + skip_span`, ... (`generateSpotList`). Below the span that
//!    is the set `j mod skip_span == skip_offset`; at or past it, the first
//!    `skip_offset` spots are dropped and the rest are kept every `skip_span`.
//! 3. **Target.** The regional quantity target is the mean of
//!    `density_expression` over the set's accepted spots, times the region
//!    area.
//! 4. **Trim.** Stable-sort the set by favorability descending, then keep spots
//!    while the accumulated quantity is under target. With
//!    `hard_region_target_quantity` the last kept spot's quantity is cut to hit
//!    the target exactly, and its cone shrinks self-similarly - radius and peak
//!    both scale by `(q'/q)^(1/3)`.
//!
//! ## Every step runs in f32
//!
//! The dart throw's threshold too: see [`select_spots`].
//!
//! The 2.1.28 binary's spot-list generator (`0x259fe70` to `0x25a0080`) sums
//! the density, divides by the count, multiplies by the squared region size,
//! accumulates and cuts, all in f32. The sum matters: an f64 one left 120 of
//! the 14,980 starting-patch positions one f32 step off (#261).
//!
//! **With a hard target, EVERY kept spot goes through the shrink**, cut or not.
//! The cube root is the running fastapprox one, and it does not return 1 for 1,
//! so an uncut spot's cone is a hair off its full size.
//! `reproduces_the_games_resource_patches_at_moved_controls_bit_for_bit` grades
//! that: leaving uncut spots alone costs 86 of its positions.

use crate::fast_approx::fast_cbrt;
use crate::poison;
use crate::spot_candidates::{spot_seed_word, SpotPoint, SpotRegionKey};
use crate::taus88::{seeded_state, taus88_next};

/// Per-rejection decay of the SQUARED spacing threshold.
///
/// Measured exactly: `sqrt(15/16)` on distances beat `61/63` and `e^(-1/31)` on
/// 12 of 12 discriminating seeds. The game works in squared space and knocks
/// 1/16 off per rejection. An f32 holds it exactly.
const SPACING_SQ_DECAY: f32 = 15.0 / 16.0;

/// Safety valve only. The game showed no cap through ~170 tried candidates, but
/// a degenerate config - huge spacing, tiny region - must not spin forever.
const MAX_TRIED: usize = 100_000;

/// A spot expression: quantity per unit area, spot quantity or favorability,
/// evaluated at a spot position.
pub type SpotExpression<'a> = &'a dyn Fn(f64, f64) -> f64;

/// A batched spot-quantity expression, evaluated over a whole skip set at once.
pub type SpotQuantityBatch<'a> = &'a dyn Fn(&[SpotPoint]) -> Vec<f64>;

/// One selected spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectedSpot {
    pub x: i64,
    pub y: i64,
    pub quantity: f64,
    /// 1 without a hard target. With one, `(q'/q)^(1/3)` by [`fast_cbrt`], which
    /// is not quite 1 for an uncut spot either.
    /// Multiply the spot's radius by this when rendering the cone.
    pub cone_scale: f64,
}

/// The expressions and knobs of one `spot_noise` call.
pub struct SpotSelectParams<'a> {
    pub region_size: u64,
    pub candidate_spot_count: usize,
    /// `suggested_minimum_candidate_point_spacing`.
    pub spacing: f64,
    pub skip_span: usize,
    pub skip_offset: usize,
    pub hard_region_target_quantity: bool,
    /// Quantity per unit area, evaluated at accepted spot positions.
    pub density: SpotExpression<'a>,
    pub quantity: SpotExpression<'a>,
    pub favorability: SpotExpression<'a>,
    /// Optional batched spot quantity, evaluated over ALL skip-set accepted
    /// spots at once in acceptance order, before the sort and trim. Overrides
    /// `quantity` when present.
    ///
    /// Needed for a `spot_quantity_expression` containing a `random_penalty` -
    /// a batch op whose per-spot value depends on the whole spot list and its
    /// order, which the game evaluates at the skip-set spots as one batch. The
    /// returned slice aligns with the input spots.
    pub quantity_batch: Option<SpotQuantityBatch<'a>>,
}

/// The spots of one region, in favorability order - the order the trim ran in.
#[must_use]
pub fn select_spots(key: &SpotRegionKey, p: &SpotSelectParams) -> Vec<SelectedSpot> {
    let span = p.skip_span.max(1);
    let rs = p.region_size as i64;
    let half = (p.region_size / 2) as i64;
    let needed = p.candidate_spot_count * span;

    // The candidate stream, drawn lazily rather than through
    // `spot_candidate_points`, because the walk length is not known in advance.
    let mut st = seeded_state(spot_seed_word(key));

    // Phase 1: dart throw with a decaying squared threshold.
    let mut accepted: Vec<SpotPoint> = Vec::new();
    // In f32, as the game has it, and it decides spots: the ore patches' spacing
    // is 32 * sqrt(2), whose square is 2048 exactly. In f32 it comes out just
    // under and in f64 just over, so only f64 refuses a candidate exactly 2048
    // off (#535).
    let spacing = p.spacing as f32;
    let mut spacing_sq = spacing * spacing;
    let mut tried = 0usize;
    while accepted.len() < needed && tried < MAX_TRIED {
        tried += 1;
        let x = key.region_x * rs + (u64::from(taus88_next(&mut st)) % p.region_size) as i64 - half;
        let y = key.region_y * rs + (u64::from(taus88_next(&mut st)) % p.region_size) as i64 - half;
        let mut ok = true;
        for a in &accepted {
            // Exact in f32 wherever it can matter: the offsets are whole and
            // the widest spacing's square, 1500^2, is below 2^24.
            let dx = (x - a.x) as f32;
            let dy = (y - a.y) as f32;
            if dx * dx + dy * dy < spacing_sq {
                ok = false;
                break;
            }
        }
        if ok {
            accepted.push(SpotPoint { x, y });
        } else {
            spacing_sq *= SPACING_SQ_DECAY;
        }
    }

    // Phase 2: this expression's skip set. `generateSpotList` copies the
    // accepted indices `skip_offset, skip_offset + skip_span, ...`. That is
    // `j % span == skip_offset` only while the offset is below the span;
    // Gleba's `gleba_simple_spot` runs offset 1 with span 1, which keeps every
    // accepted spot but the first (#489).
    let mine: Vec<SpotPoint> = accepted
        .iter()
        .enumerate()
        .filter(|&(j, _)| j >= p.skip_offset && (j - p.skip_offset).is_multiple_of(span))
        .map(|(_, a)| *a)
        .collect();

    // Phase 3: the regional target, from density at the set's own spots.
    let target: f32 = if mine.is_empty() {
        0.0
    } else {
        // f32 throughout, as the module header says.
        let sum: f32 = mine.iter().fold(0.0, |sum, a| {
            sum + (p.density)(a.x as f64, a.y as f64) as f32
        });
        ((rs * rs) as f32) * (sum / mine.len() as f32)
    };

    let batched = p.quantity_batch.map(|f| f(&mine));

    // Phase 4: stable sort by favorability descending, then accumulate to
    // target.
    let mut ranked: Vec<(usize, SpotPoint, f64)> = mine
        .iter()
        .enumerate()
        .map(|(j, a)| (j, *a, (p.favorability)(a.x as f64, a.y as f64)))
        .collect();
    ranked.sort_by(|a, b| {
        // Written as the TypeScript comparator rather than as a key, because
        // `b.fav - a.fav || a.j - b.j` treats a NaN difference as falsy and
        // falls through to index order. The `else` arm below does the same.
        // No reachable favorability expression produces a NaN; if one ever did,
        // this comparator would stop being a total order and Rust's sort would
        // panic rather than silently misorder, which is the better failure.
        let d = b.2 - a.2;
        if d < 0.0 {
            std::cmp::Ordering::Less
        } else if d > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            a.0.cmp(&b.0)
        }
    });

    let mut out = Vec::new();
    let mut acc = 0.0f32;
    for (j, spot, _) in ranked {
        if acc >= target {
            break;
        }
        let mut q = match &batched {
            Some(values) => values[j],
            None => (p.quantity)(spot.x as f64, spot.y as f64),
        } as f32;
        // The game skips a spot with non-positive quantity or radius - "not
        // emitted, not counted toward the target". Near spawn, regular resource
        // density fades to 0 so its spots get quantity 0; emitting them renders
        // a degenerate flat cone across the whole cull radius. Skipping BEFORE
        // the accumulation is what keeps a zero spot from consuming the budget.
        if q <= 0.0 {
            continue;
        }
        let mut cone_scale = 1.0;
        if p.hard_region_target_quantity {
            // Every kept spot, not only the one that is cut: see the header.
            let left = target - acc;
            let kept = if q < left { q } else { left };
            cone_scale = f64::from(fast_cbrt(kept / q));
            q = kept;
        }
        out.push(SelectedSpot {
            x: poison::i64_result(spot.x),
            y: spot.y,
            quantity: f64::from(q),
            cone_scale,
        });
        acc += q;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: SpotRegionKey = SpotRegionKey {
        seed0: 123_456,
        seed1: 100,
        region_x: 0,
        region_y: 0,
    };

    fn params<'a>(
        density: SpotExpression<'a>,
        quantity: SpotExpression<'a>,
        favorability: SpotExpression<'a>,
        quantity_batch: Option<SpotQuantityBatch<'a>>,
    ) -> SpotSelectParams<'a> {
        SpotSelectParams {
            region_size: 1024,
            candidate_spot_count: 21,
            spacing: 45.254_833_995_939_045,
            skip_span: 1,
            skip_offset: 0,
            hard_region_target_quantity: false,
            density,
            quantity,
            favorability,
            quantity_batch,
        }
    }

    /// A spot with non-positive quantity is skipped rather than emitted. Near
    /// spawn the regular resource density fades to 0, so this is the ordinary
    /// case rather than an edge one.
    #[test]
    fn emits_no_spot_whose_quantity_is_non_positive() {
        let one = |_: f64, _: f64| 1.0;
        let step = |x: f64, _: f64| if x > 0.0 { 1000.0 } else { 0.0 };
        let out = select_spots(&KEY, &params(&one, &step, &one, None));
        assert!(!out.is_empty(), "the x>0 spots must survive");
        assert!(out.iter().all(|s| s.quantity > 0.0));
    }

    /// An offset at or past the span drops the first `skip_offset` accepted
    /// spots and keeps the rest (#489). Under constant density the trim keeps
    /// every spot, so offset 1 with span 1 is offset 0 minus its first spot,
    /// which is what the game's constant-favorability arm showed
    /// (`docs/noise/spot-noise-NOTES.md`). The old `j % span == offset`
    /// filter kept nothing here.
    #[test]
    fn an_offset_past_the_span_drops_the_first_spots() {
        let one = |_: f64, _: f64| 1.0;
        let q = |_: f64, _: f64| 10.0;
        let at = |offset: usize, span: usize| {
            let mut p = params(&one, &q, &one, None);
            p.skip_offset = offset;
            p.skip_span = span;
            select_spots(&KEY, &p)
        };
        let all = at(0, 1);
        assert_eq!(all.len(), 21);
        assert_eq!(at(1, 1), all[1..].to_vec());
        assert_eq!(at(5, 1), all[5..].to_vec());
        // Below the span the rule is the old one: offset 1 of span 3 keeps
        // accepted spots 1, 4, 7, ... of the 63 the walk accepts.
        let span3 = at(1, 3);
        assert_eq!(span3.len(), 21);
    }

    #[test]
    fn emits_nothing_when_every_quantity_is_zero() {
        let one = |_: f64, _: f64| 1.0;
        let zero = |_: f64, _: f64| 0.0;
        assert!(select_spots(&KEY, &params(&one, &zero, &one, None)).is_empty());
    }

    /// The same guard applies to a batched quantity, which is the path a
    /// `random_penalty`-bearing expression takes.
    #[test]
    fn skips_non_positive_quantities_from_a_batch_too() {
        let one = |_: f64, _: f64| 1.0;
        let zero = |_: f64, _: f64| 0.0;
        let batch = |spots: &[SpotPoint]| -> Vec<f64> {
            spots
                .iter()
                .map(|s| if s.x > 0 { 1000.0 } else { 0.0 })
                .collect()
        };
        let out = select_spots(&KEY, &params(&one, &zero, &one, Some(&batch)));
        assert!(!out.is_empty());
        assert!(out.iter().all(|s| s.quantity > 0.0));
    }

    /// The batch is evaluated over the skip set in ACCEPTANCE order, and
    /// indexed by acceptance index rather than by rank. Getting that wrong
    /// would pair each spot with another spot's quantity, which is invisible
    /// when every quantity is equal.
    #[test]
    fn a_batched_quantity_is_indexed_by_acceptance_order() {
        let one = |_: f64, _: f64| 1.0;
        let zero = |_: f64, _: f64| 0.0;
        // Favorability reverses acceptance order, so rank and acceptance index
        // disagree for every spot.
        let fav = |x: f64, _: f64| -x;
        let batch = |spots: &[SpotPoint]| -> Vec<f64> {
            // A distinct, position-derived quantity per spot.
            spots.iter().map(|s| 1000.0 + s.x as f64).collect()
        };
        let out = select_spots(&KEY, &params(&one, &zero, &fav, Some(&batch)));
        assert!(!out.is_empty());
        for s in &out {
            assert_eq!(
                s.quantity,
                1000.0 + s.x as f64,
                "spot {s:?} got another's q"
            );
        }
    }

    /// Rejection decays the threshold, so a spacing far larger than the region
    /// still fills its quota rather than spinning to `MAX_TRIED`.
    #[test]
    fn a_huge_spacing_still_fills_the_quota_because_the_threshold_decays() {
        let one = |_: f64, _: f64| 1.0;
        let q = |_: f64, _: f64| 10_000.0;
        let mut p = params(&one, &q, &one, None);
        p.spacing = 20_000.0;
        p.candidate_spot_count = 6;
        let out = select_spots(&KEY, &p);
        assert!(!out.is_empty(), "the decay must let candidates through");
    }
}
