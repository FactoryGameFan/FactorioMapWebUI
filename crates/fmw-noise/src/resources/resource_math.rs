//! The `distance`-dependent local functions and scalar local_expressions of
//! `resource_autoplace_all_patches` (`core/prototypes/noise-functions.lua`),
//! ported from `src/noise/resources/resourceMath.ts`.
//!
//! Pure math, no RNG - the spot RNG lives in [`super::regular_patches`].
//!
//! `controls` are the `frequency_multiplier` / `size_multiplier`
//! (= `control:<x>:frequency` / `control:<x>:size`). `sign` mirrors the Lua
//! `has_starting_area_placement` ternary argument: -1 (no special starting
//! area), 0 (false), 1 (true). None of the six base resources pass nil, so
//! `sign` is 1 (iron/copper/coal/stone) or 0 (oil/uranium) - the `sign == -1`
//! branches never fire for them, but are kept for fidelity.
//!
//! ## Every step is rounded to f32 (#521)
//!
//! The game evaluates these local_expressions in its f32 noise machine, one
//! operation at a time, in the order the Lua writes them. So each `*`, `/`, `+`
//! and `-` below goes through [`f32r`], the literals are narrowed before they
//! meet a value, and the products keep the Lua's grouping rather than the
//! TypeScript's (`pi/3 * rq ^ 2` is `(pi/3) * (rq*rq)`, not `((pi/3)*rq)*rq`).
//!
//! The catalog's own constants are already f32 (`nauvis_catalog::f32c`). The
//! control levers are not, so `frequency` and `size` are narrowed where they
//! are read. `min` and `max` pick one of their inputs and need no rounding.
//! Before #521 this module said it narrowed NOTHING, on the grounds that the
//! machine folds these scalars once. Folding does not change the precision the
//! machine folds them at.

use crate::eval::math::{f32r, max2, min2, PI};
use crate::fast_approx::{fast_cbrt, folded_cbrt};

use super::nauvis_catalog::ResourceParams;

/// `double_density_distance`.
pub const DOUBLE_DENSITY_DISTANCE: f64 = 1300.0;
/// `regular_patch_fade_in_distance`.
pub const REGULAR_PATCH_FADE_IN_DISTANCE: f64 = 300.0;
/// `starting_resource_placement_radius`.
///
/// **150, and that is a 2.1.9 value.** It was 120 through 2.0.77. See
/// `docs/nauvis-resources-port-survey.md` for the other seven constants that
/// moved in the same window.
pub const STARTING_RESOURCE_PLACEMENT_RADIUS: f64 = 150.0;

/// `(params.regular_blob_amplitude_multiplier or 1) / 8`.
const REGULAR_BLOB_AMPLITUDE_MULTIPLIER: f64 = 1.0 / 8.0;
/// `(params.starting_blob_amplitude_multiplier or 1) / 8`.
const STARTING_BLOB_AMPLITUDE_MULTIPLIER: f64 = 1.0 / 8.0;
/// `starting_patches_split`.
const STARTING_PATCHES_SPLIT: f64 = 0.5;

/// `control:<x>:frequency` and `control:<x>:size`, as the noise-function
/// multipliers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResourceControls {
    pub frequency: f64,
    pub size: f64,
}

/// All three `control:<res>:frequency|size|richness` levers for one resource.
///
/// The TypeScript declares this in `resolveResource.ts` and passes a
/// structural `{ frequency, size, richness }` literal to the three patch
/// builders. Rust has no structural typing, so the three would each need their
/// own named type; one type beside [`ResourceControls`] is the same thing said
/// once. [`ResourceControls`] stays separate because the patch builders
/// deliberately hand the math layer only two of the three - richness never
/// reaches a field value, only the wrapper that scales it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResourceControlLevers {
    pub frequency: f64,
    pub size: f64,
    pub richness: f64,
}

impl ResourceControlLevers {
    /// All three levers at the game's default of 1.
    #[must_use]
    pub const fn defaults() -> Self {
        Self {
            frequency: 1.0,
            size: 1.0,
            richness: 1.0,
        }
    }

    /// The two levers the math layer reads.
    #[must_use]
    pub const fn controls(&self) -> ResourceControls {
        ResourceControls {
            frequency: self.frequency,
            size: self.size,
        }
    }
}

