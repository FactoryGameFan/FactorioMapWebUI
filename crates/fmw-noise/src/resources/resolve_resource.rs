//! Which ore the zoomed-out resource overlay draws at a world tile, if any.
//! Ported from `src/noise/resources/resolveResource.ts`; since #635 it picks
//! the winner as the game does, not the first in order.
//!
//! The game's generator ([`crate::placement::generate`], which the view at one
//! tile per pixel runs) serves the ores in two groups by autoplace `order`:
//! `"b"` is coal, copper, iron and stone, and `"c"` is uranium. This resolver
//! has no roll, so an ore takes part where its probability is at least 0.5.
//!
//! 1. **Inside a group, the tile goes to the highest probability**, a tie to
//!    the higher richness, and a full tie to the first by name.
//! 2. **The group's winner is drawn if its amount, `floor(richness)`, is at
//!    least 1** (#632). The game creates nothing for an amount of 0.
//! 3. **Uranium gets the tile only if no ore of the first group is there**,
//!    however rich it is. An ore already on the tile blocks it.
//!
//! Measured on real surfaces (`scripts/probes/nauvis-ore-richness`), all but
//! the full tie, which no captured tile has and which follows the generator.
//!
//! All six resources share one candidate stream partitioned by
//! `skip_span = 6` / `skip_offset = patch_set_index` for the regular set, and
//! the four solids share another partitioned by `skip_span = 4` / the same
//! offset - the solids register first, so their starting-set index equals their
//! regular `patch_set_index`.
//!
//! ## Crude oil is deliberately absent from the result
//!
//! It is the one `placement: Roll` resource, and a roll needs the chunk stream
//! and the collision gate that a per-tile pure resolver cannot express. The
//! renderer paints it in its own pass. **Leaving oil in this loop is what used
//! to paint its whole patch extent as solid ore** - 1,234 tiles against the
//! game's 8 entities in `[0,0]-[512,512]`.
//!
//! [`compare_priority`] is only for oil's mark: the renderer asks it which
//! ores the mark is drawn over.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::distance_from_nearest_point::Point;
use crate::eval::math::min2;
use crate::expressions::nauvis_map_type::NauvisElevation;

use super::nauvis_catalog::{
    ResourceOrder, ResourceParams, ResourcePlacement, NAUVIS_RESOURCE_CATALOG,
};
use super::resource_math::ResourceControlLevers;
use super::resource_patches::{ResourcePatches, ResourcePatchesCtx};

/// The regular set shares one candidate stream across all six resources.
pub const REGULAR_SKIP_SPAN: usize = 6;
/// The starting set shares one candidate stream across the four solids.
pub const STARTING_SKIP_SPAN: usize = 4;

/// Everything the resolver needs.
#[derive(Clone, Debug)]
pub struct ResourceResolverCtx {
    pub seed0: u32,
    /// Per-resource control levers, keyed by `control_name`. A missing entry is
    /// all-default.
    pub controls: BTreeMap<String, ResourceControlLevers>,
    pub starting_positions: Vec<Point>,
    /// Elevation inputs for the starting favorability coupling (solids only).
    pub segmentation_multiplier: f64,
    pub water_level: f64,
    pub starting_lake_positions: Option<Vec<Point>>,
    /// Which tree the map's `elevation` property names.
    pub elevation: NauvisElevation,
}

impl ResourceResolverCtx {
    /// Every resource at the game's default controls, spawning at the origin.
    #[must_use]
    pub fn defaults(seed0: u32) -> Self {
        Self {
            seed0,
            controls: BTreeMap::new(),
            starting_positions: vec![Point { x: 0.0, y: 0.0 }],
            segmentation_multiplier: 1.0,
            water_level: 0.0,
            starting_lake_positions: None,
            elevation: NauvisElevation::Nauvis,
        }
    }
}

fn order_rank(o: ResourceOrder) -> i32 {
    match o {
        ResourceOrder::B => 0,
        ResourceOrder::C => 1,
    }
}

/// Draw priority between two resources: [`Ordering::Less`] when `a` is drawn in
/// preference to `b`.
///
/// The TypeScript is `orderRank(a) - orderRank(b) || a.index - b.index`, and
/// JavaScript's `||` falls through on 0 - so in Rust it is `then`, not a
/// two-key tuple comparison written by hand.
#[must_use]
pub fn compare_priority(a: &ResourceParams, b: &ResourceParams) -> Ordering {
    order_rank(a.order)
        .cmp(&order_rank(b.order))
        .then(a.patch_set_index.cmp(&b.patch_set_index))
}

