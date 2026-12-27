//! Vulcanus's reusable helper closures, ported from
//! `src/noise/expressions/vulcanusHelpers.ts`.
//!
//! `vulcanus_detail_noise`, `vulcanus_plasma`, `vulcanus_threshold`,
//! `vulcanus_contrast`, `vulcanus_biome_noise`, the `vulcanus_scale_multiplier`
//! program constant, and the six `vulcanus_wobble_*` fields built from
//! `vulcanus_detail_noise`. Transcribed from
//! `space-age/prototypes/planet/planet-vulcanus-map-gen.lua` (helper section,
//! lines ~48-94 and ~399-425).
//!
//! These are the building blocks the rest of the Vulcanus tree calls, so they
//! land first: climate, biomes, elevation and the resource stack all read them,
//! and a transcription error here would arrive blended into every one of those
//! rather than localised.
//!
//! ## The two seed constants are one digit apart, and confusing them is silent
//!
//! `vulcanus_detail_noise` offsets its `seed1` parameter by `+ 12243`.
//! `vulcanus_plasma`'s FIRST basis term has a hardcoded `seed1 = 12643` that
//! does NOT depend on the function's `seed` parameter at all - only the SECOND
//! term uses `13423 + seed`. The two constants differ by a transposed digit.
//!
//! Getting either wrong produces a perfectly plausible noise field rather than
//! a slightly wrong one, so no residual-size check would flag it. They are
//! written down here and pinned by their own tests rather than trusted.
//!
//! ## The six wobbles are kept per tile
//!
//! The biomes read each wobble three times a tile, and the spawn and the
//! resources read them again, so each keeps its value ([`GridMemo`]). The other
//! helpers have one reader each and keep nothing.

use crate::at::At;
use crate::basis_noise::{tables_from_seed, BasisNoiseTables};
use crate::eval::ctx::EvalCtx;
use crate::eval::math::{clamp, f32r, slider_rescale};
use crate::eval::memo_grid::GridMemo;
use crate::eval::primitives::{basis_noise_expr_at, BasisExprParams};
use crate::multioctave_noise::{MultioctaveParams, Prepared};
use crate::poison;

/// `vulcanus_detail_noise` adds this to the `seed1` it is given.
const DETAIL_NOISE_SEED_OFFSET: u32 = 12_243;
/// `vulcanus_plasma`'s first basis term, hardcoded and independent of `seed`.
const PLASMA_SEED1_A: u32 = 12_643;
/// `vulcanus_plasma`'s second basis term adds this to `seed`.
const PLASMA_SEED1_B_BASE: u32 = 13_423;

/// `vulcanus_threshold(value, threshold) = (value - (1 - threshold)) * (1 / threshold)`.
///
/// Pure arithmetic with no noise and no seed dependency. The noise machine
/// evaluates it one f32 operation at a time (#521), so each step is rounded in
/// the Lua's order: `1 - threshold`, the subtraction, `1 / threshold`, then the
/// product. It is the reciprocal-then-multiply rather than a divide, because
/// those are not the same operation once a rounding lands between them. Both
/// arguments are narrowed first: they are f32 values in the game.
#[must_use]
pub fn threshold(value: f64, threshold: f64) -> f64 {
    let value = f32r(value);
    let threshold = f32r(threshold);
    let shifted = f32r(value - f32r(1.0 - threshold));
    f32r(shifted * f32r(1.0 / threshold))
}

/// `vulcanus_contrast(value, c) = clamp(value, c, 1) - c`.
///
/// Note the clamp's LOWER bound is `c` and the subtraction is of the same `c`,
/// so the result is zero below the knee rather than negative. A version that
/// clamped to `[0, 1]` and then subtracted would be a different function that
/// still looked plausible everywhere above the knee.
#[must_use]
pub fn contrast(value: f64, c: f64) -> f64 {
    // f32 knee and f32 subtraction (#521). The clamp itself is exact.
    let c = f32r(c);
    f32r(clamp(f32r(value), c, 1.0) - c)
}

/// `vulcanus_plasma(seed, scale, scale2, magnitude1, magnitude2)`, with both
/// basis terms' tables derived once.
///
/// `abs(A - B)` of two `basis_noise` calls at different scales and seeds. Both
/// terms are f32 values, so their difference is one f32 operation (#521); the
/// absolute value is exact. See
/// [`basis_noise_expr`](crate::eval::primitives::basis_noise_expr).
pub struct Plasma {
    a: BasisExprParams,
    b: BasisExprParams,
    tables_a: BasisNoiseTables,
    tables_b: BasisNoiseTables,
}

impl Plasma {
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> f64 {
        self.eval_at(At::point(x, y))
    }