/// `Math.min(Math.max(v, lo), hi)`, written as the TypeScript writes it.
///
/// NOT [`crate::eval::math::clamp`], which is the comparison form
/// `v < lo ? lo : v > hi ? hi : v`. The two differ on a negative zero: with
/// `lo = 0`, `Math.max(-0, 0)` is `+0` while the comparison form returns `-0`
/// unchanged. No reachable input here produces a `-0` numerator, so this is
/// fidelity rather than a fix - but the argument order is inventoried in the
/// port survey for a reason, and picking the other helper would quietly change
/// which one this is.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    min2(max2(v, lo), hi)
}

/// -1 (no starting area), 0 (false), 1 (true). Base resources are only 1 or 0.
fn starting_sign(params: &ResourceParams) -> i8 {
    i8::from(params.has_starting_area_placement)
}

/// `size_effective_distance_at(distance)`.
#[must_use]
pub fn size_effective_distance_at(distance: f64, params: &ResourceParams) -> f64 {
    if starting_sign(params) == -1 {
        distance
    } else {
        f32r(distance - REGULAR_PATCH_FADE_IN_DISTANCE)
    }
}

/// `regular_density_at(distance)`: base density scaled by the controls, the
/// spawn fade-in, and the double-density ramp.
#[must_use]
pub fn regular_density_at(
    distance: f64,
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    let fade_in = if starting_sign(params) == -1 {
        1.0
    } else {
        clamp(
            f32r(
                f32r(distance - STARTING_RESOURCE_PLACEMENT_RADIUS)
                    / REGULAR_PATCH_FADE_IN_DISTANCE,
            ),
            0.0,
            1.0,
        )
    };
    let double_up = f32r(
        1.0 + clamp(
            f32r(size_effective_distance_at(distance, params) / DOUBLE_DENSITY_DISTANCE),
            0.0,
            1.0,
        ),
    );
    // Left to right, exactly as the Lua writes the product.
    let mut v = f32r(params.base_density * f32r(controls.frequency));
    v = f32r(v * f32r(controls.size));
    v = f32r(v * fade_in);
    f32r(v * double_up)
}

/// `regular_spot_quantity_base_at(distance)`: stuff per spot before the
/// `random_penalty` jitter.
///
/// **Two sequential divides, not `1e6 / (spots * frequency)`.** Every fixture
/// case has `frequency = 1`, so the second divide is by one and the fixtures
/// cannot tell the two forms apart - measured, by folding the field values with
/// the divides collapsed and getting the identical checksum. Off the default
/// control they differ, so the form is kept.
#[must_use]
pub fn regular_spot_quantity_base_at(
    distance: f64,
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    let per_spot = f32r(1_000_000.0 / params.base_spots_per_km2);
    let per_spot = f32r(per_spot / f32r(controls.frequency));
    f32r(per_spot * regular_density_at(distance, params, controls))
}

/// `regular_spot_height_typical_at(distance)`: the typical cone peak there.
///
/// `cube_root` is the one thing the Lua does not say, because it depends on
/// the call (#261):
///
/// - Called with the map's `distance`, the `^ (1/3)` is left for run time, and
///   the noise machine evaluates it through its fastapprox `pow`:
///   [`fast_cbrt`]. An exact root there leaves a ~7e-5 relative error that
///   dominates the blob term. See `docs/noise/random-penalty-NOTES.md`.
/// - Called with the constant `regular_blob_amplitude_maximum_distance`,
///   everything under the `^` is a constant, and the compiler folds it exactly:
///   [`folded_cbrt`].
fn regular_spot_height_typical_at(
    distance: f64,
    params: &ResourceParams,
    controls: &ResourceControls,
    cube_root: fn(f32) -> f32,
) -> f64 {
    let mean_size = f32r(f32r(params.random_spot_size_min + params.random_spot_size_max) / 2.0);
    let q = f32r(mean_size * regular_spot_quantity_base_at(distance, params, controls));
    f32r(f64::from(cube_root(q as f32)) / rq_disc_area(params.regular_rq_factor))
}

/// `pi/3 * rq ^ 2`, the Lua's grouping: `(pi/3) * (rq * rq)`.
///
/// `^ 2` is the machine's exact squaring, so it is a plain f32 product.
fn rq_disc_area(rq: f64) -> f64 {
    f32r(f32r(PI / 3.0) * f32r(rq * rq))
}

