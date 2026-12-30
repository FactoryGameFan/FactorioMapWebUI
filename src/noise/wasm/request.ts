/**
 * The TypeScript half of the WASM render boundary: writing a request.
 *
 * The Rust half is `crates/fmw-wasm/src/abi.rs`, and its module docs carry the
 * layout tables and the reasoning. Keep the two in step; three things make that
 * enforceable rather than a promise:
 *
 * - the module exports `request_bytes()` and `abi_version()`, and
 *   {@link encodeRenderRequest} refuses to write against a module that
 *   disagrees with the constants here;
 * - a committed round-trip fixture (`test/fixtures/wasm-request.v3.json`) pins
 *   the exact bytes of a known request of each planet's shape, so neither side
 *   can move a field without the other going red;
 * - every rejection has its own status code, so a mismatch says which kind.
 *
 * Little-endian throughout, which is the byte order WebAssembly specifies for
 * its own loads - so nothing swaps on any host.
 *
 * ## v2 splits the layout: a common prefix, then a planet block
 *
 * v1 was one fixed 104-byte struct with Fulgora's two island sliders and four
 * trig values baked in. Vulcanus needs 31 more `f64`, and Nauvis will need its
 * own set again, so the reserved word became `params_bytes` and each planet
 * declares its own block. A Fulgora request was 104 bytes until #363 added the
 * two scrap sliders, and 120 after.
 *
 * ## v3 adds the accuracy word
 *
 * A `u32 accuracy` at offset 56 (0 = High, 1 = Fast) and four bytes of
 * padding, so the prefix is 64 bytes and every planet block starts 8 bytes
 * later than at v2. A Fulgora request is 128 bytes now.
 */

import { f32 } from "../eval/f32";
import { seedNormalized, seedSmall } from "../expressions/vulcanusSeed";
import { gameCos, gameSin } from "../gameTrig";

/** `'FMWR'` little-endian. Must equal `fmw_wasm::abi::MAGIC`. */
export const MAGIC = 0x52574d46;

/** Must equal `fmw_wasm::abi::ABI_VERSION`. Bump both together, never one. */
export const ABI_VERSION = 3;

/** Must equal `fmw_wasm::abi::COMMON_BYTES`. */
export const COMMON_BYTES = 64;

/** Must equal `fmw_wasm::abi::ACCURACY_OFFSET`. */
export const ACCURACY_OFFSET = 56;

/**
 * The `accuracy` codes. Mirrors `fmw_wasm::abi::Accuracy`.
 *
 * High is the graded real-surface render. Fast drops the ring of chunks and
 * the correction margin around the window, which roughly halves an entity
 * render, at the cost of entities and tiles near the window's edge. Only the
 * real-surface entity views read it; every other view draws the same pixels
 * at either setting.
 */
export const ACCURACY = { high: 0, fast: 1 } as const;

/** One of the two accuracy settings. */
export type Accuracy = keyof typeof ACCURACY;

/** Must equal `fmw_wasm::abi::FULGORA_PARAMS_BYTES`. */
export const FULGORA_PARAMS_BYTES = 80;

/** Must equal `fmw_wasm::abi::VULCANUS_PARAMS_BYTES`. */
export const VULCANUS_PARAMS_BYTES = 312;

/** Must equal `fmw_wasm::abi::AQUILO_PARAMS_BYTES`. */
export const AQUILO_PARAMS_BYTES = 128;

/**
 * Must equal `fmw_wasm::abi::GLEBA_PARAMS_BYTES`: three terrain levers, the
 * `gleba_stone` control's three, `control:gleba_plants:size`, the
 * `gleba_cliff` control's frequency and size, then the `gleba_enemy_base`
 * control's frequency and size.
 */
export const GLEBA_PARAMS_BYTES = 88;

/** Capacity of a Nauvis request's starting-point list. Mirrors
 * `fmw_wasm::abi::NAUVIS_MAX_STARTING_POINTS`. */
export const NAUVIS_MAX_STARTING_POINTS = 8;

/** Offset of the starting-area radius inside the Nauvis block: just past the
 * starting-point list. Mirrors `fmw_wasm::abi::NAUVIS_STARTING_AREA_RADIUS_OFFSET`. */
export const NAUVIS_STARTING_AREA_RADIUS_OFFSET = 376 + 8 + NAUVIS_MAX_STARTING_POINTS * 16;

/** Must equal `fmw_wasm::abi::NAUVIS_PARAMS_BYTES`: 376 bytes of levers and
 * boxes, one count plus `NAUVIS_MAX_STARTING_POINTS` `[x, y]` pairs, then the
 * starting-area radius (512 -> 520) and the map type's two slots (-> 536), each
 * appended. */
export const NAUVIS_PARAMS_BYTES = NAUVIS_STARTING_AREA_RADIUS_OFFSET + 24;

/** Offset of the `elevation` slot; the override bits follow it. Mirrors
 * `fmw_wasm::abi::NAUVIS_ELEVATION_OFFSET`. */
export const NAUVIS_ELEVATION_OFFSET = NAUVIS_STARTING_AREA_RADIUS_OFFSET + 8;

/** What a map's `elevation` property names, by the code the engine reads. */
const NAUVIS_ELEVATION = { nauvis: 0, lakes: 1, island: 2 } as const;

/** One of Nauvis's three elevation trees. */
export type NauvisElevationName = keyof typeof NAUVIS_ELEVATION;

