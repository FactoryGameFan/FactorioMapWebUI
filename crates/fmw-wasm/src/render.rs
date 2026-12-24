//! The render entry point: decode a request, sweep the window, fill RGBA.
//!
//! One boundary crossing per sweep rather than one per sample - which is the
//! shape that made WASM measure well in the #215 spike, and the reason
//! `runRenderRequest`'s signature does not change.

use crate::abi::{
    self, Accuracy, AquiloParams, FulgoraParams, GlebaParams, NauvisParams, Params, Request,
    Status, VulcanusBearing, VulcanusParams,
};
use core::cell::RefCell;
use fmw_noise::at::At;
use fmw_noise::cliffs::catalog::{modified_elevation_interval, CliffControls, CliffSettings};
use fmw_noise::cliffs::catalog::{CLIFF_MAP_COLOR, CLIFF_MARK_BACK_PX, CLIFF_MARK_SIZE_PX};
use fmw_noise::cliffs::fields::NauvisCliffFields;
use fmw_noise::cliffs::placement::{CliffBands, CliffPlacement};
use fmw_noise::cliffs::standing::StandingCliff;
use fmw_noise::cliffs::vulcanus_fields::{
    VulcanusCliffFields, VulcanusLavaTiles, VULCANUS_CLIFF_ELEVATION_0,
    VULCANUS_CLIFF_ELEVATION_INTERVAL, VULCANUS_CLIFF_SMOOTHING,
};
use fmw_noise::cliffs::vulcanus_ore_rejection::VulcanusOreRejection;
use fmw_noise::distance_from_nearest_point::Point as NauvisPoint;
use fmw_noise::enemies::autoplace::NauvisEnemyFields;
use fmw_noise::enemies::catalog::{EnemyControls, ENEMY_MAP_COLOR};
use fmw_noise::enemies::field::{EnemyBaseField, EnemyFieldParams};
use fmw_noise::enemies::placement::NauvisEnemyPlacement;
use fmw_noise::eval::ctx::{EvalCtx, ResourceLevers, VulcanusResourceControls};
use fmw_noise::expressions::aquilo_resources::{
    AquiloBearings, AquiloLevers, AquiloResourceControls,
};
use fmw_noise::expressions::aquilo_stack::{
    tile_at, AquiloCtx, AquiloStack, AQUILO_CORRECTION_MARGIN_CHUNKS,
};
use fmw_noise::expressions::elevation_lakes::{ElevationLakes, ElevationLakesParams};
use fmw_noise::expressions::elevation_nauvis::{ElevationNauvis, ElevationNauvisParams};
use fmw_noise::expressions::fulgora_scrap::ScrapControls;
use fmw_noise::expressions::fulgora_shared::FulgoraCtx;
use fmw_noise::expressions::fulgora_stack::{
    FulgoraStack, CORRECTION_MARGIN_CHUNKS as FULGORA_CORRECTION_MARGIN_CHUNKS,
};
use fmw_noise::expressions::gleba_nests::GlebaEnemyControls;
use fmw_noise::expressions::gleba_resources::GlebaStoneControls;
use fmw_noise::expressions::gleba_stack::{
    GlebaCtx, GlebaStack, KeptInputs, CORRECTION_MARGIN_CHUNKS,
};
use fmw_noise::expressions::gleba_terrain::GlebaControls;
use fmw_noise::expressions::nauvis_stack::{NauvisCtx, NauvisStack, NAUVIS_RESOURCE_COUNT};
use fmw_noise::expressions::starting_spot_at_angle::AngleTrig;
use fmw_noise::expressions::vulcanus_biomes::VulcanusBiomes;
use fmw_noise::expressions::vulcanus_stack::{VulcanusBase, VulcanusStack};
use fmw_noise::placement::aquilo::{
    real_surface_window, AquiloEntityView, AquiloPlaced, AQUILO_ENTITY_RING_CHUNKS,
};
use fmw_noise::placement::fulgora::{
    apply_chunks as fulgora_apply_chunks, corrected_tiles_keeping as fulgora_corrected_keeping,
    queue_chunks as fulgora_queue_chunks, FulgoraEntityFields, FulgoraSurface,
    KeptInputs as FulgoraKeptInputs, FULGORA_ENTITY_COUNT, FULGORA_ENTITY_RING_CHUNKS,
    SCRAP as FULGORA_SCRAP,
};
use fmw_noise::placement::fulgora_cliffs::{fulgora_cliffs, FulgoraCliffControls};
use fmw_noise::placement::gleba::{
    columns, place_chunks_with_cliffs as place_gleba_chunks_with_cliffs, GlebaLayer, GlebaPaint,
    GlebaPlaced,
};
use fmw_noise::placement::gleba_cliffs::{
    queued_gleba_cliffs, GlebaCliffControls, GLEBA_CLIFF_COLOR,
};
use fmw_noise::placement::gleba_towers::surface_tower_grid;
use fmw_noise::placement::nauvis::{
    columns as nauvis_columns, nauvis_groups, place_chunks_with_cliffs, queue_chunks, CliffApply,
    NauvisEntityFields, NauvisGroups, NauvisPlaced, FIRST_RESOURCE, NAUVIS_ENTITY_RING_CHUNKS,
};
use fmw_noise::placement::nauvis_cliffs::{nauvis_cliffs, NauvisCliffRules, ResourceTiles};
use fmw_noise::placement::roll::PLACEMENT_MARK_RADIUS_PX;
use fmw_noise::placement::vulcanus::{
    apply_chunks as vulcanus_apply_chunks, queue_chunks as vulcanus_queue_chunks,
    KeptInputs as VulcanusKeptInputs, VulcanusApply, VulcanusEntityFields, VulcanusPlaced,
    VulcanusSurface, VULCANUS_ENTITY_RING_CHUNKS,
};
use fmw_noise::placement::vulcanus_cliffs::vulcanus_cliffs;
use fmw_noise::resources::aquilo_wells::AquiloWell;
use fmw_noise::resources::fulgora_catalog::{FulgoraScrapPlacement, SCRAP_MAP_COLOR};
use fmw_noise::resources::nauvis_catalog::NAUVIS_RESOURCE_CATALOG;
use fmw_noise::resources::nauvis_entities::{NauvisResourceFields, STREAM_TO_CATALOG};
use fmw_noise::resources::nauvis_oil::{crude_oil, NauvisOilPlacement};
use fmw_noise::resources::resolve_resource::{
    compare_priority, ResourceResolver, ResourceResolverCtx,
};
use fmw_noise::resources::resource_math::ResourceControlLevers;
use fmw_noise::resources::vulcanus_catalog::{
    VulcanusResource, VulcanusResourcePlacement, RESOURCE_PROBABILITY_THRESHOLD,
    VULCANUS_RESOURCE_CATALOG,
};
use fmw_noise::resources::vulcanus_geyser::VulcanusGeyserPlacement;
use fmw_noise::resources::vulcanus_ore_roll::{ore_probability, VulcanusOreRoll};
use fmw_noise::rocks::aquilo_icebergs::{iceberg_probabilities, iceberg_tile_allowed};
use fmw_noise::rocks::catalog::{RockControls, NAUVIS_ROCK_MARK_RADIUS_PX};
use fmw_noise::rocks::catalog::{ROCK_MAP_COLOR, VULCANUS_ROCK_MARK_RADIUS_PX};
use fmw_noise::rocks::field::NauvisRockFields;
use fmw_noise::rocks::nauvis_placement::NauvisRockPlacement;
use fmw_noise::rocks::vulcanus_field::VulcanusRockFields;
use fmw_noise::rocks::vulcanus_placement::VulcanusRockPlacement;
use fmw_noise::tiles::fulgora_catalog::FulgoraTile;
use fmw_noise::tiles::nauvis_catalog::{NauvisTile, NauvisTileCatalog};
use fmw_noise::tiles::nauvis_correction::{
    nauvis_corrected_tiles, nauvis_corrected_tiles_keeping, nauvis_corrected_tiles_reading_out,
    KeptClimate, NAUVIS_CORRECTION_MARGIN_CHUNKS,
};
use fmw_noise::tiles::nauvis_resolve::{is_water_tile, nauvis_tile};
use fmw_noise::tiles::vulcanus_catalog::VulcanusTile;
use fmw_noise::tiles::vulcanus_correction;
use fmw_noise::trees::catalog::{TREE_MAP_COLOR, TREE_MAX_ALPHA};
use fmw_noise::trees::entities::NauvisTreeProbabilities;
use fmw_noise::trees::field::{TreeBase, TreeFields};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// `planet` code for Fulgora.
pub const PLANET_FULGORA: u32 = 0;

/// `planet` code for Vulcanus.
pub const PLANET_VULCANUS: u32 = 1;
/// Planet code for Nauvis.
pub const PLANET_NAUVIS: u32 = 2;
/// Planet code for Aquilo.
pub const PLANET_AQUILO: u32 = 3;
/// Planet code for Gleba.
pub const PLANET_GLEBA: u32 = 4;
/// `view` code for the land mask - land versus ocean, no land argmax.
pub const VIEW_LANDMASK: u32 = 0;
/// `view` code for the full terrain render, all ten tile colours.
pub const VIEW_TERRAIN: u32 = 1;
/// `view` code for the scrap FOOTPRINT - white where `probability > 0`.
///
/// Deliberately the footprint predicate rather than a rolled overlay. A roll
/// paints only where a random draw succeeds, about 40% of the positions where
/// the model's probability is nonzero, so diffing rolled pixels against the
/// game's drawn pixels measures the salt rather than the model. Whether the
/// model rolls at the right RATE is a separate question with its own gate.
pub const VIEW_SCRAP_FOOTPRINT: u32 = 2;

/// Terrain with the cliff footprint painted over it.
///
/// A composite rather than a bare field: the cliff overlay has nothing to draw
/// on its own, and the two passes share the whole field DAG below the tile
/// argmax. Sending it as one request is what lets the engine share that DAG -
/// splitting it would build the chain twice.
pub const VIEW_CLIFFS: u32 = 3;

/// Terrain with the rock overlay painted over it.
pub const VIEW_ROCKS: u32 = 4;

/// Terrain with the resource overlay painted over it.
pub const VIEW_RESOURCES: u32 = 5;

/// Terrain with every overlay this planet has, in the renderer's own order.
///
/// **Cliffs paint first and every other overlay over them**, which is the
/// game's own preview order (`MapPreviewGenerator::Worker::computeEntities`
/// draws the cliff list, then every other autoplaced entity on top). On Vulcanus
/// that is cliffs, resources, rocks; on Nauvis cliffs, trees, resources, rocks,
/// enemies. Both used to paint cliffs LAST, which was the old TypeScript
/// composite's order and not the game's.
pub const VIEW_ALL: u32 = 6;

/// Terrain with the Nauvis tree overlay blended over it.
///
/// The first `view` code neither of the other two planets has: trees have no
/// Fulgora or Vulcanus meaning at all. Adding a code is not a layout change -
/// `view` has been a `u32` in the common prefix since v1 - but the module's own
/// `supported` match has to name it, or the render comes back
/// `unsupported planet or view`.
pub const VIEW_TREES: u32 = 7;

/// Terrain with the Nauvis enemy-base overlay painted over it.
///
/// The second `view` code no other planet has. Fulgora and Vulcanus have no
/// enemy bases at all.
pub const VIEW_ENEMIES: u32 = 8;

/// `view` code for the raw ELEVATION render on the `lakes` tree.
///
/// **Three codes rather than one plus a `map_type` field**, because the common
/// prefix has no such field and `view` is already a `u32`. Adding codes is free;
/// adding a field is a layout change. The three trees are the three the
/// TypeScript's `mapType` selects, and `renderElevation.ts` dispatches on
/// exactly that.
///
/// This view is NOT the terrain palette. It paints two colours - water below
/// zero, land at or above - which is what makes it the island finder's and the
/// Lakes/Island presets' default view.
pub const VIEW_ELEVATION_LAKES: u32 = 9;

/// `view` code for the ELEVATION render on the `nauvis` tree.
/// See [`VIEW_ELEVATION_LAKES`].
pub const VIEW_ELEVATION_NAUVIS: u32 = 10;

/// `view` code for the ELEVATION render on the `island` tree.
///
/// `elevation_island` is `elevation_lakes` with bias `-1000` and segmentation
/// quartered, which `ElevationLakesParams::to_island` applies. The RAW user
/// segmentation goes in and the divide happens there, so this path must not
/// pre-divide or it lands twice.
pub const VIEW_ELEVATION_ISLAND: u32 = 11;

/// Aquilo only: white where any well's probability, or an iceberg's on a tile
/// that allows one, is above 0, and black elsewhere.
///
/// A superset check for the render parity work, never offered by the panel. An
/// entity the roll placed must sit on a white pixel, so a black pixel under a
/// painted mark is a placement bug. Probability is read per tile; the placement
/// roll and the collision test are NOT applied, which is what makes it a
/// superset.
pub const VIEW_ENTITY_FOOTPRINT: u32 = 12;

/// Gleba only: the agricultural-tower scores of the Map Tools tower finder
/// (#581), one tile per pixel on a whole-tile origin, not a picture.
///
/// - **R**: how many of its 48 cells a tower centred on the tile plants
///   yumako, 0 where it cannot stand.
/// - **G**: the same for jellynut.
/// - **B**: bit 0, a tower can stand there; bits 1 and 2, a cell centred on
///   the tile plants yumako or jellynut; bits 3 and 4, all 9 of that cell's
///   tiles are yumako or jellynut soil, whatever blocks it.
/// - **A**: 255.
///
/// It ignores the accuracy word and always reads the High reach: a tower near
/// the window's edge reads tiles and cliffs 10 tiles past it, which is what
/// the ring is for. At any other zoom, or a fractional origin, the module
/// refuses it with `unsupported planet or view`, because the scores are
/// defined on the corrected tiles.
pub const VIEW_TOWER_SCORES: u32 = 13;

/// [`VIEW_TOWER_SCORES`]'s B channel: a tower can stand on the tile.
pub const TOWER_BIT_STAND: u8 = 1;
/// [`VIEW_TOWER_SCORES`]'s B channel: a cell centred on the tile plants
/// yumako (`<< 1`) or jellynut (`<< 2`).
pub const TOWER_BIT_CELL_PLANTS: u8 = 2;
/// [`VIEW_TOWER_SCORES`]'s B channel: a cell centred on the tile is all
/// yumako (`<< 3`) or jellynut (`<< 4`) soil.
pub const TOWER_BIT_CELL_SOIL: u8 = 8;

/// The land colour, `FULGORA_LANDMASK_LAND_RGB` in
/// `src/noise/preview/renderFulgoraTerrain.ts`.
///
/// Magenta, and deliberately not a terrain colour: the island finder collapses
/// the image against the two ocean colours, so any non-ocean colour is correct,
/// and one that could never be mistaken for terrain is honest about that.
const LAND: [u8; 3] = [255, 0, 255];

/// `WATER_RGBA` in `src/noise/preview/renderElevation.ts`.
///
/// The elevation view's whole palette is this and [`ELEVATION_LAND`]: the
/// render is a sign test on the tree, not a tile lookup.
const ELEVATION_WATER: [u8; 3] = [40, 90, 150];

/// `LAND_RGBA` in `src/noise/preview/renderElevation.ts`.
const ELEVATION_LAND: [u8; 3] = [70, 120, 60];

/// `COLORS.shallow`.
const SHALLOW: [u8; 3] = [74, 42, 43];

/// `COLORS.deep`.
///
/// The Lua defines it as `{49*1.15, 31*1.15, 35*1.15}` = (56.35, 35.65, 40.25),
/// and the game **TRUNCATES**: green is the only discriminating channel, and
/// the game's own `--generate-map-preview` PNG shows 35 at every one of the
/// 371,721 deep-ocean pixels sampled, where every rounding rule gives 36.
/// Written as the truncation rather than as `[56, 35, 40]` so the reading stays
/// visible - using `round` here painted 91% of a whole-image Fulgora comparison
/// as different.
const DEEP: [u8; 3] = [
    (49.0 * 1.15) as u8,
    (31.0 * 1.15) as u8,
    (35.0 * 1.15) as u8,
];

/// The colour the scrap-footprint view paints where scrap COULD land.
///
/// The game's own `map_color` for scrap is `{0.9, 0.9, 0.9} * 255` = 229, and
/// that triple was confirmed against the preview PNG rather than from the Lua
/// alone. This view paints it so the two images can be compared directly.
///
/// **Re-exported rather than re-typed** (#363). This file held its own literal
/// until the scrap catalog landed in `fmw-noise`; two copies of a map colour
/// with nothing comparing them is exactly the shape #364 removed for the
/// Vulcanus cliff tiles.
const SCRAP_FOOTPRINT: [u8; 3] = SCRAP_MAP_COLOR;

/// The eight land tile colours, read from each tile's `map_color` in
/// `tiles-fulgora.lua` rather than picked by eye.
///
/// `oil-ocean-shallow` and `-shallow-2` both declare `{74, 42, 43}`, and
/// `oil-ocean-deep` and `-deep-2` both declare the scaled triple above - which
/// is why the resolver only has to get shallow-versus-deep right and never
/// which variant of each.
fn tile_color(tile: FulgoraTile) -> [u8; 3] {
    match tile {
        FulgoraTile::FulgoranDust => [112, 65, 50],
        FulgoraTile::FulgoranDunes => [125, 71, 59],
        FulgoraTile::FulgoranSand => [118, 68, 56],
        FulgoraTile::FulgoranRock => [131, 85, 66],
        FulgoraTile::FulgoranPaving => [120, 94, 67],
        FulgoraTile::FulgoranWalls => [114, 75, 65],
        FulgoraTile::FulgoranConduit => [100, 79, 68],
        FulgoraTile::FulgoranMachinery => [89, 79, 68],
        FulgoraTile::Shallow | FulgoraTile::Shallow2 => SHALLOW,
        FulgoraTile::Deep | FulgoraTile::Deep2 => DEEP,
    }
}

/// Render one request into `out`, returning a [`Status`].
///
/// `out` must be at least `width * height * 4` bytes; the caller owns it, which
/// is what lets the module reuse one buffer for every request in a worker's
/// lifetime rather than allocating.
pub fn render(request: &[u8], out: &mut [u8]) -> Status {
    let req = match abi::decode(request) {
        Ok(r) => r,
        Err(status) => return status,
    };
    // The planet/view pair is checked BEFORE the buffer size, so an unsupported
    // view reports as one rather than as a size problem. Vulcanus has no ocean
    // and no scrap, so the land mask and the scrap footprint are meaningless
    // there rather than merely unimplemented.
    //
    // Nauvis serves TERRAIN and the TREE overlay. The remaining four -
    // resources, rocks, cliffs and enemies - are the follow-up, and until they
    // land an `all` request has to stay on the TypeScript path rather than
    // silently returning terrain plus trees.
    //
    // This note sits ABOVE the expression rather than beside a match arm
    // because rustfmt wedges an interior comment onto the end of the preceding
    // line and then indents its continuations to column 80, which is how the
    // previous version of it ended up unreadable.
    let supported = matches!(
        (req.planet, req.view),
        (
            PLANET_FULGORA,
            VIEW_LANDMASK | VIEW_TERRAIN | VIEW_SCRAP_FOOTPRINT | VIEW_RESOURCES | VIEW_ALL
        ) | (
            PLANET_VULCANUS,
            VIEW_TERRAIN | VIEW_CLIFFS | VIEW_ROCKS | VIEW_RESOURCES | VIEW_ALL
        ) | (
            PLANET_NAUVIS,
            VIEW_TERRAIN
                | VIEW_TREES
                | VIEW_ROCKS
                | VIEW_ENEMIES
                | VIEW_CLIFFS
                | VIEW_RESOURCES
                | VIEW_ALL
                | VIEW_ELEVATION_LAKES
                | VIEW_ELEVATION_NAUVIS
                | VIEW_ELEVATION_ISLAND
        ) | (
            PLANET_AQUILO,
            VIEW_TERRAIN | VIEW_RESOURCES | VIEW_ROCKS | VIEW_ALL | VIEW_ENTITY_FOOTPRINT
        ) | (
            PLANET_GLEBA,
            VIEW_TERRAIN
                | VIEW_RESOURCES
                | VIEW_ALL
                | VIEW_TREES
                | VIEW_CLIFFS
                | VIEW_ENEMIES
                | VIEW_TOWER_SCORES
        )
    );
    if !supported || (req.view == VIEW_TOWER_SCORES && !on_whole_tiles(&req)) {
        return Status::UnsupportedPlanetOrView;
    }
    let Some(needed) = (req.width as usize)
        .checked_mul(req.height as usize)
        .and_then(|p| p.checked_mul(4))
    else {
        return Status::OutputTooLarge;
    };
    if needed > out.len() {
        return Status::OutputTooLarge;
    }
    // The decoder already guaranteed the block matches the planet code, so a
    // mismatch here would be a decoder bug rather than a caller error - which is
    // why these arms return a status instead of being `unreachable!()`. A trap
    // would poison the instance for every later request in the worker.
    match (req.planet, req.params) {
        (PLANET_FULGORA, Params::Fulgora(p)) => render_fulgora(&req, &p, &mut out[..needed]),
        (PLANET_VULCANUS, Params::Vulcanus(p)) => render_vulcanus(&req, &p, &mut out[..needed]),
        (PLANET_NAUVIS, Params::Nauvis(p)) => render_nauvis(&req, &p, &mut out[..needed]),
        (PLANET_AQUILO, Params::Aquilo(p)) => render_aquilo(&req, &p, &mut out[..needed]),
        (PLANET_GLEBA, Params::Gleba(p)) => render_gleba(&req, &p, &mut out[..needed]),
        _ => return Status::UnsupportedPlanetOrView,
    }
    Status::Ok
}

