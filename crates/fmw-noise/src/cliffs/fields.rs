//! The two Nauvis cliff fields, ported from `src/noise/cliffs/cliffFields.ts`.
//!
//! - `cliff_elevation_nauvis` decides which band a cliff sits on.
//! - `cliffiness_nauvis` is the 0/10 gate for whether a cell may carry a cliff
//!   at all.
//!
//! Both are compositions of parts this crate already carries and already
//! grades, so nothing new is derived here. See
//! `docs/nauvis-cliff-rock-fields-port-survey.md` for the dependency inventory
//! and the measurements behind the tests.
//!
//! ## The gate is DISCRETE, and its margins were measured
//!
//! `cliffiness_nauvis` is `(main_cliffiness >= cliff_cutoff) * 10`, so every
//! output is exactly 0 or 10 and a mismatch against the game is a real term or
//! cutoff bug rather than f32 drift. That also means CLAUDE.md's discrete-output
//! rule applies: a one-ULP numeric perturbation changes which side of a
//! comparison a value falls on essentially never.
//!
//! How near it comes was measured on 2026-08-26 over all 1024 fixture positions
//! at both seeds, rather than assumed. The closest any position sits to the
//! cutoff is **2.343776e-4** (seed 777771) and **3.402424e-3** (seed 123456), re-measured
//! after #521 rounded the sub-terms to f32 (they were 2.344133e-4 and 3.402456e-3);
//! nothing at either seed is within 1e-5. One f32 ULP at the cutoff's 0.707 is
//! about 6e-8, so a single bent leaf is some 3,900 ULPs short of flipping the
//! gate. See [`crate::poison`] and `scripts/verify-rust.sh` for what
//! that meant for the hook.

use crate::at::At;
use crate::basis_noise::{tables_from_seed, BasisNoiseTables};
use crate::cliffs::placement::CliffFields;
use crate::cliffs::vulcanus_fields::CliffinessBasic;
use crate::distance_from_nearest_point::{distance_from_nearest_point, Point};
use crate::eval::math::{f32r, min, min2, slider_to_linear};
use crate::eval::primitives::{basis_noise_expr_at, BasisExprParams};
use crate::expressions::elevation_nauvis::{ElevationNauvis, ElevationNauvisParams};
use crate::expressions::nauvis_map_type::{MapElevation, NauvisOverrides};
use crate::expressions::nauvis_shared::{NauvisShared, NauvisSharedParams};
use crate::fast_approx::folded_three_halves;

use super::catalog::{
    modified_elevation_interval, modified_richness, CliffControls, CliffSettings,
    LOW_FREQ_CLIFFINESS_SEED1,
};

/// Free variables of the Nauvis cliff fields.
pub struct CliffFieldParams {
    /// Map seed (= `map_seed` / `seed0`).
    pub seed0: u32,
    /// The `nauvis_cliff` autoplace control.
    pub controls: CliffControls,
    /// The cliff-related `MapGenSettings` fields.
    pub settings: CliffSettings,
    /// `control:water:frequency`; 1 at the default. The RAW control.
    pub segmentation_multiplier: f64,
    /// `10 * log2(control:water:size)`; 0 at the default. Reaches the tree
    /// through `elevation_nauvis_no_cliff`.
    pub water_level: f64,
    /// Spawn points for `distance`.
    pub starting_positions: Vec<Point>,
    /// Lake points for `starting_lake_distance`. `None` derives the game's own.
    pub starting_lake_positions: Option<Vec<Point>>,
    /// The map's property overrides: the elevation and the two cliff fields.
    pub overrides: NauvisOverrides,
}

impl CliffFieldParams {
    /// The game's defaults, spawning at the origin.
    #[must_use]
    pub fn defaults(seed0: u32) -> Self {
        Self {
            seed0,
            controls: CliffControls::defaults(),
            settings: CliffSettings::defaults(),
            segmentation_multiplier: 1.0,
            water_level: 0.0,
            starting_positions: vec![Point { x: 0.0, y: 0.0 }],
            starting_lake_positions: None,
            overrides: NauvisOverrides::default(),
        }
    }
}

/// `cliff_elevation_nauvis` and `cliffiness_nauvis`, with every table and
/// octave stack derived once.
///
/// Built together because they share a [`NauvisShared`]: the elevation reads
/// `hills` and `cliff_level`, and the gate reads `cliff_ringbreak`,
/// `forest_path_billows`, `bridge_billows` and `nauvis_seg` off the same layer.
/// Building two would derive every table twice for no gain.
pub struct NauvisCliffFields {
    shared: NauvisShared,
    no_cliff_elevation: ElevationNauvis,
    low_freq_tables: BasisNoiseTables,
    low_freq_params: BasisExprParams,
    starting_positions: Vec<Point>,
    segmentation_multiplier: f64,
    /// `min(slider_to_linear(cliff_frequency, -1.7, 1.7),
    ///      slider_to_linear(cliff_richness, -1, 1))` - position-independent.
    low_freq_lever: f64,
    /// `2 * (0.5 - 0.5*slider_to_linear(cliff_richness, -1, 1))^1.5`.
    cliff_cutoff: f64,
    /// The map's `elevation`, when `cliff_elevation` is
    /// `cliff_elevation_from_elevation`.
    from_elevation: Option<MapElevation>,
    /// `cliffiness_basic`, when `cliffiness` names it.
    basic: Option<CliffinessBasic>,
}