/// The compiled resolver over the THRESHOLD catalog resources whose `size`
/// control is above 0.
pub struct ResourceResolver {
    /// Sorted as the generator serves them: by autoplace `order`, then by name.
    fields: Vec<(&'static ResourceParams, ResourcePatches)>,
}

impl ResourceResolver {
    #[must_use]
    pub fn new(ctx: &ResourceResolverCtx) -> Self {
        let mut fields: Vec<(&'static ResourceParams, ResourcePatches)> = Vec::new();
        for params in NAUVIS_RESOURCE_CATALOG.iter() {
            // Roll resources - crude oil alone - are not thresholded and are
            // not resolved here. See the module header.
            if params.placement == ResourcePlacement::Roll {
                continue;
            }
            let levers = ctx
                .controls
                .get(params.control_name)
                .copied()
                .unwrap_or_else(ResourceControlLevers::defaults);
            // A disabled resource never appears.
            if levers.size <= 0.0 {
                continue;
            }
            let patches = ResourcePatches::new(
                params,
                &ResourcePatchesCtx {
                    seed0: ctx.seed0,
                    controls: levers,
                    starting_positions: ctx.starting_positions.clone(),
                    segmentation_multiplier: ctx.segmentation_multiplier,
                    water_level: ctx.water_level,
                    starting_lake_positions: ctx.starting_lake_positions.clone(),
                    elevation: ctx.elevation,
                    regular_skip_span: REGULAR_SKIP_SPAN,
                    regular_skip_offset: params.patch_set_index,
                    starting_skip_span: STARTING_SKIP_SPAN,
                    starting_skip_offset: params.patch_set_index,
                },
            );
            fields.push((params, patches));
        }
        fields.sort_by_key(|(p, _)| (order_rank(p.order), p.name));
        Self { fields }
    }

    /// The resource drawn at `(x, y)`, or `None`, by the module header's rule.
    #[must_use]
    pub fn resolve(&self, x: f64, y: f64) -> Option<&'static ResourceParams> {
        for group in self.fields.chunk_by(|a, b| a.0.order == b.0.order) {
            let mut best: Option<(&(&'static ResourceParams, ResourcePatches), f64)> = None;
            for ore in group {
                let Some(field) = ore.1.field_if_likely(x, y) else {
                    continue;
                };
                // The probability is the field clamped to 1. The richness is
                // read only for a tie, and for the winner.
                let wins = best.is_none_or(|(b, b_field)| {
                    let (p, b_p) = (min2(field, 1.0), min2(b_field, 1.0));
                    p > b_p
                        || p == b_p
                            && ore.1.richness_of(field, x, y) > b.1.richness_of(b_field, x, y)
                });
                if wins {
                    best = Some((ore, field));
                }
            }
            if let Some((ore, field)) = best {
                if ore.1.richness_of(field, x, y) >= 1.0 {
                    return Some(ore.0);
                }
            }
        }
        None
    }

    /// The resources this resolver holds, in the order the game serves them.
    #[must_use]
    pub fn resources(&self) -> Vec<&'static ResourceParams> {
        self.fields.iter().map(|(p, _)| *p).collect()
    }

    /// One held resource's field, by `control_name`.
    #[must_use]
    pub(crate) fn patches(&self, control_name: &str) -> Option<&ResourcePatches> {
        self.fields
            .iter()
            .find(|(p, _)| p.control_name == control_name)
            .map(|(_, patches)| patches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::nauvis_catalog::resource_by_name;

    fn p(name: &str) -> &'static ResourceParams {
        resource_by_name(name).expect(name)
    }

    #[test]
    fn order_beats_index_and_index_breaks_a_tie_within_an_order() {
        // Uranium is index 5 and oil is index 4, both order "c"; iron is index
        // 0 and order "b". The inversion #22 item 3 shipped was exactly a
        // comparator that got one of these two keys the wrong way round.
        assert_eq!(
            compare_priority(p("iron-ore"), p("uranium-ore")),
            Ordering::Less
        );
        assert_eq!(
            compare_priority(p("uranium-ore"), p("iron-ore")),
            Ordering::Greater
        );
        assert_eq!(
            compare_priority(p("crude-oil"), p("uranium-ore")),
            Ordering::Less
        );
        assert_eq!(
            compare_priority(p("iron-ore"), p("copper-ore")),
            Ordering::Less
        );
        assert_eq!(compare_priority(p("stone"), p("crude-oil")), Ordering::Less);
        assert_eq!(
            compare_priority(p("iron-ore"), p("iron-ore")),
            Ordering::Equal
        );
    }

    #[test]
    fn the_resolver_holds_five_resources_in_the_games_order_and_never_oil() {
        let r = ResourceResolver::new(&ResourceResolverCtx::defaults(123_456));
        let names: Vec<&str> = r.resources().iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            vec!["coal", "copper-ore", "iron-ore", "stone", "uranium-ore"]
        );
        assert!(
            r.patches("crude-oil").is_none(),
            "oil must not be resolved here"
        );
    }

    #[test]
    fn a_disabled_resource_is_dropped_rather_than_held_at_zero() {
        // Dropped, so it costs nothing to build - which matters because
        // building a solid constructs a whole `elevation_nauvis` tree.
        let mut ctx = ResourceResolverCtx::defaults(123_456);
        ctx.controls.insert(
            "coal".to_string(),
            ResourceControlLevers {
                frequency: 1.0,
                size: 0.0,
                richness: 1.0,
            },
        );
        let r = ResourceResolver::new(&ctx);
        let names: Vec<&str> = r.resources().iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            vec!["copper-ore", "iron-ore", "stone", "uranium-ore"]
        );
    }