/// `regular_blob_amplitude_maximum_distance`.
#[must_use]
pub fn regular_blob_amplitude_maximum_distance(params: &ResourceParams) -> f64 {
    if starting_sign(params) == -1 {
        DOUBLE_DENSITY_DISTANCE
    } else {
        DOUBLE_DENSITY_DISTANCE + REGULAR_PATCH_FADE_IN_DISTANCE
    }
}

/// `regular_spot_height_typical_at(regular_blob_amplitude_maximum_distance)`,
/// the constant half of the `min` in [`regular_blob_amplitude_at`].
///
/// A position-independent scalar, so a field works it out once.
#[must_use]
pub fn regular_spot_height_at_maximum_distance(
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    regular_spot_height_typical_at(
        regular_blob_amplitude_maximum_distance(params),
        params,
        controls,
        folded_cbrt,
    )
}

/// `regular_blob_amplitude_at(distance)` at the map's own `distance`, given
/// [`regular_spot_height_at_maximum_distance`].
#[must_use]
pub fn regular_blob_amplitude_at(
    distance: f64,
    height_at_maximum: f64,
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    let at_d = regular_spot_height_typical_at(distance, params, controls, fast_cbrt);
    // Max-distance value first, as the TypeScript writes it.
    f32r(REGULAR_BLOB_AMPLITUDE_MULTIPLIER * min2(height_at_maximum, at_d))
}

/// `regular_blob_amplitude_at(regular_blob_amplitude_maximum_distance)`, the
/// call `basement_value` makes: a constant, and at least the amplitude at any
/// distance.
///
/// Both sides of the `min` are the same folded height here, so it is that
/// height alone.
#[must_use]
pub fn regular_blob_amplitude_maximum(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    f32r(
        REGULAR_BLOB_AMPLITUDE_MULTIPLIER
            * regular_spot_height_at_maximum_distance(params, controls),
    )
}

/// `starting_amount`: total resource "stuff" allotted to the starting area,
/// before the split.
#[must_use]
pub fn starting_amount(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    let v = f32r(20000.0 * params.base_density);
    let v = f32r(v * f32r(f32r(controls.frequency) + 1.0));
    f32r(v * f32r(controls.size))
}

/// `starting_area_spot_quantity`: `starting_amount` spread across the
/// starting-area spots. Two sequential divides, as written.
#[must_use]
pub fn starting_area_spot_quantity(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    let v = f32r(starting_amount(params, controls) / STARTING_PATCHES_SPLIT);
    f32r(v / f32r(controls.frequency))
}

/// `starting_modulation(distance)`: 1 inside the starting-area placement
/// radius, 0 outside (the boundary itself is outside).
#[must_use]
pub fn starting_modulation(distance: f64) -> f64 {
    if distance < STARTING_RESOURCE_PLACEMENT_RADIUS {
        1.0
    } else {
        0.0
    }
}

/// `starting_density_at(distance)`: `starting_amount` spread over the
/// starting-area disc, gated by `starting_modulation`.
#[must_use]
pub fn starting_density_at(
    distance: f64,
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    // `pi * r * r` is `(pi * r) * r`.
    let disc =
        f32r(f32r(PI * STARTING_RESOURCE_PLACEMENT_RADIUS) * STARTING_RESOURCE_PLACEMENT_RADIUS);
    f32r(f32r(starting_amount(params, controls) / disc) * starting_modulation(distance))
}

/// `starting_rq_factor * starting_area_spot_quantity ^ (1/3)`: the starting
/// set's `spot_radius_expression`, a constant the compiler folds (#261).
#[must_use]
pub fn starting_spot_radius(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    f32r(
        params.starting_rq_factor
            * f64::from(folded_cbrt(
                starting_area_spot_quantity(params, controls) as f32
            )),
    )
}

/// `2 * starting_rq_factor * starting_area_spot_quantity ^ (1/3)`: the starting
/// set's `maximum_spot_basement_radius`, folded like the radius.
#[must_use]
pub fn starting_maximum_basement_radius(
    params: &ResourceParams,
    controls: &ResourceControls,
) -> f64 {
    f32r(
        f32r(2.0 * params.starting_rq_factor)
            * f64::from(folded_cbrt(
                starting_area_spot_quantity(params, controls) as f32
            )),
    )
}

