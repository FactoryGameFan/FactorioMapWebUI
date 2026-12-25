import { readFileSync } from "node:fs";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { afterAll, describe, expect, it } from "vite-plus/test";

import {
  RECORDING,
  consultedCount,
  expectFrozen,
  expectRecordedRows,
  flushRecording,
  foldPixels,
  frozenCount,
} from "./tier3Frozen";

import { withDiffArtifacts } from "./diffArtifacts";
import { decodePng } from "./oracle/decodePng";
import realSurface from "./fixtures/oracle-vulcanus-real-surface.seed123456.json";
import { createRenderCache } from "./renderCache";
import { planTiles, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import { compileEngine, instantiateEngine } from "../src/noise/wasm/engine";
import { CLIFF_MAP_COLOR } from "../src/noise/cliffs/cliffCatalog";
import { ROCK_MAP_COLOR } from "../src/noise/rocks/rockCatalog";
import { VULCANUS_RESOURCE_CATALOG } from "../src/noise/resources/vulcanusResourceCatalog";
import type { VulcanusResourceControls } from "../src/noise/eval/ctx";
import {
  ENGINE_REQUIRED,
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";

/**
 * Tier 3 for Vulcanus (#225): the Rust engine's terrain render against the
 * TypeScript one, and both against the game's own preview PNG.
 *
 * The Fulgora counterpart is `wasmFulgoraRenderParity.spec.ts`, and this follows
 * its shape deliberately - the two arms of tier 3 answer different questions and
 * neither substitutes for the other:
 *
 * - **WASM against TypeScript** must be BYTE-IDENTICAL. It says the port did not
 *   change behaviour, which is what makes the engine a speed choice rather than
 *   a behaviour switch, and it is what lets `runRenderRequest` dispatch to
 *   whichever path is available without a window in which the answer is wrong.
 * - **WASM against the game's PNG** says how far both ports sit from the game.
 *   Because the first arm holds, that count must be EXACTLY the TypeScript's
 *   number rather than merely under a bound.
 *
 * The seed here is a SURFACE seed, and getting that wrong is the failure that
 * looks like a broken port. `oracle-preview-vulcanus-terrain.seed123456.png`
 * comes from `--generate-map-preview --map-gen-seed 123456`, and the game
 * derives Vulcanus's surface seed as `mapSeed + crc32("vulcanus")`.
 */
const FIXTURES = join(import.meta.dirname, "fixtures");
const SIZE = 1024;

/**
 * The tier-3 freeze section for this spec. See `tier3Frozen.ts`.
 *
 * Every render below is checked against a frozen checksum. #227 has now
 * deleted the TypeScript arm, so that is the only check left: with the Vulcanus
 * branch gone, `runRenderRequest(req)` with the engine left off no longer
 * returns a second opinion, it refuses. Had the freeze not landed first, the
 * comparison would have passed while grading nothing.
 */
const SECTION = "vulcanus:render";

/**
 * Rows this spec must record, as a literal - the same guard tier 2 documents:
 * adding a case makes a record run DROP the section until this is updated.
 *
 * 4 terrain windows + 5 routed views + 4 rocks + 5 resources + 4 composite
 * + 4 cliffs.
 *
 * The three `renderTiled` helpers are NOT here: every one of their calls passes
 * the engine, so they compare tiled against whole rather than Rust against
 * TypeScript, and the deletion leaves them intact.
 */
const ROWS = 26;

expectRecordedRows(SECTION, ROWS);
afterAll(flushRecording);

/** Freeze one render, and compare the two arms while both exist. */
/**
 * `ts` is omitted where #227 deleted the TypeScript renderer this block used to
 * compare against - see `tier3Frozen.ts`. The engine's fold is still graded
 * against the frozen value captured while the two demonstrably agreed.
 */
function freeze(
  label: string,
  name: string,
  wasm: ArrayLike<number>,
  ts?: ArrayLike<number>,
): void {
  expectFrozen(SECTION, label, name, foldPixels(wasm), ts && foldPixels(ts));
}

/** `surfaceSeedForPlanet("vulcanus", 123456)`. */
const VULCANUS_SURFACE_SEED = 1249936247;

/**
 * Pixels that differ from the game's terrain-only capture, out of all
 * 1,048,576, with nothing masked and the render's ore levers matching the
 * capture's: 99.9993% agreement.
 *
 * **Until 2026-09-16 this was 10,610, and 10,603 of those were the render's
 * ore levers, not its terrain.** The capture forces the four Vulcanus resource
 * controls to size 0, and a request that names no `vulcanusResourceControls`
 * defaults every one to size 1. The game gates each ore's probability on
 * `control:<ore>:size > 0`, and the tile stack paints jagged ground, soil-light
 * and cracks-warm from those same ore fields - so the render drew every ore
 * patch's halo tiles and the game, with ore off, drew none. Measured before
 * the request was changed: 88% of the 10,610 sat exactly on the render's own
 * ore footprint (1.6% of the image), 99% within 16 tiles of it, and every
 * cluster over 100 pixels was one patch. Eric saw it in the diff image.
 *
 * Before that, until 2026-09-14, it was 12,423 of 929,686 compared with
 * 118,890 rock and cliff pixels masked; the terrain-only re-capture showed
 * 3,593 of those were lichen-tree tints. The "1.50% under the old mask against
 * 0.95% elsewhere" that re-capture left unexplained was this: ore patches are
 * where rocks are removed, so the masked region held more halo than the rest.
 *
 * What remains is seven single pixels, each a swap between two dark volcanic
 * tiles. Not diagnosed, and this does not bless them; freezing the count is
 * what makes a change to it a finding. Note what this pairing cannot see: with
 * ore off on both sides, the ore-halo tiles themselves are graded against
 * nothing, because the only game image that has them has ore drawn on top.
 *
 * **7 -> 1 on 2026-10-18 (#451)**, when the terrain sweep started evaluating
 * each tile through the game's CHUNK-GRID noise path, the one its own preview
 * uses, including the basalt-lakes multisample's same-chunk 33rd column. Six
 * of the seven were the point path's rounding.
 *
 * **1 -> 0 on 2026-11-24 (#521)**, when every Vulcanus expression layer was
 * rounded to f32 one step at a time, as the game evaluates it. The last pixel
 * was a volcanic-cracks / volcanic-cracks-warm swap; the point-kernel test in
 * `crates/fmw-noise/src/fixtures.rs` now has cracks equal to the game's score
 * to the ULP, and the spawn and biome chains are what flipped the winner.
 *
 * **0 -> 39,950 on 2026-11-26, and the PNG is now a reference, not the
 * target.** The render runs tile correction at one tile per pixel, as a real
 * surface does and the game's preview does not, so it now draws what a
 * player's map shows (`crates/fmw-noise/src/tiles/vulcanus_correction.rs`).
 * The 39,950 pixels are where correction changed a tile's colour: the raw
 * argmax still matches this PNG at every pixel. They are where the real
 * surface differs from the PNG: an uncommitted real capture of this whole
 * 1024 x 1024 window (one radius request) differs from the PNG at 39,949
 * pixels, and from our render at 3, all at its left edge. Inside the committed
 * real-surface window the test below pins it pixel by pixel.
 */
const DIFFERING_PX = 39950;

/**
 * The count the same comparison reports with the ore levers left at their
 * defaults - i.e. mismatched against the capture. Asserted as a control so the
 * levers stay load-bearing: if this ever equals `DIFFERING_PX`, the request has
 * stopped carrying them and the comparison has gone vacuous on that axis.
 *
 * 10,610 -> 10,605 on 2026-10-18 with the grid path (#451), five fewer in
 * the same change that took `DIFFERING_PX` from 7 to 1. Which five was not
 * checked pixel by pixel.
 *
 * 10,605 -> 10,636 on 2026-11-24 with #521's f32 rounding. This arm compares
 * a deliberately mismatched render, so the count only has to stay far from
 * `DIFFERING_PX`; its drift with the arithmetic is not a finding.
 *
 * 10,636 -> 50,383 on 2026-11-26 with tile correction, which adds its own
 * 39,950 pixels on top of the ore halo's 10,636, less 203 where the two
 * overlap.
 *
 * 50,383 -> 50,094 on 2026-12-24 (#22): the ground at a tungsten patch's edge
 * now reads the ore's own penalty draw, so the halo is a little smaller.
 */
const DIFFERING_PX_AT_DEFAULT_LEVERS = 50094;

/** The capture's own setting: `--map-gen-settings` with each of these at size 0. */
const ORE_LEVERS_OFF: VulcanusResourceControls = {
  tungstenOre: { frequency: 1, size: 0 },
  vulcanusCoal: { frequency: 1, size: 0 },
  calcite: { frequency: 1, size: 0 },
  sulfuricAcidGeyser: { frequency: 1, size: 0 },
};

/**
 * Cliff pixels the overlay paints over terrain, per window, in `WINDOWS` order.
 *
 * Frozen rather than bounded, for the reason every count in this port is: a
 * bound wide enough to be safe is wide enough to swallow a change worth several
 * cells. Both renderers produce these, because the comparison above is
 * byte-identity.
 *
 * `tall, coarse` was 1379 before #414. The one pixel is tile (-2008, 1008), a
 * cliff over a tungsten patch that the engine's removal geometry takes out.
 * That window's terrain, resource and rock renders did not move, and the
 * composite count below held, because the ore now shows where the cliff was.
 *
 * `square at origin`, the one window at one tile per pixel, went 640 -> 419 on
 * 2026-12-24 (#22): a cliff there is now painted over its own box, not a 4 x 4
 * block. `wasmVulcanusEntityParity.spec.ts` grades that against a real surface.
 * It went 419 -> 431 on 2026-12-25 (#84): the window reaches negative y, where two
 * orientations cover one row more (`StandingCliff::footprint`).
 */
const CLIFF_PIXELS_PER_WINDOW = [431, 572, 1378, 48];

/**
 * Rock pixels the overlay paints over terrain, per window, in `WINDOWS` order.
 *
 * Frozen for the same reason the cliff counts are. Unlike the resource overlay
 * below, rocks are dense enough that every one of the four windows carries
 * them, so this list needs no window set of its own.
 *
 * `square at origin` went 510 -> 431 on 2026-12-24 (#22), when the rocks at
 * one tile per pixel started coming from the game's own generator.
 */
const ROCK_PIXELS_PER_WINDOW = [431, 54, 106, 96];

/**
 * Overlay pixels the `all` composite paints over terrain, per window.
 *
 * Larger than the rock and cliff counts added together in the windows where an
 * overlay covers another's pixels - which is the point of asserting it
 * separately rather than deriving it.
 *
 * `square at origin` went 1041 -> 839 on 2026-12-24 with the two above (#22),
 * and 839 -> 847 on 2026-12-25 with the cliffs (#84).
 */
const ALL_PIXELS_PER_WINDOW = [847, 620, 1435, 124];

let compiled: WebAssembly.Module | undefined;
async function engine() {
  compiled ??= await compileEngine(
    readFileSync(join(import.meta.dirname, "../src/noise/wasm/engine.wasm")),
  );
  return instantiateEngine(compiled);
}

/**
 * Each whole-window render, drawn once per run and copied out on every read.
 * The resource view of `coarse, all four entries` is the costly one, and four
 * tests read it. Keyed on the whole request - see `renderCache.ts` for why
 * that matters here of all places. Worker tiles and the three 1024 renders
 * below are not routed through it: no two of them share a request.
 */
const render = createRenderCache();

function reference(name: string): { width: number; height: number; rgb: Uint8Array } {
  const bytes = new Uint8Array(readFileSync(join(FIXTURES, name)));
  return decodePng(bytes, (b) => new Uint8Array(inflateSync(b)));
}

interface Window {
  readonly label: string;
  readonly width: number;
  readonly height: number;
  readonly originX: number;
  readonly originY: number;
  readonly tilesPerPixel: number;
}

/**
 * Four windows that vary every geometry field INDEPENDENTLY.
 *
 * Varying them together would leave a swapped width and height, or an origin
 * folded into the wrong axis, indistinguishable from a correct render - which is
 * the same reason the Fulgora spec uses a non-square window and a fractional
 * origin rather than four scaled squares.
 */
const WINDOWS: Window[] = [
  {
    label: "square at origin",
    width: 64,
    height: 64,
    originX: -32,
    originY: -32,
    tilesPerPixel: 1,
  },
  {
    label: "wide, offset",
    width: 96,
    height: 24,
    originX: 512.5,
    originY: -1024.25,
    tilesPerPixel: 1,
  },
  { label: "tall, coarse", width: 24, height: 96, originX: -2048, originY: 768, tilesPerPixel: 8 },
  {
    label: "fine, far field",
    width: 48,
    height: 32,
    originX: 3000.75,
    originY: -2999.5,
    tilesPerPixel: 0.5,
  },
];

function request(w: Window): ElevationRenderRequest {
  return {
    id: 1,
    planet: "vulcanus",
    view: "terrain",
    seed0: VULCANUS_SURFACE_SEED,
    width: w.width,
    height: w.height,
    originX: w.originX,
    originY: w.originY,
    tilesPerPixel: w.tilesPerPixel,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [{ x: 0, y: 0 }],
  };
}

describe("the WASM engine renders Vulcanus terrain to its frozen bytes", () => {
  it("matches its frozen bytes across four windows", async () => {
    const e = await engine();
    for (const w of WINDOWS) {
      const req = request(w);
      const wasm = render(req, e);
      expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
      freeze(w.label, "terrain", wasm);
    }
  }, 300000);

  /**
   * Anti-vacuity for the comparison above: the four windows must actually
   * contain more than one tile colour, or "identical" would be satisfied by two
   * renderers that both painted a flat field.
   *
   * Checked per window rather than over the union, because one rich window would
   * otherwise cover for three flat ones.
   */
  it("each of those windows carries several distinct colours", async () => {
    const e = await engine();
    for (const w of WINDOWS) {
      const px = render(request(w), e);
      const distinct = new Set<number>();
      for (let i = 0; i < px.length; i += 4) {
        distinct.add((px[i] << 16) | (px[i + 1] << 8) | px[i + 2]);
      }
      expect(distinct.size, `${w.label}: distinct colours`).toBeGreaterThan(2);
    }
  }, 300000);

  /**
   * Every Vulcanus view now goes through the engine, and the ones that do not
   * are the ones the planet cannot have.
   *
   * This test used to assert the opposite - that `rocks`, `resources` and `all`
   * stayed on the TypeScript path - and it is what would have gone red if they
   * had moved without being graded. They have moved, and the three describe
   * blocks below are what grades them.
   *
   * The land mask and the scrap footprint are still refused, and by STATUS
   * rather than by falling back: Vulcanus has no ocean and no scrap, so those
   * views are meaningless here rather than merely unimplemented.
   */
  it("routes every view the planet has through the engine", async () => {
    const e = await engine();
    const w = WINDOWS[0] as Window;
    for (const view of ["terrain", "cliffs", "rocks", "resources", "all"] as const) {
      const composite = { ...request(w), view };
      const withEngine = render(composite, e);

      // This used to render the same request twice - once with the engine and
      // once without - and assert the two agreed. #227 makes that the sharper
      // statement it was always standing in for: with no TypeScript left to
      // fall back to, a view that reaches the engine is exactly a view that
      // REFUSES to render without one. A view that quietly returned pixels here
      // would be a view the module still serves off some other path.
      expect(() => runRenderRequest(composite), `${view}: must need the engine`).toThrow(
        ENGINE_REQUIRED,
      );

      // Prefixed: this block sweeps WINDOWS[0] through every view, so a bare
      // window label would collide with the per-view blocks below.
      freeze(`routes ${view}`, view, withEngine);
    }

    // And `all` really does differ from bare terrain here, so the assertion
    // above is not comparing two copies of the same picture.
    const all = render({ ...request(w), view: "all" }, e);
    const terrain = render(request(w), e);
    expect(Array.from(all)).not.toEqual(Array.from(terrain));
  }, 300000);
});

/** How many pixels of `overlay` are not the colour `terrain` has there. */
function paintedOver(overlay: Uint8ClampedArray, terrain: Uint8ClampedArray): number {
  let n = 0;
  for (let i = 0; i < overlay.length; i += 4) {
    if (
      overlay[i] !== terrain[i] ||
      overlay[i + 1] !== terrain[i + 1] ||
      overlay[i + 2] !== terrain[i + 2]
    ) {
      n++;
    }
  }
  return n;
}

const isColor = (px: Uint8ClampedArray, i: number, c: readonly number[]): boolean =>
  px[i] === c[0] && px[i + 1] === c[1] && px[i + 2] === c[2];

/**
 * Tier 3 for the ROCK overlay - the first of the two views that carry the
 * placement roll across the boundary.
 *
 * The roll is what makes this different from every earlier view: the module
 * seeds taus88 per 32-tile chunk and resolves a whole chunk at a time, so a
 * mis-ported chunk seed word or draw order gives an overlay that is uniform,
 * deterministic, plausible, and wrong at every tile. Byte-identity against the
 * TypeScript is what says the stream and the greedy collision pass agree.
 */
describe("the WASM engine renders the Vulcanus rock overlay to its frozen bytes", () => {
  const rockRequest = (w: Window): ElevationRenderRequest => ({ ...request(w), view: "rocks" });

  it("matches its frozen bytes across four windows", async () => {
    const e = await engine();
    for (const w of WINDOWS) {
      const req = rockRequest(w);
      const wasm = render(req, e);
      expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
      freeze(w.label, "rocks", wasm);
    }
  }, 300000);

  /**
   * Anti-vacuity, and the assertion that needs making: byte-identity between
   * two renders that painted NO rocks would be satisfied by an engine whose
   * rock pass never ran.
   *
   * Counted per window and frozen, so a pass that starts placing more or fewer
   * is a finding rather than noise. Every rock pixel must also be the rock
   * colour - a pass that painted the right COUNT of the wrong colour would
   * otherwise slip through.
   */
  it("paints rock pixels in every window, and only rock-coloured ones", async () => {
    const e = await engine();
    const counts: number[] = [];
    for (const w of WINDOWS) {
      const wasm = render(rockRequest(w), e);
      const terrain = render(request(w), e);
      let painted = 0;
      for (let i = 0; i < wasm.length; i += 4) {
        if (isColor(wasm, i, ROCK_MAP_COLOR) && !isColor(terrain, i, ROCK_MAP_COLOR)) painted++;
      }
      expect(painted, `${w.label}: rock pixels`).toBe(paintedOver(wasm, terrain));
      counts.push(painted);
    }
    expect(counts).toEqual(ROCK_PIXELS_PER_WINDOW);
  }, 300000);

  /**
   * Rendering the window as tiles must reproduce the single whole-image render
   * byte for byte, through the ENGINE.
   *
   * This is what the placement sweep box exists to provide, and it is a
   * SECOND box rather than a reuse of the cliff one because the two halos are
   * different shapes - the cliff block is asymmetric and its directions cross,
   * a placement mark is a symmetric 3x3.
   *
   * The second arm is what stops this being vacuous: dropping `fullImage`
   * removes the halo and the tiles must come back DIFFERENT. Measured at 92
   * pixels on this window, so the halo is load-bearing rather than defensive.
   */
  it("tiles to the same bytes as one whole render, and the halo is what makes it so", async () => {
    const e = await engine();
    const w = WINDOWS[2] as Window; // tall, coarse - 8 tiles per pixel
    const whole = render(rockRequest(w), e);

    const full: ImageBox = {
      originX: w.originX,
      originY: w.originY,
      width: w.width,
      height: w.height,
      tilesPerPixel: w.tilesPerPixel,
    };
    const renderTiled = (halo: boolean): Uint8ClampedArray => {
      const tiles = planTiles(full, 8).map((t) => {
        const out = runRenderRequest(
          {
            ...rockRequest(w),
            originX: t.originX,
            originY: t.originY,
            width: t.width,
            height: t.height,
            ...(halo ? { fullImage: full } : {}),
          },
          e,
        );
        return {
          dx: t.dx,
          dy: t.dy,
          width: t.width,
          height: t.height,
          data: new Uint8ClampedArray(out.buffer),
        };
      });
      return stitchTiles(full, tiles);
    };

    expect(Array.from(renderTiled(true))).toEqual(Array.from(whole));
    expect(Array.from(renderTiled(false))).not.toEqual(Array.from(whole));
  }, 300000);
});

/**
 * Tier 3 for the RESOURCE overlay, which has two passes rather than one: the
 * geyser ROLLS and paints a 3x3 mark, the three solid ores THRESHOLD and paint
 * a single pixel each.
 *
 * **This block has its own windows, and it has to.** Ore patches are far
 * sparser than rocks: three of the four windows the rest of this file uses
 * contain no ore at all, so a per-window count over them would read
 * `[0, 0, 53, 0]` and three quarters of the comparison would be vacuous. These
 * five were found by sweeping the map for ore and then varying width, height,
 * origin and tiles-per-pixel independently across what was left, so a swapped
 * width and height or an origin folded into the wrong axis is still visible.
 *
 * Between them the five cover all FOUR catalog entries. Only the last carries
 * geysers, which is why it is here at all - it is the one window that grades
 * the rolled pass.
 */
describe("the WASM engine renders the Vulcanus resource overlay to its frozen bytes", () => {
  const ORE_WINDOWS: Window[] = [
    {
      label: "square on a coal patch",
      width: 64,
      height: 64,
      originX: -64,
      originY: -128,
      tilesPerPixel: 1,
    },
    { label: "wide, offset", width: 96, height: 24, originX: -96, originY: -110, tilesPerPixel: 1 },
    {
      label: "tall, coarse",
      width: 24,
      height: 96,
      originX: -2048,
      originY: 768,
      tilesPerPixel: 8,
    },
    {
      label: "fine, fractional origin",
      width: 48,
      height: 32,
      originX: 140.5,
      originY: -110.25,
      tilesPerPixel: 0.5,
    },
    {
      label: "coarse, all four entries",
      width: 128,
      height: 128,
      originX: 0,
      originY: 0,
      tilesPerPixel: 8,
    },
  ];

  /**
   * Pixels of each catalog entry's `map_color`, per window, in `ORE_WINDOWS`
   * order and then catalog order (tungsten, calcite, coal, geyser).
   *
   * Every solid-ore count fell when the overlay started reading the game's own
   * `random_penalty` roll (#84) - 2755 -> 2586 on the coal patch - and none
   * rose, because `rp <= 1` makes the rolled footprint a subset of the old
   * one. The geyser's 37 did not move; its placement is a different roll.
   *
   * `fine, fractional origin`'s calcite went 6 -> 4 when the overlay started
   * reading the ore field at each pixel's tile rather than at the raw pixel
   * point, as the graded footprint does. The two lost pixels are tile
   * (160, -95), which had been sampled at y = -94.75; the four left are
   * exactly two whole tiles' worth in that row.
   *
   * The coal patch went 2586 -> 2585 on 2026-12-24 (#22), when the ores at one
   * tile per pixel started coming from the game's own generator. That window is
   * inside the real surface `vulcanus_entities_whole_windows` replays, where
   * every coal tile matches.
   *
   * Frozen exact counts rather than "more than zero", for the reason every
   * count in this port is frozen: a bound wide enough to be safe is wide enough
   * to swallow a whole patch. The zeros are real and are what makes the table
   * worth writing out - each window carries a DIFFERENT ore, so a resolver
   * wired to one region field for all three would show up as the same column
   * everywhere.
   */
  const ORE_PIXELS = [
    [0, 0, 2585, 0],
    [0, 0, 1210, 0],
    [47, 0, 0, 0],
    [0, 4, 0, 0],
    [41, 144, 71, 37],
  ];

  const oreRequest = (w: Window): ElevationRenderRequest => ({
    ...request(w),
    view: "resources",
    width: w.width,
    height: w.height,
    originX: w.originX,
    originY: w.originY,
    tilesPerPixel: w.tilesPerPixel,
  });

  it("matches its frozen bytes across five windows", async () => {
    const e = await engine();
    for (const w of ORE_WINDOWS) {
      const req = oreRequest(w);
      const wasm = render(req, e);
      expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
      freeze(w.label, "resources", wasm);
    }
  }, 300000);

  /**
   * Every catalog entry is painted somewhere, in its OWN colour, at a frozen
   * count.
   *
   * Byte-identity above would be satisfied by two renderers that both painted
   * nothing, and by two that both painted the wrong ore - this is the assertion
   * that says which entry landed where.
   */
  it("paints each entry's own map colour, at the counts measured", async () => {
    const e = await engine();
    const table: number[][] = [];
    for (const w of ORE_WINDOWS) {
      const px = render(oreRequest(w), e);
      table.push(
        VULCANUS_RESOURCE_CATALOG.map((entry) => {
          let n = 0;
          for (let i = 0; i < px.length; i += 4) if (isColor(px, i, entry.mapColor)) n++;
          return n;
        }),
      );
    }
    expect(table).toEqual(ORE_PIXELS);
    // All four entries reach a pixel somewhere in the set, so no entry is
    // graded only by its own zeros.
    const perEntry = VULCANUS_RESOURCE_CATALOG.map((_, i) =>
      table.reduce((a, row) => a + (row[i] as number), 0),
    );
    expect(perEntry.every((n) => n > 0)).toBe(true);
  }, 300000);

  /**
   * The geyser's 3x3 mark straddles worker-tile seams, so the resource view
   * needs the same halo the rock view does - and the same proof that it is
   * doing something.
   *
   * Run on the one window that has geysers. The three thresholded ores paint a
   * single pixel each and ignore the sweep box entirely, so without a geyser in
   * frame the second arm below would pass on a window where the halo changes
   * nothing.
   */
  it("tiles to the same bytes as one whole render, and the halo is what makes it so", async () => {
    const e = await engine();
    const w = ORE_WINDOWS[4] as Window;
    const whole = render(oreRequest(w), e);
    const full: ImageBox = {
      originX: w.originX,
      originY: w.originY,
      width: w.width,
      height: w.height,
      tilesPerPixel: w.tilesPerPixel,
    };
    const renderTiled = (halo: boolean): Uint8ClampedArray => {
      const tiles = planTiles(full, 32).map((t) => {
        const out = runRenderRequest(
          {
            ...oreRequest(w),
            originX: t.originX,
            originY: t.originY,
            width: t.width,
            height: t.height,
            ...(halo ? { fullImage: full } : {}),
          },
          e,
        );
        return {
          dx: t.dx,
          dy: t.dy,
          width: t.width,
          height: t.height,
          data: new Uint8ClampedArray(out.buffer),
        };
      });
      return stitchTiles(full, tiles);
    };
    expect(Array.from(renderTiled(true))).toEqual(Array.from(whole));
    expect(Array.from(renderTiled(false))).not.toEqual(Array.from(whole));
  }, 300000);
});

/**
 * Tier 3 for the `all` composite - terrain, then cliffs, then resources, then
 * rocks, in one request (cliffs first, as the game's own preview draws them).
 *
 * Sent as one request rather than four for the reason `cliffs` is: every
 * overlay shares the whole field DAG below the tile argmax, so splitting them
 * would build that chain four times.
 */
describe("the WASM engine renders the Vulcanus composite to its frozen bytes", () => {
  const allRequest = (w: Window): ElevationRenderRequest => ({ ...request(w), view: "all" });

  it("matches its frozen bytes across four windows", async () => {
    const e = await engine();
    const counts: number[] = [];
    for (const w of WINDOWS) {
      const req = allRequest(w);
      const wasm = render(req, e);
      freeze(w.label, "all", wasm);
      counts.push(paintedOver(wasm, render(request(w), e)));
    }
    expect(counts).toEqual(ALL_PIXELS_PER_WINDOW);
  }, 300000);

  /**
   * The paint ORDER, asserted rather than described.
   *
   * Cliffs paint FIRST and resources and rocks over them, which is the game's
   * own preview order (`computeEntities` draws the cliff list, then every other
   * autoplaced entity on top; Factorio 2.1.23). Until 2026-11-25 this composite
   * painted cliffs LAST, so a cliff covered the ore it crossed. Reordering the
   * passes changes only the pixels where two of them land, which is a few
   * hundred out of 16,384 here - invisible to a whole-image bound, and exactly
   * what this counts.
   *
   * **Graded by reading the game's code, not by a pixel count against the
   * game**: no committed preview PNG shows entities (all four are
   * terrain-only), so the order is pinned here as a frozen overlap count, and
   * this is the only place it is.
   *
   * Before the reorder, 165 ore pixels in this window were covered, 1 by a rock
   * and 164 by a cliff (they were 208 and 206 before #407, 201 and 199 before
   * #414, and 165 since the ore overlay reads the game's `random_penalty` roll,
   * #84). The same pixels are where a cliff and an ore mark land together, and
   * now the ore wins them: 162 cliff pixels show ore, and 0 ore pixels show a
   * cliff. The other 2 of the old 164 are under a rock too, and the rock wins
   * both, so rocks now cover 3 ore pixels (1 before) and 492 cliff pixels.
   *
   * The control is the old direction. Painting cliffs LAST puts `oreCoveredByCliff`
   * back at 164 and `cliffCoveredByOre` and `cliffCoveredByRock` at 0, so a
   * regression to the old order fails all three.
   */
  it("paints cliffs first and the resource and rock overlays over them", async () => {
    const e = await engine();
    const w: Window = {
      label: "coarse, all four entries",
      width: 128,
      height: 128,
      originX: 0,
      originY: 0,
      tilesPerPixel: 8,
    };
    const geometry = {
      width: w.width,
      height: w.height,
      originX: w.originX,
      originY: w.originY,
      tilesPerPixel: w.tilesPerPixel,
    };
    const renderView = (view: "all" | "resources" | "cliffs") =>
      render({ ...request(w), ...geometry, view }, e);
    const all = renderView("all");
    const resources = renderView("resources");
    const cliffs = renderView("cliffs");

    const oreColors = VULCANUS_RESOURCE_CATALOG.map((p) => p.mapColor);
    const isOre = (px: Uint8ClampedArray, i: number) => oreColors.some((c) => isColor(px, i, c));
    let oreCoveredByCliff = 0;
    let oreCoveredByRock = 0;
    let cliffCoveredByOre = 0;
    let cliffCoveredByRock = 0;
    for (let i = 0; i < all.length; i += 4) {
      // Ore the resources view paints that the composite no longer shows.
      if (isOre(resources, i) && !isOre(all, i)) {
        if (isColor(all, i, CLIFF_MAP_COLOR)) oreCoveredByCliff++;
        if (isColor(all, i, ROCK_MAP_COLOR)) oreCoveredByRock++;
      }
      // Cliff pixels the cliffs view paints that the composite shows as
      // something else.
      if (isColor(cliffs, i, CLIFF_MAP_COLOR) && !isColor(all, i, CLIFF_MAP_COLOR)) {
        if (isOre(all, i)) cliffCoveredByOre++;
        if (isColor(all, i, ROCK_MAP_COLOR)) cliffCoveredByRock++;
      }
    }
    expect({ oreCoveredByCliff, oreCoveredByRock, cliffCoveredByOre, cliffCoveredByRock }).toEqual({
      oreCoveredByCliff: 0,
      oreCoveredByRock: 3,
      cliffCoveredByOre: 162,
      cliffCoveredByRock: 492,
    });
  }, 300000);
});

/**
 * Tier 3 for the CLIFF view, which the module renders as a composite: terrain,
 * then the cliff footprint over it.
 *
 * Sent as one request rather than two on purpose - the cliff overlay has nothing
 * to draw on its own, and the two passes share the whole field DAG below the
 * tile argmax, which splitting would build twice.
 */
describe("the WASM engine renders Vulcanus cliffs to its frozen bytes", () => {
  const cliffRequest = (w: Window): ElevationRenderRequest => ({
    ...request(w),
    view: "cliffs",
  });

  it("matches its frozen bytes across four windows", async () => {
    const e = await engine();
    for (const w of WINDOWS) {
      const req = cliffRequest(w);
      const wasm = render(req, e);
      expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
      freeze(w.label, "cliffs", wasm);
    }
  }, 300000);

  /**
   * Anti-vacuity, and the assertion that actually needs making: byte-identity
   * between two renders that painted NO cliffs would be satisfied by an engine
   * whose cliff pass never ran.
   *
   * Counted per window rather than over the union, because one cliff-rich window
   * would otherwise cover for three empty ones - and the count is frozen, so a
   * pass that starts placing more or fewer is a finding rather than noise.
   */
  it("paints cliff pixels in every window, and the same ones the TypeScript does", async () => {
    const e = await engine();
    const isCliff = (px: Uint8ClampedArray, i: number): boolean =>
      px[i] === CLIFF_MAP_COLOR[0] &&
      px[i + 1] === CLIFF_MAP_COLOR[1] &&
      px[i + 2] === CLIFF_MAP_COLOR[2];

    const counts: number[] = [];
    for (const w of WINDOWS) {
      const wasm = render(cliffRequest(w), e);
      const terrain = render(request(w), e);
      let painted = 0;
      let overTerrain = 0;
      for (let i = 0; i < wasm.length; i += 4) {
        if (!isCliff(wasm, i)) continue;
        painted++;
        // A cliff pixel that was ALREADY that colour in the terrain render
        // proves nothing, so count the ones the overlay actually changed.
        if (!isCliff(terrain, i)) overTerrain++;
      }
      expect(painted, `${w.label}: cliff pixels`).toBeGreaterThan(0);
      expect(overTerrain, `${w.label}: pixels the overlay changed`).toBeGreaterThan(0);
      counts.push(overTerrain);
    }
    expect(counts).toEqual(CLIFF_PIXELS_PER_WINDOW);
  }, 300000);

  /**
   * Rendering the window as tiles must reproduce the single whole-image render
   * byte for byte, through the ENGINE.
   *
   * This is the guarantee the cell query box exists to provide, and it is the
   * reason that box is sent across the ABI rather than derived inside the
   * module: a cliff cell centred just outside a tile still owes it pixels,
   * because the 4px block spans `px - 2 ..= px + 1`.
   *
   * The second arm is what stops this being vacuous. Dropping `fullImage`
   * removes the halo - `cliffCellQueryBox` then returns the bare pixel box - and
   * the tiles must come back DIFFERENT. Without that arm the test would pass on
   * a window where no cliff happens to straddle a seam, which is most of them:
   * at 1 tile per pixel the 4px block sits on a 4px lattice and a 32px seam is a
   * multiple of 4, so blocks never straddle. `tilesPerPixel: 8` is chosen for
   * exactly that reason, not for coverage.
   */
  it("tiles to the same bytes as one whole render, and the halo is what makes it so", async () => {
    const e = await engine();
    const w = WINDOWS[2] as Window; // tall, coarse - 8 tiles per pixel
    const whole = render(cliffRequest(w), e);

    const full: ImageBox = {
      originX: w.originX,
      originY: w.originY,
      width: w.width,
      height: w.height,
      tilesPerPixel: w.tilesPerPixel,
    };
    const renderTiled = (halo: boolean): Uint8ClampedArray => {
      const tiles = planTiles(full, 8).map((t) => {
        const out = runRenderRequest(
          {
            ...cliffRequest(w),
            originX: t.originX,
            originY: t.originY,
            width: t.width,
            height: t.height,
            ...(halo ? { fullImage: full } : {}),
          },
          e,
        );
        return {
          dx: t.dx,
          dy: t.dy,
          width: t.width,
          height: t.height,
          data: new Uint8ClampedArray(out.buffer),
        };
      });
      return stitchTiles(full, tiles);
    };

    expect(Array.from(renderTiled(true))).toEqual(Array.from(whole));
    expect(Array.from(renderTiled(false))).not.toEqual(Array.from(whole));
  }, 300000);
});

describe("the WASM engine agrees with the game's own Vulcanus preview PNG", () => {
  /**
   * The same 1024x1024 comparison `previewAgreement.spec.ts` made of the
   * TypeScript renderer (deleted in #360), run through the real boundary.
   *
   * **The count is EXACT, not a bound.** A bound here would pass for any change
   * worth thousands of pixels.
   *
   * **Nothing is masked.** Vulcanus has no control that disables its cliffs,
   * rocks, crater cliffs, chimneys or lichen trees, so until 2026-09-14 the
   * capture drew all of them and this test masked the rock- and cliff-coloured
   * pixels. The capture now removes them with a data-stage mod
   * (`TERRAIN_ONLY_DATA_FINAL_FIXES` in `test/oracle/previewCompare.ts`), so the
   * reference is terrain alone and the comparison covers the whole image.
   *
   * **The render's levers must match the capture's.** The capture has the four
   * resource controls at size 0, and the request says so explicitly; left to
   * default they are size 1, and the count is 10,610 instead of 7 - see
   * `DIFFERING_PX`. The control test below keeps that difference visible.
   */
  const full: ElevationRenderRequest = {
    ...request(WINDOWS[0] as Window),
    width: SIZE,
    height: SIZE,
    originX: -SIZE / 2,
    originY: -SIZE / 2,
    tilesPerPixel: 1,
    vulcanusResourceControls: ORE_LEVERS_OFF,
  };

  it("differs from the game's terrain-only capture on exactly the frozen pixel count", async () => {
    const e = await engine();
    const game = reference("oracle-preview-vulcanus-terrain.seed123456.png");
    expect([game.width, game.height]).toEqual([SIZE, SIZE]);

    const ours = new Uint8ClampedArray(runRenderRequest(full, e).buffer);

    const rgbAt = (rgb: Uint8Array, i: number): [number, number, number] => [
      rgb[i * 3],
      rgb[i * 3 + 1],
      rgb[i * 3 + 2],
    ];
    const oursAt = (b: Uint8ClampedArray, i: number): [number, number, number] => [
      b[i * 4],
      b[i * 4 + 1],
      b[i * 4 + 2],
    ];
    const same = (a: readonly number[], b: readonly number[]): boolean =>
      a[0] === b[0] && a[1] === b[1] && a[2] === b[2];

    let rockPx = 0;
    let cliffPx = 0;
    let differing = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      const g = rgbAt(game.rgb, i);
      if (same(g, ROCK_MAP_COLOR)) rockPx++;
      if (same(g, CLIFF_MAP_COLOR)) cliffPx++;
      if (!same(g, oursAt(ours, i))) differing++;
    }

    withDiffArtifacts(
      {
        spec: "wasmVulcanusRenderParity",
        case: "terrain-1024",
        game,
        ours: { width: SIZE, height: SIZE, rgba: ours },
      },
      () => {
        // The capture's own guard. A reference re-captured without the mod
        // carries 54,161 rock and 64,729 cliff pixels again; these name that
        // cause before the differing count reports it as a render regression.
        expect(rockPx, "rocks in the reference - was it captured without the mod?").toBe(0);
        expect(cliffPx, "cliffs in the reference - was it captured without the mod?").toBe(0);
        // Frozen exact, because #162 is the standing record of a tolerance
        // hiding a real defect.
        expect(differing).toBe(DIFFERING_PX);
      },
    );
  }, 300000);

  it("reports the old count with the ore levers left at their defaults, so the levers are load-bearing", async () => {
    // The control for the pairing above. A request carrying no
    // `vulcanusResourceControls` renders at size 1 against a capture made at
    // size 0, and the tile stack paints every ore patch's halo the game does
    // not have. If this number ever collapses to `DIFFERING_PX`, the levers
    // have stopped reaching the render and the comparison above can no longer
    // tell a matched pairing from a mismatched one.
    const e = await engine();
    const game = reference("oracle-preview-vulcanus-terrain.seed123456.png");
    const { vulcanusResourceControls: _off, ...atDefaults } = full;
    const ours = new Uint8ClampedArray(runRenderRequest(atDefaults, e).buffer);
    let differing = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      if (
        game.rgb[i * 3] !== ours[i * 4] ||
        game.rgb[i * 3 + 1] !== ours[i * 4 + 1] ||
        game.rgb[i * 3 + 2] !== ours[i * 4 + 2]
      ) {
        differing++;
      }
    }
    expect(differing).toBe(DIFFERING_PX_AT_DEFAULT_LEVERS);
    expect(differing).not.toBe(DIFFERING_PX);
  }, 300000);

  /**
   * The seed trap, asserted rather than described.
   *
   * Every `oracle-*.json` in this repo comes from a harness that FORCES the
   * surface seed; the PNGs come from `--generate-map-preview --map-gen-seed`,
   * which is a MAP seed. Rendering with the map seed produces a different planet
   * entirely, and the contrast is what makes the count above evidence of a
   * correct port rather than of a lucky constant.
   */
  it("scores far worse at the raw map seed, which is what the bug looked like", async () => {
    const e = await engine();
    const game = reference("oracle-preview-vulcanus-terrain.seed123456.png");
    const wrong: ElevationRenderRequest = {
      ...request(WINDOWS[0] as Window),
      seed0: 123456,
      width: SIZE,
      height: SIZE,
      originX: -SIZE / 2,
      originY: -SIZE / 2,
      tilesPerPixel: 1,
    };
    const ours = new Uint8ClampedArray(runRenderRequest(wrong, e).buffer);
    let differing = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      const g: [number, number, number] = [
        game.rgb[i * 3],
        game.rgb[i * 3 + 1],
        game.rgb[i * 3 + 2],
      ];
      if (g[0] !== ours[i * 4] || g[1] !== ours[i * 4 + 1] || g[2] !== ours[i * 4 + 2]) {
        differing++;
      }
    }
    // The surface seed derivation is load-bearing rather than incidental: at
    // the raw map seed 940,914 of 1,048,576 pixels differ (measured
    // 2026-11-26). This used to read `> DIFFERING_PX * 10`, which became
    // `> 0` once DIFFERING_PX reached 0, so it now states the scale directly.
    expect(differing).toBeGreaterThan((SIZE * SIZE) / 2);
  }, 300000);
});