impl NauvisCliffFields {
    #[must_use]
    pub fn new(params: &CliffFieldParams) -> Self {
        let seed0 = params.seed0;
        let seg = params.segmentation_multiplier;
        let shared = NauvisShared::new(&NauvisSharedParams {
            seed0,
            segmentation_multiplier: seg,
        });
        let nauvis_seg = shared.nauvis_seg;

        // Effective levers.
        let interval = modified_elevation_interval(
            params.settings.cliff_elevation_interval,
            params.controls.frequency,
        );
        let cliff_richness =
            modified_richness(params.settings.richness, params.controls.continuity);
        let cliff_frequency = 40.0 / interval;

        // `min2`, not `f64::min`, and in the TypeScript's own argument order -
        // see `eval::math::min2` for why that matters on signed zero.
        //
        // `eval::math::slider_to_linear`, not a second local copy. A plain-f64
        // copy used to live in `super::catalog` and was read only here; #324
        // measured both against the game and it lost 5 of 39, failing a control
        // at `s = 6`. This is the ONLY call site in the codebase that passes a
        // range whose bounds are not exactly representable in f32, so it is the
        // only one whose value moves.
        let low_freq_lever = min2(
            f64::from(slider_to_linear(cliff_frequency, -1.7, 1.7)),
            f64::from(slider_to_linear(cliff_richness, -1.0, 1.0)),
        );
        // `2 * cliff_gap_size ^ 1.5`. `cliff_richness` is a constant to the
        // compiler, so it folds the whole of it: each step in f32, and the `^`
        // exactly rather than by fastapprox (#532).
        let cliff_gap_size =
            f32r(0.5 - f32r(0.5 * f64::from(slider_to_linear(cliff_richness, -1.0, 1.0))));
        let cliff_cutoff = f32r(2.0 * f64::from(folded_three_halves(cliff_gap_size as f32)));

        Self {
            shared,
            no_cliff_elevation: ElevationNauvis::new(&ElevationNauvisParams {
                seed0,
                water_level: params.water_level,
                segmentation_multiplier: seg,
                starting_positions: params.starting_positions.clone(),
                starting_lake_positions: params.starting_lake_positions.clone(),
                with_cliff_elevation: false,
            }),
            low_freq_tables: tables_from_seed(seed0, LOW_FREQ_CLIFFINESS_SEED1),
            low_freq_params: BasisExprParams {
                seed0,
                seed1: LOW_FREQ_CLIFFINESS_SEED1,
                input_scale: nauvis_seg / 500.0,
                output_scale: 0.51,
                offset_x: 0.0,
            },
            starting_positions: params.starting_positions.clone(),
            segmentation_multiplier: seg,
            low_freq_lever,
            cliff_cutoff,
            from_elevation: params.overrides.cliff_elevation_from_elevation.then(|| {
                MapElevation::new(
                    params.overrides.elevation,
                    seed0,
                    params.water_level,
                    seg,
                    &params.starting_positions,
                    params.starting_lake_positions.as_deref(),
                )
            }),
            basic: params
                .overrides
                .cliffiness_basic
                .then(|| CliffinessBasic::new(seed0, cliff_richness)),
        }
    }

    /// `cliff_elevation_nauvis(x, y) = 10 + 30 * (hills - cliff_level)`, or the
    /// map's `elevation` under `cliff_elevation_from_elevation`.
    #[must_use]
    pub fn cliff_elevation(&self, x: f64, y: f64) -> f64 {
        self.cliff_elevation_at(At::point(x, y))
    }

    /// [`Self::cliff_elevation`] at an [`At`].
    #[must_use]
    pub fn cliff_elevation_at(&self, at: At) -> f64 {
        if let Some(e) = &self.from_elevation {
            return e.eval_at(at);
        }
        // One f32 step at a time, in the Lua's order (#521):
        // `10 + 30 * (hills - cliff_level)`.
        let diff = f32r(self.shared.hills_at(at) - self.shared.cliff_level_at(at));
        f32r(10.0 + f32r(30.0 * diff))
    }