/**
 * The property overrides that make a Nauvis map type (#486). Each is
 * independent: the dropdown changes `elevation` alone, and the game's Lakes and
 * Island presets change all six. An omitted one is the default map's. See
 * `crates/fmw-noise/src/expressions/nauvis_map_type.rs`.
 */
export interface NauvisOverrides {
  /** Read by the water tiles, the starting ores and, with
   * `cliffElevationFromElevation`, the cliffs. */
  readonly elevation?: NauvisElevationName;
  /** `moisture = "moisture_basic"`. */
  readonly moistureBasic?: boolean;
  /** `aux = "aux_basic"`. */
  readonly auxBasic?: boolean;
  /** `cliffiness = "cliffiness_basic"`. */
  readonly cliffinessBasic?: boolean;
  /** `cliff_elevation = "cliff_elevation_from_elevation"`. */
  readonly cliffElevationFromElevation?: boolean;
  /** `trees_forest_path_cutout = 1`: no paths cut through the forests. */
  readonly noForestPaths?: boolean;
}

/** The engine's bit for each flag. Mirrors `fmw_wasm::abi::NAUVIS_OVERRIDE_*`. */
const NAUVIS_OVERRIDE_BITS = {
  moistureBasic: 1,
  auxBasic: 2,
  cliffinessBasic: 4,
  cliffElevationFromElevation: 8,
  noForestPaths: 16,
} as const;

/**
 * The LARGEST request either side can produce, which is what `request_bytes()`
 * reports so one scratch buffer serves every planet.
 *
 * Under v1 this was the size of the only request there was. It is now a
 * capacity, and `encodeRenderRequest` returns the bytes it actually wrote.
 *
 * **NAUVIS is the largest now, not Vulcanus.** This was written as
 * `COMMON_BYTES + VULCANUS_PARAMS_BYTES` for three planets, which was correct
 * the whole time and silently wrong the moment the resource overlay took
 * Nauvis's block past it. A `Math.max` cannot go stale that way; the failure it
 * avoids is a scratch buffer too small, which surfaces as a truncated request
 * rather than as a size error.
 */
export const REQUEST_BYTES =
  COMMON_BYTES +
  Math.max(
    FULGORA_PARAMS_BYTES,
    VULCANUS_PARAMS_BYTES,
    NAUVIS_PARAMS_BYTES,
    AQUILO_PARAMS_BYTES,
    GLEBA_PARAMS_BYTES,
  );

/** The `planet` codes the module understands. */
export const PLANET = { fulgora: 0, vulcanus: 1, nauvis: 2, aquilo: 3, gleba: 4 } as const;

/**
 * The `view` codes the module understands.
 *
 * Adding a code is NOT a layout change - `view` is a `u32` in the common prefix
 * and has been since v1 - so `rocks`, `resources` and `all` arrived without an
 * ABI bump. What a new code does need is the module's own `supported` match to
 * name it, or the render comes back `unsupported planet or view`.
 */
export const VIEW = {
  landmask: 0,
  terrain: 1,
  scrapFootprint: 2,
  cliffs: 3,
  rocks: 4,
  resources: 5,
  all: 6,
  trees: 7,
  enemies: 8,
  elevationLakes: 9,
  elevationNauvis: 10,
  elevationIsland: 11,
  /**
   * Aquilo only: white where a well or an iceberg has a probability above 0.
   * A superset check for the render parity work, never offered by the panel.
   */
  entityFootprint: 12,
  /**
   * Gleba only: the agricultural-tower scores the Map Tools tower finder reads
   * (#581), not a picture. R and G are each tile's yumako and jellynut score,
   * B the bits in {@link TOWER_BITS}. One tile per pixel on a whole-tile origin
   * only; the module refuses anything else. See `crates/fmw-wasm/src/render.rs`.
   */
  towerScores: 13,
  /**
   * Vulcanus only: what stops a building on each tile, for the Map Tools build
   * area finder (#666), not a picture. R holds the bits in {@link BUILD_BITS}.
   * One tile per pixel on a whole-tile origin only, and always at High. See
   * `crates/fmw-wasm/src/render.rs`.
   */
  buildTiles: 14,
} as const;

/**
 * The R channel of a `buildTiles` pixel. Mirrors `BUILD_BIT_*` in
 * `crates/fmw-wasm/src/render.rs`.
 */
export const BUILD_BITS = {
  /** Lava, whatever stands on it. */
  lava: 1,
  /** A cliff's own turned box reaches into the tile. */
  cliff: 2,
  /** A crater ring segment's box does. */
  crater: 4,
} as const;

/**
 * The B channel of a `towerScores` pixel. Mirrors `TOWER_BIT_*` in
 * `crates/fmw-wasm/src/render.rs`.
 */
export const TOWER_BITS = {
  /** A tower can stand with its centre on the tile. */
  stand: 1,
  /** A cell centred on the tile plants yumako. */
  yumakoCell: 2,
  /** A cell centred on the tile plants jellynut. */
  jellynutCell: 4,
  /** All 9 tiles of a cell centred on the tile are yumako soil. */
  yumakoSoil: 8,
  /** All 9 tiles of a cell centred on the tile are jellynut soil. */
  jellynutSoil: 16,
} as const;

/**
 * The status codes `render_request` returns. Mirrors `fmw_wasm::abi::Status`.
 *
 * Named rather than numbered at the call site, because "3" and "4" are exactly
 * the kind of thing that gets mis-read in a log a year later.
 */
export const STATUS: Record<number, string> = {
  0: "ok",
  1: "short buffer",
  2: "bad magic",
  3: "bad ABI version",
  4: "unsupported planet or view",
  5: "output too large",
  6: "params length disagrees with the planet",
  7: "accuracy is neither high nor fast",
};