/// Sweep the window and paint one colour per pixel.
///
/// The land mask and the terrain view differ only in the palette: both resolve
/// the same single twelve-way tile argmax, because the game has no ocean-first
/// gate - an ocean tile wins only when its score beats every land score, so
/// "is this ocean" cannot be answered from the elevation chain alone. The land
/// mask used to skip the eight land formulas, and the old comment put that at
/// 15.7% of a tile pixel at 8 tiles/px and 13.8% at 2. Re-measured on 2026-11-25
/// against 12 island windows, interleaved, median of 15: the landmask view costs
/// 0.998x to 1.039x at 8 tiles/px and 1.005x to 1.017x at 2 after the change, in
/// the noise, because `eval_at` already evaluates every field for both views and
/// only the eight-formula argmax itself is added.
///
/// At one tile per pixel on a whole-tile origin, every view that paints a
/// tile paints the tile a REAL surface holds: the raw argmax, then tile
/// correction (`FulgoraStack::corrected_tiles`, over the window's chunks plus
/// one, in columns order). The game's preview PNG shows the raw argmax,
/// which is what any other zoom draws, since correction is defined on
/// tiles.
///
/// There, `all` and `resources` also draw what a real surface places
/// ([`FulgoraRealSurface`], #400): `resources` the scrap, `all` the scrap, the
/// cliffs, the ruins, the attractors, the fulgurites and the rocks. At any
/// other zoom both draw the salted scrap roll of [`FulgoraScrapPlacement`].
fn render_fulgora(req: &Request, p: &FulgoraParams, out: &mut [u8]) {
    let ctx = FulgoraCtx {
        seed0: req.seed0,
        islands_frequency: p.islands_frequency,
        islands_size: p.islands_size,
    };
    let controls = ScrapControls {
        frequency: p.scrap_frequency,
        size: p.scrap_size,
    };
    // ONE stack for the whole window, so the four Voronoi point caches are warm
    // across it - the same reason the TypeScript renderer shares a stack.
    //
    // Behind a `RefCell` because the composite views need it in two places at
    // once: the terrain pass walks it directly, and the scrap placement reads
    // it through `PlacementSource::probability`, which gets `&self`. The two
    // never hold a borrow at the same time - the terrain pass drops its borrow
    // before asking `placed()`.
    let stack = RefCell::new(FulgoraStack::new(
        &ctx,
        &controls,
        AngleTrig::new(p.sin_start, p.cos_start),
        AngleTrig::new(p.sin_vault, p.cos_vault),
    ));

    let overlay = matches!(req.view, VIEW_RESOURCES | VIEW_ALL);
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
    // An empty window paints nothing, and correction would still generate and
    // correct the chunks around it.
    let real = req.width > 0
        && req.height > 0
        && req.view != VIEW_SCRAP_FOOTPRINT
        && req.tiles_per_pixel == 1.0
        && whole(req.origin_x)
        && whole(req.origin_y);
    let surface = (real && overlay).then(|| FulgoraRealSurface::new(req, p, &stack));

    // Built for every view rather than only the composites. It is lazy - a
    // `PlacementSet` resolves a chunk on first ask and caches it - so a terrain
    // render that never calls `placed()` pays for an empty `BTreeMap`.
    let placement = FulgoraScrapPlacement::new(&stack);
    let placed = placement.placement_set();

    let corrected = match &surface {
        Some(r) => Some(r.window_tiles(req)),
        None => real.then(|| {
            stack.borrow_mut().corrected_tiles(
                (req.origin_x as i32, req.origin_y as i32),
                (req.width, req.height),
                FULGORA_CORRECTION_MARGIN_CHUNKS,
            )
        }),
    };

    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            // A corrected render has every tile already, so it evaluates
            // nothing per pixel; the scrap footprint view is never corrected.
            let fields = corrected
                .is_none()
                .then(|| stack.borrow_mut().eval_at(terrain_at(req, wx, wy)));
            let tile = || match (&corrected, &fields) {
                (Some(t), _) => t[(py * req.width + px) as usize],
                (None, Some(f)) => f.tile(),
                (None, None) => unreachable!("fields are evaluated when not corrected"),
            };
            let color = match req.view {
                VIEW_TERRAIN => tile_color(tile()),
                VIEW_SCRAP_FOOTPRINT => {
                    if fields.is_some_and(|f| f.scrap.probability > 0.0) {
                        SCRAP_FOOTPRINT
                    } else {
                        [0, 0, 0]
                    }
                }
                _ if overlay => {
                    // Terrain first, then the overlay paints over it - the
                    // TypeScript's order, where `renderFulgoraResources`
                    // mutates the terrain image in place.
                    if surface.is_none() && placed.placed(wx, wy) {
                        SCRAP_MAP_COLOR
                    } else {
                        tile_color(tile())
                    }
                }
                // The land mask follows the game's single twelve-way tile
                // argmax, so it agrees with the terrain view pixel for pixel.
                _ => match tile().folded() {
                    FulgoraTile::Shallow => SHALLOW,
                    FulgoraTile::Deep => DEEP,
                    _ => LAND,
                },
            };
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }
    if let Some(r) = &surface {
        r.paint(req, out);
    }
}

/// The most chunks a Fulgora real-surface render keeps the generator's inputs
/// for (`FulgoraKeptInputs`, 60 bytes a tile, so about 20 MB at the cap).
/// Sized as Vulcanus's is, to the app's largest worker tile with its ring.
const FULGORA_KEPT_CHUNKS_MAX: i64 = 324;

/// Fulgora's scrap, ruins, attractors, fulgurites, rocks and cliffs as a REAL
/// surface places them (#400), for a window at one tile per pixel on a
/// whole-tile origin (`fmw_noise::placement::fulgora`).
struct FulgoraRealSurface {
    /// The corrected tiles of the generated area, row-major from `(ox, oy)`.
    tiles: Vec<FulgoraTile>,
    ox: i64,
    oy: i64,
    aw: i64,
    surface: FulgoraSurface,
}

impl FulgoraRealSurface {
    fn new(req: &Request, p: &FulgoraParams, stack: &RefCell<FulgoraStack>) -> Self {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        // Fast drops the ring and the correction margin (`RealSurfaceReach`).
        let RealSurfaceReach { ring, margin } = RealSurfaceReach::at(
            req.accuracy,
            FULGORA_ENTITY_RING_CHUNKS,
            FULGORA_CORRECTION_MARGIN_CHUNKS,
        );
        let cx = (x0.div_euclid(32) - ring, (x0 + w - 1).div_euclid(32) + ring);
        let cy = (y0.div_euclid(32) - ring, (y0 + h - 1).div_euclid(32) + ring);
        let (ox, oy) = (cx.0 * 32, cy.0 * 32);
        let (aw, ah) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
        #[allow(clippy::cast_possible_truncation)]
        let mut kept = ((aw / 32) * (ah / 32) <= FULGORA_KEPT_CHUNKS_MAX).then(|| {
            FulgoraKeptInputs::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32))
        });
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (origin, size) = ((ox as i32, oy as i32), (aw as u32, ah as u32));
        let tiles = match kept.as_mut() {
            Some(k) => fulgora_corrected_keeping(stack, p.scrap_frequency, origin, size, margin, k),
            None => stack.borrow_mut().corrected_tiles(origin, size, margin),
        };
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let at = |tx: i64, ty: i64| {
            ((ox..ox + aw).contains(&tx) && (oy..oy + ah).contains(&ty))
                .then(|| tiles[((ty - oy) * aw + (tx - ox)) as usize])
        };
        let fields = FulgoraEntityFields {
            stack,
            scrap_frequency: p.scrap_frequency,
            kept: kept.as_ref(),
        };
        let chunks = nauvis_columns(cx, cy);
        let queues = fulgora_queue_chunks(&fields, &at, &chunks);
        let controls = FulgoraCliffControls {
            frequency: p.cliff_frequency,
            continuity: p.cliff_continuity,
        };
        let cliffs = fulgora_cliffs(stack, controls, (cx, cy));
        let surface = fulgora_apply_chunks(&queues, &chunks, &cliffs, CliffApply::GAME);
        Self {
            tiles,
            ox,
            oy,
            aw,
            surface,
        }
    }

    /// The window's own tiles, read out of the corrected area.
    fn window_tiles(&self, req: &Request) -> Vec<FulgoraTile> {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let mut tiles = Vec::with_capacity(req.width as usize * req.height as usize);
        for ty in y0..y0 + i64::from(req.height) {
            let row = ((ty - self.oy) * self.aw + (x0 - self.ox)) as usize;
            tiles.extend_from_slice(&self.tiles[row..row + req.width as usize]);
        }
        tiles
    }

    /// Paint what the view shows, as the game's preview layers it: the cliffs,
    /// then the prototypes from the last group to the first, each blended by
    /// its `map_color`'s alpha.
    fn paint(&self, req: &Request, out: &mut [u8]) {
        if req.view != VIEW_ALL {
            self.paint_prototype(req, out, FULGORA_SCRAP);
            return;
        }
        for c in &self.surface.cliffs {
            paint_tiles(req, out, c.footprint(), CLIFF_MAP_COLOR);
        }
        for proto in (0..FULGORA_ENTITY_COUNT).rev() {
            self.paint_prototype(req, out, proto);
        }
    }

    fn paint_prototype(&self, req: &Request, out: &mut [u8], proto: usize) {
        for e in self.surface.placed.iter().filter(|e| e.proto == proto) {
            let (color, alpha) = e.map_color();
            blend_tiles(req, out, e.footprint(), color, alpha);
        }
    }
}

/// [`paint_tiles`] with an alpha of 255: the game's preview blends an entity's
/// colour over what is already there, rounding down.
fn blend_tiles(
    req: &Request,
    out: &mut [u8],
    (fx0, fx1, fy0, fy1): (i64, i64, i64, i64),
    color: [u8; 3],
    alpha: u8,
) {
    let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
    let (w, h) = (i64::from(req.width), i64::from(req.height));
    let a = u32::from(alpha);
    for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
        for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
            let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
            for (px, c) in out[o..o + 3].iter_mut().zip(color) {
                #[allow(clippy::cast_possible_truncation)]
                let v = ((u32::from(c) * a + u32::from(*px) * (255 - a)) / 255) as u8;
                *px = v;
            }
        }
    }
}

/// The 19 Vulcanus tile colours, from each tile's own `map_color`.
///
/// Three of them are the same `[53, 53, 53]` in the game's data, so this is not
/// injective and nothing downstream may invert it.
fn vulcanus_tile_color(tile: VulcanusTile) -> [u8; 3] {
    tile.color()
}

/// The `EvalCtx` a Vulcanus request describes: its three sliders and its four
/// resource control pairs.
///
/// This and the three functions below are the ONE place a Vulcanus request
/// becomes a stack. They are factored out because
/// [`checksum_vulcanus`](crate::checksum_vulcanus) - tier 2 - builds the same
/// layers, and a second copy of this wiring is precisely what tier 2 cannot
/// catch: a bearing handed to the wrong layer would be reproduced identically
/// on both sides of the comparison and stay invisible. Sharing the wiring puts
/// it inside the comparison instead.
///
/// Four functions rather than one because the layers above `base` BORROW it, so
/// a single constructor returning all of them would be self-referential - see
/// `vulcanus_stack`'s module docs.
pub(crate) fn vulcanus_ctx(seed0: u32, p: &VulcanusParams) -> EvalCtx {
    let levers = |frequency: f64, size: f64| ResourceLevers { frequency, size };
    let mut ctx = EvalCtx::new(seed0);
    ctx.vulcanus_volcanism_frequency = p.volcanism_frequency;
    ctx.vulcanus_volcanism_size = p.volcanism_size;
    ctx.temperature_bias = p.temperature_bias;
    ctx.vulcanus_resource_controls = VulcanusResourceControls {
        tungsten_ore: levers(p.tungsten_frequency, p.tungsten_size),
        vulcanus_coal: levers(p.coal_frequency, p.coal_size),
        calcite: levers(p.calcite_frequency, p.calcite_size),
        sulfuric_acid_geyser: levers(p.sulfur_frequency, p.sulfur_size),
    };
    ctx
}

/// One bearing's `(sin, cos)` as an [`AngleTrig`].
///
/// The values are V8's, computed on the TypeScript side and carried in the
/// request - see `starting_spot_at_angle`'s module docs and #270.
fn bearing(p: &VulcanusParams, which: VulcanusBearing) -> AngleTrig {
    let (sin, cos) = p.bearing(which);
    AngleTrig::new(sin, cos)
}

/// The owning half of the stack: helpers, spawn, cracks and climate.
pub(crate) fn vulcanus_base(ctx: &EvalCtx, p: &VulcanusParams) -> VulcanusBase {
    VulcanusBase::new(
        ctx,
        [
            bearing(p, VulcanusBearing::SpawnAshlands),
            bearing(p, VulcanusBearing::SpawnMountains),
            bearing(p, VulcanusBearing::SpawnBasalts),
        ],
    )
}

/// The biome layer, which both the elevation and resource layers borrow.
pub(crate) fn vulcanus_biomes<'a>(
    base: &'a VulcanusBase,
    p: &VulcanusParams,
) -> VulcanusBiomes<'a> {
    base.biomes(
        bearing(p, VulcanusBearing::BiomeVolcanoSpot),
        bearing(p, VulcanusBearing::BiomeProtector),
    )
}

/// The borrowing half: elevation, resources, lava spots and the rock noise.
pub(crate) fn vulcanus_stack<'a>(
    base: &'a VulcanusBase,
    biomes: &'a VulcanusBiomes<'a>,
    p: &VulcanusParams,
) -> VulcanusStack<'a> {
    VulcanusStack::new(
        base,
        biomes,
        [
            bearing(p, VulcanusBearing::ResourceTungsten),
            bearing(p, VulcanusBearing::ResourceCoal),
            bearing(p, VulcanusBearing::ResourceCalcite),
            bearing(p, VulcanusBearing::ResourceSulfurFar),
            bearing(p, VulcanusBearing::ResourceSulfurNear),
        ],
    )
}

/// Sweep the window and paint Vulcanus's terrain.
///
/// One `VulcanusBase` and one `VulcanusStack` for the whole window, for the same
/// reason Fulgora shares one: the per-render state is the `Prepared` multioctave
/// tables, the `Plasma` leaves and the two spot-region caches, and rebuilding
/// those per pixel is the 20x mistake `multioctave_noise`'s docs record.
///
/// **The base and the biome layer are named locals rather than fields of the
/// stack**, because the layers above them borrow them - see
/// `vulcanus_stack`'s module docs. That is three lines here instead of one, and
/// it is the honest shape.
fn render_vulcanus(req: &Request, p: &VulcanusParams, out: &mut [u8]) {
    let ctx = vulcanus_ctx(req.seed0, p);
    let base = vulcanus_base(&ctx, p);
    let biomes = vulcanus_biomes(&base, p);
    let stack = vulcanus_stack(&base, &biomes, p);

    // At one tile per pixel on a whole-tile origin, the tiles a real surface
    // holds: the argmax, then tile correction over the window's chunks plus a
    // margin (`vulcanus_correction`). At any other zoom a pixel is not one
    // tile, so it draws the raw argmax, as the game's preview does. Every view
    // draws this terrain under its overlays.
    //
    // There the entity views also draw what a real surface places (#22, #84),
    // and read the terrain out of the area corrected for it.
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
    let on_tiles = req.width > 0
        && req.height > 0
        && req.tiles_per_pixel == 1.0
        && whole(req.origin_x)
        && whole(req.origin_y);
    let real = (on_tiles
        && matches!(
            req.view,
            VIEW_ROCKS | VIEW_RESOURCES | VIEW_CLIFFS | VIEW_ALL
        ))
    .then(|| VulcanusRealSurface::new(req, &ctx, &stack));
    let corrected = match &real {
        Some(r) => Some(r.window_tiles(req)),
        None => on_tiles.then(|| {
            vulcanus_correction::corrected_tiles(
                &stack,
                (req.origin_x as i32, req.origin_y as i32),
                (req.width, req.height),
                vulcanus_correction::CORRECTION_MARGIN_CHUNKS,
            )
        }),
    };

    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            let tile = match &corrected {
                Some(t) => t[(py * req.width + px) as usize],
                None => stack.tile_at(terrain_at(req, wx, wy)),
            };
            let color = vulcanus_tile_color(tile);
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }

    // Cliffs FIRST, then resources, then rocks - the game's own preview order.
    // `MapPreviewGenerator::Worker::computeEntities` draws the cliff list in one
    // loop (0x20ab1c0-0x20ab251), then every other autoplaced entity on top of
    // it (Factorio 2.1.23, `pipeline/REVIEW.md` finding 1). The composite used to
    // paint cliffs LAST, which was the TypeScript composite's old order and not
    // the game's: it drew a cliff over an ore patch, where the game draws the
    // ore over the cliff.
    //
    // **Graded by reading the code, not by a pixel count.** No committed preview
    // PNG shows entities (all four are terrain-only, #400), so nothing in the
    // gate moves on this change.
    //
    // This is a DRAWING order, so it has no real-save counterpart to keep behind
    // an option: a save has no composite. (The cliffs themselves still model a
    // real surface's ore removal - #416 - which the preview does not run; that is
    // a different difference and is left alone.) Inside the entity list the
    // game's order is queue order, earliest on top; this port keeps its own fixed
    // layer order there.
    if let Some(r) = &real {
        if matches!(req.view, VIEW_CLIFFS | VIEW_ALL) {
            r.paint_cliffs(req, out);
        }
        if matches!(req.view, VIEW_RESOURCES | VIEW_ALL) {
            r.paint(req, out, VulcanusPlaced::is_resource);
        }
        if matches!(req.view, VIEW_ROCKS | VIEW_ALL) {
            r.paint(req, out, VulcanusPlaced::is_rock);
        }
        return;
    }
    if matches!(req.view, VIEW_CLIFFS | VIEW_ALL) {
        paint_vulcanus_cliffs(req, p, &ctx, &stack, out);
    }
    if matches!(req.view, VIEW_RESOURCES | VIEW_ALL) {
        paint_vulcanus_resources(req, p, &ctx, &stack, out);
    }
    if matches!(req.view, VIEW_ROCKS | VIEW_ALL) {
        paint_vulcanus_rocks(req, p, &stack, out);
    }
}

/// The most chunks a Vulcanus real-surface render keeps the generator's
/// inputs for (`KeptInputs`, 48 bytes a tile, so about 16 MB at the cap).
/// Sized as Nauvis's is, to the app's largest worker tile with its ring.
const VULCANUS_KEPT_CHUNKS_MAX: i64 = 324;

/// Vulcanus's rocks, ores, geysers and cliffs as a REAL surface places them
/// (#22 entry 1, #84), for a window at one tile per pixel on a whole-tile
/// origin.
///
/// The game's per-chunk generator and its apply step
/// (`fmw_noise::placement::vulcanus`) run over the window's chunks and
/// [`VULCANUS_ENTITY_RING_CHUNKS`] around them, on the corrected tiles of all
/// of them. The chimneys, crater rings and trees are placed too, because they
/// share the stream and block the rocks, but no view draws them yet.
struct VulcanusRealSurface {
    /// The corrected tiles of the generated area, row-major from `(ox, oy)`.
    tiles: Vec<VulcanusTile>,
    ox: i64,
    oy: i64,
    aw: i64,
    surface: VulcanusSurface,
}

/// Paint `color` solid over the tiles `(x0, x1, y0, y1)`, inclusive, clipped
/// to the window. One tile per pixel.
fn paint_tiles(
    req: &Request,
    out: &mut [u8],
    (fx0, fx1, fy0, fy1): (i64, i64, i64, i64),
    color: [u8; 3],
) {
    let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
    let (w, h) = (i64::from(req.width), i64::from(req.height));
    for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
        for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
            let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
            out[o..o + 3].copy_from_slice(&color);
        }
    }
}

