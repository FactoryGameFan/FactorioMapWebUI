//! What a Nauvis map type changes (#486).
//!
//! A map type is a set of `property_expression_names` overrides: the surface
//! names a different expression for a property, and everything that reads the
//! PROPERTY follows. The dropdown in the game's map generator (and in this
//! app) changes `elevation` alone. The game's own presets change more
//! (`base/prototypes/map-gen-presets.lua`, the same at 2.0.77 and 2.1.28):
//!
//! | property                   | Lakes, Island                    | Ribbon world |
//! | -------------------------- | -------------------------------- | ------------ |
//! | `elevation`                | `elevation_lakes`, `_island`     | `_lakes`     |
//! | `moisture`                 | `moisture_basic`                 |              |
//! | `aux`                      | `aux_basic`                      |              |
//! | `cliffiness`               | `cliffiness_basic`               |              |
//! | `cliff_elevation`          | `cliff_elevation_from_elevation` |              |
//! | `trees_forest_path_cutout` | `1`                              | `1`          |
//!
//! So each one is its own switch here, and a map may set any mix of them.
//!
//! ## Who reads `elevation`
//!
//! On Nauvis only three things do: the two water tiles, the starting ore
//! patches (`starting_resources_lake_mask`) and `cliff_elevation` when it is
//! `cliff_elevation_from_elevation`. `cliff_elevation_nauvis`,
//! `cliffiness_nauvis`, `aux_nauvis` and `moisture_nauvis` name
//! `elevation_nauvis`'s own parts, not the property, so the dropdown alone
//! leaves the cliff lines, the climate, the trees, the rocks and the enemy
//! bases where they were, and only water moves them.
//!
//! ## `cliff_smoothing` is not a switch
//!
//! The Lakes and Island presets also ask for a cliff smoothing of 1. A real
//! game does not use it: the Nauvis planet sets it to 0 whatever the preset or
//! the exchange string says (`scripts/probes/nauvis-map-types/README.md`).

use crate::at::At;
use crate::distance_from_nearest_point::Point;
use crate::expressions::elevation_lakes::{ElevationLakes, ElevationLakesParams};
use crate::expressions::elevation_nauvis::{ElevationNauvis, ElevationNauvisParams};

/// The expression the `elevation` property names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NauvisElevation {
    /// `elevation_nauvis`, the default.
    #[default]
    Nauvis,
    /// `elevation_lakes`.
    Lakes,
    /// `elevation_island`.
    Island,
}

/// The property overrides one Nauvis map carries. [`Default`] is the default
/// map: no override at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NauvisOverrides {
    /// What `elevation` names.
    pub elevation: NauvisElevation,
    /// `moisture = "moisture_basic"`, not `moisture_nauvis`.
    pub moisture_basic: bool,
    /// `aux = "aux_basic"`, not `aux_nauvis`.
    pub aux_basic: bool,
    /// `cliffiness = "cliffiness_basic"`, not `cliffiness_nauvis`.
    pub cliffiness_basic: bool,
    /// `cliff_elevation = "cliff_elevation_from_elevation"`, not
    /// `cliff_elevation_nauvis`.
    pub cliff_elevation_from_elevation: bool,
    /// `trees_forest_path_cutout = 1`: no paths cut through the forests.
    pub no_forest_paths: bool,
}

/// What the map's `elevation` property evaluates to.
pub enum MapElevation {
    Nauvis(Box<ElevationNauvis>),
    /// `elevation_lakes` or `elevation_island`: one tree, two sets of
    /// constants.
    Lakes(Box<ElevationLakes>),
}

impl MapElevation {
    /// Build the tree `kind` names. `starting_lake_positions` of `None`
    /// derives the game's own.
    #[must_use]
    pub fn new(
        kind: NauvisElevation,
        seed0: u32,
        water_level: f64,
        segmentation_multiplier: f64,
        starting_positions: &[Point],
        starting_lake_positions: Option<&[Point]>,
    ) -> Self {
        let starting_positions = starting_positions.to_vec();
        let starting_lake_positions = starting_lake_positions.map(<[Point]>::to_vec);
        if kind == NauvisElevation::Nauvis {
            return Self::Nauvis(Box::new(ElevationNauvis::new(&ElevationNauvisParams {
                seed0,
                water_level,
                segmentation_multiplier,
                starting_positions,
                starting_lake_positions,
                with_cliff_elevation: true,
            })));
        }
        let lakes = ElevationLakesParams {
            water_level,
            segmentation_multiplier,
            starting_positions,
            starting_lake_positions,
            ..ElevationLakesParams::defaults(seed0)
        };
        Self::Lakes(Box::new(ElevationLakes::new(
            &if kind == NauvisElevation::Island {
                lakes.to_island()
            } else {
                lakes
            },
        )))
    }

    /// Evaluate at one point.
    #[must_use]
    pub fn eval(&self, x: f64, y: f64) -> f64 {
        self.eval_at(At::point(x, y))
    }

    /// Evaluate at an [`At`]; on a tile every noise op takes the grid path.
    #[must_use]
    pub fn eval_at(&self, at: At) -> f64 {
        match self {
            Self::Nauvis(e) => e.eval_at(at),
            Self::Lakes(e) => e.eval_at(at),
        }
    }
}
