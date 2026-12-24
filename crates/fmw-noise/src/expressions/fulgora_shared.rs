//! Fulgora's shared layer, ported from
//! `src/noise/expressions/fulgoraShared.ts`.
//!
//! The Voronoi grid constant, the wobble fields that distort the grid's input
//! coordinates, the offset and distorted coordinates the cell layer samples at,
//! and the two starting cones that carve out spawn. Transcribed from
//! `space-age/prototypes/planet/planet-fulgora-map-gen.lua` lines 22-124, which
//! is byte-identical 2.1.12 -> 2.1.14.
//!
//! ## No memo, because the whole chain is evaluated at one point
//!
//! The TypeScript wraps every field in `memoXY`, and it has to: it builds a DAG
//! of lazy closures, and `wobbleX` alone is read by `wx`, by both starting
//! cones, and - through `wobbleMask` - by `wy`, so an unmemoized read would run
//! its four octaves several times per pixel.
//!
//! This port evaluates the whole chain top to bottom in one pass and keeps the
//! intermediates in locals. That is what the memo achieves, with no cache, no
//! `&mut` plumbing and no borrow dance - and it is bit-identical, because a memo
//! hit returns the value the function computed rather than recomputing it.
//! Every read in this layer is at the SAME `(x, y)` as the point being
//! evaluated, checked field by field, which is what makes the substitution
//! legitimate; a field that read a neighbour would need the cache back.

use crate::at::At;
use crate::eval::math::{clamp, f32r, slider_to_linear};
use crate::expressions::starting_spot_at_angle::{starting_spot_at_angle, AngleTrig, StartingSpot};
use crate::multioctave_noise::{MultioctaveParams, Prepared};
use crate::poison;

/// `seed1` for `fulgora_wobble_x`: `crc32(utf8("fulgora_wobble_x"))`.
///
/// The game hashes a string `seed1` with a standard CRC32. Resolved once and
/// written down rather than computed, the way the TypeScript does it - and
/// **computed, never guessed**: a wrong seed produces a perfectly plausible map
/// that no residual-size check would flag, because it is a different noise
/// field rather than a slightly wrong one.
const SEED1_WOBBLE_X: u32 = 686_434_221; // 0x28EA27AD
/// `crc32(utf8("fulgora_wobble_y"))`.
const SEED1_WOBBLE_Y: u32 = 1_609_373_499; // 0x5FED173B

/// The free variables Fulgora's shared layer reads.
///
/// `seed0` is `map_seed` as the noise program sees it - the FULGORA SURFACE
/// seed, not the user's map seed. Derive it with `surface_seed_for_planet`
/// before constructing. Getting this wrong scores 0.5% overlap against the
/// preview PNGs where the right one scores 99.9%, and nothing about the wrong
/// run announces itself as a seed problem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FulgoraCtx {
    pub seed0: u32,
    /// `control:fulgora_islands:frequency` (wire value). Neutral is 1.
    pub islands_frequency: f64,
    /// `control:fulgora_islands:size` (wire value). Neutral is 1.
    pub islands_size: f64,
}

impl FulgoraCtx {
    /// Neutral sliders at a given surface seed.
    #[must_use]
    pub fn new(seed0: u32) -> Self {
        Self {
            seed0,
            islands_frequency: 1.0,
            islands_size: 1.0,
        }
    }
}

/// Every named expression this layer defines, at one position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SharedFields {
    pub wobble_influence: f64,
    pub wobble_mask: f64,
    pub wobble_x: f64,
    pub wobble_y: f64,
    pub ox: f64,
    pub oy: f64,
    pub wx: f64,
    pub wy: f64,
    pub starting_cone: f64,
    pub starting_vault_cone: f64,
    pub starting_mask: f64,
    pub starting_vault_mask: f64,
}

/// The per-render constants of Fulgora's shared layer.
pub struct FulgoraShared {
    /// `fulgora_grid` - the Voronoi cell size in tiles.
    ///
    /// **A program CONSTANT, not a field**: it depends only on the islands
    /// frequency slider. Held as the f64 widening of an f32 value, because the
    /// TypeScript writes `Math.fround(175 - sliderToLinear(...))`. That
    /// narrowing matters more than its size suggests - `grid` is the
    /// denominator of every input scale below, so an un-narrowed grid would
    /// push a small error into every noise field at once.
    pub grid: f64,
    /// `fulgora_grid / 2`, the offset that puts spawn in the middle of a cell.
    /// Halving an f32 is exact, so it needs no rounding.
    half_grid: f64,
    wobble_influence: Prepared,
    wobble_x: Prepared,
    wobble_y: Prepared,
    /// The wide disc of `fulgora_starting_cone`.
    starting_wide: StartingSpot,
    /// The tight disc of `fulgora_starting_cone`, whose distortion is damped.
    starting_tight: StartingSpot,
    /// `fulgora_starting_vault_cone`, placed opposite the starting cone.
    starting_vault: StartingSpot,
}