impl VulcanusRealSurface {
    fn new(req: &Request, ctx: &EvalCtx, stack: &VulcanusStack<'_>) -> Self {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        // Fast drops the ring and the correction margin (`RealSurfaceReach`).
        let RealSurfaceReach { ring, margin } = RealSurfaceReach::at(
            req.accuracy,
            VULCANUS_ENTITY_RING_CHUNKS,
            vulcanus_correction::CORRECTION_MARGIN_CHUNKS,
        );
        let cx = (x0.div_euclid(32) - ring, (x0 + w - 1).div_euclid(32) + ring);
        let cy = (y0.div_euclid(32) - ring, (y0 + h - 1).div_euclid(32) + ring);
        let (ox, oy) = (cx.0 * 32, cy.0 * 32);
        let (aw, ah) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
        #[allow(clippy::cast_possible_truncation)]
        let mut kept = ((aw / 32) * (ah / 32) <= VULCANUS_KEPT_CHUNKS_MAX).then(|| {
            VulcanusKeptInputs::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32))
        });
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (origin, size) = ((ox as i32, oy as i32), (aw as u32, ah as u32));
        let tiles = match kept.as_mut() {
            Some(k) => vulcanus_correction::corrected_tiles_keeping(stack, origin, size, margin, k),
            None => vulcanus_correction::corrected_tiles(stack, origin, size, margin),
        };
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let at = |tx: i64, ty: i64| {
            ((ox..ox + aw).contains(&tx) && (oy..oy + ah).contains(&ty))
                .then(|| tiles[((ty - oy) * aw + (tx - ox)) as usize])
        };
        let fields = VulcanusEntityFields::new(
            stack,
            req.seed0,
            ctx.vulcanus_resource_controls,
            kept.as_ref(),
        );
        let chunks = nauvis_columns(cx, cy);
        let queues = vulcanus_queue_chunks(&fields, &at, &chunks);
        let cliffs = vulcanus_cliffs(&VulcanusCliffFields::new(stack, req.seed0), &at, (cx, cy));
        let surface = vulcanus_apply_chunks(
            &queues,
            &chunks,
            &cliffs,
            &at,
            req.seed0,
            VulcanusApply::GAME,
        );
        Self {
            tiles,
            ox,
            oy,
            aw,
            surface,
        }
    }

    /// The window's own tiles, read out of the corrected area.
    fn window_tiles(&self, req: &Request) -> Vec<VulcanusTile> {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let mut tiles = Vec::with_capacity(req.width as usize * req.height as usize);
        for ty in y0..y0 + i64::from(req.height) {
            let row = ((ty - self.oy) * self.aw + (x0 - self.ox)) as usize;
            tiles.extend_from_slice(&self.tiles[row..row + req.width as usize]);
        }
        tiles
    }

    /// Paint every standing cliff in its `map_color` over the tiles of its
    /// orientation's box AABB, as Nauvis's.
    fn paint_cliffs(&self, req: &Request, out: &mut [u8]) {
        for c in &self.surface.cliffs {
            paint_tiles(req, out, c.footprint(), CLIFF_MAP_COLOR);
        }
    }

    /// Paint every placed entity `which` selects in its `map_color`, over the
    /// tiles its collision box covers.
    fn paint(&self, req: &Request, out: &mut [u8], which: fn(&VulcanusPlaced) -> bool) {
        for e in self.surface.placed.iter().filter(|e| which(e)) {
            paint_tiles(req, out, e.footprint(), e.map_color());
        }
    }
}

/// The three resource controls as the engine reads them.
pub(crate) fn aquilo_controls(p: &AquiloParams) -> AquiloResourceControls {
    let levers = |frequency: f64, size: f64| AquiloLevers { frequency, size };
    AquiloResourceControls {
        crude_oil: levers(p.crude_oil_frequency, p.crude_oil_size),
        lithium_brine: levers(p.lithium_brine_frequency, p.lithium_brine_size),
        fluorine_vent: levers(p.fluorine_vent_frequency, p.fluorine_vent_size),
    }
}

/// The three starting-cone bearings, from the six trig values in the block.
///
/// The values are V8's, computed on the TypeScript side; see
/// `starting_spot_at_angle`'s module docs and #270.
fn aquilo_bearings(p: &AquiloParams) -> AquiloBearings {
    let pair = |i: usize| AngleTrig::new(p.trig[i].0, p.trig[i].1);
    AquiloBearings {
        crude_oil: pair(0),
        lithium_brine: pair(1),
        fluorine_vent: pair(2),
    }
}

/// Build the Aquilo graph for one render.
pub(crate) fn aquilo_stack(seed0: u32, p: &AquiloParams) -> AquiloStack {
    AquiloStack::new(
        &AquiloCtx {
            seed0,
            controls: aquilo_controls(p),
        },
        aquilo_bearings(p),
    )
}

/// Sweep the window and paint Aquilo: the terrain, then, for `all`,
/// `resources` and `rocks`, the wells and icebergs a REAL surface places.
///
/// At one tile per pixel on a whole-tile origin the terrain is what a real
/// surface holds (#454): the raw argmax, then tile correction over the
/// window's chunks plus [`AQUILO_CORRECTION_MARGIN_CHUNKS`], as Gleba does,
/// and the entity views draw the wells and icebergs a real surface places
/// (#553, `placement::aquilo::real_surface_window`). At any other zoom, or a
/// fractional origin, a pixel is the raw argmax at a point, as the game's
/// preview draws it, and no entity is drawn: the entities a real surface
/// places depend on its corrected tiles. The app's preview is always at one
/// tile per pixel.
///
/// The stack sits behind a `RefCell` because the generator and the terrain
/// pass both evaluate it and `eval_at` needs `&mut self`. Every borrow is
/// taken and dropped inside one statement.
fn render_aquilo(req: &Request, p: &AquiloParams, out: &mut [u8]) {
    let stack = RefCell::new(aquilo_stack(req.seed0, p));

    if req.view == VIEW_ENTITY_FOOTPRINT {
        paint_aquilo_entity_footprint(req, &stack, out);
        return;
    }

    let view = match req.view {
        VIEW_ALL => Some(AquiloEntityView::All),
        VIEW_RESOURCES => Some(AquiloEntityView::Wells),
        VIEW_ROCKS => Some(AquiloEntityView::Icebergs),
        _ => None,
    };
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
    let on_tiles = req.width > 0
        && req.height > 0
        && req.tiles_per_pixel == 1.0
        && whole(req.origin_x)
        && whole(req.origin_y);
    if on_tiles {
        if let Some(view) = view {
            render_aquilo_entities(req, &stack, view, out);
            return;
        }
    }
    let corrected = on_tiles.then(|| {
        stack.borrow_mut().corrected_tiles(
            (req.origin_x as i32, req.origin_y as i32),
            (req.width, req.height),
            AQUILO_CORRECTION_MARGIN_CHUNKS,
        )
    });
    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            let tile = match &corrected {
                Some(t) => t[(py * req.width + px) as usize],
                None => stack.borrow_mut().eval_at(terrain_at(req, wx, wy)).tile(),
            };
            let color = tile.color();
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }
}

/// How far past the window a real-surface entity render reaches: `ring`
/// chunks of entities around the window's own, and tile correction reading
/// `margin` chunks past those.
///
/// High is the graded render: the planet's own ring and margin, so a worker
/// tile stitches to the whole render byte for byte. Fast is the window's own
/// chunks only, no ring and no margin. Tile correction is most of an entity
/// render's time (65 to 97% of a tile, measured), and the ring and margin
/// make a tile correct about 2.9 times its own area, so Fast takes about half
/// the time. What it gives up is measured in `docs/rust-wasm-port.md`, "Fast
/// and High": entities and corrected tiles near a chunk at the window's edge
/// can differ from the real surface, so worker tiles show faint seams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RealSurfaceReach {
    ring: i64,
    margin: i32,
}

impl RealSurfaceReach {
    /// The reach at `accuracy`, given the planet's own High ring and margin.
    fn at(accuracy: Accuracy, ring: i64, margin: i32) -> Self {
        match accuracy {
            Accuracy::High => Self { ring, margin },
            Accuracy::Fast => Self { ring: 0, margin: 0 },
        }
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    /// High keeps each planet's own ring and margin; Fast drops both. The
    /// pixels each gives are frozen in the parity specs; this pins the rule.
    #[test]
    fn high_keeps_the_planets_reach_and_fast_drops_it() {
        for (ring, margin) in [
            (GLEBA_ENTITY_RING_CHUNKS, CORRECTION_MARGIN_CHUNKS),
            (AQUILO_ENTITY_RING_CHUNKS, AQUILO_CORRECTION_MARGIN_CHUNKS),
            (NAUVIS_ENTITY_RING_CHUNKS, NAUVIS_CORRECTION_MARGIN_CHUNKS),
            (
                VULCANUS_ENTITY_RING_CHUNKS,
                vulcanus_correction::CORRECTION_MARGIN_CHUNKS,
            ),
            (FULGORA_ENTITY_RING_CHUNKS, FULGORA_CORRECTION_MARGIN_CHUNKS),
        ] {
            assert!(ring > 0 && margin > 0, "a High reach to drop");
            assert_eq!(
                RealSurfaceReach::at(Accuracy::High, ring, margin),
                RealSurfaceReach { ring, margin }
            );
            assert_eq!(
                RealSurfaceReach::at(Accuracy::Fast, ring, margin),
                RealSurfaceReach { ring: 0, margin: 0 }
            );
        }
    }
}

/// The most chunks an Aquilo entity render keeps fields for (about 160 KB
/// each, so 52 MB at the cap). Sized to the app's largest worker tile with
/// its ring: the plan gives each worker one tile (`planForPool` in
/// `src/noise/preview/tiling.ts`), and on a pool of four or fewer that is a
/// 512-pixel quarter of the preview, 16 x 16 chunks and 18 x 18 with the
/// ring. Above the cap the generator evaluates its own fields and draws the
/// same pixels more slowly.
const KEPT_CHUNKS_MAX: i64 = 324;

/// Aquilo's `all`, `resources` and `rocks` views at one tile per pixel: the
/// corrected terrain with the wells' tile rewrite drawn as its expected
/// outcome (#586, `placement::aquilo_well_tiles`), then the entities a real
/// surface places, each over its footprint (`AquiloPlaced::footprint`), in
/// the paint order that puts the earlier autoplace group on top
/// (`AquiloPlaced::paint_rank`). The rewrite is drawn in all three views,
/// because a real surface has it wherever it has the wells, whichever
/// entities a view shows; the `terrain` view runs no entity generator, so it
/// does not know where the wells are and draws none of it.
fn render_aquilo_entities(
    req: &Request,
    stack: &RefCell<AquiloStack>,
    view: AquiloEntityView,
    out: &mut [u8],
) {
    let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
    let (w, h) = (i64::from(req.width), i64::from(req.height));
    let reach = RealSurfaceReach::at(
        req.accuracy,
        AQUILO_ENTITY_RING_CHUNKS,
        AQUILO_CORRECTION_MARGIN_CHUNKS,
    );
    let surface = real_surface_window(
        stack,
        (x0, y0),
        (w, h),
        reach.ring,
        reach.margin,
        KEPT_CHUNKS_MAX,
    );
    let mut offset = 0usize;
    for ty in y0..y0 + h {
        for tx in x0..x0 + w {
            let color = surface
                .shown_tile(tx, ty)
                .expect("the entity area holds the window")
                .color();
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }
    let mut placed: Vec<&AquiloPlaced> = surface
        .placed
        .iter()
        .filter(|e| view.shows(e.entity))
        .collect();
    // Higher ranks first, so the earlier group paints last and stays on top.
    placed.sort_by_key(|e| core::cmp::Reverse(e.paint_rank()));
    for e in placed {
        let (fx0, fx1, fy0, fy1) = e.footprint();
        let c = e.entity.color();
        for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
            for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
                let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
                out[o..o + 3].copy_from_slice(&c);
            }
        }
    }
}

/// Build the Gleba graph for one render.
pub(crate) fn gleba_stack(seed0: u32, p: &GlebaParams) -> GlebaStack {
    GlebaStack::with_enemies(
        &GlebaCtx {
            seed0,
            controls: GlebaControls {
                water_frequency: p.water_frequency,
                water_size: p.water_size,
                plants_frequency: p.plants_frequency,
            },
        },
        &GlebaStoneControls {
            frequency: p.stone_frequency,
            size: p.stone_size,
            richness: p.stone_richness,
        },
        p.plants_size,
        &GlebaEnemyControls {
            frequency: p.enemy_frequency,
            size: p.enemy_size,
        },
    )
}

/// Chunks generated around a Gleba entity render's own, on each side. A
/// real surface applies chunks in columns order, so a stromatolite near a chunk edge
/// can be blocked by one the chunk above or to the left placed first; and an
/// entity's box can reach one tile into the window from the chunk beside it.
/// One ring covers both. Those ring chunks are themselves applied without
/// THEIR earlier neighbours, which could only reach a window pixel through a
/// chain of two edge collisions; the tiled-render test in
/// `test/wasmGlebaEntityParity.spec.ts` stitches to the whole render byte for
/// byte, and the whole 1024 window matches the real surface.
const GLEBA_ENTITY_RING_CHUNKS: i64 = 1;

/// The most chunks a Gleba entity render keeps terrain fields for (about
/// 36 KB each, so 12 MB at the cap). Sized, as Aquilo's is, to the app's
/// largest worker tile: a 512-pixel quarter of the preview touches 18 x 18
/// chunks with the ring. At 100, an older cap, the tiles of a 15-worker pool
/// (up to 117 chunks) fell back to evaluating the terrain twice.
const GLEBA_KEPT_CHUNKS_MAX: i64 = 324;

/// Sweep the window and paint each pixel's Gleba tile in its `map_color`,
/// and, for `trees`, `resources` and `all`, the entities a real surface
/// places over it.
///
/// At one tile per pixel on a whole-tile origin the pixels are the tiles a
/// REAL surface holds: the raw argmax (a tie going to the name that sorts
/// first), then tile correction over the window's chunks plus
/// [`CORRECTION_MARGIN_CHUNKS`] (`fmw_noise::tiles::correction`). Correction
/// is defined on tiles, so at any other zoom a pixel is the raw argmax at a
/// point, as the game's own preview draws it, and no entity is drawn: the
/// entities a real surface places depend on its corrected tiles.
fn render_gleba(req: &Request, p: &GlebaParams, out: &mut [u8]) {
    // An empty window paints nothing. Without this, tile correction would
    // still generate and correct the margin chunks around it.
    if req.width == 0 || req.height == 0 {
        return;
    }
    let stack = gleba_stack(req.seed0, p);
    let on_tiles = on_whole_tiles(req);
    if req.view == VIEW_TOWER_SCORES {
        // `render` refuses this view off whole tiles.
        render_gleba_towers(req, p, &stack, out);
        return;
    }
    if on_tiles
        && matches!(
            req.view,
            VIEW_RESOURCES | VIEW_ALL | VIEW_TREES | VIEW_CLIFFS | VIEW_ENEMIES
        )
    {
        render_gleba_entities(req, p, &stack, out);
        return;
    }
    let tiles = on_tiles.then(|| {
        stack.corrected_tiles(
            (req.origin_x as i32, req.origin_y as i32),
            (req.width, req.height),
            CORRECTION_MARGIN_CHUNKS,
        )
    });
    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let tile = match &tiles {
                Some(t) => t[(py * req.width + px) as usize],
                None => {
                    let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
                    stack.tile_at(terrain_at(req, wx, wy))
                }
            };
            let color = tile.color();
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }
}

/// One tile per pixel on a whole-tile origin: the geometry Gleba's
/// real-surface views need, since tile correction is defined on tiles.
fn on_whole_tiles(req: &Request) -> bool {
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
    req.tiles_per_pixel == 1.0 && whole(req.origin_x) && whole(req.origin_y)
}

/// [`VIEW_TOWER_SCORES`]: `surface_tower_grid` over the window, on the
/// corrected tiles and the cliffs a real surface keeps over the window's
/// chunks and one ring, as `render_gleba_entities` makes them at High.
fn render_gleba_towers(req: &Request, p: &GlebaParams, stack: &GlebaStack, out: &mut [u8]) {
    let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
    let (w, h) = (i64::from(req.width), i64::from(req.height));
    let ring = GLEBA_ENTITY_RING_CHUNKS;
    let chunks = ((x0 + w - 1).div_euclid(32) - x0.div_euclid(32) + 1 + 2 * ring)
        * ((y0 + h - 1).div_euclid(32) - y0.div_euclid(32) + 1 + 2 * ring);
    let grid = surface_tower_grid(
        stack,
        req.seed0,
        &GlebaCliffControls {
            frequency: p.cliff_frequency,
            continuity: p.cliff_continuity,
        },
        (x0, y0),
        (w, h),
        ring,
        chunks <= GLEBA_KEPT_CHUNKS_MAX,
    );
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mut bits = 0u8;
        if grid.stand[i] {
            bits |= TOWER_BIT_STAND;
        }
        for f in 0..2 {
            if grid.cell_plants[f][i] {
                bits |= TOWER_BIT_CELL_PLANTS << f;
            }
            if grid.cell_soil[f][i] {
                bits |= TOWER_BIT_CELL_SOIL << f;
            }
        }
        *px = [grid.score[0][i], grid.score[1][i], bits, 255];
    }
}

/// Gleba's `trees`, `resources`, `cliffs`, `enemies` and `all` views at one
/// tile per pixel: the corrected terrain, then the entities a real surface
/// places (#454, slices 3 to 6), each over its footprint: the plants for
/// `trees`, stone and the stromatolites for `resources`, the cliffs for
/// `cliffs`, the two pentapod nests for `enemies`, all of them for `all`.
///
/// The entities come from the game's per-chunk generator and the apply step
/// (`fmw_noise::placement::gleba`), run over the window's chunks and a ring
/// of [`GLEBA_ENTITY_RING_CHUNKS`] in columns order, on the corrected tiles
/// of all of them. Every entity view generates every entity, because a plant
/// can block a stromatolite or a nest, a nest can block a plant of a later
/// chunk, stone can remove a plant, and stone and earlier chunks' entities
/// remove cliffs. Footprints are whole
/// tiles, so two entities can share one: they paint in a fixed class order
/// (`GlebaEntity::paint_pass`), the ten trees blended first, so the pixels do
/// not depend on the order the entities were placed in.
fn render_gleba_entities(req: &Request, p: &GlebaParams, stack: &GlebaStack, out: &mut [u8]) {
    let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
    let (w, h) = (i64::from(req.width), i64::from(req.height));
    let reach = RealSurfaceReach::at(
        req.accuracy,
        GLEBA_ENTITY_RING_CHUNKS,
        CORRECTION_MARGIN_CHUNKS,
    );
    let ring = reach.ring;
    // The chunks whose entities and cliffs are placed.
    let ecx = (x0.div_euclid(32) - ring, (x0 + w - 1).div_euclid(32) + ring);
    let ecy = (y0.div_euclid(32) - ring, (y0 + h - 1).div_euclid(32) + ring);
    // Their tiles are the ones corrected.
    let (ox, oy) = (ecx.0 * 32, ecy.0 * 32);
    let (aw, ah) = ((ecx.1 - ecx.0 + 1) * 32, (ecy.1 - ecy.0 + 1) * 32);
    // Correction evaluates the terrain at every tile of these chunks, and the
    // entity fields read eight of those values at the same tiles, so keep them
    // rather than evaluate the terrain twice. Capped, as Aquilo's are, so a
    // huge window does not hold hundreds of megabytes; above it the entity
    // pass evaluates its own (the output is the same).
    let chunks = (ecx.1 - ecx.0 + 1) * (ecy.1 - ecy.0 + 1);
    let mut kept = (chunks <= GLEBA_KEPT_CHUNKS_MAX)
        .then(|| KeptInputs::new((ecx.0 as i32, ecx.1 as i32), (ecy.0 as i32, ecy.1 as i32)));
    let tiles = stack.corrected_tiles_keeping(
        (ox as i32, oy as i32),
        (aw as u32, ah as u32),
        reach.margin,
        kept.as_mut(),
    );
    let index = |tx: i64, ty: i64| ((ty - oy) * aw + (tx - ox)) as usize;

    let mut offset = 0usize;
    for ty in y0..y0 + h {
        for tx in x0..x0 + w {
            let color = tiles[index(tx, ty)].color();
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }

    let at = |tx: i64, ty: i64| {
        ((ox..ox + aw).contains(&tx) && (oy..oy + ah).contains(&ty)).then(|| tiles[index(tx, ty)])
    };
    // Each chunk's cliffs stand before its entities and block them, and the
    // entities of an earlier chunk and stone remove some, so every view that
    // draws either places both.
    let queued = queued_gleba_cliffs(
        stack,
        req.seed0,
        &GlebaCliffControls {
            frequency: p.cliff_frequency,
            continuity: p.cliff_continuity,
        },
        &at,
        ecx,
        ecy,
    );
    let (placed, cliffs) =
        place_gleba_chunks_with_cliffs(stack, &at, kept.as_ref(), &columns(ecx, ecy), &queued);
    let drawn = |layer: GlebaLayer| match req.view {
        VIEW_TREES => layer == GlebaLayer::Plants,
        VIEW_RESOURCES => layer == GlebaLayer::Resources,
        VIEW_ENEMIES => layer == GlebaLayer::Enemies,
        VIEW_CLIFFS => false,
        _ => true,
    };
    let mut placed: Vec<_> = placed
        .into_iter()
        .filter(|e| drawn(e.entity.layer()))
        .collect();
    placed.sort_by_key(|e| e.entity.paint_pass());
    let mut paint = |(fx0, fx1, fy0, fy1): (i64, i64, i64, i64), paint: GlebaPaint| {
        for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
            for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
                let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
                paint_gleba_pixel(&mut out[o..o + 3], paint);
            }
        }
    };
    // The trees blend first, then the cliffs, then the solid entities.
    let (blended, solid): (Vec<&GlebaPlaced>, Vec<&GlebaPlaced>) =
        placed.iter().partition(|e| e.entity.paint_pass() == 0);
    for e in blended {
        paint(e.footprint(), e.entity.paint());
    }
    if matches!(req.view, VIEW_CLIFFS | VIEW_ALL) {
        for c in &cliffs {
            paint(c.footprint(), GlebaPaint::Solid(GLEBA_CLIFF_COLOR));
        }
    }
    for e in solid {
        paint(e.footprint(), e.entity.paint());
    }
}