/// `starting_favorability_base_at(distance, elevation)`.
///
/// ```text
/// starting_resources_lake_mask * starting_modulation * origin_excluder * 2
///   - min(1, distance / starting_resource_placement_radius)
/// ```
///
/// where `starting_resources_lake_mask = clamp((elevation - 1)/10, 0, 1)`,
/// `origin_excluder = distance > 40` (avoid the crash site) and
/// `starting_modulation = starting_resource_placement_radius > distance`.
///
/// **In 2.1.9+ this is DETERMINISTIC** - the `random_penalty_at(0.5, 1)` term
/// the 2.0.77 expression carried is gone, and so is the separate lake field.
/// `params` and `controls` are unused today and kept for a stable signature
/// across the starting-patch local functions, matching the TypeScript.
#[must_use]
pub fn starting_favorability_base_at(
    distance: f64,
    elevation: f64,
    _params: &ResourceParams,
    _controls: &ResourceControls,
) -> f64 {
    let origin_excluder = if distance > 40.0 { 1.0 } else { 0.0 };
    let lake_mask = clamp(f32r(f32r(elevation - 1.0) / 10.0), 0.0, 1.0);
    // `lake_mask * modulation * origin_excluder * 2`, left to right. The
    // booleans are exactly 0 or 1, so those two products are exact.
    let mask = f32r(f32r(f32r(lake_mask * starting_modulation(distance)) * origin_excluder) * 2.0);
    // Literal first, as the TypeScript writes it.
    f32r(mask - min2(1.0, f32r(distance / STARTING_RESOURCE_PLACEMENT_RADIUS)))
}

/// `starting_blob_amplitude` - a scalar, referenced by `basement_value` even
/// for a regular-only resource. Every operand is a constant, so its cube root
/// is folded (#261).
#[must_use]
pub fn starting_blob_amplitude(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    f32r(
        f32r(STARTING_BLOB_AMPLITUDE_MULTIPLIER / rq_disc_area(params.starting_rq_factor))
            * f64::from(folded_cbrt(
                starting_area_spot_quantity(params, controls) as f32
            )),
    )
}