/** What every request carries, whatever planet it is for. */
interface CommonRenderRequest {
  /** Which render. Defaults to the land mask, the view #223 shipped first. */
  readonly view?: keyof typeof VIEW;
  /** The SURFACE seed, not the map seed. */
  readonly seed0: number;
  readonly width: number;
  readonly height: number;
  readonly originX: number;
  readonly originY: number;
  readonly tilesPerPixel: number;
  /**
   * Fast or High. **Defaults to High**, the graded render, so every spec that
   * omits it grades what it always graded. The app always sends its own
   * setting, whose default is Fast (`src/store/ui.ts`).
   */
  readonly accuracy?: Accuracy;
}

export interface FulgoraRenderRequest extends CommonRenderRequest {
  /** Required: every request names its planet, so none is guessed. */
  readonly planet: "fulgora";
  readonly islandsFrequency: number;
  readonly islandsSize: number;
  /**
   * `control:scrap:frequency` and `control:scrap:size`, wire values, neutral
   * at 1.
   *
   * **Optional** so the existing Fulgora call sites need no change.
   * `writeFulgoraParams` substitutes the neutral 1.
   *
   * **The module does NOT default these**, which is why the substitution has to
   * happen and why it happens exactly once. `FulgoraParams` reads both straight
   * into `ScrapControls`, so an unwritten field would encode 0 - a real slider
   * setting, and not the neutral one. One encoder-side default is the whole
   * defence, so do not add a second at a call site.
   */
  readonly scrapFrequency?: number;
  readonly scrapSize?: number;
  /**
   * `control:fulgora_cliff:frequency` and `:size` (the continuity; 0 turns
   * cliffs off), read by the entity views. Optional and defaulted to the
   * neutral 1 in the same one place as the scrap pair.
   */
  readonly cliffFrequency?: number;
  readonly cliffContinuity?: number;
}

/** One resource autoplace control's two sliders. Richness is not read. */
export interface ResourceLevers {
  readonly frequency: number;
  readonly size: number;
}

export interface VulcanusRenderRequest extends CommonRenderRequest {
  readonly planet: "vulcanus";
  readonly volcanismFrequency: number;
  readonly volcanismSize: number;
  readonly temperatureBias: number;
  readonly tungstenOre: ResourceLevers;
  readonly vulcanusCoal: ResourceLevers;
  readonly calcite: ResourceLevers;
  readonly sulfuricAcidGeyser: ResourceLevers;
  /**
   * The world box to enumerate cliff cells over, for the `cliffs` view.
   * Defaults to the request's own pixel box, which is what an untiled render
   * wants.
   *
   * **Computed here rather than in the module**, because the halo is
   * asymmetric, its two directions CROSS, and it needs the FULL image's
   * geometry - which the common prefix does not carry and only the tiled
   * renderer knows. `cliffCellQueryBox` is the one place that arithmetic lives
   * and `test/tiledEquality.spec.ts` is what guards it; the module reads the
   * answer.
   */
  readonly cellQueryBox?: {
    readonly x0: number;
    readonly y0: number;
    readonly x1: number;
    readonly y1: number;
  };
  /**
   * The world box to sweep for placement-roll hits, for the `rocks`,
   * `resources` and `all` views. Defaults to the request's own pixel box.
   *
   * A second box rather than a reuse of `cellQueryBox`, because the two halos
   * are different shapes: the cliff block spans `px - 2 ..= px + 1`, which is
   * asymmetric and whose directions cross, while a placement mark is a 3x3
   * centred on its pixel. Computed by `placementMarkSweepBox`, the same
   * function the TypeScript path passes to the two overlay renderers.
   *
   * The three THRESHOLDED ores ignore it - they paint one pixel each and sweep
   * the request's own box.
   */
  readonly placementSweepBox?: {
    readonly x0: number;
    readonly y0: number;
    readonly x1: number;
    readonly y1: number;
  };
}