    #[test]
    fn a_missing_control_entry_is_all_default_rather_than_zero() {
        // `unwrap_or(defaults())`, not `unwrap_or_default()`. A zeroed lever
        // would silently drop every resource the caller did not name.
        let named = ResourceResolver::new(&ResourceResolverCtx::defaults(123_456));
        let mut ctx = ResourceResolverCtx::defaults(123_456);
        ctx.controls
            .insert("iron-ore".to_string(), ResourceControlLevers::defaults());
        let explicit = ResourceResolver::new(&ctx);
        assert_eq!(named.resources().len(), explicit.resources().len());
        for i in 0..80 {
            let (x, y) = (f64::from(i) * 27.5 - 900.0, 143.25);
            assert_eq!(
                named.resolve(x, y).map(|r| r.name),
                explicit.resolve(x, y).map(|r| r.name)
            );
        }
    }

    #[test]
    fn the_skip_partition_is_applied_and_changes_the_field() {
        // The resolver builds with span 6 / offset = index, unlike the isolated
        // oracle's span 1. If the partition were dropped, every resource would
        // draw from the same unpartitioned stream and their patches would sit
        // on top of each other.
        let r = ResourceResolver::new(&ResourceResolverCtx::defaults(123_456));
        let held = r.patches("iron-ore").expect("iron is held");
        let unpartitioned =
            ResourcePatches::new(p("iron-ore"), &ResourcePatchesCtx::defaults(123_456));
        // A 2D sweep, not a line. Away from a cone both fields are
        // `basement + blob`, and neither term reads the skip params - so a line
        // that misses every patch compares two identical numbers and reports
        // agreement. The first line tried here did exactly that.
        let mut differs = 0;
        let mut total = 0;
        for i in 0..40 {
            for j in 0..40 {
                let x = f64::from(i) * 51.5 - 900.0;
                let y = f64::from(j) * 49.25 - 900.0;
                total += 1;
                if held.field(x, y) != unpartitioned.field(x, y) {
                    differs += 1;
                }
            }
        }
        assert!(
            differs > 0,
            "the skip partition is not reaching the field ({differs}/{total})"
        );
    }

    /// A resolver with every ore at frequency and size 6, and `richness` for
    /// the ores it names. The rest have a richness slider of `others`.
    fn overlapping(richness: &[(&str, f64)], others: f64) -> ResourceResolver {
        let mut ctx = ResourceResolverCtx::defaults(123_456);
        for params in NAUVIS_RESOURCE_CATALOG.iter() {
            let named = richness.iter().find(|(n, _)| *n == params.name);
            ctx.controls.insert(
                params.control_name.to_string(),
                ResourceControlLevers {
                    frequency: 6.0,
                    size: 6.0,
                    richness: named.map_or(others, |(_, r)| *r),
                },
            );
        }
        ResourceResolver::new(&ctx)
    }