    /// [`Self::eval`] at an [`At`] (#451).
    #[must_use]
    pub fn eval_at(&self, at: At) -> f64 {
        let a = basis_noise_expr_at(at, &self.a, &self.tables_a);
        let b = basis_noise_expr_at(at, &self.b, &self.tables_b);
        poison::f64_result(f32r(a - b).abs())
    }
}

/// One wobble field, kept per tile: the biomes, the spawn and the resources
/// each read it.
struct Wobble {
    noise: Prepared,
    memo: GridMemo<f32>,
}

impl Wobble {
    fn eval_at(&self, at: At) -> f64 {
        f64::from(self.memo.get(at, || self.noise.eval_at(at)))
    }
}

/// Vulcanus's shared helper layer, with every per-render table already derived.
pub struct VulcanusHelpers {
    seed0: u32,
    /// `vulcanus_scale_multiplier = slider_rescale(control:vulcanus_volcanism:frequency, 3)`.
    ///
    /// A program CONSTANT, not a field. Held as the f64 widening of the f32
    /// `slider_rescale` returns, because it is the numerator of
    /// `vulcanus_biome_noise`'s input scale and every biome field divides it.
    ///
    /// The neutral slider is `1`, giving exactly `1` here - confirmed against
    /// the oracle at the game's default preset, and NOT `0`.
    pub scale_multiplier: f64,
    wobble_x: Wobble,
    wobble_y: Wobble,
    wobble_large_x: Wobble,
    wobble_large_y: Wobble,
    wobble_huge_x: Wobble,
    wobble_huge_y: Wobble,
}

/// `1 / 50 / scale`, as the NOISE PROGRAM computes it (#293).
///
/// `vulcanus_detail_noise` and `vulcanus_plasma` are noise-FUNCTIONS, so this
/// division happens inside the noise machine in f32, one operation at a time -
/// not in Lua at data-load time. Computing it in f64 and narrowing once is a
/// different number, and it is the difference between `mountain_plasma` scoring
/// 10 of 38 and scoring 38 of 38 with worst residual exactly 0.
///
/// Neither `1 / 50` nor most callers' `scale` is exact in f32, so both
/// operations matter.
#[must_use]
fn input_scale_over_50(scale: f64) -> f64 {
    f64::from((1.0_f32 / 50.0_f32) / (scale as f32))
}

impl VulcanusHelpers {
    /// Build the layer for one evaluation context.
    #[must_use]
    pub fn new(ctx: &EvalCtx) -> Self {
        let seed0 = ctx.seed0;
        let scale_multiplier = f64::from(slider_rescale(ctx.vulcanus_volcanism_frequency, 3.0));
        let wobble = |seed1: u32, scale: f64, octaves: f64, magnitude: f64| Wobble {
            noise: Prepared::new(&detail_noise_params(
                seed0, seed1, scale, octaves, magnitude,
            )),
            memo: GridMemo::new(),
        };
        Self {
            seed0,
            scale_multiplier,
            // The six wobbles, verbatim from the Lua. Each pair differs ONLY in
            // its seed1 (`n` against `1000 + n`), so x and y are independent
            // noise at identical parameters.
            wobble_x: wobble(10, 1.0 / 8.0, 2.0, 4.0),
            wobble_y: wobble(1010, 1.0 / 8.0, 2.0, 4.0),
            wobble_large_x: wobble(20, 1.0 / 2.0, 2.0, 50.0),
            wobble_large_y: wobble(1020, 1.0 / 2.0, 2.0, 50.0),
            wobble_huge_x: wobble(30, 2.0, 2.0, 800.0),
            wobble_huge_y: wobble(1030, 2.0, 2.0, 800.0),
        }
    }

    /// `vulcanus_detail_noise(seed1, scale, octaves, magnitude)`.
    #[must_use]
    pub fn detail_noise(&self, seed1: u32, scale: f64, octaves: f64, magnitude: f64) -> Prepared {
        Prepared::new(&detail_noise_params(
            self.seed0, seed1, scale, octaves, magnitude,
        ))
    }

    /// `vulcanus_biome_noise(seed1, scale)`.
    ///
    /// The Lua gives this no `output_scale`, so it takes the native op's
    /// default of 1. Its `seed1` is used RAW - unlike
    /// [`detail_noise`](Self::detail_noise), there is no `+ 12243` here.
    #[must_use]
    pub fn biome_noise(&self, seed1: u32, scale: f64) -> Prepared {
        Prepared::new(&MultioctaveParams {
            seed0: self.seed0,
            seed1,
            octaves: 5.0,
            persistence: 0.65,
            input_scale: f64::from((self.scale_multiplier as f32) / (scale as f32)),
            output_scale: 1.0,
        })
    }