/// Fulgora's two bearings in DEGREES: the start bearing `f32(f32(seed0) / 360)`
/// and the vault's `f32(angle + 180)`.
///
/// **The game holds `map_seed` as an f32 before it divides** (#531), so the seed
/// is narrowed first. `f32(seed0 / 360)` rounds once and matched the game on 463
/// of 606 probed seeds; this form matches all 606. They differ whenever the seed
/// is above 2^24 and does not fit an f32. Mirrors `bearingTrig` in
/// `src/noise/wasm/request.ts`.
#[must_use]
pub fn fulgora_bearing_angles(seed0: u32) -> (f64, f64) {
    let seed = f64::from(seed0 as f32);
    let angle = f64::from((seed / 360.0) as f32);
    (angle, f64::from((angle + 180.0) as f32))
}

impl FulgoraShared {
    /// Build the layer, taking the two bearings' trig from the caller.
    ///
    /// `starting_trig` is the sine and cosine of `seed0 / 360` degrees, and
    /// `vault_trig` of that plus 180. They are inputs rather than computed here
    /// for the reason
    /// [`starting_spot_at_angle`](crate::expressions::starting_spot_at_angle)
    /// documents at length: a runtime `sin` is the one thing the determinism
    /// policy forbids, and the angle is a per-render constant so nothing is
    /// lost by lifting it out.
    ///
    /// [`FulgoraShared::with_host_trig`] computes them with the game's own
    /// sin/cos polynomial (#531), for tests.
    #[must_use]
    pub fn new(ctx: &FulgoraCtx, starting_trig: AngleTrig, vault_trig: AngleTrig) -> Self {
        let seed0 = ctx.seed0;

        // "175 - slider_to_linear(control:fulgora_islands:frequency, -50, 50)".
        // A higher frequency slider subtracts more, shrinking the cell - more
        // islands, which is the direction the control's name implies.
        let grid = f64::from(
            (175.0 - f64::from(slider_to_linear(ctx.islands_frequency, -50.0, 50.0))) as f32,
        );

        // The three multioctave calls, verbatim from the Lua. The two wobble
        // fields differ ONLY in their string seed1, so they are independent
        // noise at identical parameters - the x/y asymmetry comes from the seed
        // and nothing else.
        //
        // The game folds each scale one f32 step at a time, literals narrowed
        // first (#535). At the default grid of 175 the f64 forms give the same
        // numbers, which is how they stayed here: `128 / grid / 20` in f64 is
        // wrong at frequency 1/4 and 6, and `grid / 1.8` below at 1/3 and 2.
        let wobble_influence = MultioctaveParams {
            seed0,
            seed1: 1,
            octaves: 3.0,
            persistence: 0.5,
            input_scale: f32r(f32r(128.0 / grid) / 20.0),
            output_scale: 3.0,
        };
        let wobble_common = |seed1: u32| MultioctaveParams {
            seed0,
            seed1,
            octaves: 4.0,
            persistence: 0.7,
            input_scale: 5.0 / grid,
            output_scale: f32r(grid * f32r(0.07)),
        };

        Self {
            grid,
            half_grid: grid / 2.0,
            wobble_influence: Prepared::new(&wobble_influence),
            wobble_x: Prepared::new(&wobble_common(SEED1_WOBBLE_X)),
            wobble_y: Prepared::new(&wobble_common(SEED1_WOBBLE_Y)),
            // The wide disc is offset a little way out; the tight one sits at
            // distance 1 with its distortion damped to a quarter, which is what
            // keeps the very centre of spawn solid when the wobble runs at full
            // strength.
            starting_wide: StartingSpot {
                trig: starting_trig,
                distance: f32r(grid / 30.0),
                radius: f32r(grid / f32r(1.8)),
            },
            starting_tight: StartingSpot {
                trig: starting_trig,
                distance: 1.0,
                radius: f32r(grid / 4.0),
            },
            starting_vault: StartingSpot {
                trig: vault_trig,
                distance: f32r(grid / f32r(1.8)),
                radius: f32r(grid / f32r(1.8)),
            },
        }
    }

    /// As [`FulgoraShared::new`], but computing both bearings with the game's own
    /// sin/cos polynomial (#531).
    ///
    /// For tier-1 tests and for anything that is not the shipped engine. The
    /// bearing is `f32(f32(seed0) / 360)` degrees ([`fulgora_bearing_angles`]),
    /// and the vault sits opposite it.
    #[must_use]
    pub fn with_host_trig(ctx: &FulgoraCtx) -> Self {
        let (angle, vault_angle) = fulgora_bearing_angles(ctx.seed0);
        Self::new(
            ctx,
            AngleTrig::from_degrees(angle),
            AngleTrig::from_degrees(vault_angle),
        )
    }

    /// Evaluate every field of this layer at one position.
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> SharedFields {
        self.eval_at(At::point(x, y))
    }

