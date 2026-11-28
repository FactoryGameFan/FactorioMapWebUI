//! The twenty Nauvis tree autoplacers, as a real surface's map generation
//! reads them (#16): the fifteen forest species of [`super::catalog`] and the
//! five dead and dry trees built over them.
//!
//! From `base/prototypes/entity/trees.lua` (2.1.23), every probability an f32
//! step at a time in the Lua's own order:
//!
//! ```text
//! tree_dead_desert     = 0.2 * max(tree_08, tree_08_brown, tree_08_red,
//!                                  tree_08_extended, desert)
//!                            * clamp(1 - tree_small_noise, 0, 2)
//! tree_dead_grey_trunk = max(0.2 * max(tree_dead_desert, tree_02, tree_02_red,
//!                                      tree_03, tree_04)
//!                                * clamp(1 - tree_small_noise, 0, 2),
//!                            tree_dead_desert)
//! tree_dry_hairy       = 0.2 * max(tree_05, tree_06, tree_06_brown) * clamp(...)
//! tree_dead_dry_hairy  = 0.2 * max(tree_05, tree_06, tree_06_brown,
//!                                  tree_09, tree_09_brown, tree_09_red) * clamp(...)
//! tree_dry             = 0.2 * max(tree_01, tree_09, tree_09_brown,
//!                                  tree_09_red) * clamp(...)
//! ```
//!
//! `tree_dead_desert` has two locals of its own. Their distance and size
//! terms are PARENTHESISED in the Lua, unlike the species', so they are
//! summed first and then added:
//!
//! ```text
//! tree_08_extended = min(0.1, trees_forest_path_cutout_faded,
//!                        min(0, ramps{temperature 13, 14, 16, 17},
//!                               ramps{moisture 0.05, 0.15, 0.3, 0.4})
//!                        + (min(0, distance/20 - 3) - 0.5 + 0.2 * control:trees:size)
//!                        + tree_noise)
//! desert           = min(0.1, trees_forest_path_cutout_faded,
//!                        min(0, ramps{moisture -0.2, -0.1, 0.1, 0.2})
//!                        + (min(0, distance/20 - 3) - 0.5 + 0.2 * control:trees:size)
//!                        + min(tree_noise, desert_noise + 0.2))
//! ```
//!
//! `tree_noise` is `tree_08_red`'s own noise term (seed1 `tree-08-red`, input
//! scale 1/30, output scale 0.5), and `desert_noise` is a new one (seed1
//! `tree-08-desert`, input scale 1/50, output scale 0.7).
//!
//! The probabilities are not clamped: a negative value still wins an empty
//! tile in the generator's arbitration and still spends a draw.

use crate::at::At;
use crate::eval::math::{clamp, f32r, max, min, min2};
use crate::multioctave_noise::{MultioctaveParams, Prepared};

use super::asymmetric_ramps::asymmetric_ramps;
use super::catalog::TREE_SPECIES;
use super::field::{TreeFields, TreeTerms};

/// The twenty tree prototypes, in the order their autoplace `order` sorts
/// them, which is the order a chunk's random stream serves them. Each is a
/// group of its own: no two share an `order`.
pub const NAUVIS_TREES: [&str; 20] = [
    "tree-05",
    "tree-04",
    "tree-01",
    "tree-07",
    "tree-02",
    "tree-03",
    "tree-08",
    "tree-02-red",
    "tree-09",
    "tree-09-brown",
    "tree-08-brown",
    "tree-06",
    "tree-09-red",
    "tree-08-red",
    "tree-06-brown",
    "dead-tree-desert",
    "dead-dry-hairy-tree",
    "dry-hairy-tree",
    "dead-grey-trunk",
    "dry-tree",
];

/// The first of the five dead and dry trees in [`NAUVIS_TREES`].
pub const FIRST_DEAD_TREE: usize = 15;

/// `crc32("tree-08-desert")`.
const DESERT_NOISE_SEED1: u32 = 3_123_898_507;

/// The index in [`TREE_SPECIES`] of a forest species' expression name.
fn species_index(name: &str) -> usize {
    TREE_SPECIES
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("no species {name}"))
}

/// The twenty probabilities over one [`TreeFields`].
pub struct NauvisTreeProbabilities<'a> {
    fields: &'a TreeFields<'a>,
    /// For each of the first fifteen entries of [`NAUVIS_TREES`], its index
    /// in [`TREE_SPECIES`].
    species: [usize; FIRST_DEAD_TREE],
    desert_noise: Prepared,
}

