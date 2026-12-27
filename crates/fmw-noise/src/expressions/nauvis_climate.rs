//! The three climate expressions, ported from `src/noise/expressions/aux.ts`,
//! `moisture.ts` and `temperature.ts`.
//!
//! `aux` (= `aux_nauvis`, the "terrain type" axis), `moisture` (=
//! `moisture_nauvis`) and `temperature` (= `temperature_basic`). Together with
//! an elevation they are what the tile catalog argmaxes over, so all three have
//! to land before any Nauvis tile can be resolved.
//!
//! ## One module for three expressions, and the reason is Windows
//!
//! The TypeScript keeps them in three files and this port otherwise mirrors
//! that 1:1. It cannot here: `aux` is a reserved device name on Windows, so
//! `aux.rs` is a file that cannot be checked out there at all. Grouping the
//! three is the cheapest way around it, and they are the natural group anyway.
//!
//! `temperature_basic` is NOT Nauvis-specific despite the module's name - it is
//! a shared program, and Nauvis is simply the only planet in this port that
//! reaches it today. If a second one does, move it rather than duplicating it.
//!
//! ## Two of the three read the shared layer, and one reads nothing
//!
//! `aux` needs `nauvis_plateaus`; `moisture` needs that plus `nauvis_hills`,
//! `nauvis_bridge_billows` and `forest_path_billows`. `temperature` composes
//! nothing at all, which is why it is the one field in the Nauvis port that
//! reaches the game bit-exactly.
//!
//! ## `moisture`'s starting-area levers are DEGENERATE at their defaults
//!
//! `slider_to_linear(1, -0.5, 0.5)` is 0, so `starting_bias_change` is 0 and
//! the whole starting-area blend collapses to `base_bias` everywhere. That is a
//! real path rather than dead code - it is what the fixture exercises - but it
//! means the fixture grades none of the blend. Anything changed in there has to
//! be graded by moving the slider, not by the oracle.

use std::rc::Rc;

use crate::at::At;
use crate::distance_from_nearest_point::{distance_from_nearest_point, Point};
use crate::eval::math::{clamp, f32r, lerp_f32, max2, min, min2, slider_to_linear};
use crate::expressions::nauvis_map_type::NauvisOverrides;
use crate::expressions::nauvis_shared::{NauvisShared, NauvisSharedParams};
use crate::quick_multioctave_noise::{
    octave_terms as quick_octave_terms, sum_octaves_at as quick_sum_octaves_at,
    QuickMultioctaveParams, QuickOctaves,
};

/// `sea_level_temperature`.
const SEA_LEVEL_TEMPERATURE: f64 = 15.0;

// ---------------------------------------------------------------------------
// aux
// ---------------------------------------------------------------------------

/// Free variables of `aux_nauvis`.
#[derive(Clone, Copy, Debug)]
pub struct AuxParams {
    /// Map seed.
    pub seed0: u32,
    /// `control:water:frequency`; threads into `nauvis_plateaus`.
    pub segmentation_multiplier: f64,
    /// `control:aux:frequency`.
    pub frequency: f64,
    /// `control:aux:bias`.
    pub bias: f64,
    /// The map's property overrides; `aux_basic` is read here.
    pub overrides: NauvisOverrides,
}

impl AuxParams {
    /// The game's default controls.
    #[must_use]
    pub fn defaults(seed0: u32) -> Self {
        Self {
            seed0,
            segmentation_multiplier: 1.0,
            frequency: 1.0,
            bias: 0.0,
            overrides: NauvisOverrides::default(),
        }
    }
}

/// `clamp(0.5 + bias + 0.06 * (plateaus - 0.4) + noise, 0, 1)`, or
/// `aux_basic`, which is the same without the plateau term.
pub struct Aux {
    bias: f64,
    basic: bool,
    shared: Rc<NauvisShared>,
    noise: QuickOctaves,
}

impl Aux {
    #[must_use]
    pub fn new(params: &AuxParams) -> Self {
        let shared = NauvisShared::new(&NauvisSharedParams {
            seed0: params.seed0,
            segmentation_multiplier: params.segmentation_multiplier,
        });
        Self::sharing(params, Rc::new(shared))
    }