export interface NauvisRenderRequest extends CommonRenderRequest {
  readonly planet: "nauvis";
  /**
   * The map's starting points, world tiles. Omitted or empty means the origin.
   *
   * Capped at `NAUVIS_MAX_STARTING_POINTS`; the writer throws above that rather
   * than dropping points, because a silently shortened list moves
   * `distanceFromNearestPoint` and renders a subtly wrong planet. The spawn
   * reaches `elevation_nauvis`'s distance term, `moisture`'s starting-area
   * blend, the starting lakes, the tree distance term and the starting resource
   * patches.
   */
  readonly startingPositions?: readonly { readonly x: number; readonly y: number }[];
  /**
   * `10 * log2(control:water:size)`.
   *
   * Read by every Nauvis view, the terrain view included, since #320 closed
   * issue #326. (It used to be carried and ignored by the terrain view, which
   * resolved every tile at `waterLevel = 0` however the slider was set.)
   */
  readonly waterLevel: number;
  /** `control:water:frequency`, RAW - the `1.5 *` happens inside the layer. */
  readonly segmentationMultiplier: number;
  readonly moistureFrequency: number;
  readonly moistureBias: number;
  readonly auxFrequency: number;
  readonly auxBias: number;
  readonly startingAreaMoistureSize: number;
  readonly startingAreaMoistureFrequency: number;
  /**
   * `starting_area_radius`: `f32(150 * f32(starting_area))`, or 0 for a starting
   * area of 0. Read by the enemy-base overlay only. Required, not defaulted: a
   * writer that omitted it would send 0, which divides by zero in the field.
   */
  readonly startingAreaRadius: number;
  /** The map type (#486). Omitted means the default Nauvis map. */
  readonly overrides?: NauvisOverrides;
  /**
   * `control:temperature:frequency` / `:bias`.
   *
   * **Read by the tree overlay and by nothing else.** The tile catalog keys on
   * aux and moisture, so the terrain view leaves these at their defaults. The
   * app exposes no slider for either, but `climateReads` parses both out of an
   * imported exchange string's `property_expression_names`, so a preset really
   * can move them - and dropping them would silently render the wrong forest.
   */
  readonly temperatureFrequency: number;
  readonly temperatureBias: number;
  /** `control:trees:frequency` / `:size`. */
  readonly treesFrequency: number;
  readonly treesSize: number;
  /** `control:rocks:frequency` / `:size`. */
  readonly rocksFrequency: number;
  readonly rocksSize: number;
  /**
   * The world box to sweep for placement-roll hits, for the `rocks` view.
   * Defaults to the request's own pixel box.
   *
   * A rock mark is a symmetric 3x3 centred on its pixel, so a rock centred just
   * outside a worker tile still owes that tile pixels. Computed by
   * `placementMarkSweepBox`, the same function the TypeScript path hands to
   * `renderRocks` - the module reads the answer rather than deriving it,
   * because the box is clamped to the FULL image and only the tiled renderer
   * knows that geometry.
   */
  readonly placementSweepBox?: {
    readonly x0: number;
    readonly y0: number;
    readonly x1: number;
    readonly y1: number;
  };
  /** `control:enemy-base:frequency` / `:size`. */
  readonly enemyFrequency: number;
  readonly enemySize: number;
  /** `control:nauvis_cliff:frequency`, and `:size` which doubles as continuity. */
  readonly cliffFrequency: number;
  readonly cliffContinuity: number;
  /** The cliff-related `MapGenSettings` fields. Richness 0 disables the layer. */
  readonly cliffElevation0: number;
  readonly cliffElevationInterval: number;
  readonly cliffRichness: number;
  /**
   * The world box to enumerate cliff cells over, for the `cliffs` view.
   * Defaults to the request's own pixel box.
   *
   * A SECOND box, and the only one on this planet that is not the placement
   * sweep box. The cliff block spans `px - 2 ..= px + 1` - asymmetric, and its
   * two directions CROSS, so a mark reaching backwards must be caught from
   * ahead of the tile. `cliffCellQueryBox` is the one place that arithmetic
   * lives; the module reads the answer.
   */
  readonly cellQueryBox?: {
    readonly x0: number;
    readonly y0: number;
    readonly x1: number;
    readonly y1: number;
  };
  /**
   * Six resources' `[frequency, size, richness]`, in `RESOURCE_CATALOG` order:
   * iron-ore, copper-ore, coal, stone, crude-oil, uranium-ore.
   *
   * The only per-ENTRY lever block on this planet - every other overlay has one
   * pair for the whole layer. Ordered by the catalog rather than by name, so
   * the writer and the decoder cannot disagree about which triple is which:
   * swapping two produces a plausible planet with its ores exchanged, which no
   * whole-image bound would catch.
   */
  readonly resourceLevers: readonly (readonly [number, number, number])[];
}

/** One Aquilo resource control's two sliders. Richness is not read. */
export interface AquiloLevers {
  readonly frequency?: number;
  readonly size?: number;
}

/** The three Aquilo resource autoplace controls. */
export interface AquiloResourceControls {
  readonly crudeOil?: AquiloLevers;
  readonly lithiumBrine?: AquiloLevers;
  readonly fluorineVent?: AquiloLevers;
}

export interface AquiloRenderRequest extends CommonRenderRequest {
  readonly planet: "aquilo";
  /**
   * The three resource controls, wire values, neutral at 1.
   *
   * **Optional at every level**, and `writeAquiloParams` substitutes the
   * neutral 1 for anything absent, as `writeFulgoraParams` does for scrap. The
   * module does NOT default these, and `Default` on the Rust side is 0, which
   * is a real slider setting (size 0 removes the wells and reshapes the
   * islands). A preset with no Aquilo controls must render at 1, not 0.
   */
  readonly aquiloResourceControls?: AquiloResourceControls;
  /**
   * Written to the ABI slot and NOT read by the engine since #492: Aquilo's
   * wells and icebergs come from the game's per-chunk generator, and each
   * pixel reads only its own chunk, so there is no halo to sweep. Kept so the
   * worker pool can send one request shape to every planet and the block's
   * layout does not move.
   */
  readonly placementSweepBox?: {
    readonly x0: number;
    readonly y0: number;
    readonly x1: number;
    readonly y1: number;
  };
}

/** Gleba's levers, wire values, neutral at 1. */
export interface GlebaControls {
  /** `control:gleba_water:frequency`. */
  readonly waterFrequency?: number;
  /** `control:gleba_water:size`. */
  readonly waterSize?: number;
  /** `control:gleba_plants:frequency`, which the tile scores read. */
  readonly plantsFrequency?: number;
  /** `control:gleba_stone:frequency`, read by the stone overlay. */
  readonly stoneFrequency?: number;
  /** `control:gleba_stone:size`. */
  readonly stoneSize?: number;
  /** `control:gleba_stone:richness`. */
  readonly stoneRichness?: number;
  /** `control:gleba_plants:size`, read by the plants. */
  readonly plantsSize?: number;
  /** `control:gleba_cliff:frequency`, read by the cliffs. */
  readonly cliffFrequency?: number;
  /** `control:gleba_cliff:size`, the cliffs' continuity; 0 turns them off. */
  readonly cliffContinuity?: number;
  /** `control:gleba_enemy_base:frequency`, read by the pentapod nests. */
  readonly enemyFrequency?: number;
  /** `control:gleba_enemy_base:size`; 0 turns the nests off. */
  readonly enemySize?: number;
}