impl<'a> NauvisTreeProbabilities<'a> {
    #[must_use]
    pub fn new(fields: &'a TreeFields<'a>) -> Self {
        let species = core::array::from_fn(|k| species_index(&NAUVIS_TREES[k].replace('-', "_")));
        Self {
            fields,
            species,
            desert_noise: Prepared::new(&MultioctaveParams {
                seed0: fields.seed0(),
                seed1: DESERT_NOISE_SEED1,
                octaves: 3.0,
                persistence: 0.65,
                input_scale: f32r(f32r(1.0 / 50.0) * f32r(fields.trees_frequency())),
                output_scale: f32r(0.7),
            }),
        }
    }

    /// The shared terms at `at`, for [`Self::all_from`].
    #[must_use]
    pub fn terms_at(&self, at: At) -> TreeTerms {
        self.fields.terms_at(at)
    }

    /// Every probability at `at`, in [`NAUVIS_TREES`] order.
    #[must_use]
    pub fn all_at(&self, at: At) -> [f64; 20] {
        self.all_from(&self.terms_at(at), at)
    }

    /// Every probability from the shared terms already read at `at`.
    #[must_use]
    pub fn all_from(&self, t: &TreeTerms, at: At) -> [f64; 20] {
        self.combine(t, at, false)
    }

    /// What the generator needs at `at`: every probability above 0 exactly,
    /// and every other one at or below 0, but not necessarily its exact
    /// value. A tree whose probability is at or below 0 never places (a roll
    /// places when `p > U`, `U` in `[0, 1)`), and each tree is a group of its
    /// own, so its exact value cannot change a winner either. So a species
    /// whose `cap`, cutout or `cheap + max_noise` is already at or below 0
    /// skips its noise and reads 0.
    ///
    /// The five dead trees take a `max` over species: where that max is above
    /// 0 it is one of the exact values, and where it is not, a 0 in its place
    /// still gives a probability at or below 0. Where the cutout is at or
    /// below 0, which bounds every species and both of `tree_dead_desert`'s
    /// locals, nothing else is read. `placement_agrees_with_the_exact_path`
    /// and the replay hold it to the exact path.
    #[must_use]
    pub fn placement_at(&self, at: At) -> [f64; 20] {
        self.placement_with(at, None)
    }

    /// [`Self::placement_at`], reading the moisture from `moisture` when given
    /// (the value the tile pass already read at `at`) rather than evaluating
    /// it.
    #[must_use]
    pub fn placement_with(&self, at: At, moisture: Option<f64>) -> [f64; 20] {
        let small_noise = self.fields.small_noise_at(at);
        let cutout_faded = self.fields.cutout_faded_from(small_noise, at);
        if cutout_faded <= 0.0 {
            return [0.0; 20];
        }
        let t = TreeTerms {
            temperature: self.fields.temperature_at(at),
            moisture: moisture.unwrap_or_else(|| self.fields.moisture_at(at)),
            distance_term: self.fields.distance_term_at(at),
            small_noise,
            small_term: TreeFields::small_term(small_noise),
            cutout_faded,
        };
        self.combine(&t, at, true)
    }

