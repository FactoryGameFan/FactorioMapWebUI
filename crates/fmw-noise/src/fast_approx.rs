//! Paul Mineiro's `fastapprox` `log2` / `exp2` / `pow`, which the game's noise
//! machine uses inside its `^`, and the machine's `^` itself.
//!
//! Ported from `src/noise/fastApprox.ts`. A `^` the machine evaluates at run
//! time with an exponent that is not whole goes through these, so a ported
//! expression that takes one must too - matching them is what closes the last
//! ~1e-4 relative error. A `^` of two constants does not: see [`folded_cbrt`].
//!
//! **The rounding is per operation.** Both functions used to evaluate the whole
//! polynomial in double and round once at the end; the binary rounds after
//! every `fadd`/`fmul`/`fdiv`. The difference is ~1e-5 relative - invisible to
//! every tolerance-based fixture, and decisive for `voronoi_spot_noise` with
//! `distance_type = 'minkowski3'`, which goes 96/175 to 175/175 with it.
//!
//! The constants are written as `f32::from_bits` of the immediates in the
//! 2.1.12 arm64 disassembly rather than as decimals, so they cannot drift
//! through a decimal round-trip. Do not fold them into single expressions -
//! that reintroduces the double accumulation this module exists to prevent.

/// The one place this port's arithmetic could have differed from the
/// TypeScript's, and it is measured rather than assumed.
///
/// JavaScript has no f32 divide, so `src/noise/fastApprox.ts` writes
/// `f32(a / b)` - an f64 division narrowed afterwards. That is a DOUBLE
/// rounding, and in general it is not the same as the single-precision `fdiv`
/// the game issues and that this file writes. It cannot differ here, which was
/// established by brute force rather than by argument: both divisions have a
/// bounded divisor range (`mx + 0.35208871` lands in [0.852, 1.352] because
/// `mx` is a mantissa forced into [0.5, 1.0), and `4.842525 - z` lands in
/// (3.842, 4.843] because `z` is a fraction), so every reachable f32 divisor
/// can be enumerated.
///
/// All 5,435,075 divisors for `fast_log2` and all 2,427,401 for `fast_pow2`
/// give bit-identical results either way. Zero differences.
///
/// If a future primitive adds a division whose divisor range is not bounded,
/// re-run that enumeration before assuming the same holds.
const _DIVISION_ROUNDING_IS_MEASURED: () = ();

/// Paul Mineiro `fastlog2`, the first half of the game's run-time `pow`.
///
/// Not the noise machine's `log2` operator, which is a double-precision log2
/// (#531): that one is [`crate::eval::math::log2`].
#[must_use]
pub fn fast_log2(x: f32) -> f32 {
    let bits = x.to_bits();
    // `bits * 2^-23`. Done in f64 and narrowed, exactly as the TypeScript: the
    // product is exact in f64 (a power-of-two scale), so this is one rounding,
    // and casting `bits` to f32 first would round the mantissa away.
    let y = (f64::from(bits) * f64::from(f32::from_bits(0x3400_0000))) as f32;
    let mx = f32::from_bits((bits & 0x007f_ffff) | 0x3f00_0000);

    let mut acc = y + f32::from_bits(0xc2f8_7377);
    acc += mx * f32::from_bits(0xbfbf_bf75);
    acc + f32::from_bits(0xbfdc_e9a3) / (mx + f32::from_bits(0x3eb4_44f9))
}

/// Paul Mineiro `fastpow2`, the second half of the game's run-time `pow`.
#[must_use]
pub fn fast_pow2(p: f32) -> f32 {
    let clipp = if p < -126.0 { -126.0 } else { p };
    let z = (clipp - clipp.trunc()) + if p < 0.0 { 1.0 } else { 0.0 };

    let mut acc = clipp + f32::from_bits(0x42f2_8c51);
    acc += f32::from_bits(0x41dd_d2fe) / (f32::from_bits(0x409a_f5f8) - z);
    acc += z * f32::from_bits(0xbfbe_bc8d);

    // `Math.trunc(acc * 8388608) | 0` in the TypeScript. The multiply is f64
    // there (2^23 is exact, so it loses nothing), and `| 0` is JavaScript's
    // ToInt32, which WRAPS modulo 2^32 where Rust's `as i32` saturates.
    //
    // Reachable inputs cannot tell them apart: `clipp` is clamped at -126
    // below, and above, `acc` would have to exceed 2^31/2^23 = 256 for the
    // casts to differ, which needs `p` past 128 - beyond f32's exponent range
    // for the result anyway. Recorded because it IS a difference, not because
    // it is reachable.
    let scaled = (f64::from(acc) * 8_388_608.0).trunc();
    f32::from_bits(scaled as i64 as u32)
}

/// `x^p` via the fastapprox pair alone. `x` must be above 0: at 0 this gives a
/// tiny positive number, not 0. [`running_pow`] is the game's operator.
#[must_use]
pub fn fast_pow(x: f32, p: f32) -> f32 {
    crate::poison::f32_result(fast_pow2(p * fast_log2(x)))
}

/// `f32(1/3)`, bit pattern `0x3eaaaaab` - the exact multiplier the binary uses.
pub const ONE_THIRD_F32: f32 = f32::from_bits(0x3eaa_aaab);