    /// `main_cliffiness`, the `min` of the six sub-terms.
    ///
    /// Only for tests: the gate above it is what every consumer wants, and the
    /// first reader of this is
    /// `the_cliffiness_gate_sits_far_enough_from_its_cutoff_that_a_bent_leaf_cannot_flip_it`,
    /// which measures how far these values sit from the cutoff.
    #[cfg(test)]
    pub(crate) fn main_cliffiness(&self, x: f64, y: f64) -> f64 {
        self.main_cliffiness_at(At::point(x, y))
    }

    /// `main_cliffiness` at an [`At`].
    fn main_cliffiness_at(&self, at: At) -> f64 {
        self.main_cliffiness_with_ringbreak(at, self.shared.cliff_ringbreak_at(at))
    }

    /// `main_cliffiness` with the ringbreak term supplied. The tests use
    /// it to put the old f64 offset chain's value through the same gate.
    pub(crate) fn main_cliffiness_with_ringbreak(&self, at: At, ringbreak: f64) -> f64 {
        // Every step is an f32 operation in the Lua's order, literals included
        // (#521). The sub-terms are each `(field - c) * k`.
        let base = f32r(f32r(f32r(ringbreak) - f32r(0.01)) * 60.0);
        let forest = f32r(f32r(self.shared.forest_path_billows_at(at) - f32r(0.03)) * 12.0);
        let bridge = f32r(f32r(self.shared.bridge_billows_at(at) - f32r(0.05)) * 15.0);
        let elev = f32r(f32r(self.no_cliff_elevation.eval_at(at) - 4.0) / 2.0);

        // The PLAIN segmentation multiplier, not `nauvis_seg`, and an UNCAPPED
        // distance: the game's expression carries no `maximum_distance`, which
        // the TypeScript records as oracle-confirmed past 14,000 tiles.
        let distance = f64::from(distance_from_nearest_point(
            at.x(),
            at.y(),
            &self.starting_positions,
            f64::INFINITY,
        ));
        // `-2 + distance * segmentation_multiplier / 120`: the product and the
        // quotient first, the `-2` last.
        let start_area =
            f32r(-2.0 + f32r(f32r(distance * f32r(self.segmentation_multiplier)) / 120.0));

        // This term reads `nauvis_seg / 500` (baked into `low_freq_params`),
        // where `start_area` above reads the plain multiplier. The two really
        // do disagree on which one they take.
        let low_freq = f32r(
            f32r(1.5 + basis_noise_expr_at(at, &self.low_freq_params, &self.low_freq_tables))
                + self.low_freq_lever,
        );

        // The variadic form, because the TypeScript is one six-argument
        // `Math.min` rather than a fold - and `min` carries JavaScript's NaN
        // and signed-zero semantics, which `f64::min` does not.
        min(&[base, forest, bridge, elev, start_area, f32r(4.0 * low_freq)])
    }

    /// `cliffiness_nauvis(x, y)` - exactly 0 or 10 - or `cliffiness_basic`,
    /// which runs from 0.5 to 1.5.
    ///
    /// **The [`crate::poison::bool_result`] hook here is load-bearing, and that
    /// was measured rather than argued from the rule.** Built with
    /// `--features poison` and no hook on this line,
    /// `reproduces_the_games_nauvis_cliffiness_gate_exactly_at_both_seeds`
    /// stayed GREEN at 0 mismatches while its sibling
    /// `..._nauvis_cliff_elevation_at_both_seeds`, which shares
    /// [`NauvisShared`], fell from 355 exact to 227. So the whole chain beneath
    /// this really does move under numeric poison, and not one of the 2,048
    /// gate answers changes with it - the margin table in the module docs says
    /// why. That is CLAUDE.md's discrete-output rule reproduced on a new field
    /// rather than assumed from it.
    #[must_use]
    pub fn cliffiness(&self, x: f64, y: f64) -> f64 {
        self.cliffiness_at(At::point(x, y))
    }

    /// [`Self::cliffiness`] at an [`At`].
    #[must_use]
    pub fn cliffiness_at(&self, at: At) -> f64 {
        if let Some(basic) = &self.basic {
            return basic.eval_at(at);
        }
        if crate::poison::bool_result(self.main_cliffiness_at(at) >= self.cliff_cutoff) {
            10.0
        } else {
            0.0
        }
    }

    /// The cutoff this instance's levers produce. Read by the tests.
    #[must_use]
    pub fn cliff_cutoff(&self) -> f64 {
        self.cliff_cutoff
    }
}