/// `basement_value = -6 * max(regular_blob_amplitude_at(max_distance), starting_blob_amplitude)`.
///
/// The constant floor the spot field is initialised to and clamped at. Both
/// `spot_noise` calls in the expression share it, which is why it references
/// the starting term even for oil and uranium.
///
/// `spot_noise` takes it as a constant, so both amplitudes are folded, cube
/// roots included. Until #261 they went through [`fast_cbrt`], and every
/// position no cone reaches sat 0.61 / 0.41 / 0.375 (iron / uranium / copper)
/// above the game.
#[must_use]
pub fn basement_value(params: &ResourceParams, controls: &ResourceControls) -> f64 {
    let regular = regular_blob_amplitude_maximum(params, controls);
    // Regular first, as the TypeScript writes it.
    f32r(-6.0 * max2(regular, starting_blob_amplitude(params, controls)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::nauvis_catalog::resource_by_name;

    const DEFAULTS: ResourceControls = ResourceControls {
        frequency: 1.0,
        size: 1.0,
    };

    fn iron() -> &'static ResourceParams {
        resource_by_name("iron-ore").expect("iron is in the catalog")
    }

    #[test]
    fn the_fade_in_and_double_density_ramps_have_the_shape_the_lua_gives_them() {
        let p = iron();
        // Inside the starting radius the regular density is zero, which is what
        // makes regular spots near spawn get quantity 0 and be skipped.
        assert_eq!(regular_density_at(0.0, p, &DEFAULTS), 0.0);
        assert_eq!(regular_density_at(150.0, p, &DEFAULTS), 0.0);
        // Fully faded in at 150 + 300, still before the double-density ramp.
        assert_eq!(
            regular_density_at(450.0, p, &DEFAULTS),
            // Each step rounded to f32, as the game's noise machine does.
            f32r(10.0 * f32r(1.0 + f32r(150.0 / 1300.0)))
        );
        // The ramp saturates at fade-in + double-density distance.
        assert_eq!(regular_density_at(1600.0, p, &DEFAULTS), 20.0);
        assert_eq!(regular_density_at(99999.0, p, &DEFAULTS), 20.0);
    }

    #[test]
    fn size_effective_distance_subtracts_the_fade_in_for_every_base_resource() {
        // The `sign == -1` branch is unreachable for all six, so this pins that
        // the OTHER branch is the one every resource takes - a port that had
        // the ternary inverted would still produce a plausible ramp.
        for p in crate::resources::nauvis_catalog::NAUVIS_RESOURCE_CATALOG.iter() {
            assert_eq!(size_effective_distance_at(1000.0, p), 700.0, "{}", p.name);
            assert_eq!(
                regular_blob_amplitude_maximum_distance(p),
                1600.0,
                "{}",
                p.name
            );
        }
    }

    #[test]
    fn starting_modulation_excludes_its_own_boundary() {
        // `starting_resource_placement_radius > distance`, so 150 itself is
        // OUTSIDE. A `>=` would extend every starting patch by a ring.
        assert_eq!(starting_modulation(149.999), 1.0);
        assert_eq!(starting_modulation(150.0), 0.0);
        assert_eq!(starting_modulation(150.001), 0.0);
    }

    #[test]
    fn the_origin_excluder_keeps_starting_spots_off_the_crash_site() {
        // New in 2.1.9: `origin_excluder = "distance > 40"`. Without it the
        // favorability peaks at spawn and the game buries the crash site.
        let p = iron();
        let high_elevation = 20.0;
        let at_30 = starting_favorability_base_at(30.0, high_elevation, p, &DEFAULTS);
        let at_50 = starting_favorability_base_at(50.0, high_elevation, p, &DEFAULTS);
        assert!(at_30 < 0.0, "inside 40 the mask is zeroed: {at_30}");
        assert!(
            at_50 > 1.0,
            "outside 40 it is the lake mask times two: {at_50}"
        );
        assert_eq!(
            starting_favorability_base_at(40.0, high_elevation, p, &DEFAULTS),
            f32r(-f32r(40.0 / 150.0))
        );
    }

    #[test]
    fn the_lake_mask_clamps_and_the_distance_term_clamps() {
        let p = iron();
        // Below water the mask is 0, so favorability is just the distance term.
        assert_eq!(
            starting_favorability_base_at(100.0, 0.5, p, &DEFAULTS),
            f32r(-f32r(100.0 / 150.0))
        );
        // The distance term is `min(1, d / 150)`, clamped - a 2.1.9 change.
        // Beyond the radius the modulation zeroes the mask too, so it is -1 flat.
        assert_eq!(
            starting_favorability_base_at(300.0, 99.0, p, &DEFAULTS),
            -1.0
        );
        assert_eq!(
            starting_favorability_base_at(9999.0, 99.0, p, &DEFAULTS),
            -1.0
        );
    }

    #[test]
    fn the_basement_is_the_larger_of_the_two_blob_amplitudes_times_minus_six() {
        // Iron's regular amplitude wins its max, and that is worth pinning: a
        // port that took the starting term would be 8.5x too shallow and every
        // patch edge would sit in the wrong place.
        let p = iron();
        let regular = regular_blob_amplitude_maximum(p, &DEFAULTS);
        let starting = starting_blob_amplitude(p, &DEFAULTS);
        assert!(regular > starting, "{regular} vs {starting}");
        assert_eq!(basement_value(p, &DEFAULTS), f32r(-6.0 * regular));
    }

    #[test]
    fn a_regular_only_resource_still_reads_the_starting_blob_amplitude() {
        // Oil and uranium have no starting placement, and the basement STILL
        // references the starting term because both `spot_noise` calls in the
        // expression share one basement. Dropping it would be invisible for
        // iron (whose regular term wins anyway) and wrong for anything whose
        // starting term is the larger.
        for name in ["crude-oil", "uranium-ore"] {
            let p = resource_by_name(name).expect(name);
            assert!(!p.has_starting_area_placement);
            assert!(starting_blob_amplitude(p, &DEFAULTS) > 0.0, "{name}");
        }
    }

    #[test]
    fn the_controls_reach_the_scalars_they_belong_to() {
        // Every fixture case runs at frequency = size = 1, so a control dropped
        // on the floor would be invisible to tier 1 entirely.
        let p = iron();
        let base = starting_area_spot_quantity(p, &DEFAULTS);
        let freq = ResourceControls {
            frequency: 2.0,
            size: 1.0,
        };
        let size = ResourceControls {
            frequency: 1.0,
            size: 2.0,
        };
        assert_ne!(starting_area_spot_quantity(p, &freq), base, "frequency");
        assert_ne!(starting_area_spot_quantity(p, &size), base, "size");
        assert_ne!(
            regular_density_at(1000.0, p, &freq),
            regular_density_at(1000.0, p, &DEFAULTS),
            "frequency reaches the regular density"
        );
        assert_ne!(
            regular_density_at(1000.0, p, &size),
            regular_density_at(1000.0, p, &DEFAULTS),
            "size reaches the regular density"
        );
    }

    #[test]
    fn frequency_cancels_out_of_the_regular_quantity_base_but_only_algebraically() {
        // `(1e6 / spots / f) * (baseDensity * f * size * ...)`: the `f`
        // divides out. So MORE frequency means more spots of the SAME size,
        // which is the knob's whole meaning - and it also means this scalar is
        // a poor place to look for a dropped frequency lever.
        //
        // It cancels EXACTLY at the powers of two, and does not at 0.3 or 3.
        // That is the f32 rounding of each step showing: the algebra is exact,
        // the arithmetic is not, and which one you get depends on the value.
        // Worth knowing before reading an unchanged number here as a dropped
        // control.
        let p = iron();
        let base = regular_spot_quantity_base_at(1000.0, p, &DEFAULTS);
        for f in [0.5, 2.0, 4.0] {
            let c = ResourceControls {
                frequency: f,
                size: 1.0,
            };
            assert_eq!(
                regular_spot_quantity_base_at(1000.0, p, &c),
                base,
                "at f = {f}"
            );
        }
        let awkward = ResourceControls {
            frequency: 0.3,
            size: 1.0,
        };
        assert_ne!(regular_spot_quantity_base_at(1000.0, p, &awkward), base);
        let three = ResourceControls {
            frequency: 3.0,
            size: 1.0,
        };
        let off = regular_spot_quantity_base_at(1000.0, p, &three);
        assert_ne!(off, base);
        assert!((off - base).abs() / base < 1e-6, "an f32 step, not a lever");
    }

    #[test]
    fn the_two_sequential_divides_are_not_one_divide_by_a_product() {
        // Off the default control the two forms differ in the last bits, and
        // no fixture can see it because every case has frequency = 1. Pinned
        // here so the collapse cannot be made silently.
        let p = iron();
        let c = ResourceControls {
            frequency: 0.3,
            size: 1.0,
        };
        // Each divide rounds to f32, so the two forms differ in the last bit.
        let two = f32r(f32r(1_000_000.0 / p.base_spots_per_km2) / f32r(c.frequency));
        let one = f32r(1_000_000.0 / f32r(p.base_spots_per_km2 * f32r(c.frequency)));
        assert_ne!(two, one);
        assert_eq!(
            regular_spot_quantity_base_at(1000.0, p, &c),
            f32r(two * regular_density_at(1000.0, p, &c))
        );
    }

    #[test]
    fn a_constant_cube_root_is_folded_exactly_and_a_running_one_is_not() {
        // #261. The two roots differ by ~5e-5, and which one the game uses
        // depends on whether the compiler can fold it. Pinned as values on both
        // sides, so swapping either root turns this red.
        let p = iron();
        let max_distance = regular_blob_amplitude_maximum_distance(p);
        let folded = regular_spot_height_at_maximum_distance(p, &DEFAULTS);
        let running = regular_spot_height_typical_at(max_distance, p, &DEFAULTS, fast_cbrt);
        assert!(running < folded, "{running} vs {folded}");
        assert!((folded - running) / folded < 1e-4, "a small gap");
        // Past the maximum distance the density is flat, so the `min` meets the
        // same quantity on both sides and picks between the two ROOTS.
        assert_eq!(
            regular_blob_amplitude_at(5000.0, folded, p, &DEFAULTS),
            f32r(running / 8.0)
        );
        assert_eq!(
            regular_blob_amplitude_maximum(p, &DEFAULTS),
            f32r(folded / 8.0)
        );

        let root = f64::from(folded_cbrt(starting_area_spot_quantity(p, &DEFAULTS) as f32));
        assert_eq!(
            starting_spot_radius(p, &DEFAULTS),
            f32r(p.starting_rq_factor * root)
        );
        assert_eq!(
            starting_blob_amplitude(p, &DEFAULTS),
            f32r(f32r(0.125 / rq_disc_area(p.starting_rq_factor)) * root)
        );
    }
}
