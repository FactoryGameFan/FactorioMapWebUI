//! `variable_persistence_multioctave_noise` -
//! `NoiseOperations::VariablePersistenceMultioctaveNoise`.
//!
//! Ported from `src/noise/variablePersistenceMultioctaveNoise.ts`; derivation
//! in `docs/noise/variable-persistence-multioctave-noise-NOTES.md`. This is the
//! op the elevation tree uses (nauvis `make_0_12like_lakes`). Its defining
//! feature: `persistence` is spatially varying - a noise expression the game
//! evaluates per tile - so the caller supplies it per point.
//!
//! N octaves of `basis_noise` sharing one `(seed0, seed1)`, each halving the
//! input scale and weighted by a power of the per-tile persistence, combined in
//! Horner order so octave k carries weight `p^(N-1-k)`, every step rounded to
//! f32. No RMS normalisation - it is the raw weighted sum times a `2^N` gain.
//!
//! **There is NO per-octave x shift.** The port once carried a fitted `-7936`,
//! which is `-31 * 256` and so names the same field as zero; `::run`'s octave
//! loop reloads the x/y offsets from the same two constant slots every
//! iteration and has no counter-scaled term. In f64 removing it changes
//! nothing; in f32 it is the difference between 3.6e-1 and bit-exact.

use crate::at::At;
use crate::basis_noise::{
    basis_noise, basis_noise_grid, grid_coordinate, tables_from_seed, BasisNoiseTables,
};

/// Parameters for [`variable_persistence_multioctave_noise`]. `f64` for the
/// same reason as [`crate::multioctave_noise::MultioctaveParams`].
#[derive(Clone, Copy, Debug)]
pub struct VariablePersistenceParams {
    /// Map seed.
    pub seed0: u32,
    /// Per-call seed selector.
    pub seed1: u32,
    /// Octave count (>= 1).
    pub octaves: u32,
    /// Base input scale; octave 0 uses `input_scale / 2`.
    pub input_scale: f64,
    /// Overall output multiplier (the op additionally applies a `2^octaves` gain).
    pub output_scale: f64,
    /// World-space x translation applied to every octave.
    pub offset_x: f64,
}

/// The per-octave scales and the folded output gain.
pub struct VariablePersistenceTerms {
    scales: Vec<f32>,
    gain: f32,
    offset_x: f64,
}

/// Derive the per-octave input scales and the `output_scale * 2^N` gain.
#[must_use]
pub fn terms(params: &VariablePersistenceParams) -> VariablePersistenceTerms {
    // `2^octaves` is exact in f64 for every reachable octave count, so the
    // product is one f64 multiply narrowed once - matching the TypeScript,
    // where both operands are JavaScript numbers.
    let gain = (params.output_scale * f64::from(2u32.pow(params.octaves))) as f32;

    let mut scale = (params.input_scale as f32) * 0.5;
    let mut scales = Vec::with_capacity(params.octaves as usize);
    for _ in 0..params.octaves {
        scales.push(scale);
        scale *= 0.5;
    }
    VariablePersistenceTerms {
        scales,
        gain,
        offset_x: params.offset_x,
    }
}

/// Evaluate the op at `(x, y)` with a per-tile `persistence`.
///
/// Horner order exactly as the game's `run` does it: add the octave, then
/// multiply the running accumulator by the tile's persistence - except after
/// the last octave.
///
/// Note the two coordinates are NOT symmetric, and that mirrors the
/// TypeScript rather than being an oversight. `x + offset_x` is a sum of two
/// f64s narrowed to f32 before the scale multiply, while `y * scale` is an f64
/// multiply of the un-narrowed `y` that is narrowed afterwards. Making them
/// match would change which point is evaluated.
///
/// ## `persistence` is f64, and it took a NEW fixture to find that out (#226)
///
/// It was `f32` from phase 1 until phase 6, matching neither the TypeScript -
/// where `acc = f32(acc * persistence)` multiplies an f32 accumulator by an
/// un-narrowed JavaScript number - nor, as it turns out, the game.
///
/// **No fixture in the tree could see it, and that is measured rather than
/// argued.** `oracle-variable-persistence-multioctave`'s captured
/// `persistenceField` is `0.35 + 0.25 * basis_noise{...}` evaluated in the
/// noise machine, so all 38 of its values are exactly f32; at an f32-exact
/// persistence the two forms are bit-identical, and that test scores 152/152
/// either way. It is the same shape as #191 and #309: a narrowing the fixtures
/// agree on because the fixtures only ever offer values already on the grid.
///
/// What DOES discriminate is `oracle-multioctave-wrappers`'s
/// `amplitudeCorrected` section, because those cases pass a raw program
/// constant - `0.7`, which is not f32-exact - straight in as the persistence.
/// The game holds it as an f32, and [`AmplitudeCorrectedGame`] narrows it
/// before it reaches this function (#254). Every caller now passes an f32-exact
/// persistence, so the operand width here no longer changes a shipped value.
#[must_use]
pub fn eval(
    x: f64,
    y: f64,
    persistence: f64,
    terms: &VariablePersistenceTerms,
    tables: &BasisNoiseTables,
) -> f32 {
    let xo = (x + terms.offset_x) as f32;
    // `y` is narrowed for the same reason `x` is: the noise machine holds its
    // coordinate values at f32, so the scale multiply is an f32 operation on
    // both operands. `x` was always narrowed here through the `offset_x` add;
    // `y` had no add to narrow it and so was silently multiplied in f64 (#191).
    let yf = y as f32;
    let last = terms.scales.len().saturating_sub(1);
    let mut acc = 0.0f32;
    for (k, &scale) in terms.scales.iter().enumerate() {
        let xk = xo * scale;
        let yk = yf * scale;
        acc += basis_noise(f64::from(xk), f64::from(yk), tables);
        if k < last {
            // f32 accumulator times an f64 persistence, narrowed once - the
            // TypeScript's `f32(acc * persistence)`. Widening `acc` here rather
            // than narrowing `persistence` is the whole content of the note
            // above; do not "simplify" it back to an f32 multiply.
            acc = (f64::from(acc) * persistence) as f32;
        }
    }
    acc * terms.gain
}