    /// [`ResourceResolver::resolve`] beside the rule written out over the
    /// public probability and richness, on every fourth tile of a window whose
    /// ores overlap. The counts are frozen: a window with no overlap would
    /// grade nothing.
    #[test]
    fn resolve_is_the_games_rule_over_every_ore() {
        let r = overlapping(&[("uranium-ore", 6.0)], 1.0 / 6.0);
        let (mut shared, mut uranium_blocked, mut not_first) = (0, 0, 0);
        for i in 0..64 * 64 {
            let (x, y) = (
                f64::from(i % 64) * 4.0 - 2816.0,
                f64::from(i / 64) * 4.0 + 256.0,
            );
            let at: Vec<(&str, f64, f64)> = r
                .fields
                .iter()
                .map(|(p, f)| (p.name, f.probability(x, y), f.richness(x, y)))
                .filter(|(_, p, _)| *p >= 0.5)
                .collect();
            let best = |uranium: bool| {
                at.iter()
                    .filter(|(n, _, _)| (*n == "uranium-ore") == uranium)
                    .reduce(|a, b| if (b.1, b.2) > (a.1, a.2) { b } else { a })
                    .filter(|(_, _, rich)| *rich >= 1.0)
                    .map(|(n, _, _)| *n)
            };
            let want = best(false).or_else(|| best(true));
            assert_eq!(r.resolve(x, y).map(|p| p.name), want, "at ({x}, {y})");
            shared += usize::from(at.len() > 1);
            uranium_blocked += usize::from(best(true).is_some() && want != Some("uranium-ore"));
            not_first += usize::from(want.is_some() && want != at.first().map(|(n, _, _)| *n));
        }
        assert_eq!((shared, uranium_blocked, not_first), (122, 48, 36));
    }

    /// Three tiles whose ore a real surface settles (`oracle-nauvis-ore-overlap`
    /// and `oracle-nauvis-ore-richness`), one for each part of the rule.
    #[test]
    fn an_overlap_goes_to_the_ore_the_game_keeps() {
        let ore = |r: &ResourceResolver, x, y| r.resolve(x, y).map(|p| p.name);
        // The highest probability first: copper is at 0.74 and far richer, and
        // the game keeps coal, at 1.
        let r = overlapping(&[("copper-ore", 10_000.0)], 0.01);
        assert_eq!(ore(&r, 1191.0, 264.0), Some("coal"));
        // Then the richness: coal and stone are both at 1, coal is first in
        // either order, and stone is the richer.
        let r = overlapping(&[], 1.0 / 6.0);
        assert_eq!(ore(&r, 35.0, 61.0), Some("stone"));
        // Not across the groups: uranium is 140 times richer than the coal.
        let r = overlapping(&[("uranium-ore", 6.0)], 1.0 / 6.0);
        assert_eq!(ore(&r, 772.0, -274.0), Some("coal"));
    }

    /// The game creates no ore whose `floor(richness)` is 0 (#632). At
    /// (81, -17) iron passes the probability on the default map with a
    /// richness below 1 and a real surface holds nothing there. At (8, 73), in
    /// the `mixed-overlap` arm of `oracle-nauvis-ore-richness`, coal has no
    /// amount and stone after it does, and the game has stone.
    #[test]
    fn an_ore_with_no_amount_is_not_drawn_and_the_next_one_is() {
        let r = ResourceResolver::new(&ResourceResolverCtx::defaults(123_456));
        let iron = r.patches("iron-ore").expect("iron is held");
        assert!(iron.probability(81.0, -17.0) >= 0.5);
        let richness = iron.richness(81.0, -17.0);
        assert!(richness > 0.0 && richness < 1.0, "{richness}");
        assert_eq!(r.resolve(81.0, -17.0).map(|p| p.name), None);

        let mut ctx = ResourceResolverCtx::defaults(123_456);
        for (name, richness) in [
            ("iron-ore", 1.0 / 6.0),
            ("copper-ore", 6.0),
            ("coal", 1.0 / 6.0),
            ("stone", 6.0),
            ("uranium-ore", 6.0),
        ] {
            ctx.controls.insert(
                name.to_string(),
                ResourceControlLevers {
                    frequency: 6.0,
                    size: 6.0,
                    richness,
                },
            );
        }
        let r = ResourceResolver::new(&ctx);
        let held: Vec<(&str, bool)> = r
            .fields
            .iter()
            .filter(|(_, f)| f.probability(8.0, 73.0) >= 0.5)
            .map(|(p, f)| (p.name, f.richness(8.0, 73.0) >= 1.0))
            .collect();
        assert_eq!(held, [("coal", false), ("stone", true)]);
        assert_eq!(r.resolve(8.0, 73.0).map(|p| p.name), Some("stone"));
    }
}