export interface GlebaRenderRequest extends CommonRenderRequest {
  readonly planet: "gleba";
  /**
   * Optional, and `writeGlebaParams` substitutes the neutral 1 for anything
   * absent. The module does NOT default these; the Rust `Default` is 0.
   */
  readonly glebaControls?: GlebaControls;
}

export type WasmRenderRequest =
  | FulgoraRenderRequest
  | VulcanusRenderRequest
  | NauvisRenderRequest
  | AquiloRenderRequest
  | GlebaRenderRequest;

/**
 * `f32(f32(a / 180) * f32(PI))`, then the GAME's `sin`/`cos` - the narrowing
 * lattice `startingSpotAtAngle` needs (#279).
 *
 * `(a / 180) * PI32` is in that order on purpose: `a * (PI32 / 180)` is a
 * different number, because `PI32 / 180` is not exact.
 *
 * The sine and cosine are the game's own polynomial from `../gameTrig`, not
 * `Math.sin`: the two differ by one ULP on about 5% of inputs (#531). They use
 * no libm, so V8 and the WASM module agree, and the #270 rule still holds -
 * the values are computed here and cross the boundary as numbers.
 */
function trigOf(angleDegrees: number): { sin: number; cos: number } {
  const radians = f32(f32(angleDegrees / 180) * f32(Math.PI));
  return { sin: gameSin(radians), cos: gameCos(radians) };
}

/**
 * Fulgora's two bearings' sine and cosine, computed HERE and sent as values.
 *
 * A one-ULP `sin` difference lands straight in `startingSpotAtAngle`, and #270
 * measured that V8 and the libm `wasm32-unknown-unknown` links really do
 * disagree, in a place `cargo test` on the host cannot see. Every call site's
 * angle is a per-render constant, so lifting the trig out costs nothing and
 * closes the question instead of bounding it.
 *
 * **Every step is narrowed to f32, and this must stay token-for-token identical
 * to `fulgoraShared.ts`** (#279), which #371 deleted - the port is
 * `crates/fmw-noise/src/expressions/fulgora_shared.rs`. The Rust side reads `spot.trig.sin` straight
 * into the arithmetic without re-narrowing, so an un-narrowed value sent from
 * here would make the WASM render differ from the TypeScript one - which is
 * precisely what tier 3's byte-identical RGBA comparison exists to catch, and it
 * would be a real divergence rather than a test problem.
 *
 * The bearing is `f32(f32(seed0) / 360)` degrees and the vault sits at
 * `f32(angle + 180)`. **The game holds `map_seed` as an f32 before it divides**
 * (#531): `f32(seed0 / 360)` rounds once and matched the game on 463 of 606
 * probed seeds, `f32(f32(seed0) / 360)` on all 606. The two differ whenever the
 * seed is above 2^24 and does not fit an f32.
 */
export function bearingTrig(seed0: number): {
  sinStart: number;
  cosStart: number;
  sinVault: number;
  cosVault: number;
} {
  const angle = f32(f32(seed0) / 360);
  const start = trigOf(angle);
  const vault = trigOf(f32(angle + 180));
  return {
    sinStart: start.sin,
    cosStart: start.cos,
    sinVault: vault.sin,
    cosVault: vault.cos,
  };
}

/** `vulcanus_starting_direction`, `vulcanus_ashlands_angle` and `vulcanus_mountains_angle`. */
function vulcanusAngles(seed0: number): {
  direction: number;
  ashlands: number;
  mountains: number;
} {
  const direction = -1 + 2 * (seedSmall(seed0) & 1);
  const ashlands = f32(seedNormalized(seed0) * 3600);
  return { direction, ashlands, mountains: f32(ashlands + f32(120 * direction)) };
}

/**
 * The bearing of `demolisher_starting_area`:
 * `vulcanus_mountains_angle - 5 * vulcanus_starting_direction`. The engine does
 * not read it, so it is not one of the ten below; the build area finder does
 * (`src/noise/buildAreas/demolisherStart.ts`).
 */
export function demolisherStartTrig(seed0: number): { sin: number; cos: number } {
  const { direction, mountains } = vulcanusAngles(seed0);
  return trigOf(f32(mountains - f32(5 * direction)));
}

/**
 * Vulcanus's TEN bearings, in the order `fmw_wasm::abi::VulcanusBearing` names
 * them.
 *
 * The order is load-bearing and the enum on the Rust side exists so neither
 * half has to remember it: two of these swapped produces a perfectly plausible
 * planet with its biomes rotated, which no bound and no smoke test would catch.
 *
 * The narrowings differ per group and are transcribed from the call sites
 * rather than normalised. The TypeScript files named below went in #371; their
 * ports under `crates/fmw-noise/src/expressions/` keep the same narrowings:
 *
 * - the three SPAWN angles are narrowed by `vulcanusSpawn.ts`, with
 *   `f32(120 * direction)` narrowed separately before the add;
 * - the volcano-spot disc is the mountains angle unchanged, and the protector
 *   is `f32(mountainsAngle + 180 * direction)` (#531). It used to be sent
 *   **un-narrowed**, "as `vulcanusBiomes.ts` writes it", but the game narrows
 *   the sum like every other step of its noise machine: the un-narrowed form
 *   matched the game's protector angle on 567 of 606 probed seeds and this form
 *   on all 606. `180 * direction` is exactly +-180, so only the sum rounds;
 * - the five RESOURCE angles narrow the offset and then the sum, as
 *   `vulcanusResources.ts` writes them.
 *
 * Normalising those three styles into one would change five of the ten values.
 * (Since #531 the protector has the same shape as the resource angles, with an
 * offset of 180.)
 */