    /// The twenty probabilities; with `skip`, [`Self::placement_at`]'s rule.
    fn combine(&self, t: &TreeTerms, at: At, skip: bool) -> [f64; 20] {
        let mut p = [0.0; 20];
        for k in 0..FIRST_DEAD_TREE {
            p[k] = if skip && self.fields.certainly_not_positive(self.species[k], t) {
                0.0
            } else {
                self.fields.probability_from(self.species[k], t, at)
            };
        }
        let by = |name: &str| p[NAUVIS_TREES.iter().position(|n| *n == name).unwrap_or(0)];
        let (t01, t02, t02r, t03, t04) = (
            by("tree-01"),
            by("tree-02"),
            by("tree-02-red"),
            by("tree-03"),
            by("tree-04"),
        );
        let (t05, t06, t06b) = (by("tree-05"), by("tree-06"), by("tree-06-brown"));
        let (t08, t08b, t08r) = (by("tree-08"), by("tree-08-brown"), by("tree-08-red"));
        let (t09, t09b, t09r) = (by("tree-09"), by("tree-09-brown"), by("tree-09-red"));

        // `clamp(1 - tree_small_noise, 0, 2)`.
        let fade = clamp(f32r(1.0 - t.small_noise), 0.0, 2.0);
        let dead = |m: f64| f32r(f32r(f32r(0.2) * m) * fade);

        // The two locals' shared tail: `(min(0, distance/20 - 3) - 0.5 + 0.2
        // * size)`, summed inside its own parentheses.
        let tail = f32r(f32r(t.distance_term - f32r(0.5)) + self.fields.size_gain());
        let climate_extended = f32r(
            min(&[
                0.0,
                asymmetric_ramps(t.temperature, 13.0, 14.0, 16.0, 17.0),
                asymmetric_ramps(t.moisture, 0.05, 0.15, 0.3, 0.4),
            ]) + tail,
        );
        let climate_desert =
            f32r(min2(0.0, asymmetric_ramps(t.moisture, -0.2, -0.1, 0.1, 0.2)) + tail);
        // Both locals add at most `tree_noise`, whose magnitude is bounded
        // by `tree_08_red`'s, so where neither sum can pass 0 neither noise
        // is read.
        let bound = self.fields.max_noise(self.species[13]);
        let (extended, desert) =
            if skip && climate_extended + bound <= 0.0 && climate_desert + bound <= 0.0 {
                (0.0, 0.0)
            } else {
                let tree_noise = self.fields.species_noise_at(self.species[13], at);
                let extended = min(&[
                    f32r(0.1),
                    t.cutout_faded,
                    f32r(climate_extended + tree_noise),
                ]);
                let desert_noise = f64::from(self.desert_noise.eval_at(at));
                let desert = min(&[
                    f32r(0.1),
                    t.cutout_faded,
                    f32r(climate_desert + min2(tree_noise, f32r(desert_noise + f32r(0.2)))),
                ]);
                (extended, desert)
            };
        let dead_desert = dead(max(&[t08, t08b, t08r, extended, desert]));
        p[FIRST_DEAD_TREE] = dead_desert;
        p[FIRST_DEAD_TREE + 1] = dead(max(&[t05, t06, t06b, t09, t09b, t09r]));
        p[FIRST_DEAD_TREE + 2] = dead(max(&[t05, t06, t06b]));
        p[FIRST_DEAD_TREE + 3] =
            max(&[dead(max(&[dead_desert, t02, t02r, t03, t04])), dead_desert]);
        p[FIRST_DEAD_TREE + 4] = dead(max(&[t01, t09, t09b, t09r]));
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The twenty sort in the order their autoplace `order` strings sort,
    /// bytewise, which is the order `prepareAutoplacers` serves them in. The
    /// strings are the ones the game reports at runtime
    /// (`oracle-nauvis-real-surface-trees.seed123456.json`).
    #[test]
    fn the_trees_are_listed_in_autoplace_order() {
        let order = |n: &str| match n {
            "tree-01" => "a[tree]-b[forest]-a[wet]-c[cold]",
            "tree-02" => "a[tree]-b[forest]-b[moist]-b[cold]",
            "tree-02-red" => "a[tree]-b[forest]-c[medium]-b[cold]",
            "tree-03" => "a[tree]-b[forest]-b[moist]-c[hot]",
            "tree-04" => "a[tree]-b[forest]-a[wet]-b[medium]",
            "tree-05" => "a[tree]-b[forest]-a[wet]-a[hot]",
            "tree-06" => "a[tree]-b[forest]-d[dry]-c[cold]",
            "tree-06-brown" => "a[tree]-b[forest]-e[verydry]-c[cold]",
            "tree-07" => "a[tree]-b[forest]-b[moist]-a[medium]",
            "tree-08" => "a[tree]-b[forest]-c[medium]-a[medium]",
            "tree-08-brown" => "a[tree]-b[forest]-d[dry]-b[medium]",
            "tree-08-red" => "a[tree]-b[forest]-e[verydry]-b[medium]",
            "tree-09" => "a[tree]-b[forest]-c[medium]-c[hot]",
            "tree-09-brown" => "a[tree]-b[forest]-d[dry]-a[hot]",
            "tree-09-red" => "a[tree]-b[forest]-e[verydry]-a[hot]",
            "dead-tree-desert" => "a[tree]-d[dead]-a[desert]",
            "dead-dry-hairy-tree" => "a[tree]-d[dead]-c[dead-hairy]",
            "dry-hairy-tree" => "a[tree]-d[dead]-c[hairy]",
            "dead-grey-trunk" => "a[tree]-d[dead]-d[grey]",
            "dry-tree" => "a[tree]-d[dead]-e[dry-tree]",
            _ => panic!("{n}"),
        };
        for w in NAUVIS_TREES.windows(2) {
            assert!(order(w[0]).as_bytes() < order(w[1]).as_bytes(), "{w:?}");
        }
    }
}
