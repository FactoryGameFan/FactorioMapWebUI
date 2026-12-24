//! Each of Vulcanus's three tile gates against the game data that decides it
//! (#369).
//!
//! Cliffs, rocks and geysers all refuse `lava` and `lava-hot` today, for three
//! unrelated reasons. So there is one test per gate, each reads only its own
//! part of the prototypes, and a gate that stops matching the game turns its
//! own test red. **Do not merge the gates or these tests**: the three sets are
//! equal by coincidence.
//!
//! Ground truth is `oracle-vulcanus-tile-gates.json`. It holds one version's
//! data, so a change in the game shows only once
//! `scripts/probes/vulcanus-tile-gates/capture.ts` is run again on that version.
//!
//! Each gate is asked through the code the renderer calls, at one real map
//! position per tile.

use std::collections::{BTreeMap, BTreeSet};

use crate::cliffs::placement::TileCollision;
use crate::cliffs::vulcanus_fields::VulcanusLavaTiles;
use crate::eval::ctx::EvalCtx;
use crate::expressions::vulcanus_stack::{VulcanusBase, VulcanusStack};
use crate::placement::roll::PlacementSource;
use crate::resources::vulcanus_geyser::VulcanusGeyserPlacement;
use crate::rocks::vulcanus_field::VulcanusRockFields;
use crate::rocks::vulcanus_placement::VulcanusRockPlacement;
use crate::test_json::Json;
use crate::tiles::vulcanus_catalog::TILE_ORDER;

const FIXTURE: &str = "test/fixtures/oracle-vulcanus-tile-gates.json";

/// The four prototypes the rock overlay draws.
const ROCKS: [&str; 4] = [
    "huge-volcanic-rock",
    "big-volcanic-rock",
    "huge-volcanic-rock-hot",
    "big-volcanic-rock-hot",
];

type Names = BTreeSet<String>;

fn names(list: &Json) -> Names {
    list.as_array()
        .iter()
        .map(|n| n.as_str().to_owned())
        .collect()
}

/// Every Vulcanus tile in the fixture, with its collision layers.
fn game_tiles(fixture: &Json) -> BTreeMap<String, Names> {
    let Json::Obj(tiles) = fixture.get("tiles") else {
        panic!("tiles is not an object");
    };
    tiles.iter().map(|(n, l)| (n.clone(), names(l))).collect()
}

/// The tiles whose collision mask shares a layer with `entity`'s.
fn refused_by_mask(fixture: &Json, entity: &str) -> Names {
    let mask = names(fixture.get("entities").get(entity).get("collisionLayers"));
    game_tiles(fixture)
        .into_iter()
        .filter(|(_, layers)| !layers.is_disjoint(&mask))
        .map(|(name, _)| name)
        .collect()
}

/// The tiles `refuses` says no to, asked at one map position per tile.
fn refused_by_port(stack: &VulcanusStack<'_>, refuses: impl Fn(i32, i32) -> bool) -> Names {
    let mut at = BTreeMap::new();
    'sweep: for y in (-2048..2048).step_by(16) {
        for x in (-2048..2048).step_by(16) {
            let tile = stack.tile(f64::from(x), f64::from(y));
            at.entry(tile.name()).or_insert((x, y));
            if at.len() == TILE_ORDER.len() {
                break 'sweep;
            }
        }
    }
    // Without this, a tile the sweep missed would count as allowed.
    assert_eq!(
        at.len(),
        TILE_ORDER.len(),
        "the sweep missed a tile: {at:?}"
    );
    at.into_iter()
        .filter(|&(_, (x, y))| refuses(x, y))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Run `check` on Vulcanus at map seed 123456.
fn with_stack(check: impl FnOnce(&EvalCtx, &VulcanusStack<'_>)) {
    let ctx = EvalCtx::new(1_249_936_247);
    let base = VulcanusBase::with_host_trig(&ctx);
    let biomes = base.biomes_with_host_trig();
    let stack = VulcanusStack::with_host_trig(&base, &biomes);
    check(&ctx, &stack);
}

/// Cliffs: the cliff's collision mask against each tile's.
#[test]
fn the_cliff_gate_matches_the_games_collision_masks() {
    let fixture = crate::test_json::load(FIXTURE);
    let game = refused_by_mask(&fixture, fixture.get("cliff").as_str());
    with_stack(|_, stack| {
        let gate = VulcanusLavaTiles::new(stack);
        let port = refused_by_port(stack, |x, y| gate.collides(x.into(), y.into()));
        assert_eq!(
            port, game,
            "CLIFF gate (VulcanusTile::is_cliff_blocking): port left, game right"
        );
    });
}

/// Rocks: the tiles no rock prototype's autoplace list names.
///
/// The rocks' collision masks refuse the lava pair too. That is not what this
/// gate is about, but a mask that refused a tile the lists allow would make the
/// gate wrong, so the second assertion rules that out.
#[test]
fn the_rock_gate_matches_the_games_tile_lists() {
    let fixture = crate::test_json::load(FIXTURE);
    let mut game: Names = game_tiles(&fixture).into_keys().collect();
    for rock in ROCKS {
        for tile in names(fixture.get("entities").get(rock).get("tileRestriction")) {
            game.remove(&tile);
        }
    }
    with_stack(|ctx, stack| {
        let fields = VulcanusRockFields::new(stack, ctx.seed0);
        let gate = VulcanusRockPlacement::new(&fields);
        let port = refused_by_port(stack, |x, y| !gate.tile_allowed(x.into(), y.into()));
        assert_eq!(
            port, game,
            "ROCK gate (rocks::vulcanus_placement tile_allowed): port left, game right"
        );
        for rock in ROCKS {
            assert!(
                refused_by_mask(&fixture, rock).is_subset(&port),
                "ROCK gate: {rock}'s collision mask refuses a tile the gate allows"
            );
        }
    });
}

/// Geysers: the resource's collision mask against each tile's, and no list.
#[test]
fn the_geyser_gate_matches_the_games_collision_masks() {
    let fixture = crate::test_json::load(FIXTURE);
    let geyser = "sulfuric-acid-geyser";
    let restriction = fixture
        .get("entities")
        .get(geyser)
        .get_opt("tileRestriction");
    assert!(
        restriction.is_none(),
        "GEYSER gate: the game now restricts its tiles by a list too"
    );
    let game = refused_by_mask(&fixture, geyser);
    with_stack(|ctx, stack| {
        let gate = VulcanusGeyserPlacement::new(stack, &ctx.vulcanus_resource_controls);
        let port = refused_by_port(stack, |x, y| !gate.tile_allowed(x.into(), y.into()));
        assert_eq!(
            port, game,
            "GEYSER gate (resources::vulcanus_geyser tile_allowed): port left, game right"
        );
    });
}