export function vulcanusBearingTrig(seed0: number): { sin: number; cos: number }[] {
  const { direction, ashlands, mountains } = vulcanusAngles(seed0);
  const basalts = f32(ashlands + f32(240 * direction));
  const offset = (base: number, degrees: number): number => f32(base + f32(degrees * direction));

  return [
    trigOf(ashlands),
    trigOf(mountains),
    trigOf(basalts),
    // The volcano disc sits at the mountains bearing; the protector is mirrored
    // across it and its sum is narrowed to f32 (#531).
    trigOf(mountains),
    offsetTrig(mountains, 180),
    offsetTrig(basalts, -10),
    offsetTrig(ashlands, 15),
    offsetTrig(mountains, -20),
    offsetTrig(mountains, 10),
    offsetTrig(mountains, 30),
  ];

  function offsetTrig(base: number, degrees: number): { sin: number; cos: number } {
    return trigOf(offset(base, degrees));
  }
}

/**
 * Aquilo's three bearings, in the order the block carries them: crude oil,
 * lithium brine, fluorine vent.
 *
 * `aquilo_angle = map_seed_normalized * 3600`, narrowed to f32, then `+ 120`
 * and `+ 240`, each sum narrowed. The fluorine vent's two cones share the
 * third bearing.
 */
export function aquiloBearingTrig(seed0: number): { sin: number; cos: number }[] {
  const base = f32(seedNormalized(seed0) * 3600);
  return [trigOf(base), trigOf(f32(base + 120)), trigOf(f32(base + 240))];
}

/**
 * Write a request into `target`, returning the bytes written.
 *
 * The return value is the LENGTH of this request, not the buffer's capacity -
 * a Fulgora request is 128 bytes and a Vulcanus one is 376, and the module is
 * handed the length so it can check the declared block against what arrived.
 */
export function encodeRenderRequest(target: Uint8Array, req: WasmRenderRequest): number {
  const planet = req.planet;
  if (!Object.hasOwn(PLANET, planet)) {
    throw new Error(`unknown planet ${String(planet)} in render request`);
  }
  // Each planet names its own block. A planet added to `PLANET` without an arm
  // here throws rather than being sent Fulgora's layout.
  let paramsBytes: number;
  if (planet === "vulcanus") paramsBytes = VULCANUS_PARAMS_BYTES;
  else if (planet === "nauvis") paramsBytes = NAUVIS_PARAMS_BYTES;
  else if (planet === "fulgora") paramsBytes = FULGORA_PARAMS_BYTES;
  else if (planet === "aquilo") paramsBytes = AQUILO_PARAMS_BYTES;
  else if (planet === "gleba") paramsBytes = GLEBA_PARAMS_BYTES;
  else throw new Error(`no params layout for planet ${String(planet)} in render request`);
  const total = COMMON_BYTES + paramsBytes;
  if (target.byteLength < total) {
    throw new RangeError(
      `WASM ${planet} request needs ${String(total)} bytes, target has ${String(target.byteLength)}`,
    );
  }
  const view = new DataView(target.buffer, target.byteOffset, total);

  view.setUint32(0, MAGIC, true);
  view.setUint32(4, ABI_VERSION, true);
  view.setUint32(8, PLANET[planet], true);
  view.setUint32(12, VIEW[req.view ?? "landmask"], true);
  // `setUint32` takes the number modulo 2^32, so a surface seed above 2^31 -
  // which is the normal case - writes its true bit pattern rather than
  // saturating. Fulgora's own seed for map seed 123456 is 2,967,702,466.
  view.setUint32(16, req.seed0, true);
  view.setUint32(20, req.width, true);
  view.setUint32(24, req.height, true);
  view.setUint32(28, paramsBytes, true);
  view.setFloat64(32, req.originX, true);
  view.setFloat64(40, req.originY, true);
  view.setFloat64(48, req.tilesPerPixel, true);
  const accuracy = req.accuracy ?? "high";
  if (!Object.hasOwn(ACCURACY, accuracy)) {
    throw new Error(`unknown accuracy ${String(accuracy)} in render request`);
  }
  view.setUint32(ACCURACY_OFFSET, ACCURACY[accuracy], true);
  // The padding word after it, written so a reused buffer cannot leak a
  // previous request's bytes into it.
  view.setUint32(ACCURACY_OFFSET + 4, 0, true);

  if (planet === "vulcanus") {
    writeVulcanusParams(view, req as VulcanusRenderRequest);
  } else if (planet === "nauvis") {
    writeNauvisParams(view, req as NauvisRenderRequest);
  } else if (planet === "fulgora") {
    writeFulgoraParams(view, req as FulgoraRenderRequest);
  } else if (planet === "aquilo") {
    writeAquiloParams(view, req as AquiloRenderRequest);
  } else if (planet === "gleba") {
    writeGlebaParams(view, req as GlebaRenderRequest);
  } else {
    throw new Error(`no params writer for planet ${String(planet)} in render request`);
  }
  return total;
}