/// The trait impl the cliff placement engine needs.
///
/// The two methods already existed as inherent ones; this is the wiring that
/// lets `CliffPlacement` be built for Nauvis at all. Until the overlay landed,
/// `vulcanus_fields` was the only implementor - which is why the placement
/// engine, `connections.rs` included, had been ported for a year with no Nauvis
/// caller.
impl CliffFields for NauvisCliffFields {
    fn cliff_elevation_at(&self, at: At) -> f64 {
        // **`cliff_elevation`, not the tile generator's `elevation`.**
        // `multisample`'s offsets are in the CONSUMING program's grid units and
        // the cliff generator walks a 4-tile lattice, so the same expression
        // spans 4 tiles here and 1 there (#83). `NauvisCliffFields` builds the
        // cliff-grid form; nothing here may substitute the per-tile one.
        NauvisCliffFields::cliff_elevation_at(self, at)
    }

    fn cliffiness_at(&self, at: At) -> f64 {
        NauvisCliffFields::cliffiness_at(self, at)
    }
}

#[cfg(test)]
mod trait_impl_tests {
    use super::*;

    /// The trait methods answer the same numbers the inherent ones do.
    ///
    /// Trivial-looking, and it is the guard against the one mistake this impl
    /// invites: forwarding `cliff_elevation` to the tile generator's
    /// `elevation` instead. The two are genuinely different fields - the cliff
    /// generator walks a 4-tile lattice where every per-tile consumer walks 1,
    /// so `multisample`'s offsets span 4 tiles here and 1 there - and taking
    /// the wrong one was issue #18's root cause (#83). Nothing else in this
    /// crate would notice: the placement engine only sees the trait.
    #[test]
    fn the_trait_forwards_to_the_cliff_grid_fields_not_the_tile_ones() {
        let fields = NauvisCliffFields::new(&CliffFieldParams::defaults(123_456));
        let mut moved = 0usize;
        for j in 0..16 {
            for i in 0..16 {
                let (x, y) = (f64::from(i) * 37.0 - 300.0, f64::from(j) * 41.0 - 300.0);
                let via_trait = CliffFields::cliff_elevation(&fields, x, y);
                let direct = fields.cliff_elevation(x, y);
                assert_eq!(
                    via_trait.to_bits(),
                    direct.to_bits(),
                    "elevation at ({x}, {y})"
                );
                let gate_trait = CliffFields::cliffiness(&fields, x, y);
                let gate_direct = fields.cliffiness(x, y);
                assert_eq!(
                    gate_trait.to_bits(),
                    gate_direct.to_bits(),
                    "gate at ({x}, {y})"
                );
                if gate_direct != 0.0 {
                    moved += 1;
                }
            }
        }
        // Anti-vacuity: a gate that is 0 everywhere would satisfy the equality
        // above however it were wired. `cliffiness_nauvis` is a hard 0 or 10,
        // so this counts the positions where it actually answers 10.
        assert!(moved > 0, "the swept window must contain cliffy positions");
    }

    /// Why #324 moved no frozen count, stated as an assertion rather than as a
    /// hope.
    ///
    /// The lever is `min(slider_to_linear(cliff_frequency, -1.7, 1.7),
    /// slider_to_linear(cliff_richness, -1, 1))`. Every committed cliff fixture
    /// was captured at the default controls, where `cliff_richness` is 1 and the
    /// second argument is therefore exactly 0 - and the first is 0 too, so the
    /// `min` is 0 whichever implementation computes it. That is the whole reason
    /// swapping the refuted f64 copy for `eval::math::slider_to_linear` left all
    /// 453 tests green.
    ///
    /// The second half is the anti-vacuity control. A test that only pinned the
    /// default to 0 would pass just as well if the lever had been wired to a
    /// constant, so it also asserts the lever is LIVE off the default - which is
    /// where the fix does change what ships.
    #[test]
    fn the_lever_is_zero_at_the_default_controls_and_live_off_them() {
        let lever = |frequency: f64, richness: f64| {
            NauvisCliffFields::new(&CliffFieldParams {
                controls: CliffControls {
                    frequency,
                    continuity: 1.0,
                },
                settings: CliffSettings {
                    richness,
                    ..CliffSettings::defaults()
                },
                ..CliffFieldParams::defaults(123_456)
            })
            .low_freq_lever
        };

        // The default, and the reason no fixture can see this change.
        assert_eq!(lever(1.0, 1.0), 0.0);
        // At the default richness the `min` stays pinned to that 0 for every
        // frequency AT OR ABOVE 1, because the frequency arm is then >= 0 too.
        // This is the masking the issue described, and it is why the default is
        // not a lucky single point.
        assert_eq!(lever(2.0, 1.0), 0.0);
        assert_eq!(lever(6.0, 1.0), 0.0);

        // Below 1 the frequency arm goes negative and WINS the min, so the
        // masking stops - `(-1.7, 1.7)` is the range whose bounds f32 cannot
        // hold, and this is the case that reads it.
        assert!(lever(0.5, 1.0) < 0.0);

        // And the richness arm is live in both directions off its own default.
        assert!(lever(1.0, 0.5) < 0.0);
        assert!(lever(1.5, 2.0) > 0.0);
    }
}