/// Evaluate `variable_persistence_multioctave_noise`, deriving tables and terms
/// per call. Use [`terms`] plus [`eval`] when sweeping a grid.
#[must_use]
pub fn variable_persistence_multioctave_noise(
    x: f64,
    y: f64,
    persistence: f64,
    params: &VariablePersistenceParams,
) -> f32 {
    let tables = tables_from_seed(params.seed0, params.seed1);
    eval(x, y, persistence, &terms(params), &tables)
}

/// Free variables of `amplitude_corrected_multioctave_noise`.
pub struct AmplitudeCorrectedParams {
    /// Map seed (basis seed word).
    pub seed0: u32,
    /// Per-call seed selector.
    pub seed1: u32,
    /// Octave count.
    pub octaves: u32,
    /// Noise units per world tile.
    pub input_scale: f64,
    /// World-space x translation applied before `input_scale`.
    pub offset_x: f64,
    /// The persistence the correction is computed for, and the one the octave
    /// stack below runs at.
    pub persistence: f64,
    /// Target amplitude the correction normalises to.
    pub amplitude: f64,
}

/// Evaluate the op at world tile `(x, y)` the way map generation does: through
/// the CHUNK-GRID path (#451).
///
/// Read off 2.1.20's `VariablePersistenceMultioctaveNoise::run` (0x251b390)
/// and graded against `test/fixtures/oracle-quick-vp-grid.seed123456.json`.
/// Each octave is one grid `basis_noise` call - origin = the tile's chunk
/// origin plus the offsets, added in f32; step 1; the octave's own input
/// scale; output scale 1 - adding into one buffer, which `run` then multiplies
/// by the tile's persistence, except after the last octave, and finally by the
/// gain.
///
/// **The persistence multiply is f32 here, unlike [`eval`]'s.** On the grid
/// the buffer and the persistence are both noise registers, which are f32, and
/// the disassembly is a plain `mulss`. [`eval`] still takes an f64, as the
/// TypeScript did; see its note.
#[must_use]
pub fn eval_grid(
    chunk: (i32, i32),
    index: (u32, u32),
    persistence: f32,
    offset_y: f32,
    terms: &VariablePersistenceTerms,
    tables: &BasisNoiseTables,
) -> f32 {
    let ((cx, cy), (i, r)) = (chunk, index);
    let origin = (cx as f32 + terms.offset_x as f32, cy as f32 + offset_y);
    let last = terms.scales.len().saturating_sub(1);
    let mut acc = 0.0f32;
    for (k, &scale) in terms.scales.iter().enumerate() {
        let nx = grid_coordinate(i, 1.0, origin.0, scale);
        let ny = grid_coordinate(r, 1.0, origin.1, scale);
        acc += basis_noise_grid(nx, ny, tables) * 1.0;
        if k < last {
            acc *= persistence;
        }
    }
    acc * terms.gain
}

/// [`eval`] at an [`At`]: the chunk-grid path for a tile, the point path
/// otherwise. On the grid the persistence is a noise register, so it is
/// narrowed to f32 first; see [`eval_grid`].
#[must_use]
pub fn eval_at(
    at: At,
    persistence: f64,
    terms: &VariablePersistenceTerms,
    tables: &BasisNoiseTables,
) -> f32 {
    match at {
        At::Point { x, y } => eval(x, y, persistence, terms, tables),
        At::Grid { cx, cy, i, r } => {
            eval_grid((cx, cy), (i, r), persistence as f32, 0.0, terms, tables)
        }
    }
}