/**
 * Nauvis's block: eight climate levers, the tree overlay's four, the rock
 * overlay's two, its sweep box, the enemy overlay's two, then the cliff
 * overlay's five, its own query box, then the resource overlay's eighteen. No
 * trig, and two boxes.
 *
 * No trig because Nauvis reaches no `starting_spot_at_angle` - it is the one
 * planet whose whole chain is free of transcendentals, so nothing has to be
 * computed in V8 and handed across (#270).
 *
 * The tree overlay needs no box at all, which is a property of trees rather
 * than an omission: it reads its density FIELD at a one-cell border in world
 * coordinates instead of reading neighbouring image pixels. The rock and enemy
 * overlays do read the image - their 3x3 marks straddle seams - and because
 * both marks are symmetric and the same size, ONE box covers them both. The
 * cliff overlay needs its own, because its block spans `px - 2 ..= px + 1`:
 * asymmetric, and the two directions cross.
 */
function writeNauvisParams(view: DataView, req: NauvisRenderRequest): void {
  const p = COMMON_BYTES;
  view.setFloat64(p, req.waterLevel, true);
  view.setFloat64(p + 8, req.segmentationMultiplier, true);
  view.setFloat64(p + 16, req.moistureFrequency, true);
  view.setFloat64(p + 24, req.moistureBias, true);
  view.setFloat64(p + 32, req.auxFrequency, true);
  view.setFloat64(p + 40, req.auxBias, true);
  view.setFloat64(p + 48, req.startingAreaMoistureSize, true);
  view.setFloat64(p + 56, req.startingAreaMoistureFrequency, true);
  view.setFloat64(p + 64, req.temperatureFrequency, true);
  view.setFloat64(p + 72, req.temperatureBias, true);
  view.setFloat64(p + 80, req.treesFrequency, true);
  view.setFloat64(p + 88, req.treesSize, true);
  view.setFloat64(p + 96, req.rocksFrequency, true);
  view.setFloat64(p + 104, req.rocksSize, true);
  const sweep = req.placementSweepBox ?? {
    x0: req.originX,
    y0: req.originY,
    x1: req.originX + req.width * req.tilesPerPixel,
    y1: req.originY + req.height * req.tilesPerPixel,
  };
  view.setFloat64(p + 112, sweep.x0, true);
  view.setFloat64(p + 120, sweep.y0, true);
  view.setFloat64(p + 128, sweep.x1, true);
  view.setFloat64(p + 136, sweep.y1, true);
  view.setFloat64(p + 144, req.enemyFrequency, true);
  view.setFloat64(p + 152, req.enemySize, true);
  view.setFloat64(p + 160, req.cliffFrequency, true);
  view.setFloat64(p + 168, req.cliffContinuity, true);
  view.setFloat64(p + 176, req.cliffElevation0, true);
  view.setFloat64(p + 184, req.cliffElevationInterval, true);
  view.setFloat64(p + 192, req.cliffRichness, true);
  const cells = req.cellQueryBox ?? {
    x0: req.originX,
    y0: req.originY,
    x1: req.originX + req.width * req.tilesPerPixel,
    y1: req.originY + req.height * req.tilesPerPixel,
  };
  view.setFloat64(p + 200, cells.x0, true);
  view.setFloat64(p + 208, cells.y0, true);
  view.setFloat64(p + 216, cells.x1, true);
  view.setFloat64(p + 224, cells.y1, true);
  if (req.resourceLevers.length !== 6) {
    throw new Error(`resourceLevers must hold 6 entries, got ${req.resourceLevers.length}`);
  }
  for (let i = 0; i < 6; i++) {
    const at = p + 232 + i * 24;
    view.setFloat64(at, req.resourceLevers[i][0], true);
    view.setFloat64(at + 8, req.resourceLevers[i][1], true);
    view.setFloat64(at + 16, req.resourceLevers[i][2], true);
  }

  // The starting points. An empty list is legal and means the origin, which is
  // what the module does with a zero count and what the game's own default is.
  // Refusing an over-long list is deliberate: silently dropping points past the
  // cap would move `distanceFromNearestPoint` and render a subtly wrong planet.
  const spawn = req.startingPositions ?? [];
  if (spawn.length > NAUVIS_MAX_STARTING_POINTS) {
    throw new Error(
      `startingPositions holds ${spawn.length} points, over the ABI cap of ${NAUVIS_MAX_STARTING_POINTS}`,
    );
  }
  view.setFloat64(p + 376, spawn.length, true);
  for (let i = 0; i < NAUVIS_MAX_STARTING_POINTS; i++) {
    const at = p + 384 + i * 16;
    const pt = spawn[i];
    view.setFloat64(at, pt ? pt.x : 0, true);
    view.setFloat64(at + 8, pt ? pt.y : 0, true);
  }
  view.setFloat64(p + NAUVIS_STARTING_AREA_RADIUS_OFFSET, req.startingAreaRadius, true);

  const overrides = req.overrides ?? {};
  let bits = 0;
  for (const [flag, bit] of Object.entries(NAUVIS_OVERRIDE_BITS)) {
    if (overrides[flag as keyof typeof NAUVIS_OVERRIDE_BITS]) bits += bit;
  }
  view.setFloat64(
    p + NAUVIS_ELEVATION_OFFSET,
    NAUVIS_ELEVATION[overrides.elevation ?? "nauvis"],
    true,
  );
  view.setFloat64(p + NAUVIS_ELEVATION_OFFSET + 8, bits, true);
}