/// The game's `x ^ p` at run time, for a `p` that is not a whole number.
///
/// Around the fastapprox pair the game tests the base (`pow::run`, 0x25267f0 in
/// 2.1.23): 0 of either sign gives +0, or +infinity for a negative `p`, and a
/// base below 0 or NaN gives NaN. Without the tests the pair returns finite
/// numbers there, such as 1.8e-13 for `0 ^ (1/3)` (#532).
#[must_use]
pub fn running_pow(x: f32, p: f32) -> f32 {
    if x > 0.0 {
        fast_pow(x, p)
    } else if x == 0.0 {
        if p < 0.0 {
            f32::INFINITY
        } else {
            0.0
        }
    } else {
        f32::NAN
    }
}

/// `x^(1/3)` as the game evaluates it at run time ([`running_pow`]).
///
/// **The exponent is `f32(1/3)`, not the double `1/3`, and that is worth 3.0%
/// of all inputs** (#163). The game reaches this through
/// `pow(float, float)` - both parameters are `float` and the multiply
/// by the exponent is `fmul s0, s0, s1` - so `0.3333333333333333` never
/// appears; `0.3333333432674408` does. At the 24 positions in
/// `oracle-fastpow.seed123456.json` chosen because the two differ, the double
/// scores 0/24 and this scores 24/24.
#[must_use]
pub fn fast_cbrt(x: f32) -> f32 {
    running_pow(x, ONE_THIRD_F32)
}

/// `x^(1/3)` as the game folds it when `x` is a CONSTANT, in f32. `x` must be
/// at least 0.
///
/// The noise compiler folds a `^` whose two operands are both constants. The
/// fold (`BinaryExpression<..., Folding::pow>::computeConstant`, 2.1.28 at
/// `0x1584770`) narrows both operands to f32, calls the exact f64
/// `Math::powPrecise`, and narrows the result. Only a `^` left for run time
/// goes through [`fast_cbrt`]. A map's `control:` sliders are constants to the
/// compiler, so an expression of those alone folds too (#261).
///
/// **The exponent is [`ONE_THIRD_F32`] here as well**, not 1/3, so this is not
/// `cbrt`: at 1e6 the two are 1.4e-7 apart, more than an f32 step.
///
/// **It is written as square roots so that no libm is involved.** `powf`
/// differs between hosts, and the module's copy is a third one (#327).
/// `f32(1/3)` is `0xaaaaab / 2^25`, so walking those bits from the lowest, with
/// one `sqrt` per bit, gives the power. IEEE 754 fixes the result of `sqrt` and
/// `*`, so the answer has the same bits everywhere. Each step halves the error
/// it was handed, so the f64 result is within a few units in its last place,
/// 29 bits below the f32 it is narrowed to.
#[must_use]
pub fn folded_cbrt(x: f32) -> f32 {
    /// The significand of [`ONE_THIRD_F32`], with its implicit top bit.
    const SIGNIFICAND: u32 = (ONE_THIRD_F32.to_bits() & 0x007f_ffff) | 0x0080_0000;
    /// `ONE_THIRD_F32 = SIGNIFICAND / 2^BITS`.
    const BITS: u32 = 25;
    let x = f64::from(x);
    let mut r = 1.0f64;
    for bit in 0..BITS {
        if (SIGNIFICAND >> bit) & 1 == 1 {
            r *= x;
        }
        r = r.sqrt();
    }
    crate::poison::f32_result(r as f32)
}

/// `x^1.5` as the game folds it when `x` is a CONSTANT, in f32.
///
/// The same fold as [`folded_cbrt`]: the exact f64 power of the f32 operand,
/// narrowed. It is written `x * sqrt(x)` so that no libm is involved, and is
/// within two units in the last place of the f64 result, 29 bits below the f32
/// it is narrowed to. NaN below 0 and infinity at infinity, as the game's.
#[must_use]
pub fn folded_three_halves(x: f32) -> f32 {
    let x = f64::from(x);
    crate::poison::f32_result((x * x.sqrt()) as f32)
}

/// The noise machine's `^` with a CONSTANT exponent, in f32.
///
/// It is **three different functions**, dispatched on the exponent: repeated
/// squaring for a whole number, exact `sqrt` for 0.5, and [`running_pow`]
/// otherwise. Settled against `oracle-fastpow.seed123456.json` at 123/123 per
/// branch (#161, #163), where the 0.5 case was a refutation of the then-current
/// model rather than a confirmation. Do not collapse these into one call.
///
/// A negative whole exponent is 1 over the squarings, so it is exact too, and a
/// base of -0 keeps its sign (#532, `oracle-noise-op-edges.json`). An exponent
/// that is itself a variable differs at 0.5 and at -0; no shipped expression
/// has one.
#[must_use]
pub fn noise_machine_pow(base: f32, exponent: f32) -> f32 {
    if exponent == 0.5 {
        return crate::poison::f32_result(base.sqrt());
    }
    if exponent.fract() != 0.0 {
        // Already bent inside `fast_pow`; bending again here would only make
        // the perturbation larger, not more detectable.
        return running_pow(base, exponent);
    }
    let mut result = 1.0f32;
    let mut b = base;
    let mut e = exponent.abs() as u32;
    while e > 0 {
        if e & 1 == 1 {
            result *= b;
        }
        b *= b;
        e >>= 1;
    }
    if exponent < 0.0 {
        result = 1.0 / result;
    }
    crate::poison::f32_result(result)
}