/**
 * The target: `get_tile` on a REAL Vulcanus surface, 256 x 256 around spawn
 * (`oracle-vulcanus-real-surface.seed123456.json`, one radius request, the
 * capture's own levers). Eric ruled on 2026-11-26 that the engine should show
 * what the map will actually look like, not the preview PNG. Each tile is
 * drawn in its own `map_color`, so the three ash tiles that share one colour
 * are graded by name in `crates/fmw-noise/src/tiles/vulcanus_correction.rs`,
 * not here.
 */
describe("the WASM engine against the real Vulcanus surface", () => {
  const SIDE = realSurface.window.width;
  const WINDOW: ElevationRenderRequest = {
    ...request(WINDOWS[0] as Window),
    width: SIDE,
    height: SIDE,
    originX: realSurface.window.x0,
    originY: realSurface.window.y0,
    tilesPerPixel: 1,
    vulcanusResourceControls: ORE_LEVERS_OFF,
  };

  const real = (() => {
    const rgb = new Uint8Array(SIDE * SIDE * 3);
    let i = 0;
    for (const row of realSurface.rows) {
      for (const c of row) {
        const name = realSurface.names[
          realSurface.alphabet.indexOf(c)
        ] as keyof typeof realSurface.tiles;
        rgb.set(realSurface.tiles[name].mapColor, i * 3);
        i++;
      }
    }
    expect(i).toBe(SIDE * SIDE);
    return rgb;
  })();

  const sameAt = (rgb: Uint8Array, px: ArrayLike<number>, i: number): boolean =>
    rgb[i * 3] === px[i * 4] &&
    rgb[i * 3 + 1] === px[i * 4 + 1] &&
    rgb[i * 3 + 2] === px[i * 4 + 2];

  /** The real-surface window cut out of the 1024 preview PNG. */
  const previewWindow = (): Uint8Array => {
    const png = reference("oracle-preview-vulcanus-terrain.seed123456.png");
    const off = (png.width - SIDE) / 2;
    const rgb = new Uint8Array(SIDE * SIDE * 3);
    for (let y = 0; y < SIDE; y++) {
      const start = ((y + off) * png.width + off) * 3;
      rgb.set(png.rgb.subarray(start, start + SIDE * 3), y * SIDE * 3);
    }
    return rgb;
  };

  /**
   * **1 of 65,536 pixels**, at (-127, 95): we draw lava-hot, this capture
   * lava. That tile is the order the game corrects chunks in near the edge of
   * a request, not the pass: a capture of the whole 1024 window (a larger
   * radius request) has lava-hot there too, and corrected in the order the
   * game queues the tasks for this request, every tile matches
   * (`the_games_request_order_reproduces_both_captures` in
   * `vulcanus_correction.rs`). The render keeps columns order. Before tile
   * correction this was 1,814, the gap between the preview PNG and the real
   * surface.
   */
  const DIFFERING_FROM_REAL = 1;

  it("matches the real surface at all but one pixel", async () => {
    const ours = render(WINDOW, await engine());
    const where: [number, number][] = [];
    for (let i = 0; i < SIDE * SIDE; i++) {
      if (!sameAt(real, ours, i)) {
        where.push([WINDOW.originX + (i % SIDE), WINDOW.originY + Math.floor(i / SIDE)]);
      }
    }
    withDiffArtifacts(
      {
        spec: "wasmVulcanusRenderParity",
        case: "terrain-vs-real-surface",
        game: { width: SIDE, height: SIDE, rgb: real },
        ours: { width: SIDE, height: SIDE, rgba: ours },
      },
      () => {
        expect(where.length).toBe(DIFFERING_FROM_REAL);
        expect(where).toEqual([[-127, 95]]);
      },
    );
  }, 300000);

  /**
   * The control that the correction is in the render: the preview PNG shows
   * the raw argmax, and inside this window it differs from our render exactly
   * where it differs from the real surface, plus the one tile above.
   */
  it("differs from the preview PNG exactly where the real surface does, but one", async () => {
    const png = previewWindow();
    const ours = render(WINDOW, await engine());
    let fromPng = 0;
    let realFromPng = 0;
    const onlyOne: number[] = [];
    for (let i = 0; i < SIDE * SIDE; i++) {
      const pngVsOurs = !sameAt(png, ours, i);
      const pngVsReal =
        png[i * 3] !== real[i * 3] ||
        png[i * 3 + 1] !== real[i * 3 + 1] ||
        png[i * 3 + 2] !== real[i * 3 + 2];
      fromPng += Number(pngVsOurs);
      realFromPng += Number(pngVsReal);
      if (pngVsOurs !== pngVsReal) onlyOne.push(i);
    }
    expect(realFromPng).toBe(1814);
    expect(fromPng).toBe(1815);
    // The one is (-127, 95), where the PNG and the real surface both have lava.
    expect(onlyOne).toEqual([(95 - WINDOW.originY) * SIDE + (-127 - WINDOW.originX)]);
  }, 300000);

  /**
   * Correction reads neighbouring chunks, so each worker tile corrects its own
   * one-chunk margin. Cut into the app's 128-pixel tiles, and into 100-pixel
   * tiles that are not chunk aligned, the render must still stitch back to the
   * whole one byte for byte.
   */
  it("a tiled render stitches to the whole render", async () => {
    const e = await engine();
    const full: ImageBox = {
      originX: WINDOW.originX,
      originY: WINDOW.originY,
      width: SIDE,
      height: SIDE,
      tilesPerPixel: 1,
    };
    const whole = render(WINDOW, e);
    for (const size of [128, 100]) {
      const tiles = planTiles(full, size).map((t) => ({
        dx: t.dx,
        dy: t.dy,
        width: t.width,
        height: t.height,
        data: new Uint8ClampedArray(
          runRenderRequest(
            {
              ...WINDOW,
              originX: t.originX,
              originY: t.originY,
              width: t.width,
              height: t.height,
              fullImage: full,
            },
            e,
          ).buffer,
        ),
      }));
      expect(Array.from(stitchTiles(full, tiles)), `${String(size)}-pixel tiles`).toEqual(
        Array.from(whole),
      );
    }
  }, 300000);
});

describe("the tier-3 freeze covers this spec rather than merely existing", () => {
  // Declared last on purpose: tests run in declaration order within a file, so
  // this sees every `freeze` call the run made. See the same guard on
  // `wasmNauvisRenderParity.spec.ts`, where deleting one call site left all 37
  // other tests green.
  //
  // `expectRecordedRows` guards only a RECORD run, so without this a deleted
  // `freeze` call site would leave its row in the table un-consulted while
  // every gate stayed green. Both numbers are asserted because they fail on
  // opposite mistakes: the table count catches a re-record that wrote a
  // different surface, the consulted count catches a call site that stopped
  // asking.
  it.skipIf(RECORDING)("consults every frozen row exactly once", () => {
    expect(frozenCount(SECTION), "rows in the committed table").toBe(ROWS);
    expect(consultedCount(SECTION), "distinct rows this run looked up").toBe(ROWS);
  });
});