    /// [`Self::new`], reading the shared layer out of `shared` rather than
    /// building its own. It must be for the same seed and segmentation.
    #[must_use]
    pub fn sharing(params: &AuxParams, shared: Rc<NauvisShared>) -> Self {
        Self {
            bias: params.bias,
            basic: params.overrides.aux_basic,
            shared,
            noise: quick_octave_terms(&QuickMultioctaveParams {
                seed0: params.seed0,
                seed1: 7,
                octaves: 4,
                input_scale: params.frequency / 2048.0,
                output_scale: 0.25,
                offset_x: 20_000.0 / params.frequency,
                octave_output_scale_multiplier: 0.5,
                // Three, not a half. `aux` is the one climate expression whose
                // octaves get COARSER as they go, which is why its noise reads
                // as continent-scale banding rather than as detail.
                octave_input_scale_multiplier: 3.0,
            }),
        }
    }

    /// Evaluate at one point.
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> f64 {
        self.eval_at(At::point(x, y))
    }

    /// Evaluate at an [`At`]; on a tile every noise op takes the grid path.
    ///
    /// One f32 step at a time, left to right as the Lua writes it (#452).
    /// `0.5 + bias` is a constant, so the game folds it first.
    #[must_use]
    pub fn eval_at(&self, at: At) -> f64 {
        let base = f32r(0.5 + f32r(self.bias));
        let base = if self.basic {
            base
        } else {
            f32r(base + f32r(f32r(0.06) * f32r(self.shared.plateaus_at(at) - f32r(0.4))))
        };
        clamp(
            f32r(base + f64::from(quick_sum_octaves_at(at, &self.noise))),
            0.0,
            1.0,
        )
    }
}

// ---------------------------------------------------------------------------
// moisture
// ---------------------------------------------------------------------------

/// Free variables of `moisture_nauvis`.
#[derive(Clone, Debug)]
pub struct MoistureParams {
    /// Map seed.
    pub seed0: u32,
    /// `control:water:frequency`; threads into the shared layer.
    pub segmentation_multiplier: f64,
    /// `control:moisture:frequency`.
    pub moisture_frequency: f64,
    /// `control:moisture:bias`.
    pub moisture_bias: f64,
    /// `control:starting_area_moisture:size`. Degenerate at 1 - see the module
    /// note.
    pub starting_area_moisture_size: f64,
    /// `control:starting_area_moisture:frequency`.
    pub starting_area_moisture_frequency: f64,
    /// Spawn points for the starting-area region distance (UNCAPPED, unlike the
    /// elevation tree's `starting_lake_distance`).
    pub starting_positions: Vec<Point>,
    /// The map's property overrides; `moisture_basic` and `no_forest_paths`
    /// are read here.
    pub overrides: NauvisOverrides,
}

impl MoistureParams {
    /// The game's default controls, spawning at the origin.
    #[must_use]
    pub fn defaults(seed0: u32) -> Self {
        Self {
            seed0,
            segmentation_multiplier: 1.0,
            moisture_frequency: 1.0,
            moisture_bias: 0.0,
            starting_area_moisture_size: 1.0,
            starting_area_moisture_frequency: 1.0,
            starting_positions: vec![Point { x: 0.0, y: 0.0 }],
            overrides: NauvisOverrides::default(),
        }
    }
}

/// The most composed of the three: a base noise term, a starting-area bias
/// blend, and a cutout that pulls moisture down near cliffs and forest paths so
/// they are not swallowed by high-moisture biomes. `moisture_basic` keeps the
/// first two and drops the plateau term and the cutout.
pub struct Moisture {
    basic: bool,
    no_forest_paths: bool,
    base_bias: f64,
    starting_bias: f64,
    /// `control:starting_area_moisture:frequency / 400`, folded in f32.
    region_scale: f64,
    starting_positions: Vec<Point>,
    shared: Rc<NauvisShared>,
    noise: QuickOctaves,
}

impl Moisture {
    #[must_use]
    pub fn new(params: &MoistureParams) -> Self {
        let shared = NauvisShared::new(&NauvisSharedParams {
            seed0: params.seed0,
            segmentation_multiplier: params.segmentation_multiplier,
        });
        Self::sharing(params, Rc::new(shared))
    }