/**
 * Aquilo's block: six levers, three bearings' trig and the placement sweep box
 * (written, but unread since #492).
 * See `fmw_wasm::abi` for the table.
 */
function writeAquiloParams(view: DataView, req: AquiloRenderRequest): void {
  const p = COMMON_BYTES;
  const c = req.aquiloResourceControls ?? {};
  // The ONE place an absent Aquilo slider becomes the neutral 1.
  [c.crudeOil, c.lithiumBrine, c.fluorineVent].forEach((lever, i) => {
    view.setFloat64(p + i * 16, lever?.frequency ?? 1, true);
    view.setFloat64(p + 8 + i * 16, lever?.size ?? 1, true);
  });
  aquiloBearingTrig(req.seed0).forEach((t, i) => {
    view.setFloat64(p + 48 + i * 16, t.sin, true);
    view.setFloat64(p + 56 + i * 16, t.cos, true);
  });
  const box = req.placementSweepBox ?? {
    x0: req.originX,
    y0: req.originY,
    x1: req.originX + req.width * req.tilesPerPixel,
    y1: req.originY + req.height * req.tilesPerPixel,
  };
  view.setFloat64(p + 96, box.x0, true);
  view.setFloat64(p + 104, box.y0, true);
  view.setFloat64(p + 112, box.x1, true);
  view.setFloat64(p + 120, box.y1, true);
}

/**
 * Gleba's block: six levers and no trig. Gleba's sines are per position (the
 * spiral bridges), so the module computes them itself with the game's own
 * polynomial (#531), which touches no libm. See `fmw_wasm::abi` for the table.
 */
function writeGlebaParams(view: DataView, req: GlebaRenderRequest): void {
  const p = COMMON_BYTES;
  const c = req.glebaControls ?? {};
  // The ONE place an absent Gleba slider becomes the neutral 1.
  view.setFloat64(p, c.waterFrequency ?? 1, true);
  view.setFloat64(p + 8, c.waterSize ?? 1, true);
  view.setFloat64(p + 16, c.plantsFrequency ?? 1, true);
  view.setFloat64(p + 24, c.stoneFrequency ?? 1, true);
  view.setFloat64(p + 32, c.stoneSize ?? 1, true);
  view.setFloat64(p + 40, c.stoneRichness ?? 1, true);
  view.setFloat64(p + 48, c.plantsSize ?? 1, true);
  view.setFloat64(p + 56, c.cliffFrequency ?? 1, true);
  view.setFloat64(p + 64, c.cliffContinuity ?? 1, true);
  view.setFloat64(p + 72, c.enemyFrequency ?? 1, true);
  view.setFloat64(p + 80, c.enemySize ?? 1, true);
}

function writeFulgoraParams(view: DataView, req: FulgoraRenderRequest): void {
  const trig = bearingTrig(req.seed0);
  const p = COMMON_BYTES;
  view.setFloat64(p, req.islandsFrequency, true);
  view.setFloat64(p + 8, req.islandsSize, true);
  view.setFloat64(p + 16, trig.sinStart, true);
  view.setFloat64(p + 24, trig.cosStart, true);
  view.setFloat64(p + 32, trig.sinVault, true);
  view.setFloat64(p + 40, trig.cosVault, true);
  // The ONE place an absent scrap or cliff slider becomes the neutral 1. See the field
  // docs on `FulgoraRenderRequest`.
  view.setFloat64(p + 48, req.scrapFrequency ?? 1, true);
  view.setFloat64(p + 56, req.scrapSize ?? 1, true);
  view.setFloat64(p + 64, req.cliffFrequency ?? 1, true);
  view.setFloat64(p + 72, req.cliffContinuity ?? 1, true);
}

function writeVulcanusParams(view: DataView, req: VulcanusRenderRequest): void {
  const p = COMMON_BYTES;
  view.setFloat64(p, req.volcanismFrequency, true);
  view.setFloat64(p + 8, req.volcanismSize, true);
  view.setFloat64(p + 16, req.temperatureBias, true);
  // The four resource controls in tungsten / coal / calcite / sulfur order,
  // frequency then size. The Rust struct names them, so a swapped pair here is
  // a wrong slider rather than a decode error.
  const levers = [req.tungstenOre, req.vulcanusCoal, req.calcite, req.sulfuricAcidGeyser];
  levers.forEach((lever, i) => {
    view.setFloat64(p + 24 + i * 16, lever.frequency, true);
    view.setFloat64(p + 32 + i * 16, lever.size, true);
  });
  vulcanusBearingTrig(req.seed0).forEach((t, i) => {
    view.setFloat64(p + 88 + i * 16, t.sin, true);
    view.setFloat64(p + 96 + i * 16, t.cos, true);
  });
  // The two world boxes, each defaulting to the request's own pixel box. Only
  // the views that read one consult it; every other view leaves both inert
  // rather than absent, so the block has one length per planet and
  // `BadParamsLength` stays a real check.
  const pixelBox = {
    x0: req.originX,
    y0: req.originY,
    x1: req.originX + req.width * req.tilesPerPixel,
    y1: req.originY + req.height * req.tilesPerPixel,
  };
  const writeBox = (at: number, box: typeof pixelBox): void => {
    view.setFloat64(at, box.x0, true);
    view.setFloat64(at + 8, box.y0, true);
    view.setFloat64(at + 16, box.x1, true);
    view.setFloat64(at + 24, box.y1, true);
  };
  writeBox(p + 248, req.cellQueryBox ?? pixelBox);
  writeBox(p + 280, req.placementSweepBox ?? pixelBox);
}