/// `amplitude_corrected_multioctave_noise` as the game evaluates it: 152 of
/// 152 on `oracle-multioctave-wrappers`.
///
/// The Lua wrapper derives an `output_scale` that normalises a
/// variable-persistence stack to a target amplitude, then delegates.
///
/// Two terms, and neither is enough alone:
///
/// - **The persistence is an f32 constant slot.** The op's Horner step
///   multiplies by `f32(0.8)`, not by the double `0.8`.
/// - **The `output_scale` transform is folded in f32, in the Lua's order**:
///   `((1 - p) / 2^octaves) / (1 - p^octaves) * amplitude`, each op rounded to
///   f32, with `p^octaves` the f64 `powf` of the f32 `p`, narrowed. The noise
///   machine's own square-and-multiply `pow` is NOT it: on Aquilo's elevation
///   it scored 901 of 1,024 where this scores 1,024.
///
/// Measured 2026-10-23 on the wrapper fixture's 152 points: the f64 transform
/// with an f32 persistence scores 122 (in either of two operation orders, and
/// with `amplitude` narrowed too); this form scores 152. The f32 persistence
/// alone scores 89 and the f32 transform alone 84, so each half was tried
/// before and only the pair closes it.
///
/// The port first copied the TypeScript's f64 transform, which is 81 of 152.
/// Aquilo, then Nauvis, then `elevation_lakes` and `elevation_island` moved to
/// this form, and the f64 one was deleted with its last caller (#254).
///
/// At `p == 1` the closed form is 0/0, as it is in the Lua. Every caller
/// passes a constant persistence below 1.
///
/// Built once per render: the seed tables and the octave terms are derived
/// here, not per position.
pub struct AmplitudeCorrectedGame {
    terms: VariablePersistenceTerms,
    tables: BasisNoiseTables,
    persistence: f32,
}

impl AmplitudeCorrectedGame {
    #[must_use]
    pub fn new(params: &AmplitudeCorrectedParams) -> Self {
        let p = params.persistence as f32;
        let n = params.octaves;
        let gain_base = (1.0 - p) / (2u32.pow(n) as f32);
        let series = 1.0 - (f64::from(p).powf(f64::from(n)) as f32);
        let output_scale = gain_base / series * (params.amplitude as f32);
        Self {
            terms: terms(&VariablePersistenceParams {
                seed0: params.seed0,
                seed1: params.seed1,
                octaves: n,
                input_scale: params.input_scale,
                output_scale: f64::from(output_scale),
                offset_x: params.offset_x,
            }),
            tables: tables_from_seed(params.seed0, params.seed1),
            persistence: p,
        }
    }

    /// The op at an [`At`]: the chunk-grid path for a tile, the point path
    /// otherwise.
    #[must_use]
    pub fn eval_at(&self, at: At) -> f32 {
        // The grid convention lives in the free `eval_at`; the persistence is
        // already an f32 here, so its narrowing on the grid path is a no-op.
        eval_at(at, f64::from(self.persistence), &self.terms, &self.tables)
    }
}

#[cfg(test)]
mod amplitude_corrected_libm_pins {
    /// `f64::from(p as f32).powf(n)` is the series term
    /// `AmplitudeCorrectedGame::new` narrows, and it leans on the host's libm.
    /// These are the correctly rounded f64 bits of the exact rational power
    /// (computed with Python `fractions`, 2026-10-23), for every (p, n) the
    /// wrapper fixture and Aquilo's `random_island_peaks` use. A host whose
    /// `pow` is off by an ULP fails HERE, naming its cause, rather than as a
    /// one-in-N miss in a frozen count.
    #[test]
    fn the_series_term_powf_is_correctly_rounded_on_this_host() {
        for (p, n, f64_bits, f32_bits) in [
            (0.7f64, 2.0f64, 0x3fdf_5c28_e3d7_0a40u64, 0x3efa_e147u32),
            (0.7, 4.0, 0x3fce_bb98_a4c2_f847, 0x3e75_dcc5),
            (0.6, 6.0, 0x3fa7_e34b_f3e0_37ac, 0x3d3f_1a60),
            (0.85, 3.0, 0x3fe3_a6e9_9493_74c9, 0x3f1d_374d),
            (0.8, 6.0, 0x3fd0_c6f7_b9e0_610e, 0x3e86_37be),
        ] {
            let v = f64::from(p as f32).powf(n);
            assert_eq!(v.to_bits(), f64_bits, "powf({p} as f32, {n}) f64 bits");
            assert_eq!((v as f32).to_bits(), f32_bits, "powf({p}, {n}) f32 bits");
        }
    }
}