    /// [`Self::new`], reading the shared layer out of `shared` rather than
    /// building its own. It must be for the same seed and segmentation.
    #[must_use]
    pub fn sharing(params: &MoistureParams, shared: Rc<NauvisShared>) -> Self {
        // Every step here is a constant the game folds in f32 (#452).
        let base_bias = f32r(params.moisture_bias);
        // `slider_to_linear` is f32 per operation, so this is narrowed once
        // here and widened - not evaluated in f64 (#186, #270).
        let starting_bias_change = f64::from(slider_to_linear(
            params.starting_area_moisture_size,
            -0.5,
            0.5,
        ));
        let starting_bias_magnitude = f32r(2.0 * starting_bias_change).abs();
        Self {
            basic: params.overrides.moisture_basic,
            no_forest_paths: params.overrides.no_forest_paths,
            base_bias,
            starting_bias: lerp_f32(
                base_bias,
                starting_bias_change,
                f32r(starting_bias_magnitude * f32r(1.1)),
            ),
            // `var('control:starting_area_moisture:frequency') / 400`.
            region_scale: f32r(f32r(params.starting_area_moisture_frequency) / 400.0),
            starting_positions: params.starting_positions.clone(),
            shared,
            noise: quick_octave_terms(&QuickMultioctaveParams {
                seed0: params.seed0,
                seed1: 6,
                octaves: 4,
                input_scale: params.moisture_frequency / 256.0,
                output_scale: 0.125,
                offset_x: 30_000.0 / params.moisture_frequency,
                octave_output_scale_multiplier: 1.5,
                octave_input_scale_multiplier: 1.0 / 3.0,
            }),
        }
    }

    /// Evaluate at one point.
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> f64 {
        self.eval_at(At::point(x, y))
    }

    /// Evaluate at an [`At`]; on a tile every noise op takes the grid path.
    ///
    /// One f32 step at a time, left to right as the Lua writes it (#452).
    #[must_use]
    pub fn eval_at(&self, at: At) -> f64 {
        let (x, y) = (at.x(), at.y());
        let distance = f64::from(distance_from_nearest_point(
            x,
            y,
            &self.starting_positions,
            f64::INFINITY,
        ));
        let starting_bias_region = clamp(f32r(2.0 - f32r(self.region_scale * distance)), 0.0, 1.0);
        let moisture_adjusted_bias =
            lerp_f32(self.base_bias, self.starting_bias, starting_bias_region);

        let noise = f64::from(quick_sum_octaves_at(at, &self.noise));
        if self.basic {
            // `clamp(0.45 + moisture_adjusted_bias + moisture_noise, 0, 1)`.
            return clamp(
                f32r(f32r(f32r(0.45) + moisture_adjusted_bias) + noise),
                0.0,
                1.0,
            );
        }
        let plateau_term = f32r(f32r(0.08) * f32r(self.shared.plateaus_at(at) - f32r(0.6)));
        let moisture_main = clamp(
            f32r(f32r(f32r(f32r(0.4) + moisture_adjusted_bias) + noise) - plateau_term),
            0.0,
            1.0,
        );

        // Three different fields, three different knees and three different
        // gains. The smallest wins, so any one of them can open the cutout.
        let trees_forest_path_cutout = if self.no_forest_paths {
            1.0
        } else {
            min(&[
                f32r(f32r(self.shared.bridge_billows_at(at) - f32r(0.07)) * 5.0),
                f32r(f32r(self.shared.hills_at(at) - f32r(0.1)) * 3.0),
                f32r(f32r(self.shared.forest_path_billows_at(at) - f32r(0.07)) * 3.0),
            ])
        };

        max2(
            min2(moisture_main, f32r(0.45)),
            f32r(
                moisture_main
                    - f32r(f32r(0.2) * max2(0.0, f32r(1.0 - f32r(trees_forest_path_cutout * 1.5)))),
            ),
        )
    }
}

// ---------------------------------------------------------------------------
// temperature
// ---------------------------------------------------------------------------

/// Free variables of `temperature_basic`.
#[derive(Clone, Copy, Debug)]
pub struct TemperatureParams {
    /// Map seed.
    pub seed0: u32,
    /// `control:temperature:frequency`.
    pub frequency: f64,
    /// `control:temperature:bias`.
    pub bias: f64,
}

impl TemperatureParams {
    /// The game's default controls.
    #[must_use]
    pub fn defaults(seed0: u32) -> Self {
        Self {
            seed0,
            frequency: 1.0,
            bias: 0.0,
        }
    }
}