/// Paint one pixel: a solid colour over it, or a blend toward the colour at
/// `alpha / 256`, rounded as the Nauvis tree overlay rounds its own blend.
fn paint_gleba_pixel(px: &mut [u8], paint: GlebaPaint) {
    match paint {
        GlebaPaint::Solid(c) => px.copy_from_slice(&c),
        GlebaPaint::Blend(c, alpha) => {
            let a = i32::from(alpha);
            for (p, c) in px.iter_mut().zip(c) {
                *p = (((256 - a) * i32::from(*p) + a * i32::from(c)) >> 8) as u8;
            }
        }
    }
}

/// [`VIEW_ENTITY_FOOTPRINT`]: white where a well or an iceberg could stand by
/// probability alone, black elsewhere.
///
/// An iceberg counts only on a tile its placement allows, the rule the
/// overlay itself applies through `tile_allowed`; a well has no tile rule.
fn paint_aquilo_entity_footprint(req: &Request, stack: &RefCell<AquiloStack>, out: &mut [u8]) {
    const WELLS: [AquiloWell; 3] = [
        AquiloWell::CrudeOil,
        AquiloWell::LithiumBrine,
        AquiloWell::FluorineVent,
    ];
    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            let fields = stack.borrow_mut().eval_at(tile_at(wx, wy));
            let well = WELLS
                .into_iter()
                .any(|w| w.probability(&fields.resources) > 0.0);
            let iceberg = iceberg_tile_allowed(fields.tile())
                && iceberg_probabilities(fields.terrain.high_frequency_peaks)
                    .into_iter()
                    .any(|v| v > 0.0);
            let v = if well || iceberg { 255 } else { 0 };
            out[offset] = v;
            out[offset + 1] = v;
            out[offset + 2] = v;
            out[offset + 3] = 255;
            offset += 4;
        }
    }
}

/// JavaScript's `Math.round`, which is NOT Rust's `f64::round`.
///
/// Rust rounds a half away from zero; JavaScript rounds it toward positive
/// infinity, so `Math.round(-0.5)` is `-0` and `(-0.5f64).round()` is `-1`.
/// The sweep boxes below reach this with negative pixel offsets - a halo
/// extends one pixel outside the tile by construction - so the two rules are
/// reachable rather than theoretical, and the render must be byte-identical to
/// the TypeScript's.
/// `map_color` for each Nauvis tile, from `src/noise/tiles/catalog.ts`.
///
/// **Generated from that file rather than transcribed**, then checked by tier 3:
/// a wrong colour is a whole-pixel difference, so the byte-identical render
/// comparison catches one immediately. That is the only guard there is, and it
/// is enough here - unlike the enemy layer's distance scalars, where a
/// hand-typed constant slipped in the seventh digit and needed its own test.
///
/// `sand-2` and `red-desert-3` really do share `[128, 93, 52]`; that is the
/// data file's doing, not a copy-paste.
fn nauvis_tile_color(tile: NauvisTile) -> [u8; 3] {
    match tile {
        NauvisTile::Deepwater => [38, 64, 73],
        NauvisTile::Water => [51, 83, 95],
        NauvisTile::Grass1 => [55, 53, 11],
        NauvisTile::Grass2 => [66, 57, 15],
        NauvisTile::Grass3 => [65, 52, 28],
        NauvisTile::Grass4 => [59, 40, 18],
        NauvisTile::DryDirt => [94, 66, 37],
        NauvisTile::Dirt1 => [141, 104, 60],
        NauvisTile::Dirt2 => [136, 96, 59],
        NauvisTile::Dirt3 => [133, 92, 53],
        NauvisTile::Dirt4 => [103, 72, 43],
        NauvisTile::Dirt5 => [91, 63, 38],
        NauvisTile::Dirt6 => [80, 55, 31],
        NauvisTile::Dirt7 => [80, 54, 28],
        NauvisTile::Sand1 => [138, 103, 58],
        NauvisTile::Sand2 => [128, 93, 52],
        NauvisTile::Sand3 => [115, 83, 47],
        NauvisTile::RedDesert0 => [103, 70, 32],
        NauvisTile::RedDesert1 => [116, 81, 39],
        NauvisTile::RedDesert2 => [116, 84, 43],
        NauvisTile::RedDesert3 => [128, 93, 52],
    }
}

// `WATER_EARLY_OUT_THRESHOLD` and `nauvis_tile_at` moved to
// `fmw_noise::tiles::nauvis_resolve` when the rock overlay landed: a placement
// roll's `tile_allowed` gate asks the same question about tiles OUTSIDE the
// render window, so the resolver can no longer live beside the sweep that used
// to be its only caller. The early-out's proof note moved with it.

/// Sweep the window and paint each pixel's winning tile.
///
/// One [`NauvisStack`] for the whole window, like the other two planets - it
/// holds three `NauvisShared` layers and their octave tables, and rebuilding
/// them per pixel is the mistake `multioctave_noise` already cost 20x for.
///
/// **`water_level` reaches the tile argmax as of #320.** It did not for a long
/// time: this sweep pinned it to zero to mirror `renderTerrain.ts`, which
/// resolved every tile at zero however the slider was set. #380 deleted that
/// file, which left the pinned zero agreeing with nothing, so the mirror came
/// out. The lever is invisible near spawn - see `nauvis_water_request`.
/// The [`NauvisCtx`] a Nauvis request describes.
///
/// **This and the renderer are the ONE place a Nauvis request becomes a
/// stack**, and `checksum_nauvis` - tier 2 - calls it too. A second copy of
/// this wiring is precisely what tier 2 cannot catch: a lever handed to the
/// wrong layer would be reproduced identically on both sides of the comparison
/// and stay invisible. Sharing it puts the wiring inside the comparison, the
/// same reason `vulcanus_ctx` is shared. That was #330's finding on the enemy
/// accessor, one level up.
///
/// # `water_level` used to be a PARAMETER, and #320 removed the asymmetry
///
/// Until #320 the renderer handed this function a hard-coded 0 while tier 2
/// handed it the request's real value, because `renderTerrain.ts` resolved
/// every tile at zero and tier 3 asserted the two ports agreed byte for byte.
/// #380 deleted that TypeScript, so the pinned zero had nothing left to agree
/// with. Both callers read `p.water_level` now and the parameter is gone, so
/// every Nauvis lever reaches the stack through this one function.
pub fn nauvis_ctx(seed0: u32, p: &NauvisParams) -> NauvisCtx {
    let mut resource_controls = [ResourceControlLevers::defaults(); NAUVIS_RESOURCE_COUNT];
    for (i, levers) in resource_controls.iter_mut().enumerate() {
        let [frequency, size, richness] = p.resource_levers(i);
        *levers = ResourceControlLevers {
            frequency,
            size,
            richness,
        };
    }
    NauvisCtx {
        seed0,
        water_level: p.water_level,
        segmentation_multiplier: p.segmentation_multiplier,
        moisture_frequency: p.moisture_frequency,
        moisture_bias: p.moisture_bias,
        aux_frequency: p.aux_frequency,
        aux_bias: p.aux_bias,
        // Trees are the ONE consumer of temperature - the tile catalog keys on
        // aux and moisture - so these two reach nothing on the terrain path and
        // everything on the tree overlay.
        temperature_frequency: p.temperature_frequency,
        temperature_bias: p.temperature_bias,
        starting_area_moisture_size: p.starting_area_moisture_size,
        starting_area_moisture_frequency: p.starting_area_moisture_frequency,
        // An empty list renders the default planet rather than dividing by a
        // spawn that is not there: `distance_from_nearest_point` over no points
        // has no answer, and the game's own default is a single origin spawn.
        starting_positions: if p.starting_point_count() == 0 {
            vec![NauvisPoint { x: 0.0, y: 0.0 }]
        } else {
            p.starting_points()
                .iter()
                .map(|[x, y]| NauvisPoint { x: *x, y: *y })
                .collect()
        },
        trees_frequency: p.trees_frequency,
        trees_size: p.trees_size,
        cliff_controls: CliffControls {
            frequency: p.cliff_frequency,
            continuity: p.cliff_continuity,
        },
        cliff_settings: CliffSettings {
            cliff_elevation_0: p.cliff_elevation_0,
            cliff_elevation_interval: p.cliff_elevation_interval,
            richness: p.cliff_richness,
        },
        rock_controls: RockControls {
            frequency: p.rocks_frequency,
            size: p.rocks_size,
        },
        enemy_controls: EnemyControls {
            frequency: p.enemy_frequency,
            size: p.enemy_size,
        },
        // Sent by the writer as `f32(150 * f32(starting_area))`. Only the enemy
        // field reads it (`20 / radius`): the resource radius, Vulcanus's and
        // Gleba's are constants in the Lua. See `settings/REVIEW.md` N5.
        starting_area_radius: p.starting_area_radius,
        resource_controls,
        overrides: p.overrides(),
    }
}

/// Where a terrain pixel is evaluated.
///
/// At exactly one tile per pixel on a whole-tile origin, the pixel IS a tile
/// of the game's own preview, which runs chunk-grid map generation (traced
/// 2026-10-18: `MapPreviewGenerator::computeTiles` calls the grid kernel on
/// 32x32 chunks at step 1, and nothing in the tile stage reaches the point
/// kernel). So the noise takes the grid path (#451). At any other zoom the
/// game's preview has not been measured, and the pixel stays a point.
fn terrain_at(req: &Request, wx: f64, wy: f64) -> At {
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX);
    if req.tiles_per_pixel == 1.0 && whole(wx) && whole(wy) {
        At::tile(wx as i32, wy as i32)
    } else {
        At::point(wx, wy)
    }
}

/// Nauvis's terrain tiles over a pixel rectangle that may reach past the
/// window, in the window's own pixel coordinates (so `x0` and `y0` can be
/// negative).
///
/// At one tile per pixel on a whole-tile origin the tiles are the ones a REAL
/// surface holds: the raw argmax, then tile correction over the window's
/// chunks plus a margin (`fmw_noise::tiles::nauvis_correction`), as Gleba
/// does. At any other zoom a pixel is the raw argmax at a point, as the game's
/// own preview draws it.
///
/// # Why it can be wider than the window (#566)
///
/// The rock pass sweeps one pixel past the window, because a rock there still
/// owes the window part of its 3x3 mark, and it tests that rock's own tile for
/// water before rolling. That test used to read the PAINTED buffer at
/// `py * width + px`, which for `px = -1` is the last pixel of the previous
/// row: the far edge of the same tile, not the tile being tested. A seam rock
/// then depended on the tile width, and 256 px worker tiles lost a 3 px rock
/// column on 4 of 12 seeds where the whole render had it.
///
/// So the grid takes the sweep box and holds those tiles too, and the test
/// reads the terrain at the rock's own world position, which is what the whole
/// render reads there.
///
/// # The halo is read from the margin, not corrected again
///
/// At one tile per pixel a halo tile sits in the margin chunks the window's own
/// correction has already corrected, so it is read out of that same pass
/// (`nauvis_corrected_tiles_reading_out`) at no extra cost. Correcting a
/// window widened by the halo instead pulls in a whole extra ring of chunks:
/// measured +16% on the `all` view and +27% on `rocks` at 256-pixel worker
/// tiles, which would have spent most of what 256-pixel tiles save. The
/// margin read matched the whole image's tiles at every halo tile of the 1024
/// app window (seeds 123456, 7, 8, 11, 1 to 6, 9 and 10; water levels 0, 20
/// and -15; 128 and 256 pixel tiles), where a margin of 0 missed 14 to 44 per
/// render; `halo_tiles_read_from_the_margin_match_a_window_that_holds_them`
/// keeps a case of it. A sweep box that reaches past the margin (no caller
/// sends one) falls back to correcting the widened window.
struct NauvisTerrainGrid {
    x0: i64,
    y0: i64,
    width: i64,
    tiles: Vec<NauvisTile>,
}

impl NauvisTerrainGrid {
    /// The window's tiles, widened to cover `sweep_box` (a world box, as the
    /// ABI carries it) when one is given.
    fn new(
        req: &Request,
        stack: &NauvisStack,
        catalog: &NauvisTileCatalog,
        sweep_box: Option<[f64; 4]>,
    ) -> Self {
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        let (mut x0, mut x1, mut y0, mut y1) = (0, w, 0, h);
        // An empty window paints nothing, so it needs no halo either.
        if let (Some(b), true) = (sweep_box, w > 0 && h > 0) {
            let (px0, px1, py0, py1) = sweep_pixel_range(req, b);
            x0 = x0.min(px0);
            x1 = x1.max(px1);
            y0 = y0.min(py0);
            y1 = y1.max(py1);
        }
        let (gw, gh) = (x1 - x0, y1 - y0);
        let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tiles = if req.tiles_per_pixel == 1.0
            && w > 0
            && h > 0
            && whole(req.origin_x)
            && whole(req.origin_y)
        {
            // One tile per pixel, so a pixel offset is a tile offset.
            let (wx0, wy0) = (req.origin_x as i32, req.origin_y as i32);
            let rect = ((wx0 + x0 as i32, wy0 + y0 as i32), (gw as u32, gh as u32));
            let chunk = |v: i32| v.div_euclid(32);
            let m = NAUVIS_CORRECTION_MARGIN_CHUNKS;
            let inside_margin = chunk(rect.0 .0) >= chunk(wx0) - m
                && chunk(rect.0 .0 + gw as i32 - 1) <= chunk(wx0 + w as i32 - 1) + m
                && chunk(rect.0 .1) >= chunk(wy0) - m
                && chunk(rect.0 .1 + gh as i32 - 1) <= chunk(wy0 + h as i32 - 1) + m;
            if inside_margin {
                nauvis_corrected_tiles_reading_out(
                    stack,
                    catalog,
                    (wx0, wy0),
                    (req.width, req.height),
                    m,
                    rect,
                )
            } else {
                nauvis_corrected_tiles(stack, catalog, rect.0, rect.1, m)
            }
        } else {
            let mut t = Vec::with_capacity((gw.max(0) * gh.max(0)) as usize);
            for py in y0..y1 {
                #[allow(clippy::cast_precision_loss)]
                let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
                for px in x0..x1 {
                    #[allow(clippy::cast_precision_loss)]
                    let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
                    t.push(nauvis_tile(stack, catalog, terrain_at(req, wx, wy)));
                }
            }
            t
        };
        Self {
            x0,
            y0,
            width: gw,
            tiles,
        }
    }

    /// The tile at window pixel `(px, py)`, which must lie inside the grid.
    fn at(&self, px: i64, py: i64) -> NauvisTile {
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        self.tiles[((py - self.y0) * self.width + (px - self.x0)) as usize]
    }

    /// Whether window pixel `(px, py)` is a water tile.
    fn water(&self, px: i64, py: i64) -> bool {
        is_water_tile(self.at(px, py))
    }
}

/// The most chunks a Nauvis real-surface render keeps the climate for
/// (`KeptClimate`, 24 bytes a tile, so about 8 MB at the cap). Sized, as
/// Gleba's and Aquilo's are, to the app's largest worker tile with its ring.
const NAUVIS_KEPT_CHUNKS_MAX: i64 = 324;

/// Nauvis's fish, rocks, trees, spawners, worms and resources as a REAL
/// surface places them (#16, #584), for a window at one tile per pixel on a
/// whole-tile origin.
///
/// The game's per-chunk generator and its apply step
/// (`fmw_noise::placement::nauvis`) run over the window's chunks and
/// [`NAUVIS_ENTITY_RING_CHUNKS`] around them, in COLUMNS order, on the
/// corrected tiles of all of them (tile correction over that area plus its
/// own margin). Over the 1024 window at seed 123456, with the cliffs off,
/// that places every one of the game's 9,217 resources at its position, and
/// every fish, rock, tree, spawner and worm but the few that the resources'
/// tree removal decides with a roll no preview can reproduce (#16, slices 1
/// to 3). The cliffs too (#16, slice 4): placed over the same chunks
/// and created at the start of each chunk's queue, blocking the rocks,
/// trees, spawners and worms, and removed by the resources and by the
/// entities of earlier chunks as a real surface removes them
/// (`fmw_noise::placement::nauvis_cliffs`).
struct NauvisRealSurface {
    /// The corrected tiles of the generated area, row-major from `(ox, oy)`.
    tiles: Vec<NauvisTile>,
    ox: i64,
    oy: i64,
    aw: i64,
    placed: Vec<NauvisPlaced>,
    /// The cliffs still standing once every chunk is applied.
    cliffs: Vec<StandingCliff>,
}

impl NauvisRealSurface {
    fn new(
        req: &Request,
        ctx: &NauvisCtx,
        stack: &NauvisStack,
        catalog: &NauvisTileCatalog,
    ) -> Self {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        // Fast drops the ring and the correction margin (`RealSurfaceReach`).
        let reach = RealSurfaceReach::at(
            req.accuracy,
            NAUVIS_ENTITY_RING_CHUNKS,
            NAUVIS_CORRECTION_MARGIN_CHUNKS,
        );
        let ring = reach.ring;
        let cx = (x0.div_euclid(32) - ring, (x0 + w - 1).div_euclid(32) + ring);
        let cy = (y0.div_euclid(32) - ring, (y0 + h - 1).div_euclid(32) + ring);
        let (ox, oy) = (cx.0 * 32, cy.0 * 32);
        let (aw, ah) = ((cx.1 - cx.0 + 1) * 32, (cy.1 - cy.0 + 1) * 32);
        // Correction reads `moisture_nauvis` and `aux_nauvis` at every land
        // tile of these chunks, and the rock and tree fields read the same
        // two at the same tiles, so keep them rather than evaluate them
        // twice, as Gleba and Aquilo keep theirs. Capped the same way; above
        // the cap the fields evaluate their own (the output is the same).
        let chunks = (cx.1 - cx.0 + 1) * (cy.1 - cy.0 + 1);
        #[allow(clippy::cast_possible_truncation)]
        let mut kept = (chunks <= NAUVIS_KEPT_CHUNKS_MAX)
            .then(|| KeptClimate::new((cx.0 as i32, cx.1 as i32), (cy.0 as i32, cy.1 as i32)));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tiles = nauvis_corrected_tiles_keeping(
            stack,
            catalog,
            (ox as i32, oy as i32),
            (aw as u32, ah as u32),
            reach.margin,
            kept.as_mut(),
        );

        let base = TreeBase::new(&ctx.tree_params());
        let fields = TreeFields::new(&base);
        let trees = NauvisTreeProbabilities::new(&fields);

        let rocks = NauvisRockFields::new(&ctx.rock_params());

        // The spawners and worms come last in each chunk's stream, but a
        // spawner of one chunk can block a tree of the next, so every entity
        // view places them when the enemy control is on.
        let mut enemy_params = EnemyFieldParams::defaults(req.seed0);
        enemy_params.controls = ctx.enemy_controls;
        enemy_params.starting_area_radius = ctx.starting_area_radius;
        enemy_params
            .starting_positions
            .clone_from(&ctx.starting_positions);
        let enemy_field = EnemyBaseField::new(&enemy_params);
        let enemies = NauvisEnemyFields {
            field: &enemy_field,
            starting_area_radius: ctx.starting_area_radius,
        };

        // The resources draw no jitter, so they move no other entity's
        // place in the stream; but each removes trees near it, which frees
        // the ground for a later spawner, worm or rock. So every entity view
        // places them.
        let resources = NauvisResourceFields::new(&ctx.resource_inputs());

        let sources = NauvisEntityFields {
            trees: &trees,
            rocks: &rocks,
            exact: false,
            climate: kept.as_ref(),
            enemies: Some(&enemies),
            resources: Some(&resources),
        };
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let at = |tx: i64, ty: i64| {
            ((ox..ox + aw).contains(&tx) && (oy..oy + ah).contains(&ty))
                .then(|| tiles[((ty - oy) * aw + (tx - ox)) as usize])
        };
        // A control at size 0 drops its own autoplacers, which then spend no
        // draws (`docs/noise/entity-generation-NOTES.md`, section 1). The
        // resources' autoplace names no control, so their groups always run.
        let groups = nauvis_groups(NauvisGroups {
            rocks: ctx.rock_controls.size > 0.0,
            trees: ctx.trees_size > 0.0,
            ores: true,
            enemies: ctx.enemy_controls.size > 0.0,
        });
        let chunks = nauvis_columns(cx, cy);
        let queues = queue_chunks(&sources, &at, &chunks, &groups);
        // The cliffs stand before each chunk's entities, so every entity
        // view places them; and the entities remove some, so the cliffs view
        // places every entity.
        let fields = NauvisCliffFields::new(&ctx.cliff_params());
        let queued = nauvis_cliffs(
            &fields,
            &ctx.cliff_controls,
            &ctx.cliff_settings,
            &at,
            &ResourceTiles::default(),
            (cx, cy),
            NauvisCliffRules::default(),
        );
        let (placed, cliffs) = place_chunks_with_cliffs(
            &queues,
            &chunks,
            &ctx.starting_positions,
            &queued,
            CliffApply::GAME,
        );
        Self {
            tiles,
            ox,
            oy,
            aw,
            placed,
            cliffs,
        }
    }