    /// `vulcanus_plasma(seed, scale, scale2, magnitude1, magnitude2)`.
    #[must_use]
    pub fn plasma(
        &self,
        seed: u32,
        scale: f64,
        scale2: f64,
        magnitude1: f64,
        magnitude2: f64,
    ) -> Plasma {
        Plasma {
            a: BasisExprParams {
                seed0: self.seed0,
                seed1: PLASMA_SEED1_A,
                input_scale: input_scale_over_50(scale),
                output_scale: magnitude1,
                offset_x: 0.0,
            },
            b: BasisExprParams {
                seed0: self.seed0,
                seed1: PLASMA_SEED1_B_BASE + seed,
                input_scale: input_scale_over_50(scale2),
                output_scale: magnitude2,
                offset_x: 0.0,
            },
            tables_a: tables_from_seed(self.seed0, PLASMA_SEED1_A),
            tables_b: tables_from_seed(self.seed0, PLASMA_SEED1_B_BASE + seed),
        }
    }

    /// `vulcanus_wobble_x`.
    #[must_use]
    pub fn wobble_x(&self, x: f64, y: f64) -> f64 {
        self.wobble_x_at(At::point(x, y))
    }

    /// [`Self::wobble_x`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_x_at(&self, at: At) -> f64 {
        self.wobble_x.eval_at(at)
    }
    /// `vulcanus_wobble_y`.
    #[must_use]
    pub fn wobble_y(&self, x: f64, y: f64) -> f64 {
        self.wobble_y_at(At::point(x, y))
    }

    /// [`Self::wobble_y`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_y_at(&self, at: At) -> f64 {
        self.wobble_y.eval_at(at)
    }
    /// `vulcanus_wobble_large_x`.
    #[must_use]
    pub fn wobble_large_x(&self, x: f64, y: f64) -> f64 {
        self.wobble_large_x_at(At::point(x, y))
    }

    /// [`Self::wobble_large_x`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_large_x_at(&self, at: At) -> f64 {
        self.wobble_large_x.eval_at(at)
    }
    /// `vulcanus_wobble_large_y`.
    #[must_use]
    pub fn wobble_large_y(&self, x: f64, y: f64) -> f64 {
        self.wobble_large_y_at(At::point(x, y))
    }

    /// [`Self::wobble_large_y`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_large_y_at(&self, at: At) -> f64 {
        self.wobble_large_y.eval_at(at)
    }
    /// `vulcanus_wobble_huge_x`.
    #[must_use]
    pub fn wobble_huge_x(&self, x: f64, y: f64) -> f64 {
        self.wobble_huge_x_at(At::point(x, y))
    }

    /// [`Self::wobble_huge_x`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_huge_x_at(&self, at: At) -> f64 {
        self.wobble_huge_x.eval_at(at)
    }
    /// `vulcanus_wobble_huge_y`.
    #[must_use]
    pub fn wobble_huge_y(&self, x: f64, y: f64) -> f64 {
        self.wobble_huge_y_at(At::point(x, y))
    }

    /// [`Self::wobble_huge_y`] at an [`At`] (#451).
    #[must_use]
    pub fn wobble_huge_y_at(&self, at: At) -> f64 {
        self.wobble_huge_y.eval_at(at)
    }
}