/// `clamp(15 + bias + noise, -20, 50)`.
pub struct Temperature {
    bias: f64,
    noise: QuickOctaves,
}

impl Temperature {
    #[must_use]
    pub fn new(params: &TemperatureParams) -> Self {
        Self {
            bias: params.bias,
            noise: quick_octave_terms(&QuickMultioctaveParams {
                seed0: params.seed0,
                seed1: 5,
                octaves: 4,
                input_scale: params.frequency / 32.0,
                output_scale: 1.0 / 20.0,
                offset_x: 40_000.0 / params.frequency,
                octave_output_scale_multiplier: 3.0,
                octave_input_scale_multiplier: 1.0 / 3.0,
            }),
        }
    }

    /// Evaluate at one point.
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> f64 {
        self.eval_at(At::point(x, y))
    }

    /// Evaluate at an [`At`]; on a tile the noise op takes the grid path.
    ///
    /// One f32 step at a time, left to right as the Lua writes it (#521).
    /// `15 + bias` is a constant, so the game folds it first.
    #[must_use]
    pub fn eval_at(&self, at: At) -> f64 {
        let base = f32r(SEA_LEVEL_TEMPERATURE + f32r(self.bias));
        clamp(
            f32r(base + f64::from(quick_sum_octaves_at(at, &self.noise))),
            -20.0,
            50.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_starting_area_moisture_levers_are_inert_at_their_defaults() {
        // `slider_to_linear(1, -0.5, 0.5) == 0`, so the blend collapses and the
        // fixture grades none of it. Asserted so that the degeneracy is a
        // recorded property rather than something a later reader rediscovers
        // by finding the blend untested.
        assert_eq!(slider_to_linear(1.0, -0.5, 0.5), 0.0);
        let default = Moisture::new(&MoistureParams::defaults(123_456));
        assert_eq!(default.starting_bias, 0.0);

        let mut moved = MoistureParams::defaults(123_456);
        moved.starting_area_moisture_size = 4.0;
        let moved = Moisture::new(&moved);
        assert_ne!(
            moved.starting_bias, default.starting_bias,
            "moving the slider must reach the blend"
        );
        // And it must reach the OUTPUT near spawn, or the lever is wired to
        // nothing. Far away the region clamp is 0 and the two agree by design.
        assert_ne!(moved.eval(0.0, 0.0), default.eval(0.0, 0.0));
        assert_eq!(moved.eval(50_000.0, 0.0), default.eval(50_000.0, 0.0));
    }

    /// The cutout is a `min` of three terms with three different knees, so a
    /// port that dropped one would still produce a plausible moisture map.
    /// Each must be the winner somewhere on this grid, and `Moisture::eval`
    /// must follow it there.
    ///
    /// The audit (2026-11-26) changed this: it used to recompute the three
    /// terms with its own constants and count the winners, and never evaluated
    /// the moisture field. It now reads the cutout BACK OUT of `Moisture::eval`.
    /// A moisture bias of 5 pins `moisture_main` at its clamp of 1, so the
    /// output is `max(0.45, 1 - 0.2 * max(0, 1 - 1.5 * cutout))` and the
    /// cutout is `(1 - (1 - out) / 0.2) / 1.5` wherever it is below 2/3. That
    /// recovered value is compared with the smallest of the three terms read
    /// from the shared layer.
    #[test]
    fn the_moisture_cutout_reads_all_three_fields() {
        let m = Moisture::new(&MoistureParams {
            moisture_bias: 5.0,
            ..MoistureParams::defaults(123_456)
        });
        // How often each term is the winner AND the cutout is open (below 2/3).
        let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
        for i in -25i32..25 {
            for j in -25i32..25 {
                let (x, y) = (f64::from(i) * 53.5, f64::from(j) * 61.25);
                let terms = [
                    f32r(f32r(m.shared.bridge_billows(x, y) - f32r(0.07)) * 5.0),
                    f32r(f32r(m.shared.hills(x, y) - f32r(0.1)) * 3.0),
                    f32r(f32r(m.shared.forest_path_billows(x, y) - f32r(0.07)) * 3.0),
                ];
                let lowest = min(&terms);
                if lowest >= 0.66 {
                    continue;
                }
                let out = m.eval(x, y);
                let recovered = (1.0 - (1.0 - out) / 0.2) / 1.5;
                assert!(
                    (recovered - lowest).abs() < 1e-5,
                    "cutout read back as {recovered} at ({x}, {y}), the three terms \
                     give {lowest} from {terms:?}"
                );
                if terms[0] == lowest {
                    a += 1;
                }
                if terms[1] == lowest {
                    b += 1;
                }
                if terms[2] == lowest {
                    c += 1;
                }
            }
        }
        // Each wins a substantial share of the open points, so dropping any
        // one of them would move the field.
        assert!(a > 100 && b > 100 && c > 100, "winners {a} {b} {c}");
    }

    #[test]
    fn aux_and_temperature_shift_by_exactly_their_bias_where_neither_clamp_bites() {
        // The biases are user controls that no oracle fixture moves off zero,
        // so this is the only thing grading them.
        //
        // The identity holds only where the UNBIASED field is off both bounds:
        // at a position `aux` already clamps to 0, adding a bias may leave it
        // at 0, and `min(base + bias, 1)` would be wrong. That is the
        // expression behaving correctly, so the test states the narrower true
        // thing and freezes how much of the grid it covers.
        let base_aux = Aux::new(&AuxParams::defaults(123_456));
        let mut biased = AuxParams::defaults(123_456);
        biased.bias = 0.1;
        let biased_aux = Aux::new(&biased);

        let base_t = Temperature::new(&TemperatureParams::defaults(123_456));
        let mut biased_tp = TemperatureParams::defaults(123_456);
        biased_tp.bias = 5.0;
        let biased_t = Temperature::new(&biased_tp);

        let mut interior = 0usize;
        let mut saturated = 0usize;
        for i in -20i32..20 {
            for j in -20i32..20 {
                let (x, y) = (f64::from(i) * 71.5, f64::from(j) * 83.25);
                let a = base_aux.eval(x, y);
                let t = base_t.eval(x, y);
                if a > 0.0 && a + 0.1 < 1.0 && t > -20.0 && t + 5.0 < 50.0 {
                    interior += 1;
                    // `aux` is rounded to f32 at every step (#452), and so is
                    // its bias, so the shift is 0.1 to within one f32 step at
                    // the field's scale of 1, not to 1e-9. Measured worst:
                    // 0.7 of a step.
                    assert!(
                        (biased_aux.eval(x, y) - (a + 0.1)).abs() < f64::from(f32::EPSILON),
                        "aux bias shift at ({x}, {y})"
                    );
                    // Temperature is f32 per step too (#521), so the shift is
                    // 5 to within one f32 step at the field's scale (up to
                    // 50, where a step is 2^-18).
                    assert!(
                        (biased_t.eval(x, y) - (t + 5.0)).abs() <= 64.0 * f64::from(f32::EPSILON),
                        "temperature bias shift at ({x}, {y})"
                    );
                } else {
                    saturated += 1;
                }
                // Monotonic everywhere, clamps included.
                assert!(biased_aux.eval(x, y) >= a);
                assert!(biased_t.eval(x, y) >= t);
            }
        }
        // Frozen both ways. 1,501 of 1,600 grid points are off both bounds, so
        // the identity is graded over nearly all of them; the other 99 are the
        // clamp doing its job and are the reason the identity is stated
        // narrowly rather than as `min(base + bias, hi)`.
        assert_eq!(interior, 1501, "points where neither clamp bites");
        assert_eq!(saturated, 99, "points where one of the clamps bites");
    }

    #[test]
    fn every_field_stays_inside_its_clamp_under_an_extreme_bias() {
        let mut hot = TemperatureParams::defaults(123_456);
        hot.bias = 1000.0;
        let mut cold = TemperatureParams::defaults(123_456);
        cold.bias = -1000.0;
        let (hot, cold) = (Temperature::new(&hot), Temperature::new(&cold));
        let mut wet = AuxParams::defaults(123_456);
        wet.bias = 10.0;
        let wet = Aux::new(&wet);
        for i in -10i32..10 {
            let (x, y) = (f64::from(i) * 101.5, f64::from(i) * -97.25);
            assert_eq!(hot.eval(x, y), 50.0);
            assert_eq!(cold.eval(x, y), -20.0);
            assert_eq!(wet.eval(x, y), 1.0);
        }
    }
}