    /// Paint every standing cliff solid in its `map_color` over the tiles of
    /// its orientation's box AABB, from the fixed table
    /// (`StandingCliff::footprint`), clipped to the window.
    fn paint_cliffs(&self, req: &Request, out: &mut [u8]) {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        for c in &self.cliffs {
            let (fx0, fx1, fy0, fy1) = c.footprint();
            for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
                for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
                    let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
                    out[o..o + 3].copy_from_slice(&CLIFF_MAP_COLOR);
                }
            }
        }
    }

    /// The window's own tiles, read out of the corrected area.
    fn window_terrain(&self, req: &Request) -> NauvisTerrainGrid {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        let mut tiles = Vec::with_capacity((w * h) as usize);
        for ty in y0..y0 + h {
            let row = ((ty - self.oy) * self.aw + (x0 - self.ox)) as usize;
            tiles.extend_from_slice(&self.tiles[row..row + w as usize]);
        }
        NauvisTerrainGrid {
            x0: 0,
            y0: 0,
            width: w,
            tiles,
        }
    }

    /// Paint every placed entity `which` selects over its footprint, clipped
    /// to the window: a tree blends toward the chart's default tree colour,
    /// `{0.19, 0.39, 0.19, 0.40}` (trees have no `map_color`), at 102 / 256,
    /// once per tree, so overlapping trees compound, as Gleba's ten trees do;
    /// a resource paints its `map_color` solid over its collision box (an
    /// ore's tile, a crude-oil well's 3 by 3); a rock paints its `map_color`
    /// (129, 105, 78) solid; a spawner or worm,
    /// which has no `map_color`, paints the enemy colour the other Nauvis
    /// enemy overlay uses, [`ENEMY_MAP_COLOR`], solid. (The game's Gleba
    /// preview draws its nests at (255, 25, 25), the same `{1, 0.1, 0.1}`
    /// truncated where this one rounds; Nauvis keeps one colour at every zoom.)
    fn paint(&self, req: &Request, out: &mut [u8], which: fn(&NauvisPlaced) -> bool) {
        let (x0, y0) = (req.origin_x as i64, req.origin_y as i64);
        let (w, h) = (i64::from(req.width), i64::from(req.height));
        for e in self.placed.iter().filter(|e| which(e)) {
            let (fx0, fx1, fy0, fy1) = e.footprint();
            for ty in fy0.max(y0)..=fy1.min(y0 + h - 1) {
                for tx in fx0.max(x0)..=fx1.min(x0 + w - 1) {
                    let o = (((ty - y0) * w + (tx - x0)) * 4) as usize;
                    let px = &mut out[o..o + 3];
                    if e.is_tree() {
                        let a = 102;
                        for (p, c) in px.iter_mut().zip(TREE_MAP_COLOR) {
                            *p = (((256 - a) * i32::from(*p) + a * i32::from(c)) >> 8) as u8;
                        }
                    } else if e.is_enemy() {
                        px.copy_from_slice(&ENEMY_MAP_COLOR);
                    } else if e.is_resource() {
                        let c = STREAM_TO_CATALOG[e.proto - FIRST_RESOURCE];
                        px.copy_from_slice(&NAUVIS_RESOURCE_CATALOG[c].map_color);
                    } else {
                        px.copy_from_slice(&ROCK_MAP_COLOR);
                    }
                }
            }
        }
    }
}

/// Sweep the window and paint each pixel's winning tile, then the overlays.
fn render_nauvis(req: &Request, p: &NauvisParams, out: &mut [u8]) {
    // The elevation views share the planet code and nothing else: they paint a
    // sign test on one tree, with no tile argmax, no catalog and no overlay. So
    // they leave before the terrain sweep builds a catalog they would not read.
    if matches!(
        req.view,
        VIEW_ELEVATION_LAKES | VIEW_ELEVATION_NAUVIS | VIEW_ELEVATION_ISLAND
    ) {
        render_nauvis_elevation(req, p, out);
        return;
    }
    let ctx = nauvis_ctx(req.seed0, p);
    let stack = NauvisStack::new(&ctx);
    let catalog = NauvisTileCatalog::new(req.seed0);

    // At one tile per pixel on a whole-tile origin, the rocks, trees,
    // spawners and worms are the ones a REAL surface places (#16): the
    // per-chunk generator over the window's chunks and a ring, on the
    // corrected tiles of all of them, then the apply step. The window's
    // terrain is read out of the same corrected area.
    let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX / 2);
    let real = (req.tiles_per_pixel == 1.0
        && whole(req.origin_x)
        && whole(req.origin_y)
        && req.width > 0
        && req.height > 0
        && matches!(
            req.view,
            VIEW_TREES | VIEW_ROCKS | VIEW_ENEMIES | VIEW_RESOURCES | VIEW_CLIFFS | VIEW_ALL
        ))
    .then(|| NauvisRealSurface::new(req, &ctx, &stack, &catalog));

    // The terrain grid is the window, plus the old rock pass's sweep halo when
    // that pass runs: its pre-roll water test reads the terrain one pixel past
    // the window's edge (#566), so those tiles are resolved here too.
    let rocks = matches!(req.view, VIEW_ROCKS | VIEW_ALL);
    let terrain = match &real {
        Some(r) => r.window_terrain(req),
        None => NauvisTerrainGrid::new(
            req,
            &stack,
            &catalog,
            rocks.then_some(p.placement_sweep_box),
        ),
    };

    let mut offset = 0usize;
    for py in 0..req.height {
        for px in 0..req.width {
            let tile = terrain.at(i64::from(px), i64::from(py));
            let color = nauvis_tile_color(tile);
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }

    // The overlay passes - and for `all` that ORDER IS THE OUTPUT, not a detail.
    //
    // **Cliffs first, then everything else on top of them**, which is the game's
    // preview order: `computeEntities` draws the cliff list in one loop
    // (0x20ab1c0-0x20ab251) and then every other autoplaced entity over it
    // (Factorio 2.1.23, `pipeline/REVIEW.md` finding 1). Cliffs used to paint
    // LAST here - the TypeScript composite's own order, not the game's - so a
    // cliff covered the ore, rock or spawner mark it should sit under.
    //
    // **Graded by reading the code, not by a pixel count.** No committed preview
    // PNG shows entities (all four are terrain-only, #400), so nothing in the
    // gate moves on this change.
    //
    // It is a DRAWING order, so it has no real-save counterpart to keep behind
    // an option: a save has no composite. Inside the entity list the game's
    // order is queue order, earliest on top; this port keeps its own fixed layer
    // order for the rest: trees first, under everything (a forest reads as
    // cleared rather than as an obstacle), then resources, then the two
    // obstructions, rocks and spawners, over the top.
    //
    // **These `if`s were in a different order until the composite landed**
    // - resources sat after rocks and enemies - and nothing could tell, because
    // a single-overlay view triggers exactly one of them. `all` is the first
    // request that runs more than one, so it is the first thing that grades the
    // order at all. `paints resources under the obstructions` freezes it.
    //
    // **On a real surface the cliffs paint after the trees' blend** and
    // before the solid entities, as Gleba's do: a tree's footprint can share a
    // tile with a cliff's box AABB, and the cliff covers it.
    if matches!(req.view, VIEW_CLIFFS | VIEW_ALL) && real.is_none() {
        paint_nauvis_cliffs(req, p, &ctx, out);
    }
    if matches!(req.view, VIEW_TREES | VIEW_ALL) {
        match &real {
            Some(r) => r.paint(req, out, NauvisPlaced::is_tree),
            None => paint_nauvis_trees(req, &ctx, out),
        }
    }
    if let (true, Some(r)) = (matches!(req.view, VIEW_CLIFFS | VIEW_ALL), &real) {
        r.paint_cliffs(req, out);
    }
    if matches!(req.view, VIEW_RESOURCES | VIEW_ALL) {
        match &real {
            Some(r) => r.paint(req, out, NauvisPlaced::is_resource),
            None => paint_nauvis_resources(req, p, &ctx, &stack, &catalog, out),
        }
    }
    // An empty window has no terrain grid to read, so it paints no rocks.
    if matches!(req.view, VIEW_ROCKS | VIEW_ALL) && req.width > 0 && req.height > 0 {
        match &real {
            Some(r) => r.paint(req, out, NauvisPlaced::is_rock),
            None => paint_nauvis_rocks(req, p, &stack, &catalog, &ctx, &terrain, out),
        }
    }
    if matches!(req.view, VIEW_ENEMIES | VIEW_ALL) {
        match &real {
            Some(r) => r.paint(req, out, NauvisPlaced::is_enemy),
            None => paint_nauvis_enemies(req, p, &stack, &catalog, &ctx, out),
        }
    }
}

/// The elevation render: a sign test on one of the three elevation trees.
///
/// This is `renderElevation.ts`'s ten-line paint loop. Sweep the window,
/// evaluate the tree, and paint [`ELEVATION_WATER`] below zero and
/// [`ELEVATION_LAND`] at or above. There is no tile argmax, no catalog and no
/// overlay - which is why it is far cheaper than the terrain view despite
/// running the same elevation chain underneath.
///
/// **`starting_lake_positions` is always derived here, never sent.** `None`
/// tells the tree to compute the game's own positions from
/// `(seed0, starting_positions)`, which is what the TypeScript does when the
/// caller passes nothing. A caller-supplied list is a DIFFERENT answer rather
/// than a slower one, and the common prefix has no room for a variable-length
/// array in any case, so `runRenderRequest` keeps that case on the TypeScript
/// path. See the note on [`crate::abi::NauvisParams::starting_positions`].
fn render_nauvis_elevation(req: &Request, p: &NauvisParams, out: &mut [u8]) {
    // An empty list renders the default planet rather than dividing by a spawn
    // that is not there - the same rule `nauvis_ctx` applies, and the game's own
    // default is a single origin spawn.
    let starting_positions: Vec<NauvisPoint> = if p.starting_point_count() == 0 {
        vec![NauvisPoint { x: 0.0, y: 0.0 }]
    } else {
        p.starting_points()
            .iter()
            .map(|xy| NauvisPoint { x: xy[0], y: xy[1] })
            .collect()
    };

    // The tree is compiled ONCE, outside the pixel loops - the octave stacks and
    // basis tables are the expensive part, and the TypeScript compiles its
    // evaluator once for the same reason. Boxing it costs one indirect call per
    // pixel and keeps the sweep below written a single time.
    let eval_at: Box<dyn Fn(f64, f64) -> f64> = if req.view == VIEW_ELEVATION_NAUVIS {
        let tree = ElevationNauvis::new(&ElevationNauvisParams {
            water_level: p.water_level,
            segmentation_multiplier: p.segmentation_multiplier,
            starting_positions,
            starting_lake_positions: None,
            ..ElevationNauvisParams::defaults(req.seed0)
        });
        Box::new(move |x, y| tree.eval(x, y))
    } else {
        let base = ElevationLakesParams {
            water_level: p.water_level,
            segmentation_multiplier: p.segmentation_multiplier,
            starting_positions,
            starting_lake_positions: None,
            ..ElevationLakesParams::defaults(req.seed0)
        };
        // `to_island` applies the bias AND the segmentation divide itself, so
        // the raw control goes in here. Pre-dividing would apply it twice.
        let params = if req.view == VIEW_ELEVATION_ISLAND {
            base.to_island()
        } else {
            base
        };
        let tree = ElevationLakes::new(&params);
        Box::new(move |x, y| tree.eval(x, y))
    };

    let mut offset = 0usize;
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            let color = if eval_at(wx, wy) < 0.0 {
                ELEVATION_WATER
            } else {
                ELEVATION_LAND
            };
            out[offset] = color[0];
            out[offset + 1] = color[1];
            out[offset + 2] = color[2];
            out[offset + 3] = 255;
            offset += 4;
        }
    }
}

/// The two water colours the overlays refuse to paint over.
///
/// Derived from [`nauvis_tile_color`] rather than re-typed, so the predicate
/// cannot drift from the palette it is testing against. `renderResources.ts`
/// writes `WATER_TILE_COLORS` out by hand and every Nauvis overlay imports it
/// from there; taking it from the one function that owns the colours removes
/// that second copy on this side.
fn is_nauvis_water(r: u8, g: u8, b: u8) -> bool {
    let px = [r, g, b];
    px == nauvis_tile_color(NauvisTile::Deepwater) || px == nauvis_tile_color(NauvisTile::Water)
}

/// The separable footprint kernel for a 1.0-tile charted box.
///
/// A tree's charted box is one tile square with a uniform sub-tile offset, so it
/// paints its own pixel with probability 1, each edge neighbour with 0.5 and
/// each diagonal with 0.25 - which is this kernel applied on both axes. See
/// `renderTrees.ts`, whose header carries the disassembly reference.
const TREE_KERNEL_WEIGHT: [f64; 3] = [0.5, 1.0, 0.5];