/// The `multioctave_noise{...}` parameters `vulcanus_detail_noise` expands to.
///
/// Free rather than a method so the `+ 12243` offset has exactly one home; both
/// [`VulcanusHelpers::new`] and [`VulcanusHelpers::detail_noise`] go through it.
fn detail_noise_params(
    seed0: u32,
    seed1: u32,
    scale: f64,
    octaves: f64,
    magnitude: f64,
) -> MultioctaveParams {
    MultioctaveParams {
        seed0,
        seed1: seed1 + DETAIL_NOISE_SEED_OFFSET,
        octaves,
        persistence: 0.6,
        input_scale: input_scale_over_50(scale),
        output_scale: magnitude,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> EvalCtx {
        EvalCtx::new(123_456)
    }

    /// The neutral volcanism slider puts the multiplier at exactly 1, which is
    /// what the oracle fixture carries at every position. If the ctx neutral
    /// were 0 in slider space this would not be 1.
    #[test]
    fn the_default_scale_multiplier_is_exactly_one() {
        assert_eq!(VulcanusHelpers::new(&ctx()).scale_multiplier, 1.0);
    }

    /// The detail-noise offset is `+ 12243` and the plasma constants are
    /// `12643` and `13423 + seed`. Asserted against the numbers rather than
    /// left to the fixture, because a wrong seed is a DIFFERENT field rather
    /// than a slightly wrong one and no residual check would see it.
    #[test]
    fn the_seed_constants_are_the_ones_the_lua_writes() {
        let p = detail_noise_params(123_456, 10, 1.0 / 8.0, 2.0, 4.0);
        assert_eq!(p.seed1, 12_253);

        let plasma = VulcanusHelpers::new(&ctx()).plasma(102, 2.5, 10.0, 125.0, 625.0);
        assert_eq!(plasma.a.seed1, 12_643);
        assert_eq!(plasma.b.seed1, 13_525);
    }

    /// The plasma's FIRST term ignores `seed` entirely. A port that threaded
    /// `seed` into both terms would still produce plausible noise, so this is
    /// the assertion that pins it.
    #[test]
    fn only_the_second_plasma_term_depends_on_the_seed() {
        let h = VulcanusHelpers::new(&ctx());
        let one = h.plasma(102, 2.5, 10.0, 125.0, 625.0);
        let two = h.plasma(777, 2.5, 10.0, 125.0, 625.0);
        assert_eq!(one.a.seed1, two.a.seed1);
        assert_ne!(one.b.seed1, two.b.seed1);
    }

    /// `1/50/scale` is not `scale/50`, and the two agree only at `scale = 1`.
    /// The wobbles use 1/8, 1/2 and 2, where they do not.
    #[test]
    fn the_input_scale_is_the_reciprocal_of_fifty_times_scale() {
        let p = detail_noise_params(1, 0, 1.0 / 8.0, 2.0, 4.0);
        // The noise program computes `1 / 50 / scale` in f32, one operation at
        // a time (#293), so this is 0.15999999642372131 and not 0.16.
        assert_eq!(p.input_scale, f64::from((1.0_f32 / 50.0_f32) / 0.125_f32));
        // Still discriminating: inverting the division lands somewhere else.
        assert_ne!(p.input_scale, (1.0 / 8.0) / 50.0);
        // And the f64 form this used to assert is a DIFFERENT number. That gap
        // is the whole of #293 - `1 / 8` is exact in f32, so the divisor is not
        // what moved; `1 / 50` is not, and neither is the quotient.
        assert_ne!(p.input_scale, 1.0 / 50.0 / (1.0 / 8.0));
    }

    /// `threshold` maps its own threshold to 0 and 1 to 1, which is the
    /// property every caller relies on.
    #[test]
    fn threshold_maps_the_knee_to_zero_and_one_to_one() {
        for t in [0.1, 0.25, 0.5, 0.9] {
            // f32 arithmetic (#521), so f32 precision.
            assert!(threshold(1.0 - t, t).abs() < 1e-6);
            assert!((threshold(1.0, t) - 1.0).abs() < 1e-6);
        }
    }

    /// `contrast` is zero at and below the knee and never negative, which a
    /// clamp to `[0, 1]` followed by `- c` would get wrong.
    #[test]
    fn contrast_is_zero_below_the_knee_and_never_negative() {
        let c = 0.3;
        assert_eq!(contrast(0.0, c), 0.0);
        assert_eq!(contrast(c, c), 0.0);
        assert_eq!(contrast(-5.0, c), 0.0);
        assert_eq!(contrast(1.0, c), f32r(1.0 - f32r(c)));
        assert!((contrast(1.0, c) - 0.7).abs() < 1e-6);
        for k in 0..100 {
            assert!(contrast(f64::from(k) * 0.02 - 0.5, c) >= 0.0);
        }
    }

    /// The x and y members of each wobble pair are independent fields, not the
    /// same field read twice. A copy-paste that built both from one seed shows
    /// here.
    ///
    /// A count rather than "differs at every point": `basis_noise` returns
    /// exactly zero on integer lattice points, so two independent fields CAN
    /// agree, and an all-or-nothing assertion would be measuring the sample
    /// grid rather than the seeds.
    #[test]
    fn each_wobble_pair_is_two_different_fields() {
        let h = VulcanusHelpers::new(&ctx());
        let mut differ = 0usize;
        for k in 0..64 {
            let (x, y) = (f64::from(k) * 13.5 - 300.0, f64::from(k) * -7.25 + 90.0);
            differ += usize::from(h.wobble_x(x, y) != h.wobble_y(x, y));
            differ += usize::from(h.wobble_large_x(x, y) != h.wobble_large_y(x, y));
            differ += usize::from(h.wobble_huge_x(x, y) != h.wobble_huge_y(x, y));
        }
        assert!(differ > 180, "only {differ} of 192 wobble readings differ");
    }

    /// `biome_noise` uses its `seed1` RAW, where `detail_noise` offsets by
    /// 12243. Reading the same number into both would be an easy and silent
    /// mistake, so it is pinned.
    #[test]
    fn biome_noise_does_not_apply_the_detail_noise_seed_offset() {
        let h = VulcanusHelpers::new(&ctx());
        let biome = h.biome_noise(10, 1.0);
        let detail = h.detail_noise(10, 1.0, 5.0, 1.0);
        let mut differ = 0usize;
        for k in 1..33 {
            let (x, y) = (f64::from(k) * 5.5, f64::from(k) * -3.0);
            differ += usize::from(biome.eval(x, y) != detail.eval(x, y));
        }
        assert!(differ > 28, "only {differ} of 32 readings differ");
    }
}
