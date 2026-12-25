//! Enemy-base constants and distance scalars, ported from
//! `src/noise/enemies/enemyCatalog.ts`.

use crate::eval::math::{clamp, f32r, max2};

/// `basis_noise` / `spot_noise` `seed1` for the enemy layer.
pub const ENEMY_SEED1: u32 = 123;

/// `spot_noise` region size, in tiles.
pub const ENEMY_REGION_SIZE: u64 = 512;

/// `candidate_spot_count`.
pub const ENEMY_CANDIDATE_SPOT_COUNT: usize = 100;

/// The candidate spacing `spot_noise` uses for the enemy-base field.
///
/// `enemy_base_probability` passes `candidate_point_count = 100` and no
/// `suggested_minimum_candidate_point_spacing`, so the game derives the spacing
/// from the count. `SpotNoise::compile` (0x307033d in 2.1.23, the same sequence
/// in 2.0.77 and 2.1.25) does, in this order: `imul` the region size by itself
/// as a u32, `div` by the count (an unsigned integer divide), `cvtsi2sd`,
/// `sqrtsd`, `mulsd` by 0.5, then `cvtsd2ss` and a store to the f32 at
/// `+0x60`. For this field that is `f32(0.5 * sqrt(u32(512 * 512 / 100)))`,
/// which is `f32(0.5 * sqrt(2621))` = 25.597850799560547.
///
/// Until 2026-11-25 this was 45.254833995939045 (`32 * sqrt 2`), a number the
/// notes had recorded as the game's default. The binary does the reverse: the
/// count defaults to 256 and the spacing is derived from it. The 2.1.11 field
/// fixture is blind to the difference (it scores the same at 45.25 and at
/// 25.6); `oracle-enemy-base-full.2.1.23.json` is not.
///
/// A function, not a `const`, because `f64::sqrt` is not `const`.
#[must_use]
pub fn enemy_spacing() -> f64 {
    // `skip_span` is 1 here, so the count is `candidate_spot_count` as is.
    let region = ENEMY_REGION_SIZE as u32;
    let count = ENEMY_CANDIDATE_SPOT_COUNT as u32;
    let cells = region * region / count;
    f64::from((0.5 * f64::from(cells).sqrt()) as f32)
}

/// The spot field's basement - what a position with no cone over it reads.
///
/// **This value is why the exact-match metric needs reading carefully on this
/// layer.** A position at the basement sits near -1007, where one f32 ULP is
/// about 6e-5 - larger than the whole residual - so it is exact for free. See
/// the field's own tier-1 test.
pub const ENEMY_BASEMENT: f64 = -1000.0;

/// How far a spot can be from a sample and still raise it above the basement.
pub const ENEMY_MAX_SPOT_BASEMENT_RADIUS: f64 = 128.0;

/// The cap the spawner applies: `clamp(min(field, cap), 0, 1)`.
///
/// Both spawners pass `distance_factor = 0`, at which
/// `enemy_autoplace_base`'s `min(probability * max(0, 1 + ...), 0.25 + df*0.05)`
/// collapses to exactly `min(enemy_base_probability, 0.25)`.
pub const ENEMY_PLACEMENT_CAP: f64 = 0.25;

/// `starting_area_radius` at the default `starting_area` of 1, which is what
/// [`EnemyFieldParams::defaults`](super::field::EnemyFieldParams::defaults)
/// uses.
///
/// The game computes it as `f32(150 * f32(starting_area))`, or 0 when
/// `starting_area` is 0 (`createContext`, Factorio 2.1.23, 0x20b017a). The app
/// sends the real value with each Nauvis request, so a preset's own starting
/// area reaches the field; this constant is only the default for callers with no
/// preset - the tier-1 fixtures, which were captured at 1.
///
/// **Only the enemy field scales with it.** The resource placement radius is
/// 150 in the Lua on purpose, and the Vulcanus (0.7 * 0.75) and Gleba (0.7)
/// radii are constants too.
pub const DEFAULT_STARTING_AREA_RADIUS: f64 = 150.0;

/// `map_color` for the enemy-base overlay.
pub const ENEMY_MAP_COLOR: [u8; 3] = [255, 26, 26];