/// Blend the tree overlay over an already-painted terrain buffer.
///
/// # Why a border buffer rather than a halo
///
/// Each pixel reads a 3x3 neighbourhood, but of the DENSITY FIELD rather than of
/// the image - so the border cells are a pure function of world position and a
/// tiled render reproduces an untiled one with no widened query box. That is why
/// Nauvis's ABI block still carries no boxes after this slice, and it is the one
/// overlay of the five for which that is true.
///
/// The buffer is `(width + 2) * (height + 2)` `f64`, sampled at exactly the
/// world coordinates the pixel loop uses, which also keeps the cost at one
/// density evaluation per pixel instead of nine.
///
/// # The blend is integer arithmetic, deliberately
///
/// `alpha` becomes an 8-bit byte, is fixed up from a 255-scale to a 256-scale,
/// and the channels are mixed with a shift. Reproducing the TypeScript's float
/// rounding instead would differ by a unit on some pixels, and tier 3 compares
/// bytes.
fn paint_nauvis_trees(req: &Request, ctx: &NauvisCtx, out: &mut [u8]) {
    let base = TreeBase::new(&ctx.tree_params());
    let fields = TreeFields::new(&base);

    let width = req.width as usize;
    let height = req.height as usize;
    let buf_w = width + 2;
    let buf_h = height + 2;
    let mut density = vec![0.0f64; buf_w * buf_h];
    for by in 0..buf_h {
        let wy = req.origin_y + (by as f64 - 1.0) * req.tiles_per_pixel;
        for bx in 0..buf_w {
            let wx = req.origin_x + (bx as f64 - 1.0) * req.tiles_per_pixel;
            density[by * buf_w + bx] = fields.density(wx, wy);
        }
    }

    for py in 0..height {
        for px in 0..width {
            let o = (py * width + px) * 4;
            if is_nauvis_water(out[o], out[o + 1], out[o + 2]) {
                continue;
            }

            // The game blends once per DRAWN TREE, so nine neighbours compound
            // rather than capping at one tree's alpha. The multiplication order
            // is the TypeScript's - dy outer, dx inner, `d * wx * wy` - because
            // f64 multiplication is not associative and tier 3 compares bytes.
            let mut miss = 1.0f64;
            for (dy, wy) in TREE_KERNEL_WEIGHT.iter().enumerate() {
                let by = py + dy;
                for (dx, wx) in TREE_KERNEL_WEIGHT.iter().enumerate() {
                    let bx = px + dx;
                    let p = density[by * buf_w + bx] * wx * wy;
                    miss *= 1.0 - TREE_MAX_ALPHA * p;
                }
            }
            let alpha = 1.0 - miss;
            if alpha <= 0.0 {
                continue;
            }

            // `alpha` is in (0, 1] here, so JavaScript's round-half-up and
            // Rust's round-half-away-from-zero agree; `js_round` is used anyway
            // so the rule is the same one every other pass in this file states.
            let a = js_round(alpha * 255.0) as i32;
            let a = a + (a >> 7);
            for c in 0..3usize {
                let mixed = (256 - a) * i32::from(out[o + c]) + a * i32::from(TREE_MAP_COLOR[c]);
                out[o + c] = (mixed >> 8) as u8;
            }
            out[o + 3] = 255;
        }
    }
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The pixel range a world box covers in this request's grid, as the
/// TypeScript's renderers compute it.
///
/// The result may extend OUTSIDE `0..width` / `0..height`, and that is the
/// point: a mark centred just beyond the tile still paints the part of itself
/// that falls inside. [`paint_mark`] clips, so a wider sweep can never paint
/// outside the tile's own bounds.
fn sweep_pixel_range(req: &Request, world_box: [f64; 4]) -> (i64, i64, i64, i64) {
    let [x0, y0, x1, y1] = world_box;
    #[allow(clippy::cast_possible_truncation)]
    let to_px = |v: f64, origin: f64| js_round((v - origin) / req.tiles_per_pixel) as i64;
    (
        to_px(x0, req.origin_x),
        to_px(x1, req.origin_x),
        to_px(y0, req.origin_y),
        to_px(y1, req.origin_y),
    )
}

/// Paint a `(2r+1)x(2r+1)` mark centred on one pixel, clipped to the grid.
///
/// The counterpart of `paintMark` in `src/noise/preview/renderCliffs.ts`.
/// Cliffs do NOT use it - their block is the EVEN 4 wide and anchored on the
/// cell's own footprint, which no radius can express, so they keep their own
/// painter.
fn paint_mark(out: &mut [u8], width: i64, height: i64, px: i64, py: i64, color: [u8; 3], r: i64) {
    // Never-skip is the whole difference from `paint_mark_skipping`. Vulcanus
    // excludes lava at PLACEMENT time, so its three call sites have nothing to
    // test while painting.
    paint_mark_skipping(out, (width, height), px, py, color, r, |_, _, _| false);
}

/// [`paint_mark`], but skipping any pixel the predicate rejects.
///
/// Nauvis's overlays exclude water at PAINT time - `renderRocks.ts` passes
/// `isWater` to `paintMark` as its `skipPixel` - so a mark centred inland stops
/// at the coastline rather than spilling onto the sea. Vulcanus has nothing to
/// skip, because it excludes lava at PLACEMENT time instead, which is why
/// `paint_mark` keeps its shorter signature and its three call sites there are
/// unchanged.
fn paint_mark_skipping(
    out: &mut [u8],
    dims: (i64, i64),
    px: i64,
    py: i64,
    color: [u8; 3],
    r: i64,
    skip: impl Fn(u8, u8, u8) -> bool,
) {
    let (width, height) = dims;
    for dy in -r..=r {
        let y = py + dy;
        if y < 0 || y >= height {
            continue;
        }
        for dx in -r..=r {
            let x = px + dx;
            if x < 0 || x >= width {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let o = ((y * width + x) * 4) as usize;
            if skip(out[o], out[o + 1], out[o + 2]) {
                continue;
            }
            out[o] = color[0];
            out[o + 1] = color[1];
            out[o + 2] = color[2];
            out[o + 3] = 255;
        }
    }
}

/// Composite the Nauvis rock overlay over terrain that is already painted.
///
/// Rolls rather than thresholds, like the Vulcanus pass below: it draws the
/// placement set's per-tile `U` and places where `U < rock_density(x, y)` AND
/// the water restriction and collision gates pass.
///
/// Two things Vulcanus's pass does not have. The water gate is real here, and
/// it appears TWICE for different reasons - once before the roll, and once
/// inside the mark, where it keeps a 3x3 from spilling onto the sea.
///
/// The pre-roll test reads the rendered TERRAIN at the rock's own pixel
/// (`terrain`), not the painted buffer. At one tile per pixel that is the
/// tile-corrected tile, so it also refuses a rock on land that correction
/// turned to water beside deepwater, which the raw-argmax `tile_allowed` in
/// the placement set cannot see. It used to read the painted buffer at a
/// wrapped offset, reproducing `renderRocks.ts` byte for byte, and that made a
/// seam rock depend on the worker tile's width (#566);
/// [`NauvisTerrainGrid`] has the story. Reading terrain rather than the buffer
/// also keeps an earlier overlay out of the answer: in the `all` view crude
/// oil paints first and its mark may spill onto water, which used to turn
/// those water pixels into "not water" here.
///
/// The 3x3 mark can straddle a tile seam, hence the halo-widened
/// `placement_sweep_box` rather than the request's own pixel box.
fn paint_nauvis_rocks(
    req: &Request,
    p: &NauvisParams,
    stack: &NauvisStack,
    catalog: &NauvisTileCatalog,
    ctx: &NauvisCtx,
    terrain: &NauvisTerrainGrid,
    out: &mut [u8],
) {
    let fields = NauvisRockFields::new(&ctx.rock_params());
    let placement = NauvisRockPlacement::new(&fields, stack, catalog);
    let set = placement.placement_set();

    let width = i64::from(req.width);
    let height = i64::from(req.height);
    let (px0, px1, py0, py1) = sweep_pixel_range(req, p.placement_sweep_box);
    for py in py0..py1 {
        let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
        for px in px0..px1 {
            if terrain.water(px, py) {
                continue;
            }
            let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
            if !set.placed(wx, wy) {
                continue;
            }
            paint_mark_skipping(
                out,
                (width, height),
                px,
                py,
                ROCK_MAP_COLOR,
                NAUVIS_ROCK_MARK_RADIUS_PX,
                is_nauvis_water,
            );
        }
    }
}

/// [`paint_mark`], recording which pixels it painted into `mark`.
///
/// Only crude oil needs this. Its 3x3 mark has to survive the thresholded pass
/// that runs over the top, but only against the resources oil OUTRANKS - so
/// pass 2 needs to know which pixels pass 1 wrote.
///
/// **It does NOT skip water**, and that is the TypeScript's behaviour rather
/// than an oversight: oil cannot PLACE on a water tile (`tile_allowed` refuses
/// it), but a mark centred on the shore may spill onto one. `renderResources.ts`
/// passes `undefined` as the skip predicate here where the rock and enemy
/// passes pass `isWater`.
fn paint_mark_recording(
    out: &mut [u8],
    dims: (i64, i64),
    px: i64,
    py: i64,
    color: [u8; 3],
    r: i64,
    mark: &mut [u8],
) {
    let (width, height) = dims;
    for dy in -r..=r {
        let y = py + dy;
        if y < 0 || y >= height {
            continue;
        }
        for dx in -r..=r {
            let x = px + dx;
            if x < 0 || x >= width {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let idx = (y * width + x) as usize;
            let o = idx * 4;
            out[o] = color[0];
            out[o + 1] = color[1];
            out[o + 2] = color[2];
            out[o + 3] = 255;
            mark[idx] = 1;
        }
    }
}

/// Composite the Nauvis resource overlay over terrain that is already painted.
///
/// # Two passes, and the order is the game's arbitration
///
/// Crude oil rolls and paints FIRST, as a 3x3 mark; the five thresholded
/// resources paint over the top, one pixel each. That looks backwards until you
/// read it as arbitration: the game picks the highest-probability entity per
/// tile, and a solid ore saturates far above oil, so a solid must win a shared
/// pixel. Overwriting reproduces that without a colour test.
///
/// The `oil_mark` is what keeps the exception: a resource that oil OUTRANKS -
/// uranium alone today - must not overwrite it. That set is computed once per
/// render from `compare_priority` rather than per pixel.
///
/// # The oil buffer is allocated lazily
///
/// Ore is sparse and oil is the sparsest of the six: of ten windows swept while
/// choosing this layer's test coverage, exactly ONE contained any. A window
/// with no oil should not pay for a `width * height` buffer, so it is allocated
/// on the first hit - which is what the TypeScript's `oilMark ??=` does.
fn paint_nauvis_resources(
    req: &Request,
    p: &NauvisParams,
    map: &NauvisCtx,
    stack: &NauvisStack,
    catalog: &NauvisTileCatalog,
    out: &mut [u8],
) {
    let width = i64::from(req.width);
    let height = i64::from(req.height);

    let mut controls: BTreeMap<String, ResourceControlLevers> = BTreeMap::new();
    for (i, entry) in NAUVIS_RESOURCE_CATALOG.iter().enumerate() {
        let [frequency, size, richness] = p.resource_levers(i);
        controls.insert(
            entry.control_name.to_string(),
            ResourceControlLevers {
                frequency,
                size,
                richness,
            },
        );
    }

    let mut ctx = ResourceResolverCtx::defaults(req.seed0);
    ctx.controls = controls.clone();
    ctx.segmentation_multiplier = p.segmentation_multiplier;
    // The request's water level. Every Nauvis pass reads it now: the terrain
    // view stopped ignoring it in #320 (issue #326), so resources, cliffs and
    // terrain all see the same value.
    ctx.water_level = p.water_level;
    ctx.starting_positions.clone_from(&map.starting_positions);
    ctx.starting_lake_positions = None;
    ctx.elevation = map.overrides.elevation;
    let resolver = ResourceResolver::new(&ctx);

    // Pass 1: crude oil.
    let oil = crude_oil();
    let oil_levers = controls
        .get(oil.control_name)
        .copied()
        .unwrap_or_else(ResourceControlLevers::defaults);
    let mut oil_mark: Option<Vec<u8>> = None;
    if oil_levers.size > 0.0 {
        let placement = NauvisOilPlacement::new(
            req.seed0,
            oil_levers,
            p.segmentation_multiplier,
            map.starting_positions.clone(),
            stack,
            catalog,
        );
        let set = placement.placement_set();
        let (px0, px1, py0, py1) = sweep_pixel_range(req, p.placement_sweep_box);
        for py in py0..py1 {
            let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
            for px in px0..px1 {
                let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
                if !set.placed(wx, wy) {
                    continue;
                }
                let mark = oil_mark.get_or_insert_with(|| vec![0u8; (width * height) as usize]);
                paint_mark_recording(
                    out,
                    (width, height),
                    px,
                    py,
                    oil.map_color,
                    PLACEMENT_MARK_RADIUS_PX,
                    mark,
                );
            }
        }
    }

    // The catalog entries a painted oil mark survives: the ones oil is drawn in
    // preference to. Uranium alone today. Six comparisons once, not per pixel.
    let oil_outranks: Vec<&'static str> = NAUVIS_RESOURCE_CATALOG
        .iter()
        .filter(|entry| compare_priority(oil, entry) == Ordering::Less)
        .map(|entry| entry.name)
        .collect();

    // Pass 2: the thresholded resources, over the top. This sweeps the
    // request's OWN pixel box - each paints a single pixel, so nothing
    // straddles a seam and the halo is oil's alone.
    for py in 0..height {
        let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
        for px in 0..width {
            #[allow(clippy::cast_sign_loss)]
            let idx = (py * width + px) as usize;
            let o = idx * 4;
            if is_nauvis_water(out[o], out[o + 1], out[o + 2]) {
                continue;
            }
            let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
            let Some(winner) = resolver.resolve(wx, wy) else {
                continue;
            };
            if oil_mark.as_ref().is_some_and(|m| m[idx] == 1) && oil_outranks.contains(&winner.name)
            {
                continue;
            }
            out[o] = winner.map_color[0];
            out[o + 1] = winner.map_color[1];
            out[o + 2] = winner.map_color[2];
            out[o + 3] = 255;
        }
    }
}

/// Composite the Nauvis cliff overlay over terrain that is already painted.
///
/// # It builds its own elevation, and that is the point
///
/// The render's shared `NauvisStack` takes the request's `water_level` (since
/// #320, which closed issue #326: the terrain view used to resolve every tile
/// at 0). The cliff layer still builds its own `cliff_elevation_nauvis`, because
/// the cliff fields need an elevation WITHOUT the cliff term, so this pass
/// builds `NauvisCliffFields` from `p.water_level` instead of borrowing the
/// stack. Both read the same request value; nothing is pinned or ignored.
///
/// # The mark is an even-sided block, not a radius
///
/// It spans `px - CLIFF_MARK_BACK_PX ..= px + CLIFF_MARK_SIZE_PX -
/// CLIFF_MARK_BACK_PX - 1`, i.e. 2 back and 1 forward, anchored on the cell's
/// own 4-tile footprint rather than centred on it. No radius can express that,
/// which is why this does not go through `paint_mark_skipping` - but it DOES
/// need that function's water skip, so the loop is written out with the test
/// inline.
///
/// # `floor`, not `js_round`
///
/// A cell's centre is converted with `floor`, matching `paintCliffCells`. The
/// two roll overlays use `js_round` on their SWEEP BOX instead. Different
/// quantisations for different jobs, and mixing them shifts cliffs by a pixel.
fn paint_nauvis_cliffs(req: &Request, p: &NauvisParams, ctx: &NauvisCtx, out: &mut [u8]) {
    let params = ctx.cliff_params();
    // `cliff_params` leaves the lake positions `None`, which derives the game's
    // own from the seed and the spawn,
    // which is what the TypeScript does when the caller passes nothing - and
    // `runRenderRequest` refuses the engine for a caller that passes some.
    let fields = NauvisCliffFields::new(&params);

    let placement = CliffPlacement::new(
        &fields,
        CliffBands {
            elevation0: p.cliff_elevation_0,
            interval: modified_elevation_interval(p.cliff_elevation_interval, p.cliff_frequency),
            // Nauvis sets `cliff_smoothing` to 0 explicitly. Vulcanus sets
            // nothing and takes the prototype default of 1; using Nauvis's
            // value there cost 57-69% recall (#18), so this is not a shared
            // constant even though both planets name it.
            smoothing: 0.0,
            disabled: p.cliff_continuity == 0.0 || p.cliff_richness == 0.0,
            ..CliffBands::default()
        },
    );

    let [x0, y0, x1, y1] = p.cell_query_box;
    let width = i64::from(req.width);
    let height = i64::from(req.height);
    let lo = CLIFF_MARK_BACK_PX;
    let hi = CLIFF_MARK_SIZE_PX - CLIFF_MARK_BACK_PX - 1;

    for cell in placement.placed_cells(x0, y0, x1, y1) {
        let cx = ((cell.x - req.origin_x) / req.tiles_per_pixel).floor() as i64;
        let cy = ((cell.y - req.origin_y) / req.tiles_per_pixel).floor() as i64;
        for dy in -lo..=hi {
            let y = cy + dy;
            if y < 0 || y >= height {
                continue;
            }
            for dx in -lo..=hi {
                let x = cx + dx;
                if x < 0 || x >= width {
                    continue;
                }
                #[allow(clippy::cast_sign_loss)]
                let o = ((y * width + x) * 4) as usize;
                // Nauvis excludes water at PAINT time, unlike Vulcanus which
                // excludes lava at placement time. A block straddling a
                // coastline stops there rather than spilling onto the sea.
                if is_nauvis_water(out[o], out[o + 1], out[o + 2]) {
                    continue;
                }
                out[o] = CLIFF_MAP_COLOR[0];
                out[o + 1] = CLIFF_MAP_COLOR[1];
                out[o + 2] = CLIFF_MAP_COLOR[2];
                out[o + 3] = 255;
            }
        }
    }
}

/// Composite the Nauvis enemy-base overlay over terrain that is already painted.
///
/// Simpler than the rock pass in one way: there is no pre-roll water skip, so
/// it needs no terrain past the window. The water test happens only inside the
/// mark, where it stops a 3x3 from spilling onto the sea and reads only the
/// window's own pixels, and inside `tile_allowed`, which is a pure function of
/// world position.
///
/// The mark is the same symmetric 3x3 the rocks paint, which is why this reads
/// the same `placement_sweep_box` rather than needing one of its own.
fn paint_nauvis_enemies(
    req: &Request,
    p: &NauvisParams,
    stack: &NauvisStack,
    catalog: &NauvisTileCatalog,
    ctx: &NauvisCtx,
    out: &mut [u8],
) {
    let mut params = EnemyFieldParams::defaults(req.seed0);
    params.controls = ctx.enemy_controls;
    params.starting_area_radius = ctx.starting_area_radius;
    params
        .starting_positions
        .clone_from(&ctx.starting_positions);
    let field = EnemyBaseField::new(&params);
    let placement = NauvisEnemyPlacement::new(&field, stack, catalog);
    let set = placement.placement_set();

    let width = i64::from(req.width);
    let height = i64::from(req.height);
    let (px0, px1, py0, py1) = sweep_pixel_range(req, p.placement_sweep_box);
    for py in py0..py1 {
        let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
        for px in px0..px1 {
            let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
            if !set.placed(wx, wy) {
                continue;
            }
            paint_mark_skipping(
                out,
                (width, height),
                px,
                py,
                ENEMY_MAP_COLOR,
                PLACEMENT_MARK_RADIUS_PX,
                is_nauvis_water,
            );
        }
    }
}

/// Composite the Vulcanus rock overlay over terrain that is already painted.
///
/// Rolls rather than thresholds: it draws the placement set's per-tile `U` and
/// places where `U < density(x, y)` AND the tile-restriction and collision
/// gates pass. Positions are not tile-exact - there is no cross-overlay
/// arbitration against other autoplacers and no jitter draw within the tile -
/// but density is the property under test, and this is a faithful roll against
/// it rather than a threshold on it.
///
/// Two differences from the Nauvis renderer, neither of which needs a branch
/// here: Vulcanus has no water tile to exclude, and it deliberately omits the
/// `rocks` autoplace control, so there is no frequency or size to thread.
///
/// The 3x3 mark can straddle a tile seam, which is why the sweep runs over the
/// halo-widened `placement_sweep_box` rather than the request's own pixel box.
fn paint_vulcanus_rocks(
    req: &Request,
    p: &VulcanusParams,
    stack: &VulcanusStack<'_>,
    out: &mut [u8],
) {
    let fields = VulcanusRockFields::new(stack, req.seed0);
    let placement = VulcanusRockPlacement::new(&fields);
    let set = placement.placement_set();

    let (px0, px1, py0, py1) = sweep_pixel_range(req, p.placement_sweep_box);
    let width = i64::from(req.width);
    let height = i64::from(req.height);
    for py in py0..py1 {
        #[allow(clippy::cast_precision_loss)]
        let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
        for px in px0..px1 {
            #[allow(clippy::cast_precision_loss)]
            let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
            if !set.placed(wx, wy) {
                continue;
            }
            paint_mark(
                out,
                width,
                height,
                px,
                py,
                ROCK_MAP_COLOR,
                VULCANUS_ROCK_MARK_RADIUS_PX,
            );
        }
    }
}

/// Composite the Vulcanus ore overlay over terrain that is already painted.
///
/// **Two placement modes, because Vulcanus has two kinds of resource**, and the
/// catalog's `placement` picks per entry:
///
/// - The three solid ores THRESHOLD. Their probability is
///   `(size > 0) * 1000 * ((1 + region) * rp - 1)`, which is
///   `(size > 0) * 1000 * region` once `random_penalty` goes to 1, and it
///   saturates to ~1 inside a patch and 0 outside - so `probability >= 0.5` is
///   the patch boundary.
/// - The sulfuric-acid geyser ROLLS. Its probability peaks below 0.09 anywhere
///   on the map, so no threshold on it yields a footprint.
///
/// **Paint order: geyser marks first, then the three thresholded ores over the
/// top.** The game arbitrates a tile among competing autoplacers by maximum
/// probability, and calcite saturates to ~1 against the geyser's <0.09, so a
/// solid ore must win a shared pixel. Painting the ores last reproduces that
/// without a colour test: any geyser pixel an ore also claims is simply
/// overwritten. It also keeps the ore pass a per-pixel pure function of world
/// position.
///
/// **No water exclusion**, unlike the Nauvis renderer: Vulcanus has no water
/// tile, and ore exclusion is expressed through the biome favorabilities rather
/// than a tile test. The geyser's roll does carry a lava gate, which is a
/// different mechanism - a collision mask, not a favorability.
fn paint_vulcanus_resources(
    req: &Request,
    p: &VulcanusParams,
    ctx: &EvalCtx,
    stack: &VulcanusStack<'_>,
    out: &mut [u8],
) {
    let controls = &ctx.vulcanus_resource_controls;
    let active: Vec<VulcanusResource> = VULCANUS_RESOURCE_CATALOG
        .into_iter()
        .filter(|r| r.enabled(controls))
        .collect();
    if active.is_empty() {
        return;
    }
    let width = i64::from(req.width);
    let height = i64::from(req.height);

    // Pass 1: the rolled entries, painted as 3x3 marks. Unlike rocks - where a
    // block would merge scattered rocks into a blob - a geyser is a 2.8 x 2.8
    // entity placed roughly once per 3000 tiles, so a single pixel disappears.
    for entry in active
        .iter()
        .filter(|r| r.placement() == VulcanusResourcePlacement::Roll)
    {
        let geyser = VulcanusGeyserPlacement::new(stack, controls);
        let set = geyser.placement_set();
        let (px0, px1, py0, py1) = sweep_pixel_range(req, p.placement_sweep_box);
        for py in py0..py1 {
            #[allow(clippy::cast_precision_loss)]
            let wy = req.origin_y + py as f64 * req.tiles_per_pixel;
            for px in px0..px1 {
                #[allow(clippy::cast_precision_loss)]
                let wx = req.origin_x + px as f64 * req.tiles_per_pixel;
                if !set.placed(wx, wy) {
                    continue;
                }
                paint_mark(
                    out,
                    width,
                    height,
                    px,
                    py,
                    entry.map_color(),
                    PLACEMENT_MARK_RADIUS_PX,
                );
            }
        }
    }

    // Pass 2: the thresholded ores, over the top. They paint one pixel each and
    // sweep the request's own box rather than the halo, because there is no
    // mark to straddle a seam. First in catalog order wins a pixel.
    let thresholded: Vec<VulcanusResource> = active
        .into_iter()
        .filter(|r| r.placement() == VulcanusResourcePlacement::Threshold)
        .collect();
    if thresholded.is_empty() {
        return;
    }
    // The solid ores' `random_penalty_between(0.9, 1, 1)`, one draw per tile
    // from the tile's chunk batch and shared by all three, so the overlay
    // paints the tiles the game put an entity on rather than every tile one
    // could stand on.
    let roll = VulcanusOreRoll::new();
    for py in 0..req.height {
        let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
        for px in 0..req.width {
            let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
            // One evaluation for all three ores rather than one per ore, and
            // through the `ore_regions` projection rather than the whole
            // resource layer: the full layer also evaluates the sulfur cones,
            // the sulfur spots, the patch noise and four favorabilities, none
            // of which a solid ore reads. The projection agrees with the full
            // layer on raw bits (its twin test in `vulcanus_resources.rs`),
            // and it halves this pass.
            //
            // Both the field and the roll are read at the pixel's TILE, as
            // `VulcanusOreFootprint::occupies` reads them. At a fractional
            // origin or below one tile a pixel, a raw-coordinate region would
            // pair one tile's `rp` with a point elsewhere in it, which is not
            // the graded footprint.
            let (tx, ty) = (wx.floor(), wy.floor());
            let regions = stack.ore_regions(tx, ty);
            let penalty = roll.penalty_at(tx, ty);
            for entry in &thresholded {
                // Every thresholded entry is a solid ore, so this always has
                // a region; the `else` is the geyser, which rolls instead.
                let Some(region) = entry.ore_region(&regions) else {
                    continue;
                };
                if ore_probability(region, penalty) < RESOURCE_PROBABILITY_THRESHOLD {
                    continue;
                }
                let color = entry.map_color();
                let o = ((py * req.width + px) * 4) as usize;
                out[o] = color[0];
                out[o + 1] = color[1];
                out[o + 2] = color[2];
                out[o + 3] = 255;
                break; // first in catalog order wins
            }
        }
    }
}

/// Composite the Vulcanus cliff footprint over terrain that is already painted.
///
/// The whole field DAG is shared with the terrain pass above - the tile resolver
/// the lava rejection asks and the resource regions the ore rejection asks are
/// the SAME `VulcanusStack` the argmax just used. Building a private one here
/// would duplicate the entire chain, which is the mistake the TypeScript's
/// `sharedStack` plumbing exists to avoid.
///
/// Two rejections run, and both act on the CROSSING rather than as a
/// post-filter: a rejected cell's four edge registers are zeroed, so a surviving
/// neighbour loses the shared one and changes orientation. The post-filter
/// reading predicts 1,662 cases of a survivor keeping such an edge and the game
/// shows 0.
///
/// **Lava exclusion happens at PLACEMENT, not at paint time.** The Nauvis
/// renderer skips water-coloured pixels as it paints; here the cells never
/// exist, because `tryToAddCliff` runs a real collision test and drops the
/// entity. A paint-time skip would leave the cell in the placement and every
/// spec that scores against `find_entities_filtered` would still count it.
fn paint_vulcanus_cliffs(
    req: &Request,
    p: &VulcanusParams,
    ctx: &EvalCtx,
    stack: &VulcanusStack<'_>,
    out: &mut [u8],
) {
    let fields = VulcanusCliffFields::new(stack, req.seed0);
    let lava = VulcanusLavaTiles::new(stack);
    let ore = VulcanusOreRejection::new(stack, &ctx.vulcanus_resource_controls);
    let placement = CliffPlacement::new(
        &fields,
        CliffBands {
            elevation0: VULCANUS_CLIFF_ELEVATION_0,
            interval: VULCANUS_CLIFF_ELEVATION_INTERVAL,
            smoothing: VULCANUS_CLIFF_SMOOTHING,
            reject_at_crossing_stage: true,
            ..CliffBands::default()
        },
    )
    .with_tile_collision(&lava)
    .with_cell_rejection(&ore);

    let [x0, y0, x1, y1] = p.cell_query_box;
    let width = req.width as i64;
    let height = req.height as i64;
    let lo = CLIFF_MARK_BACK_PX;
    let hi = CLIFF_MARK_SIZE_PX - CLIFF_MARK_BACK_PX - 1;

    for cell in placement.placed_cells(x0, y0, x1, y1) {
        let cx = ((cell.x - req.origin_x) / req.tiles_per_pixel).floor() as i64;
        let cy = ((cell.y - req.origin_y) / req.tiles_per_pixel).floor() as i64;
        for dy in -lo..=hi {
            let y = cy + dy;
            if y < 0 || y >= height {
                continue;
            }
            for dx in -lo..=hi {
                let x = cx + dx;
                if x < 0 || x >= width {
                    continue;
                }
                let o = ((y * width + x) * 4) as usize;
                out[o] = CLIFF_MAP_COLOR[0];
                out[o + 1] = CLIFF_MAP_COLOR[1];
                out[o + 2] = CLIFF_MAP_COLOR[2];
                out[o + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_water_early_out_picks_the_same_tile_as_the_full_argmax() {
        // The early-out skips 19 land `noise_layer_noise` evaluations wherever
        // water is winning by enough. It is an optimisation with a proof behind
        // it, and this is the proof's empirical half: over a grid that spans
        // deep water, coast and inland, the shortcut and the full argmax must
        // agree at every position.
        //
        // **The grid has to contain water, or this asserts nothing.** That is
        // the failure mode a `for` loop over land would hide, so the counts are
        // frozen: an early-out that never fires proves nothing about the
        // early-out.
        let ctx = NauvisCtx::defaults(123_456);
        let stack = NauvisStack::new(&ctx);
        let catalog = NauvisTileCatalog::new(ctx.seed0);

        let mut took_shortcut = 0usize;
        let mut total = 0usize;
        let mut deep = 0usize;
        for i in 0..90 {
            for j in 0..90 {
                let x = f64::from(i) * 37.0 - 1600.0;
                let y = f64::from(j) * 37.0 - 1600.0;
                total += 1;

                let elevation = stack.elevation_nauvis.eval(x, y);
                let full = catalog.resolve(&NauvisTileFields {
                    x,
                    y,
                    elevation,
                    aux: stack.aux.eval(x, y),
                    moisture: stack.moisture.eval(x, y),
                    grid: false,
                });
                let shortcut =
                    fmw_noise::tiles::nauvis_resolve::nauvis_tile_at(&stack, &catalog, x, y);
                assert_eq!(shortcut, full, "early-out disagrees at ({x}, {y})");

                if water_base(elevation, 0.0, 100.0) >= WATER_EARLY_OUT_THRESHOLD {
                    took_shortcut += 1;
                    if full == NauvisTile::Deepwater {
                        deep += 1;
                    }
                }
            }
        }
        assert_eq!(total, 8100, "the sweep changed shape");
        // Anti-vacuity, frozen: the early-out has to actually fire, and it has
        // to produce BOTH water tiles - a grid that only ever reached deepwater
        // would leave the `>=` tie-break untested.
        assert_eq!(took_shortcut, 1631, "positions taking the shortcut");
        assert_eq!(deep, 1310, "of those, deepwater");
        assert!(
            took_shortcut - deep > 0,
            "the shortcut never picked plain water, so its tie-break is untested"
        );
    }
    use crate::abi::{
        ABI_VERSION, COMMON_BYTES, FULGORA_PARAMS_BYTES, MAGIC, NAUVIS_PARAMS_BYTES,
        NAUVIS_STARTING_AREA_RADIUS_OFFSET, VULCANUS_BEARINGS, VULCANUS_PARAMS_BYTES,
    };
    // Both moved to `fmw_noise::tiles::nauvis_resolve` with the resolver; the
    // early-out equivalence test below is the only remaining caller in this
    // crate, so they are imported here rather than at file scope.
    use fmw_noise::tiles::helpers::water_base;
    use fmw_noise::tiles::nauvis_catalog::NauvisTileFields;
    use fmw_noise::tiles::nauvis_resolve::WATER_EARLY_OUT_THRESHOLD;

    /// A common prefix for `planet`, sized for that planet's block.
    fn prefix(planet: u32, params_bytes: usize, width: u32, height: u32, seed0: u32) -> Vec<u8> {
        let mut b = vec![0u8; COMMON_BYTES + params_bytes];
        b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        b[4..8].copy_from_slice(&ABI_VERSION.to_le_bytes());
        b[8..12].copy_from_slice(&planet.to_le_bytes());
        b[16..20].copy_from_slice(&seed0.to_le_bytes());
        b[20..24].copy_from_slice(&width.to_le_bytes());
        b[24..28].copy_from_slice(&height.to_le_bytes());
        b[28..32].copy_from_slice(&(params_bytes as u32).to_le_bytes());
        b[32..40].copy_from_slice(&(-256.0f64).to_le_bytes());
        b[40..48].copy_from_slice(&(-256.0f64).to_le_bytes());
        b[48..56].copy_from_slice(&8.0f64.to_le_bytes());
        b
    }

    fn request(width: u32, height: u32) -> Vec<u8> {
        let mut b = prefix(
            PLANET_FULGORA,
            FULGORA_PARAMS_BYTES,
            width,
            height,
            2_967_702_466,
        );
        let p = COMMON_BYTES;
        b[p..p + 8].copy_from_slice(&1.0f64.to_le_bytes());
        b[p + 8..p + 16].copy_from_slice(&1.0f64.to_le_bytes());
        b
    }

    /// A Vulcanus terrain request at the real surface seed for map seed 123456,
    /// with the ten bearings computed on the host the way a tier-1 test does.
    ///
    /// The trig is the Rust copy of the game's polynomial here rather than
    /// V8's copy, which is fine for a shape test - the point of sending it as
    /// values is that the SHIPPED path uses V8's, and tier 3 is where that is
    /// checked against the TypeScript.
    fn vulcanus_request(width: u32, height: u32) -> Vec<u8> {
        let mut b = prefix(
            PLANET_VULCANUS,
            VULCANUS_PARAMS_BYTES,
            width,
            height,
            1_249_936_247,
        );
        b[12..16].copy_from_slice(&VIEW_TERRAIN.to_le_bytes());
        // Neutral sliders: frequency and size are 1, temperature bias 0.
        for at in [0, 8, 24, 32, 40, 48, 56, 64, 72, 80].map(|o| COMMON_BYTES + o) {
            b[at..at + 8].copy_from_slice(&1.0f64.to_le_bytes());
        }
        let ctx = EvalCtx::new(1_249_936_247);
        let spawn = fmw_noise::expressions::vulcanus_spawn::VulcanusSpawn::with_host_trig(&ctx);
        let dir = spawn.starting_direction;
        let narrowed =
            |base: f64, offset: f64| f64::from((base + f64::from((offset * dir) as f32)) as f32);
        let angles = [
            spawn.ashlands_angle,
            spawn.mountains_angle,
            spawn.basalts_angle,
            spawn.mountains_angle,
            narrowed(spawn.mountains_angle, 180.0),
            narrowed(spawn.basalts_angle, -10.0),
            narrowed(spawn.ashlands_angle, 15.0),
            narrowed(spawn.mountains_angle, -20.0),
            narrowed(spawn.mountains_angle, 10.0),
            narrowed(spawn.mountains_angle, 30.0),
        ];
        assert_eq!(angles.len(), VULCANUS_BEARINGS);
        for (i, a) in angles.into_iter().enumerate() {
            let t = AngleTrig::from_degrees(a);
            let at = COMMON_BYTES + 88 + i * 16;
            b[at..at + 8].copy_from_slice(&t.sin.to_le_bytes());
            b[at + 8..at + 16].copy_from_slice(&t.cos.to_le_bytes());
        }
        b
    }

    /// The deep colour truncates. Written out because it is the reading that a
    /// `round` would silently undo, and it was worth 91% of a whole-image
    /// comparison when it was wrong.
    #[test]
    fn the_deep_colour_truncates_rather_than_rounding() {
        assert_eq!(DEEP, [56, 35, 40]);
        // GREEN is `31 * 1.15` = 35.65, and it is the only channel that can
        // tell truncation from rounding: it rounds to 36 under every rounding
        // rule and the game shows 35. Red (56.35) and blue (40.25) floor and
        // round identically, so neither discriminates.
        assert_eq!((31.0f64 * 1.15).round() as u8, 36);
        assert_eq!((31.0f64 * 1.15) as u8, 35);
        assert_eq!((49.0f64 * 1.15).round() as u8, (49.0f64 * 1.15) as u8);
        assert_eq!((35.0f64 * 1.15).round() as u8, (35.0f64 * 1.15) as u8);
    }

    #[test]
    fn fills_every_pixel_with_an_opaque_known_colour() {
        let mut out = vec![0u8; 32 * 16 * 4];
        assert_eq!(render(&request(32, 16), &mut out), Status::Ok);
        let mut seen = [0usize; 3];
        for px in out.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "alpha must be opaque");
            match [px[0], px[1], px[2]] {
                LAND => seen[0] += 1,
                SHALLOW => seen[1] += 1,
                DEEP => seen[2] += 1,
                other => panic!("unexpected colour {other:?}"),
            }
        }
        // Non-vacuity: this window really does contain all three, so a renderer
        // that painted one colour everywhere would fail here rather than pass.
        assert!(seen.iter().all(|c| *c > 0), "colour counts {seen:?}");
    }

    /// Row-major, and the row stride is `width`. A transposed loop produces the
    /// same colour histogram, so only a positional check sees it.
    #[test]
    fn writes_rows_major_with_the_requested_width() {
        let mut wide = vec![0u8; 8 * 2 * 4];
        assert_eq!(render(&request(8, 2), &mut wide), Status::Ok);
        // The second row of an 8x2 render must equal the first row of a render
        // whose origin is one row further down.
        let mut shifted_req = request(8, 1);
        shifted_req[40..48].copy_from_slice(&(-256.0f64 + 8.0).to_le_bytes());
        let mut shifted = vec![0u8; 8 * 4];
        assert_eq!(render(&shifted_req, &mut shifted), Status::Ok);
        assert_eq!(&wide[32..64], &shifted[..]);
    }

    #[test]
    fn refuses_an_output_buffer_that_is_too_small() {
        let mut out = vec![0u8; 32 * 16 * 4 - 1];
        assert_eq!(render(&request(32, 16), &mut out), Status::OutputTooLarge);
    }

    /// A Nauvis request at the game's default controls.
    ///
    /// Twelve levers, and the four the tree overlay added are at their own
    /// defaults rather than zero: `trees_size` of 0 disables the layer outright
    /// and would make the test below assert over an empty overlay.
    fn nauvis_request(width: u32, height: u32) -> Vec<u8> {
        let mut b = prefix(PLANET_NAUVIS, NAUVIS_PARAMS_BYTES, width, height, 123_456);
        b[12..16].copy_from_slice(&VIEW_TERRAIN.to_le_bytes());
        // water_level and the two bias levers stay 0; everything else is 1.
        for at in [8, 16, 32, 48, 56, 64, 80].map(|o| COMMON_BYTES + o) {
            b[at..at + 8].copy_from_slice(&1.0f64.to_le_bytes());
        }
        // The game's default starting area (1) is a radius of 150. A zero here
        // would divide by zero in the enemy field.
        let at = COMMON_BYTES + NAUVIS_STARTING_AREA_RADIUS_OFFSET;
        b[at..at + 8].copy_from_slice(&150.0f64.to_le_bytes());
        b
    }

    /// The tree overlay blends toward the tree colour and touches nothing else.
    ///
    /// Byte-exactness against the TypeScript is tier 3's job
    /// (`test/wasmNauvisRenderParity.spec.ts`); what this adds is a control
    /// `cargo test` can run alone: the overlay must actually change pixels, must
    /// move every changed channel toward `TREE_MAP_COLOR`, and must leave water
    /// alone.
    #[test]
    fn the_nauvis_tree_overlay_blends_toward_the_tree_colour_and_spares_water() {
        let (w, h) = (48u32, 48u32);
        let mut terrain = vec![0u8; (w * h * 4) as usize];
        assert_eq!(
            render(&nauvis_request(w, h), &mut terrain),
            Status::Ok,
            "the terrain arm must render"
        );

        let mut b = nauvis_request(w, h);
        b[12..16].copy_from_slice(&VIEW_TREES.to_le_bytes());
        let mut trees = vec![0u8; (w * h * 4) as usize];
        assert_eq!(
            render(&b, &mut trees),
            Status::Ok,
            "the trees arm must render"
        );

        let mut changed = 0usize;
        let mut water = 0usize;
        for i in (0..trees.len()).step_by(4) {
            let is_water = is_nauvis_water(terrain[i], terrain[i + 1], terrain[i + 2]);
            if is_water {
                water += 1;
                assert_eq!(
                    &trees[i..i + 4],
                    &terrain[i..i + 4],
                    "water at byte {i} must be left alone"
                );
                continue;
            }
            let mut moved = false;
            for c in 0..3 {
                if trees[i + c] == terrain[i + c] {
                    continue;
                }
                moved = true;
                let (a, t) = (terrain[i + c], TREE_MAP_COLOR[c]);
                let (lo, hi) = (a.min(t), a.max(t));
                assert!(
                    trees[i + c] >= lo && trees[i + c] <= hi,
                    "byte {i} channel {c}: {} is outside [{lo}, {hi}]",
                    trees[i + c]
                );
            }
            if moved {
                changed += 1;
            }
        }
        // Anti-vacuity, both ways: an overlay that painted nothing satisfies
        // every assertion above, and so does a window with no water in it.
        assert!(changed > 0, "the overlay must change some pixel");
        assert!(water > 0, "the window must contain water to grade the skip");
    }

    /// A Nauvis request with EVERY overlay lever live, over a window at `origin`.
    ///
    /// `nauvis_request` leaves the rock, enemy, cliff and resource levers at
    /// zero, which would make an overlay paint nothing. The origin is a
    /// parameter because the enemy overlay deliberately paints nothing near
    /// spawn.
    fn nauvis_overlay_request(width: u32, height: u32, view: u32, origin: f64) -> Vec<u8> {
        let mut b = nauvis_request(width, height);
        b[12..16].copy_from_slice(&view.to_le_bytes());
        b[32..40].copy_from_slice(&origin.to_le_bytes());
        b[40..48].copy_from_slice(&origin.to_le_bytes());
        // trees_size, rocks, enemies, cliff frequency/continuity/richness.
        let p = COMMON_BYTES;
        for at in [88usize, 96, 104, 144, 152, 160, 168, 192].map(|o| p + o) {
            b[at..at + 8].copy_from_slice(&1.0f64.to_le_bytes());
        }
        b[p + 176..p + 184].copy_from_slice(&10.0f64.to_le_bytes());
        b[p + 184..p + 192].copy_from_slice(&40.0f64.to_le_bytes());
        // The world box the window covers, grown well past the mark radius, for
        // the placement sweep and the cliff cell query alike. `nauvis_request`
        // renders at 8 tiles per pixel.
        let far = origin + f64::from(width) * 8.0 + 64.0;
        for (i, v) in [origin - 64.0, origin - 64.0, far, far].iter().enumerate() {
            b[p + 112 + i * 8..p + 120 + i * 8].copy_from_slice(&v.to_le_bytes());
            b[p + 200 + i * 8..p + 208 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        for i in 0..6 {
            let at = p + 232 + i * 24;
            for k in 0..3 {
                b[at + k * 8..at + k * 8 + 8].copy_from_slice(&1.0f64.to_le_bytes());
            }
        }
        b
    }

    /// The paint-time water skip, graded directly, on BOTH water tiles.
    ///
    /// Ported from the four specs that each carried a "never paints over water"
    /// claim for one overlay - `renderCliffs`, `renderRocks`, `renderEnemies`
    /// and `renderResources` - which #227 deletes. Rust has the predicate
    /// (`is_nauvis_water`, derived from the palette so it cannot drift) and
    /// every overlay passes it, but the only test of it was the tree one.
    ///
    /// **This grades the mechanism rather than a window, and it names both
    /// tiles rather than sampling one.** Two plants shaped it. Rendering each
    /// overlay and checking no water pixel moved is nearly vacuous - rocks are
    /// excluded from water at PLACEMENT time, so no mark gets the chance to
    /// spill, and deleting the rock overlay's skip entirely leaves such a test
    /// green. Sampling a water colour out of a render is vacuous the other way:
    /// the window handed back deepwater, so a predicate that stopped
    /// recognising shallow water also passed. Both were planted, not assumed.
    #[test]
    fn the_water_skip_spares_both_nauvis_water_tiles() {
        const C: [u8; 3] = [10, 20, 30];
        let (w, h) = (5i64, 5i64);

        for (tile, name) in [
            (NauvisTile::Water, "water"),
            (NauvisTile::Deepwater, "deepwater"),
        ] {
            let rgb = nauvis_tile_color(tile);
            let mut img = Vec::with_capacity((w * h * 4) as usize);
            for _ in 0..(w * h) {
                img.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            let before = img.clone();
            paint_mark_skipping(&mut img, (w, h), 2, 2, C, 2, is_nauvis_water);
            assert_eq!(img, before, "{name}: a mark painted over it");
        }

        // The same mark on a land base must paint all 25, or the loop above
        // would hold for a painter that does nothing at all.
        let mut land = vec![0u8; (w * h * 4) as usize];
        paint_mark_skipping(&mut land, (w, h), 2, 2, C, 2, is_nauvis_water);
        let painted = (0..land.len())
            .step_by(4)
            .filter(|&i| land[i..i + 3] == C)
            .count();
        assert_eq!(painted, 25, "the same mark must paint a land base");
    }

    /// Every Nauvis overlay renders, and none of them moves a water pixel.
    ///
    /// Weaker than it looks - see the test above for why - but it does pin that
    /// each overlay paints SOMETHING in a real window, which the four deleted
    /// specs also covered and nothing else here does.
    #[test]
    fn every_nauvis_overlay_paints_and_leaves_water_alone() {
        let (w, h) = (48u32, 48u32);
        let bytes = (w * h * 4) as usize;

        for (view, name, origin) in [
            (VIEW_CLIFFS, "cliffs", -256.0f64),
            (VIEW_ROCKS, "rocks", -256.0),
            (VIEW_RESOURCES, "resources", -256.0),
            (VIEW_ENEMIES, "enemies", 2048.0),
        ] {
            let mut terrain = vec![0u8; bytes];
            assert_eq!(
                render(
                    &nauvis_overlay_request(w, h, VIEW_TERRAIN, origin),
                    &mut terrain
                ),
                Status::Ok,
                "the terrain arm at {origin} must render"
            );
            let mut out = vec![0u8; bytes];
            assert_eq!(
                render(&nauvis_overlay_request(w, h, view, origin), &mut out),
                Status::Ok,
                "the {name} arm must render"
            );

            let mut changed = 0usize;
            for i in (0..out.len()).step_by(4) {
                if is_nauvis_water(terrain[i], terrain[i + 1], terrain[i + 2]) {
                    assert_eq!(
                        &out[i..i + 4],
                        &terrain[i..i + 4],
                        "{name}: water at byte {i} was painted over"
                    );
                } else if out[i..i + 4] != terrain[i..i + 4] {
                    changed += 1;
                }
            }
            // An overlay that painted nothing satisfies the loop above.
            assert!(changed > 0, "{name} painted nothing");
        }
    }

    /// The enemy overlay reads the request's starting-area radius.
    ///
    /// The game removes enemies out to `starting_area_radius`, so a bigger
    /// starting area empties a bigger disc. This renders the same 896 x 896 tile
    /// window around the spawn at the default radius (150) and at the slider's
    /// largest (starting area 6, radius 900) and counts enemy-coloured pixels.
    /// (Ribbon world's 450 leaves this window's one
    /// spawner, 9 pixels, standing.) Which pixels the field puts there
    /// is graded against the game by tier 1
    /// (`the_enemy_field_follows_the_games_starting_area_radius`); this pins
    /// that the REQUEST SLOT reaches the field, which tier 1 cannot see.
    ///
    /// The control is the 150 arm: it must paint something, or a request that
    /// painted nothing at 900 would pass for the wrong reason.
    #[test]
    fn the_nauvis_enemy_overlay_reads_the_starting_area_radius() {
        let (w, h) = (112u32, 112u32);
        let count_enemies = |radius: f64| -> usize {
            let mut b = nauvis_overlay_request(w, h, VIEW_ENEMIES, -448.0);
            let at = COMMON_BYTES + NAUVIS_STARTING_AREA_RADIUS_OFFSET;
            b[at..at + 8].copy_from_slice(&radius.to_le_bytes());
            let mut out = vec![0u8; (w * h * 4) as usize];
            assert_eq!(render(&b, &mut out), Status::Ok);
            (0..out.len())
                .step_by(4)
                .filter(|&i| out[i..i + 3] == ENEMY_MAP_COLOR)
                .count()
        };
        let default_radius = count_enemies(150.0);
        let largest_radius = count_enemies(900.0);
        println!(
            "MEASURED enemy pixels: radius 150 -> {default_radius}, radius 900 -> {largest_radius}"
        );
        assert!(default_radius > 0, "the control painted no enemies");
        assert!(
            largest_radius < default_radius,
            "a bigger starting area must paint fewer enemies near spawn"
        );
    }

    /// Whether a pixel carries the colour, for the mark tests below.
    fn mark_painted(out: &[u8], w: i64, x: i64, y: i64, color: [u8; 3]) -> bool {
        #[allow(clippy::cast_sign_loss)]
        let o = ((y * w + x) * 4) as usize;
        out[o..o + 3] == color
    }

    /// `paint_mark` paints a `(2r+1)` square centred on the pixel.
    ///
    /// Ported from `test/renderCliffs.spec.ts`'s `paintMark` block for #227.
    /// `render.rs` had no test for either painter, though every placement
    /// overlay on both planets goes through them.
    #[test]
    fn a_mark_is_a_2r_plus_1_square_centred_on_the_pixel() {
        const C: [u8; 3] = [10, 20, 30];
        let (w, h) = (7i64, 7i64);
        let mut out = vec![0u8; (w * h * 4) as usize];
        paint_mark(&mut out, w, h, 3, 3, C, 1);

        let painted = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| mark_painted(&out, w, x, y, C))
            .count();
        assert_eq!(painted, 9, "a radius of 1 is a 3x3 block");
        for y in 2..=4 {
            for x in 2..=4 {
                assert!(mark_painted(&out, w, x, y, C), "({x},{y}) must be painted");
            }
        }
    }

    /// It clips at the edge rather than wrapping.
    #[test]
    fn a_mark_clips_at_the_image_edge_instead_of_wrapping() {
        const C: [u8; 3] = [10, 20, 30];
        let (w, h) = (4i64, 4i64);
        let mut out = vec![0u8; (w * h * 4) as usize];
        paint_mark(&mut out, w, h, 0, 0, C, 1);

        let painted = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| mark_painted(&out, w, x, y, C))
            .count();
        assert_eq!(painted, 4, "a corner mark keeps only its in-image quarter");
        // The opposite edges are what a wrap would have reached.
        assert!(
            !mark_painted(&out, w, w - 1, 0, C) && !mark_painted(&out, w, 0, h - 1, C),
            "the mark wrapped instead of clipping"
        );
    }

    /// It consults the skip predicate per pixel, not per mark.
    #[test]
    fn a_mark_honours_the_skip_predicate_per_pixel() {
        const C: [u8; 3] = [10, 20, 30];
        const SENTINEL: [u8; 3] = [99, 0, 0];
        let (w, h) = (3i64, 3i64);
        let mut out = vec![0u8; (w * h * 4) as usize];
        // One pixel of the nine carries a colour the predicate rejects.
        out[4 * 4] = SENTINEL[0];

        paint_mark_skipping(&mut out, (w, h), 1, 1, C, 1, |r, _, _| r == SENTINEL[0]);

        let painted = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| mark_painted(&out, w, x, y, C))
            .count();
        assert_eq!(painted, 8, "the skipped pixel must be the only one left");
        assert!(
            mark_painted(&out, w, 1, 1, SENTINEL),
            "the skipped pixel must keep its own colour"
        );
    }

    /// One catalog entry's chart colour, by name.
    fn resource_color(name: &str) -> [u8; 3] {
        NAUVIS_RESOURCE_CATALOG
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name} is missing from NAUVIS_RESOURCE_CATALOG"))
            .map_color
    }

    /// A Nauvis `resources` request over the 3x3 window centred on world tile
    /// `(wx, wy)`, one tile per pixel, every resource at the same lever setting.
    ///
    /// Mirrors `markColors` in the deleted `test/renderResourcesPaintOrder.spec.ts`.
    fn oil_probe_request(seed0: u32, wx: f64, wy: f64, control: f64) -> Vec<u8> {
        let mut b = prefix(PLANET_NAUVIS, NAUVIS_PARAMS_BYTES, 3, 3, seed0);
        b[12..16].copy_from_slice(&VIEW_RESOURCES.to_le_bytes());
        b[32..40].copy_from_slice(&(wx - 1.0).to_le_bytes());
        b[40..48].copy_from_slice(&(wy - 1.0).to_le_bytes());
        b[48..56].copy_from_slice(&1.0f64.to_le_bytes());

        // The climate levers the terrain under the overlay reads, plus the
        // segmentation multiplier the oil placement reads. The two bias levers
        // and `water_level` stay 0, which is the game's own default.
        for at in [8usize, 16, 32, 48, 56, 64, 80].map(|o| COMMON_BYTES + o) {
            b[at..at + 8].copy_from_slice(&1.0f64.to_le_bytes());
        }
        let at = COMMON_BYTES + NAUVIS_STARTING_AREA_RADIUS_OFFSET;
        b[at..at + 8].copy_from_slice(&150.0f64.to_le_bytes());

        // `placement_sweep_box`, the window grown by the mark radius so a well
        // whose CENTRE lies outside still paints its halo into the window. The
        // app's own writer computes this; a box that only covered the window
        // would drop exactly the halo this test is about.
        for (i, v) in [wx - 2.0, wy - 2.0, wx + 3.0, wy + 3.0].iter().enumerate() {
            let at = COMMON_BYTES + 112 + i * 8;
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }

        // Every resource at the same frequency and size, richness 1 - the
        // spec's `allControls`.
        for i in 0..6 {
            let at = COMMON_BYTES + 232 + i * 24;
            b[at..at + 8].copy_from_slice(&control.to_le_bytes());
            b[at + 8..at + 16].copy_from_slice(&control.to_le_bytes());
            b[at + 16..at + 24].copy_from_slice(&1.0f64.to_le_bytes());
        }
        b
    }

    /// The nine pixels of that window, as RGB, through the OLDER resource
    /// overlay (`paint_nauvis_resources`) over the terrain, as every zoom
    /// but one tile per pixel still draws it. At one tile per pixel the
    /// window now takes the real-surface path (#16, slice 3), where uranium
    /// wins a tile its patch saturates, as the game's arbitration has it, so
    /// the overlay is called directly here.
    fn oil_probe(seed0: u32, wx: f64, wy: f64, control: f64) -> Vec<[u8; 3]> {
        let bytes = oil_probe_request(seed0, wx, wy, control);
        let req = abi::decode(&bytes).expect("the probe must decode");
        let Params::Nauvis(p) = req.params else {
            panic!("a Nauvis request");
        };
        let ctx = nauvis_ctx(req.seed0, &p);
        let stack = NauvisStack::new(&ctx);
        let catalog = NauvisTileCatalog::new(req.seed0);
        let terrain = NauvisTerrainGrid::new(&req, &stack, &catalog, None);
        let mut out = vec![0u8; 3 * 3 * 4];
        for py in 0..3_i64 {
            for px in 0..3_i64 {
                #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                let o = ((py * 3 + px) * 4) as usize;
                out[o..o + 3].copy_from_slice(&nauvis_tile_color(terrain.at(px, py)));
                out[o + 3] = 255;
            }
        }
        paint_nauvis_resources(&req, &p, &ctx, &stack, &catalog, &mut out);
        (0..9)
            .map(|i| [out[i * 4], out[i * 4 + 1], out[i * 4 + 2]])
            .collect()
    }

    /// Crude oil vs the thresholded resources: which one owns a shared pixel.
    ///
    /// Ported from `test/renderResourcesPaintOrder.spec.ts` for #227. The
    /// mechanism is already here - `oil_mark` and `oil_outranks` in
    /// `paint_nauvis_resources` - but nothing graded it, so an inverted
    /// `compare_priority` would have shipped green.
    ///
    /// Oil's 3x3 marks are painted in pass 1 and the thresholded resources over
    /// the top in pass 2. That is right for the four solids, whose autoplace
    /// order "b" beats oil's "c", and **wrong for uranium**, which is also "c"
    /// but sorts after oil. Issue #22 recorded the inversion as latent on one
    /// measurement - over `[-2048,-2048]-[2048,2048]` at seed 123456 the oil and
    /// uranium footprints share 0 tiles - and that turned out to be a property
    /// of the seed, not of the geometry. A 1024-window sweep over 1.7e10 tiles
    /// found 7 wells overwritten by uranium, 5 of them on all nine mark pixels.
    ///
    /// The four cases below are that sweep's output, one per behaviour the
    /// paint order has to get right, at two control settings that differ by
    /// three orders of magnitude in how often this happens.
    #[test]
    fn keeps_an_oil_well_that_a_uranium_patch_covers_at_default_controls() {
        // About one well in 41,000 - rare, and real.
        let oil = resource_color("crude-oil");
        assert_eq!(oil_probe(2_980_111_949, -1584.0, 513.0, 1.0), vec![oil; 9]);
    }

    #[test]
    fn keeps_an_oil_well_that_a_uranium_patch_covers_at_600_percent() {
        // Seed 123456 - the very seed whose "0 shared tiles" made this look
        // unreachable - hides two wells inside `[-1024, 1024)^2` at 600%, which
        // is a notch the game's own map-gen GUI offers.
        let oil = resource_color("crude-oil");
        assert_eq!(oil_probe(123_456, 600.0, 895.0, 6.0), vec![oil; 9]);
    }

    #[test]
    fn still_lets_iron_ore_cover_an_oil_well() {
        // The arm that fails if the fix is "paint oil last" rather than "paint
        // oil last where oil outranks the winner". Without it a guard that
        // reversed the whole order would pass.
        let iron = resource_color("iron-ore");
        assert_eq!(oil_probe(123_456, 675.0, -508.0, 6.0), vec![iron; 9]);
    }

    #[test]
    fn leaves_uranium_alone_where_no_oil_well_sits_under_it() {
        // One tile off the hidden well above, outside its 3x3 mark. Without this
        // the three assertions above would also pass a renderer that painted oil
        // over everything.
        let uranium = resource_color("uranium-ore");
        assert_eq!(
            oil_probe(2_980_111_949, -1584.0, 517.0, 1.0),
            vec![uranium; 9]
        );
    }

    #[test]
    fn refuses_a_planet_or_view_it_cannot_render() {
        let mut out = vec![0u8; 4 * 4 * 4];
        // An unknown planet code is caught by the decoder, because it cannot
        // know how long the block should be.
        let mut b = request(4, 4);
        b[8..12].copy_from_slice(&99u32.to_le_bytes());
        assert_eq!(render(&b, &mut out), Status::UnsupportedPlanetOrView);
        // An unknown VIEW is caught by the dispatch, after a clean decode.
        //
        // The code here used to be 7, which stopped being unknown the moment
        // `VIEW_TREES` took it. The assertion still passed - Fulgora does not
        // serve trees either - so nothing went red while the test's stated
        // reason quietly became false. Any code past the last real view works;
        // 99 is far enough ahead that the next four overlays cannot reach it.
        let mut b = request(4, 4);
        b[12..16].copy_from_slice(&99u32.to_le_bytes());
        assert_eq!(render(&b, &mut out), Status::UnsupportedPlanetOrView);
        // Trees are a NAUVIS view. Asking Fulgora for one is refused, which is
        // what keeps the pair check a pair check rather than a view check.
        let mut b = request(4, 4);
        b[12..16].copy_from_slice(&VIEW_TREES.to_le_bytes());
        assert_eq!(render(&b, &mut out), Status::UnsupportedPlanetOrView);
        // Vulcanus has no ocean and no scrap, so the land mask and the scrap
        // footprint are meaningless there rather than merely unimplemented.
        let mut b = vulcanus_request(4, 4);
        b[12..16].copy_from_slice(&VIEW_LANDMASK.to_le_bytes());
        assert_eq!(render(&b, &mut out), Status::UnsupportedPlanetOrView);
        let mut b = vulcanus_request(4, 4);
        b[12..16].copy_from_slice(&VIEW_SCRAP_FOOTPRINT.to_le_bytes());
        assert_eq!(render(&b, &mut out), Status::UnsupportedPlanetOrView);
    }

    /// Vulcanus's terrain sweep paints only colours the catalog knows, and more
    /// than one of them.
    ///
    /// The non-vacuity half matters more than it looks: a renderer that painted
    /// a single colour everywhere would satisfy "every colour is in the
    /// catalog" perfectly, and that is the failure a wrongly-wired stack
    /// produces.
    #[test]
    fn vulcanus_paints_only_catalogued_colours_and_more_than_one() {
        use fmw_noise::tiles::vulcanus_catalog::TILE_ORDER;
        let mut out = vec![0u8; 24 * 12 * 4];
        assert_eq!(render(&vulcanus_request(24, 12), &mut out), Status::Ok);
        let known: Vec<[u8; 3]> = TILE_ORDER.iter().map(|t| t.color()).collect();
        let mut distinct: Vec<[u8; 3]> = Vec::new();
        for px in out.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "alpha must be opaque");
            let rgb = [px[0], px[1], px[2]];
            assert!(known.contains(&rgb), "uncatalogued colour {rgb:?}");
            if !distinct.contains(&rgb) {
                distinct.push(rgb);
            }
        }
        assert!(
            distinct.len() > 1,
            "one colour over the whole window: {distinct:?}"
        );
    }

    /// The Vulcanus sweep is row-major with the requested stride, checked the
    /// same positional way Fulgora's is - a transposed loop gives the same
    /// histogram.
    #[test]
    fn vulcanus_writes_rows_major_with_the_requested_width() {
        let mut wide = vec![0u8; 8 * 2 * 4];
        assert_eq!(render(&vulcanus_request(8, 2), &mut wide), Status::Ok);
        let mut shifted_req = vulcanus_request(8, 1);
        shifted_req[40..48].copy_from_slice(&(-256.0f64 + 8.0).to_le_bytes());
        let mut shifted = vec![0u8; 8 * 4];
        assert_eq!(render(&shifted_req, &mut shifted), Status::Ok);
        assert_eq!(&wide[32..64], &shifted[..]);
    }

    /// The rendered colour is the catalogued colour of the tile the stack
    /// resolves - not some other tile's, and not a palette that drifted from
    /// the catalog.
    ///
    /// Checked against the stack directly rather than against a second copy of
    /// the colour table, so a mis-wired `vulcanus_tile_color` shows up here.
    #[test]
    fn each_vulcanus_pixel_carries_its_own_tiles_colour() {
        let mut out = vec![0u8; 6 * 6 * 4];
        let req_bytes = vulcanus_request(6, 6);
        assert_eq!(render(&req_bytes, &mut out), Status::Ok);
        let req = abi::decode(&req_bytes).expect("should decode");
        let Params::Vulcanus(p) = req.params else {
            panic!("wrong block")
        };
        let trig = |which: VulcanusBearing| {
            let (sin, cos) = p.bearing(which);
            AngleTrig::new(sin, cos)
        };
        let mut ctx = EvalCtx::new(req.seed0);
        ctx.vulcanus_volcanism_frequency = p.volcanism_frequency;
        ctx.vulcanus_volcanism_size = p.volcanism_size;
        let base = VulcanusBase::new(
            &ctx,
            [
                trig(VulcanusBearing::SpawnAshlands),
                trig(VulcanusBearing::SpawnMountains),
                trig(VulcanusBearing::SpawnBasalts),
            ],
        );
        let biomes = base.biomes(
            trig(VulcanusBearing::BiomeVolcanoSpot),
            trig(VulcanusBearing::BiomeProtector),
        );
        let stack = VulcanusStack::new(
            &base,
            &biomes,
            [
                trig(VulcanusBearing::ResourceTungsten),
                trig(VulcanusBearing::ResourceCoal),
                trig(VulcanusBearing::ResourceCalcite),
                trig(VulcanusBearing::ResourceSulfurFar),
                trig(VulcanusBearing::ResourceSulfurNear),
            ],
        );
        for py in 0..6u32 {
            for px in 0..6u32 {
                let wx = req.origin_x + f64::from(px) * req.tiles_per_pixel;
                let wy = req.origin_y + f64::from(py) * req.tiles_per_pixel;
                let want = stack.tile(wx, wy).color();
                let at = ((py * 6 + px) * 4) as usize;
                assert_eq!([out[at], out[at + 1], out[at + 2]], want, "at {px},{py}");
            }
        }
    }
    /// A Nauvis request at a FAR-FIELD window, for the water-level tests below.
    ///
    /// **The window is the whole difficulty here.** The starting-lake and
    /// starting-island terms dominate inside the starting area and mask the
    /// water-level term completely: #320's first measurement used an 80x80 grid
    /// at step 7 over +/-280 tiles and reported 0 of 6400 tiles differing at
    /// every water level, which reads exactly like "the lever does nothing".
    /// This spans +/-3000 instead. A window must contain the thing it grades.
    fn nauvis_water_request(view: u32, water_level: f64) -> Vec<u8> {
        let (w, h) = (60u32, 60u32);
        let mut b = nauvis_request(w, h);
        b[12..16].copy_from_slice(&view.to_le_bytes());
        // -3000 .. +3000, so the far field is inside the window.
        b[32..40].copy_from_slice(&(-3000.0f64).to_le_bytes());
        b[40..48].copy_from_slice(&(-3000.0f64).to_le_bytes());
        b[48..56].copy_from_slice(&100.0f64.to_le_bytes());
        // `water_level` is the Nauvis block's first field, so COMMON_BYTES + 0.
        b[COMMON_BYTES..COMMON_BYTES + 8].copy_from_slice(&water_level.to_le_bytes());
        b
    }

    /// Render one far-field window and hand back its bytes.
    fn nauvis_water_render(view: u32, water_level: f64) -> Vec<u8> {
        let mut out = vec![0u8; (60 * 60 * 4) as usize];
        assert_eq!(
            render(&nauvis_water_request(view, water_level), &mut out),
            Status::Ok,
            "the request must render"
        );
        out
    }

    fn differing_pixels(a: &[u8], b: &[u8]) -> usize {
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
    }

    /// `water_level = 10` is `control:water:size = 2`, the case #320 measured.
    const WATER_SIZE_2: f64 = 10.0;

    /// The CONTROL for the test below: the elevation view already reads the
    /// lever, so this proves the window and the lever can show a difference at
    /// all. Without it, a green "terrain moved" test could be measuring a
    /// window that moves under any change whatever, and a red one could be
    /// blaming the renderer for a window that shows nothing.
    #[test]
    fn the_nauvis_elevation_view_reads_the_water_level() {
        let flat = nauvis_water_render(VIEW_ELEVATION_NAUVIS, 0.0);
        let raised = nauvis_water_render(VIEW_ELEVATION_NAUVIS, WATER_SIZE_2);
        let moved = differing_pixels(&flat, &raised);
        assert!(
            moved > 0,
            "the control is vacuous: the elevation view must move when the water \
             level does, or this window grades nothing"
        );
    }

    /// Issue #320: the tile argmax must read the water level.
    ///
    /// The renderer used to hand `nauvis_ctx` a hard-coded 0 to mirror
    /// `renderTerrain.ts`, which resolved every tile at zero however the slider
    /// was set. That TypeScript is gone (#380 deleted it), so there is no longer
    /// a reference for the pinned zero to agree with - only the defect.
    #[test]
    fn the_nauvis_terrain_view_reads_the_water_level() {
        let flat = nauvis_water_render(VIEW_TERRAIN, 0.0);
        let raised = nauvis_water_render(VIEW_TERRAIN, WATER_SIZE_2);
        let total = flat.len() / 4;
        let moved = differing_pixels(&flat, &raised);
        // A THIRD of the window, not an exact count. The lever reaches the
        // argmax through `elevation_nauvis`, whose chain carries libm calls, and
        // an exact count with libm inside it is not host-portable - #327 was
        // green on macOS three times and red on every CI run for exactly that.
        // The floor is far below what is measured (1,731 of 3,600, 48.1%, which
        // is #320's own 47.5% of tiles arrived at from a different grid), so it
        // discriminates the defect without pinning a number the host can move.
        assert!(
            moved * 3 > total,
            "the terrain view is not reading the water level: {moved} of {total} \
             pixels moved between water_level 0 and {WATER_SIZE_2}, expected more \
             than a third (issue #320)"
        );
    }
}