    /// [`Self::eval`] at an [`At`] (#451).
    #[must_use]
    pub fn eval_at(&self, at: At) -> SharedFields {
        let (x, y) = (at.x(), at.y());
        let wobble_influence = f64::from(self.wobble_influence.eval_at(at));
        let wobble_x = f64::from(self.wobble_x.eval_at(at));
        let wobble_y = f64::from(self.wobble_y.eval_at(at));

        // "We usually want a lot of wobble or none at all, so influence has a
        // high output scale and then we clamp it." The +0.6 biases most of the
        // map to fully on rather than centring the mask.
        //
        // `0.6f32` is case 2 from the `eval` module docs - the engine holds the
        // literal as 0.60000002384185791016 and the f64 one is
        // 0.59999999999999997780. 96/101 exact before, **101/101 at a residual
        // of exactly 0** after, and it is what takes `wx`, `wy`,
        // `fulgora_basis`, `fulgora_pyramids` and `fulgora_pyramids_banding` to
        // 101/101 as well. See #273.
        let wobble_mask = clamp(f32r(wobble_influence + f64::from(0.6f32)), 0.0, 1.0);

        // Offset the grid by half a cell so spawn sits in the MIDDLE of a cell
        // rather than on a corner where four islands meet.
        //
        // Every step here is one f32 operation (#535). `x + grid / 2` can need more
        // than 24 bits whenever the grid is not a whole number, which is 9 of the
        // app's 12 frequency notches, so an f64 sum hands `wx` bits the game has
        // already dropped.
        let ox = f32r(x + self.half_grid);
        let oy = f32r(y + self.half_grid);

        let wx = f32r(ox + f32r(wobble_x * wobble_mask));
        let wy = f32r(oy + f32r(wobble_y * wobble_mask));

        let wide = starting_spot_at_angle(&self.starting_wide, x, y, wobble_x, wobble_y);
        let tight =
            starting_spot_at_angle(&self.starting_tight, x, y, 0.25 * wobble_x, 0.25 * wobble_y);
        let starting_cone = crate::eval::math::max(&[0.0, wide, tight]);

        let starting_vault_cone = crate::eval::math::max(&[
            0.0,
            starting_spot_at_angle(&self.starting_vault, x, y, wobble_x, wobble_y),
        ]);

        // Complementary comparisons of the same pair, so exactly one can be 1
        // where the cones differ, and both are 0 where they are equal - which
        // is everywhere both clamp to 0, i.e. most of the map.
        let starting_mask = f64::from(u8::from(starting_cone - starting_vault_cone > 0.0));
        let starting_vault_mask = f64::from(u8::from(starting_vault_cone - starting_cone > 0.0));

        SharedFields {
            wobble_influence: poison::f64_result(wobble_influence),
            wobble_mask,
            wobble_x,
            wobble_y,
            ox,
            oy,
            wx,
            wy,
            starting_cone,
            starting_vault_cone,
            starting_mask,
            starting_vault_mask,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default slider puts the grid at exactly 175, which is the value the
    /// oracle fixture carries at every position.
    #[test]
    fn the_default_grid_is_exactly_175() {
        let shared = FulgoraShared::with_host_trig(&FulgoraCtx::new(123_456));
        assert_eq!(shared.grid, 175.0);
    }

    /// The frequency slider shrinks the cell, which is the direction the
    /// control's name implies. A sign error here is invisible in a residual.
    #[test]
    fn a_higher_frequency_slider_shrinks_the_grid() {
        let ctx = |f: f64| FulgoraCtx {
            seed0: 123_456,
            islands_frequency: f,
            islands_size: 1.0,
        };
        let low = FulgoraShared::with_host_trig(&ctx(0.5)).grid;
        let high = FulgoraShared::with_host_trig(&ctx(2.0)).grid;
        assert!(high < 175.0 && low > 175.0, "low={low} high={high}");
    }

    /// The two masks cannot both be 1, and are both 0 where the cones agree.
    #[test]
    fn the_two_starting_masks_are_mutually_exclusive() {
        let shared = FulgoraShared::with_host_trig(&FulgoraCtx::new(123_456));
        for k in 0..200 {
            let (x, y) = (f64::from(k) * 7.5 - 400.0, f64::from(k) * -3.25 + 120.0);
            let f = shared.eval(x, y);
            assert!(f.starting_mask + f.starting_vault_mask <= 1.0);
        }
    }

    /// The offsets are half a cell on BOTH axes, and each reads only its own
    /// coordinate. A copy-paste that read `x` twice shows here.
    #[test]
    fn the_offsets_are_half_a_cell_on_each_axis() {
        let shared = FulgoraShared::with_host_trig(&FulgoraCtx::new(123_456));
        let f = shared.eval(10.0, -20.0);
        assert_eq!(f.ox, 10.0 + 175.0 / 2.0);
        assert_eq!(f.oy, -20.0 + 175.0 / 2.0);
    }
}