/// `random_penalty{..., amplitude = 0.1}`, the outermost operation of the
/// spawners' actual `probability_expression`.
///
/// Read by the RENDER path, not by the field - it is ported here so the render
/// PR does not have to come back for it, and it grades nothing in this layer.
pub const ENEMY_RANDOM_PENALTY_AMPLITUDE: f64 = 0.1;

/// Both spawners' `map_generator_bounding_box`, `{{-3.7,-3.2},{3.7,3.2}}`.
///
/// **Deliberately NOT `collision_box`** (`{{-2.2,-2.2},{2.2,2.2}}`). The
/// prototype docs describe `map_generator_bounding_box` as "Used instead of the
/// collision box during map generation ... if the box is bigger, the entities
/// will be placed farther apart", and the two measure very differently.
///
/// Neither Nauvis nor Vulcanus rocks declare this field, which is why the rock
/// overlays correctly use `collision_box`. **Check for
/// `map_generator_bounding_box` FIRST when porting any further overlay.**
///
/// Read by the render path, like the amplitude above.
pub const ENEMY_SPAWNER_MAP_GEN_BOX: (f64, f64) = (7.4, 6.4);

/// The `enemy-base` autoplace control's two sliders.
#[derive(Clone, Copy, Debug)]
pub struct EnemyControls {
    /// `control:enemy-base:frequency`; 1 at the default. A plain multiplier on
    /// `enemy_frequency`, so it is dead at 1.
    pub frequency: f64,
    /// `control:enemy-base:size`; 1 at the default. Enters as `sqrt(size)`, so
    /// it is dead at 1 too.
    pub size: f64,
}

impl EnemyControls {
    /// Both sliders at 1.
    #[must_use]
    pub const fn defaults() -> Self {
        Self {
            frequency: 1.0,
            size: 1.0,
        }
    }
}

/// `clamp(distance, 0, 2400) / 325`.
///
/// **Everything below saturates at `distance = 2400`**, so a sweep placed past
/// it grades the clamp and nothing else.
///
/// This and the scalars after it round to f32 at every step, in the Lua's
/// order, as the noise machine does.
#[must_use]
pub fn enemy_intensity(distance: f64) -> f64 {
    f32r(clamp(distance, 0.0, 2400.0) / 325.0)
}

/// `max(0, sqrt(size) * (15 + 4 * intensity))`.
#[must_use]
pub fn enemy_spot_radius(distance: f64, controls: &EnemyControls) -> f64 {
    let intensity = enemy_intensity(distance);
    max2(
        0.0,
        f32r(f32r(controls.size.sqrt()) * f32r(15.0 + f32r(4.0 * intensity))),
    )
}

/// `pi / 90 * radius ^ 3`.
///
/// The cube is two f32 multiplies. The game compiles a `^` with a constant
/// whole exponent to repeated squaring (`PowInt`), not to a libm power (#532).
#[must_use]
pub fn enemy_spot_quantity(distance: f64, controls: &EnemyControls) -> f64 {
    let r = enemy_spot_radius(distance, controls);
    f32r(f32r(std::f64::consts::PI / 90.0) * f32r(f32r(r * r) * r))
}

/// `(0.00001 + 0.000003 * intensity) * controls.frequency`.
#[must_use]
pub fn enemy_frequency(distance: f64, controls: &EnemyControls) -> f64 {
    let per_tile = f32r(f32r(1e-5) + f32r(f32r(3e-6) * enemy_intensity(distance)));
    f32r(per_tile * f32r(controls.frequency))
}

/// `quantity * max(0, frequency)`, the field's `density_expression`.
///
/// Its mean over a region's candidates is the total quantity that region gets,
/// so its last bits can decide whether one more base fits. In f64 one base in the
/// 121 regions around the start came or went on about 1 default map in 50,000, and on
/// 1 in 3,000 at frequency 600% and size 33% (#532).
#[must_use]
pub fn enemy_density(distance: f64, controls: &EnemyControls) -> f64 {
    let quantity = enemy_spot_quantity(distance, controls);
    let frequency = enemy_frequency(distance, controls);
    f64::from(crate::poison::f32_result(
        (quantity * max2(0.0, frequency)) as f32,
    ))
}
