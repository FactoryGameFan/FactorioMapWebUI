import { readFileSync } from "node:fs";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { afterAll, describe, expect, it } from "vite-plus/test";

import { withDiffArtifacts } from "./diffArtifacts";
import { decodePng, type DecodedImage } from "./oracle/decodePng";
import realSurface from "./fixtures/oracle-aquilo-real-surface.seed123456.json";
import realEntities from "./fixtures/oracle-aquilo-real-surface-entities.seed123456.json";
import unforcedEntities from "./fixtures/oracle-aquilo-real-surface-entities-unforced.seed123456.json";
import wellTiles from "./fixtures/oracle-aquilo-well-tile-rewrite.seed123456.json";
import wellTilesOther from "./fixtures/oracle-aquilo-well-tile-rewrite.seed987654.json";
import {
  consultedCount,
  expectFrozen,
  expectRecordedRows,
  flushRecording,
  foldPixels,
  frozenCount,
  RECORDING,
} from "./tier3Frozen";
import { surfaceSeedForPlanet } from "../src/model/planetSurfaceSeed";
import { planTiles, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
  type EngineExports,
} from "../src/noise/wasm/engine";
import type { AquiloRenderRequest, AquiloResourceControls } from "../src/noise/wasm/request";

/**
 * **Tier 3 for Aquilo: the engine's pictures against a real surface and the
 * game's own preview.**
 *
 * Tier 1 grades each Aquilo field against game captures and tier 2 freezes
 * native-against-WASM folds. Neither looks at a picture. This file does, in
 * four ways:
 *
 * 1. The terrain render against `oracle-aquilo-real-surface.seed123456.json`,
 *    `get_tile` at every tile of -128..127 on a REAL generated surface (#454):
 *    0 of 65,536 pixels differ. This is the target, since Eric's ruling of
 *    2026-11-26 that the render should show what the map will actually look
 *    like. At one tile per pixel the engine runs tile correction after the
 *    argmax (`crates/fmw-noise/src/tiles/correction.rs`), as a real surface
 *    does and the preview does not.
 * 2. The terrain render against `oracle-preview-aquilo-terrain.seed123456.png`,
 *    every one of the 1,048,576 pixels, now as a REFERENCE: it differs exactly
 *    by the correction's footprint, 718 pixels. Before the correction it was 0.
 * 3. The wells and icebergs of the `all`, `resources` and `rocks` views against
 *    `oracle-aquilo-real-surface-entities.seed123456.json`, every entity a
 *    REAL surface holds over the whole 1024 window (#553): 0 entity pixels
 *    differ from our terrain with the game's entities painted on it. Since
 *    #586 the views also draw the wells' tile rewrite as its expected
 *    outcome, graded against the game's rewritten tiles at a frozen count
 *    (`oracle-aquilo-well-tile-rewrite.seed*.json`). The game's map
 *    preview skips the apply step and runs on the raw tiles, so it shows about
 *    2.4 times as many (1,501 against 635); its full PNG is now a reference,
 *    with a superset check on the entity footprint view beside it.
 * 4. Byte-identity of the composites on small windows, frozen in
 *    `tier3-render-checksums.json` under `aquilo:render`, plus the tiling and
 *    slider checks that keep the worker pool honest.
 *
 * ## The seed and the levers must both match the capture
 *
 * The PNGs come from `--generate-map-preview --map-gen-seed 123456`, a MAP seed,
 * so every render compared with them uses the DERIVED surface seed. And the
 * terrain capture switched the three Aquilo resource controls to size 0. Those
 * controls reshape the islands (`aquilo_island_peaks` takes a max over their
 * spot fields), so a terrain render compared with that PNG sets all three to
 * size 0 as well. Both mismatches are asserted below rather than described,
 * because each one produces a count that looks like a broken port.
 */
const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");

let cachedEngine: EngineExports | undefined;
async function engine(): Promise<EngineExports> {
  cachedEngine ??= await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
  return cachedEngine;
}

/** Aquilo's surface seed at map seed 123456, 3,111,923,328. */
const SEED0 = surfaceSeedForPlanet("aquilo", 123456);

/** The game's own "off" for an autoplace control, as the terrain capture set it. */
const OFF = { frequency: 1, size: 0 } as const;
const LEVERS_OFF: AquiloResourceControls = {
  crudeOil: OFF,
  lithiumBrine: OFF,
  fluorineVent: OFF,
};

/** The PNG window: 1024 x 1024 at one tile per pixel, centred on the origin. */
const SIZE = 1024;
const PNG_WINDOW = {
  planet: "aquilo",
  seed0: SEED0,
  width: SIZE,
  height: SIZE,
  originX: -SIZE / 2,
  originY: -SIZE / 2,
  tilesPerPixel: 1,
} as const satisfies AquiloRenderRequest;

type Rgb = readonly [number, number, number];

/** `map_color` of each Aquilo tile. Ice-rough and ice-smooth share one. */
const TILE_COLORS: readonly Rgb[] = [
  [190, 194, 197], // snow-flat
  [179, 185, 192], // snow-crests
  [166, 174, 185], // snow-lumpy
  [156, 166, 181], // snow-patchy
  [100, 135, 177], // ice-rough, ice-smooth
  [21, 42, 56], // brash-ice
  [15, 13, 25], // ammoniacal-ocean
  [17, 15, 30], // ammoniacal-ocean-2
];

/**
 * The four entity colours, read off the full PNG's histogram (Task 6) and
 * matched there to each prototype's `map_color`. The engine paints the same
 * values: `AquiloWell::color` and `rocks::aquilo_icebergs::ICEBERG_COLOR`.
 */
const ENTITY_COLORS = {
  crudeOil: [198, 51, 196],
  lithiumBrine: [178, 255, 153],
  fluorineVent: [0, 204, 255],
  iceberg: [168, 188, 211],
} as const satisfies Record<string, Rgb>;
type EntityName = keyof typeof ENTITY_COLORS;
const ENTITY_NAMES = Object.keys(ENTITY_COLORS) as EntityName[];
const WELL_NAMES: readonly EntityName[] = ["crudeOil", "lithiumBrine", "fluorineVent"];

const colorKey = (r: number, g: number, b: number): number => (r << 16) | (g << 8) | b;
const TILE_KEYS = new Set(TILE_COLORS.map(([r, g, b]) => colorKey(r, g, b)));
const ENTITY_BY_KEY = new Map<number, EntityName>(
  ENTITY_NAMES.map((n) => {
    const [r, g, b] = ENTITY_COLORS[n];
    return [colorKey(r, g, b), n];
  }),
);

/** The game's colour at pixel `i`, as a key. */
const gameKey = (img: DecodedImage, i: number): number =>
  colorKey(img.rgb[i * 3] as number, img.rgb[i * 3 + 1] as number, img.rgb[i * 3 + 2] as number);
/** Our colour at pixel `i`, as a key. */
const oursKey = (px: ArrayLike<number>, i: number): number =>
  colorKey(px[i * 4] as number, px[i * 4 + 1] as number, px[i * 4 + 2] as number);

const pngCache = new Map<string, DecodedImage>();
function reference(name: string): DecodedImage {
  let img = pngCache.get(name);
  if (!img) {
    img = decodePng(
      new Uint8Array(readFileSync(join(import.meta.dirname, "fixtures", name))),
      (b) => new Uint8Array(inflateSync(b)),
    );
    pngCache.set(name, img);
  }
  return img;
}
const terrainPng = (): DecodedImage => reference("oracle-preview-aquilo-terrain.seed123456.png");
const fullPng = (): DecodedImage => reference("oracle-preview-aquilo-full.seed123456.png");

/**
 * The 1024 renders, each made once per run. Several tests read the same one,
 * and a 1024 `all` render is the most expensive thing in this file. A copy is
 * kept, because the engine's output buffer is reused by the next render.
 */
const renderCache = new Map<string, Uint8ClampedArray>();
async function pngWindowRender(
  key: string,
  over: Partial<AquiloRenderRequest>,
): Promise<Uint8ClampedArray> {
  let px = renderCache.get(key);
  if (!px) {
    px = renderThroughWasm(await engine(), { ...PNG_WINDOW, ...over }).slice();
    renderCache.set(key, px);
  }
  return px;
}

/** Pixels where the game's RGB and ours differ. */
function countDiffering(game: DecodedImage, ours: ArrayLike<number>): number {
  let n = 0;
  for (let i = 0; i < game.width * game.height; i++) {
    if (gameKey(game, i) !== oursKey(ours, i)) n++;
  }
  return n;
}

/**
 * Whether some pixel within `radius` of (x, y) (a square, so Chebyshev
 * distance) satisfies `hit`. Out-of-image pixels never do.
 */
function anyWithin(
  x: number,
  y: number,
  radius: number,
  width: number,
  height: number,
  hit: (i: number) => boolean,
): boolean {
  for (let dy = -radius; dy <= radius; dy++) {
    const yy = y + dy;
    if (yy < 0 || yy >= height) continue;
    for (let dx = -radius; dx <= radius; dx++) {
      const xx = x + dx;
      if (xx < 0 || xx >= width) continue;
      if (hit(yy * width + xx)) return true;
    }
  }
  return false;
}

/** Per-entity pixel counts in an RGBA image. */
function entityCounts(px: ArrayLike<number>): Record<EntityName, number> {
  const out = { crudeOil: 0, lithiumBrine: 0, fluorineVent: 0, iceberg: 0 };
  for (let i = 0; i < px.length / 4; i++) {
    const n = ENTITY_BY_KEY.get(oursKey(px, i));
    if (n) out[n]++;
  }
  return out;
}

describe("the full PNG holds exactly the four entity colours the engine paints", () => {
  /**
   * Step 1 of the task, as an assertion. Task 6 read these four colours off
   * the histogram; if a re-capture brings a fifth (a new entity, a changed
   * `map_color`), everything below would grade it as terrain or ignore it.
   */
  it("every pixel is a tile colour or one of the four entity colours, at the frozen counts", () => {
    const full = fullPng();
    expect([full.width, full.height]).toEqual([SIZE, SIZE]);
    const other = new Map<number, number>();
    const counts = { crudeOil: 0, lithiumBrine: 0, fluorineVent: 0, iceberg: 0 };
    for (let i = 0; i < SIZE * SIZE; i++) {
      const k = gameKey(full, i);
      const n = ENTITY_BY_KEY.get(k);
      if (n) counts[n]++;
      else if (!TILE_KEYS.has(k)) other.set(k, (other.get(k) ?? 0) + 1);
    }
    expect([...other.entries()], "colours that are neither tile nor entity").toEqual([]);
    // A property of the PNG alone. No change to the port can move these.
    expect(counts).toEqual({ crudeOil: 475, lithiumBrine: 451, fluorineVent: 157, iceberg: 4609 });
  });

  it("the terrain PNG holds tile colours only", () => {
    const terrain = terrainPng();
    expect([terrain.width, terrain.height]).toEqual([SIZE, SIZE]);
    let nonTile = 0;
    for (let i = 0; i < SIZE * SIZE; i++) if (!TILE_KEYS.has(gameKey(terrain, i))) nonTile++;
    expect(nonTile).toBe(0);
  });
});

/** The real surface's window: -128..127 on both axes. */
const REAL_SIDE = realSurface.window.width;
const REAL_WINDOW = {
  ...PNG_WINDOW,
  view: "terrain",
  width: REAL_SIDE,
  height: REAL_SIDE,
  originX: realSurface.window.x0,
  originY: realSurface.window.y0,
  aquiloResourceControls: LEVERS_OFF,
} as const satisfies AquiloRenderRequest;

/** The real-surface fixture drawn in each tile's `map_color`, as the game reported it. */
function realSurfaceImage(): DecodedImage {
  const rgb = new Uint8Array(REAL_SIDE * REAL_SIDE * 3);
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
  expect(i).toBe(REAL_SIDE * REAL_SIDE);
  return { width: REAL_SIDE, height: REAL_SIDE, rgb };
}

/** The real-surface window cut out of the centre of a 1024 PNG. */
function centreOf(png: DecodedImage): DecodedImage {
  const off = (png.width - REAL_SIDE) / 2;
  const rgb = new Uint8Array(REAL_SIDE * REAL_SIDE * 3);
  for (let y = 0; y < REAL_SIDE; y++) {
    const start = ((y + off) * png.width + off) * 3;
    rgb.set(png.rgb.subarray(start, start + REAL_SIDE * 3), y * REAL_SIDE * 3);
  }
  return { width: REAL_SIDE, height: REAL_SIDE, rgb };
}

let cachedRealWindow: Uint8ClampedArray | undefined;
async function realWindowRender(): Promise<Uint8ClampedArray> {
  cachedRealWindow ??= renderThroughWasm(await engine(), REAL_WINDOW).slice();
  return cachedRealWindow;
}

describe("the WASM engine against the real Aquilo surface", () => {
  it("the fixture is the derived seed's surface, terrain-only, levers off, one radius request", () => {
    expect(realSurface.surfaceSeed).toBe(SEED0);
    expect(realSurface.buildLine).toContain("Version: 2.1.23 ");
    expect(realSurface.chunkOrder).toBe("radius");
    expect(realSurface.pregenerated).toEqual([]);
    expect(realSurface.disabledControls).toEqual(
      expect.arrayContaining(["lithium_brine", "fluorine_vent", "aquilo_crude_oil"]),
    );
    expect(Object.keys(realSurface.counts)).toHaveLength(9);
  });

  /**
   * **0 of 65,536 pixels.** Exact, not a bound. Before tile correction was
   * wired into the Aquilo render it was 531, the whole gap between the preview
   * PNG and the real surface here. By tile NAME the Rust tests grade the same
   * window exactly too (`crates/fmw-noise/src/fixtures/aquilo_real_surface.rs`:
   * 551 names differ raw, 0 corrected).
   */
  const DIFFERING_PX_REAL = 0;

  it("matches the real surface at every pixel", async () => {
    const real = realSurfaceImage();
    const ours = await realWindowRender();
    const n = countDiffering(real, ours);
    withDiffArtifacts(
      {
        spec: "wasmAquiloRenderParity",
        case: "aquilo-terrain-vs-real-surface",
        game: real,
        ours: { width: REAL_SIDE, height: REAL_SIDE, rgba: ours },
      },
      () => {
        expect(n).toBe(DIFFERING_PX_REAL);
      },
    );
  }, 300000);

  /**
   * The control that the correction is in the render and that the preview is
   * the raw argmax: in this window the preview PNG differs from our render at
   * exactly the 531 pixels where it differs from the real surface.
   */
  it("differs from the preview PNG exactly where the real surface does", async () => {
    const png = centreOf(terrainPng());
    const real = realSurfaceImage();
    const ours = await realWindowRender();
    let onlyOne = 0;
    for (let i = 0; i < REAL_SIDE * REAL_SIDE; i++) {
      const p = gameKey(png, i);
      if ((p !== oursKey(ours, i)) !== (p !== gameKey(real, i))) onlyOne++;
    }
    expect(countDiffering(png, ours)).toBe(531);
    expect(onlyOne, "pixels where the PNG differs from one of the two only").toBe(0);
  }, 300000);
});

describe("the game's terrain PNG, for reference only", () => {
  /**
   * **718 of 1,048,576 pixels: the tile correction's footprint.** The preview
   * PNG shows the raw argmax and skips the correction a real surface runs, so
   * it is not the target and nothing may be tuned to it. Before the correction
   * was wired in this was 0 (from 2026-10-23 to 2026-11-26): the raw argmax is
   * the game's at every pixel.
   *
   * The 718 are where a real surface differs from the PNG. Against an
   * uncommitted 1024 x 1024 real surface (the same probe with the window
   * widened, 2026-11-26) the corrected tiles match `get_tile` at all
   * 1,048,576, and the raw argmax differs at 751 by name and 718 by colour. The
   * test above checks the 256 window of that against the committed fixture.
   *
   * Nothing is masked. The capture removed the icebergs with a data-stage mod
   * and switched the three wells off by control, so the reference is terrain
   * alone, and the assertion that it holds no entity colour is what names a
   * capture made without the mod before the count reports a render regression.
   */
  const DIFFERING_PX = 718;

  /**
   * The same comparison with the three resource controls left at the neutral
   * 1. The islands then take the shape the full PNG has, not the terrain
   * PNG's. If this ever falls to `DIFFERING_PX`, the levers have stopped
   * reaching the render and a matched pairing can no longer be told from a
   * mismatched one. It was 13,194 before the correction, which rewrites the
   * neutral-lever shores too.
   */
  const DIFFERING_PX_AT_DEFAULT_LEVERS = 13707;

  it("differs from the game's terrain PNG on exactly the frozen pixel count", async () => {
    const game = terrainPng();
    const ours = await pngWindowRender("terrain, levers off", {
      view: "terrain",
      aquiloResourceControls: LEVERS_OFF,
    });
    let entityPx = 0;
    for (let i = 0; i < SIZE * SIZE; i++) if (ENTITY_BY_KEY.has(gameKey(game, i))) entityPx++;
    const differing = countDiffering(game, ours);
    withDiffArtifacts(
      {
        spec: "wasmAquiloRenderParity",
        case: "aquilo-terrain-vs-game",
        game,
        ours: { width: SIZE, height: SIZE, rgba: ours },
      },
      () => {
        expect(entityPx, "entities in the reference - was it captured without the mod?").toBe(0);
        expect(differing).toBe(DIFFERING_PX);
      },
    );
  }, 300000);

  it("reports a large count with the resource levers left at neutral, so the levers are load-bearing", async () => {
    const ours = await pngWindowRender("terrain, levers neutral", { view: "terrain" });
    const differing = countDiffering(terrainPng(), ours);
    expect(differing).toBe(DIFFERING_PX_AT_DEFAULT_LEVERS);
    expect(differing).not.toBe(DIFFERING_PX);
  }, 300000);

  it("scores far worse at the raw map seed, which is what the seed trap looks like", async () => {
    // The 256 x 256 around spawn is enough to show it. The PNG's corners are
    // almost all ocean (10 land pixels in the top-left 256 x 256), so the
    // window has to hold land for the comparison to mean anything.
    const game = terrainPng();
    const SIDE = 256;
    const OFFSET = (SIZE - SIDE) / 2;
    const wrong = renderThroughWasm(await engine(), {
      ...PNG_WINDOW,
      view: "terrain",
      seed0: 123456,
      width: SIDE,
      height: SIDE,
      originX: -SIDE / 2,
      originY: -SIDE / 2,
      aquiloResourceControls: LEVERS_OFF,
    });
    let differing = 0;
    let land = 0;
    for (let y = 0; y < SIDE; y++) {
      for (let x = 0; x < SIDE; x++) {
        const k = gameKey(game, (y + OFFSET) * SIZE + x + OFFSET);
        // Aquilo is mostly ocean, so the share of all pixels says little. Count
        // where the game drew land or ice and the wrong seed did not agree.
        if (k === colorKey(15, 13, 25) || k === colorKey(17, 15, 30)) continue;
        land++;
        if (k !== oursKey(wrong, y * SIDE + x)) differing++;
      }
    }
    expect(land, `land ${String(land)}, differing ${String(differing)}`).toBeGreaterThan(1000);
    expect(differing / land).toBeGreaterThan(0.5);
  }, 300000);
});

/**
 * Each prototype's map-gen box in 1/256 tile (half width, half height), and
 * its place in the paint order: the module paints the HIGHER rank first, so
 * the earlier autoplace group ends on top (`AquiloPlaced::paint_rank`).
 */
const REAL_ENTITY_SPECS: Record<
  string,
  { readonly half: readonly [number, number]; readonly rank: number; readonly name: EntityName }
> = {
  "fluorine-vent": { half: [358, 358], rank: 0, name: "fluorineVent" },
  "lithium-brine": { half: [358, 358], rank: 1, name: "lithiumBrine" },
  "lithium-iceberg-huge": { half: [473, 320], rank: 2, name: "iceberg" },
  "lithium-iceberg-big": { half: [256, 192], rank: 3, name: "iceberg" },
  "crude-oil": { half: [358, 358], rank: 4, name: "crudeOil" },
};
type RealEntityView = "all" | "resources" | "rocks";
const shownIn = (view: RealEntityView, name: EntityName): boolean =>
  view === "all" || (view === "rocks") === (name === "iceberg");

/**
 * OUR terrain render of the 1024 window with the GAME's entities painted on
 * it the way the module paints its own: each covers the tiles `floor(left)`
 * to `ceil(right) - 1`, the higher paint rank first. A pixel where this
 * differs from our view render is a misplaced, missing or extra entity.
 */
function terrainWithGameEntities(
  terrain: Uint8ClampedArray,
  view: RealEntityView,
  gameEntities: readonly (readonly (string | number)[])[] = realEntities.entities,
): DecodedImage {
  const rgb = new Uint8Array(SIZE * SIZE * 3);
  for (let i = 0; i < SIZE * SIZE; i++) rgb.set(terrain.subarray(i * 4, i * 4 + 3), i * 3);
  const list = gameEntities
    .map(([name, x, y]) => {
      const spec = REAL_ENTITY_SPECS[name as string];
      if (!spec) throw new Error(`unknown entity ${String(name)}`);
      return { spec, x: Math.round((x as number) * 256), y: Math.round((y as number) * 256) };
    })
    .filter((e) => shownIn(view, e.spec.name))
    .sort((a, b) => b.spec.rank - a.spec.rank);
  for (const { spec, x, y } of list) {
    const [hw, hh] = spec.half;
    const x0 = Math.floor((x - hw) / 256) - PNG_WINDOW.originX;
    const x1 = Math.floor((x + hw - 1) / 256) - PNG_WINDOW.originX;
    const y0 = Math.floor((y - hh) / 256) - PNG_WINDOW.originY;
    const y1 = Math.floor((y + hh - 1) / 256) - PNG_WINDOW.originY;
    const colour = ENTITY_COLORS[spec.name];
    for (let py = Math.max(0, y0); py <= Math.min(SIZE - 1, y1); py++) {
      for (let px = Math.max(0, x0); px <= Math.min(SIZE - 1, x1); px++) {
        rgb.set(colour, (py * SIZE + px) * 3);
      }
    }
  }
  return { width: SIZE, height: SIZE, rgb };
}

/** `map_color` by tile name, for the well rewrite fixtures. */
const COLOR_BY_NAME: Record<string, Rgb> = {
  "snow-flat": [190, 194, 197],
  "snow-crests": [179, 185, 192],
  "snow-lumpy": [166, 174, 185],
  "snow-patchy": [156, 166, 181],
  "ice-rough": [100, 135, 177],
  "ice-smooth": [100, 135, 177],
  "brash-ice": [21, 42, 56],
  "ammoniacal-ocean": [15, 13, 25],
  "ammoniacal-ocean-2": [17, 15, 30],
};
const nameColor = (name: string): Rgb => {
  const c = COLOR_BY_NAME[name];
  if (!c) throw new Error(`unknown tile ${name}`);
  return c;
};

type WellTileFixture = typeof wellTilesOther;

/**
 * An RGBA terrain render of the 1024 window with the GAME's well rewrite
 * painted on it (#586): every tile the shipped run rewrote, in the name it
 * shows. Our terrain is the stripped run at every tile (asserted below), so
 * this is the map a player gets.
 */
function withGameRewrite(
  terrain: Uint8ClampedArray,
  fixture: WellTileFixture = wellTiles,
): Uint8ClampedArray {
  const out = terrain.slice();
  for (const [x, y, , after] of fixture.rewrite) {
    const i = ((y as number) - fixture.window.y0) * SIZE + ((x as number) - fixture.window.x0);
    out.set(nameColor(after as string), i * 4);
  }
  return out;
}

/**
 * Pixels where `want` and `ours` differ, split in two: `entity`, where they
 * disagree on which entity colour (or none) a pixel shows, and `tile`, where
 * both show a tile and the tiles differ. No tile shares a colour with an
 * entity, so the split is exact.
 */
function splitDiffering(
  want: DecodedImage,
  ours: ArrayLike<number>,
): { entity: number; tile: number } {
  let entity = 0;
  let tile = 0;
  for (let i = 0; i < want.width * want.height; i++) {
    const g = gameKey(want, i);
    const o = oursKey(ours, i);
    if (g === o) continue;
    if (ENTITY_BY_KEY.get(g) !== ENTITY_BY_KEY.get(o)) entity++;
    else tile++;
  }
  return { entity, tile };
}

/** A `DecodedImage` as an RGBA render, so it can stand where a render does. */
const asRgba = (img: DecodedImage): Uint8ClampedArray => {
  const px = new Uint8ClampedArray(img.width * img.height * 4);
  for (let i = 0; i < img.width * img.height; i++) {
    px.set(img.rgb.subarray(i * 3, i * 3 + 3), i * 4);
    px[i * 4 + 3] = 255;
  }
  return px;
};

/**
 * Pixels where each view's TILES differ from the map a player gets, over the
 * 1024 window at seed 123456 (#586). `drawn` is the engine as it ships, with
 * the wells' rewrite drawn as its expected outcome; `undrawn` is what the
 * engine scored before #586, with no rewrite. The `rocks` view shows every
 * tile, so its numbers are the tile counts of the Rust test
 * `the_rule_against_four_real_surfaces` (1,493 and 2,756); `all` and
 * `resources` hide each well's 3 x 3 under the well's own colour.
 */
const REWRITE_TILE_PX = {
  all: { drawn: 1427, undrawn: 2120 },
  resources: { drawn: 1427, undrawn: 2120 },
  rocks: { drawn: 1493, undrawn: 2756 },
} as const;

describe("the WASM engine draws the wells and icebergs a real surface holds (#553)", () => {
  it("the fixture is the derived seed's surface at 2.1.23, the map a player gets", () => {
    expect(realEntities.surfaceSeed).toBe(SEED0);
    expect(realEntities.buildLine).toContain("Version: 2.1.23 ");
    expect(realEntities.window).toEqual({ x0: -512, y0: -512, width: SIZE, height: SIZE });
    expect(realEntities.totals).toEqual({
      "crude-oil": 60,
      "fluorine-vent": 16,
      "lithium-brine": 51,
      "lithium-iceberg-big": 460,
      "lithium-iceberg-huge": 48,
    });
    // The ring past the window's edge holds two more.
    expect(realEntities.entities).toHaveLength(635 + 2);
  });

  /**
   * **Entities: 0 of 1,048,576 pixels in each view.** Every one of the 635
   * wells and icebergs a real surface places in the window is drawn at the
   * game's position, and nothing else is. The Rust tests grade the same
   * entities by position (`crates/fmw-noise/src/fixtures/aquilo_real_surface.rs`:
   * 635 of 635 over the window, and two smaller windows in a debug build).
   *
   * **Tiles: the wells' rewrite, at its frozen count (#586).** The want
   * image is our terrain with the GAME's rewritten tiles on it
   * (`oracle-aquilo-well-tile-rewrite.seed123456.json`), so it is the map a
   * player gets. The engine draws the rewrite's expected outcome, not the
   * game's random cluster, so the tiles differ at `REWRITE_TILE_PX`; with no
   * rewrite drawn they would differ at its `undrawn` count.
   *
   * The paint order where a well and an iceberg share a tile is the module's
   * own rule, used on both sides here, so this does not grade it; see the
   * overlap test below for where it comes from.
   */
  it.each(["all", "resources", "rocks"] as const)(
    "the %s view matches the real surface's entities at every pixel, and its tiles at the frozen count",
    async (view) => {
      const terrain = await pngWindowRender("terrain, levers neutral", { view: "terrain" });
      const ours = await pngWindowRender(`${view}, levers neutral`, { view });
      const want = terrainWithGameEntities(withGameRewrite(terrain), view);
      const n = splitDiffering(want, ours);
      withDiffArtifacts(
        {
          spec: "wasmAquiloRenderParity",
          case: `aquilo-${view}-vs-real-surface-entities`,
          game: want,
          ours: { width: SIZE, height: SIZE, rgba: ours },
        },
        () => {
          expect(n).toEqual({ entity: 0, tile: REWRITE_TILE_PX[view].drawn });
        },
      );
      // The control: the same want image against the picture with no
      // rewrite, the engine before #586. Only tiles move.
      const undrawn = splitDiffering(want, asRgba(terrainWithGameEntities(terrain, view)));
      expect(undrawn).toEqual({ entity: 0, tile: REWRITE_TILE_PX[view].undrawn });
      // The view really draws entities, so the 0 above is not a terrain match.
      const counts = entityCounts(ours);
      if (view !== "rocks") expect(counts.crudeOil).toBeGreaterThan(0);
      if (view !== "resources") expect(counts.iceberg).toBeGreaterThan(0);
    },
    300000,
  );

  /**
   * The app cuts the preview into 128-pixel tiles, one per worker. Each tile
   * places its own chunks plus one ring (`AQUILO_ENTITY_RING_CHUNKS`), so the
   * tiles must stitch to the whole render byte for byte. With no ring they do
   * not: an entity's box reaches into the next chunk, and a real surface
   * applies the chunk above or to the left first.
   */
  it("the app's 128-pixel tiles stitch to the whole render", async () => {
    const whole = await pngWindowRender("all, levers neutral", { view: "all" });
    const e = await engine();
    const full: ImageBox = {
      originX: PNG_WINDOW.originX,
      originY: PNG_WINDOW.originY,
      width: SIZE,
      height: SIZE,
      tilesPerPixel: 1,
    };
    const tiles = planTiles(full, 128).map((t) => ({
      ...t,
      data: renderThroughWasm(e, {
        ...PNG_WINDOW,
        view: "all",
        originX: t.originX,
        originY: t.originY,
        width: t.width,
        height: t.height,
      }).slice(),
    }));
    expect(tiles).toHaveLength(64);
    expect(stitchTiles(full, tiles)).toEqual(whole);
  }, 300000);
});

/**
 * **The wells' tile rewrite (#586).** Each well's `created_effect` turns the
 * water near it into snow and ice when the well is created. The inner
 * explosion is fixed (its 3 x 3 becomes `snow-lumpy`); the outer one is a
 * random cluster drawn from the surface's own generator. The engine draws the
 * expected outcome (`crates/fmw-noise/src/placement/aquilo_well_tiles.rs`),
 * calibrated on four seeds with `scripts/probes/aquilo-well-tile-rewrite`.
 * The Rust test `the_rule_against_four_real_surfaces` grades the rule on the
 * game's own tiles; these grade the render, at the calibration's first seed
 * (above) and at a second one, 987654, with its own terrain.
 */
describe("the wells' tile rewrite against real surfaces (#586)", () => {
  /** The window's terrain render at a map seed, levers neutral. */
  const terrainAt = async (mapSeed: number): Promise<Uint8ClampedArray> =>
    mapSeed === 123456
      ? pngWindowRender("terrain, levers neutral", { view: "terrain" })
      : pngWindowRender(`terrain, levers neutral, seed ${String(mapSeed)}`, {
          view: "terrain",
          seed0: surfaceSeedForPlanet("aquilo", mapSeed),
        });

  it("the fixtures are the forced request at 2.1.23, the same wells as the entity capture", () => {
    for (const [fx, mapSeed, rewritten] of [
      [wellTiles, 123456, 2756],
      [wellTilesOther, 987654, 1741],
    ] as const) {
      expect(fx.mapSeed).toBe(mapSeed);
      expect(fx.surfaceSeed).toBe(surfaceSeedForPlanet("aquilo", mapSeed));
      expect(fx.buildLine).toContain("Version: 2.1.23 ");
      expect(fx.window).toEqual({ x0: -512, y0: -512, width: SIZE, height: SIZE });
      expect(fx.rewrite).toHaveLength(rewritten);
    }
    // The 123456 capture's wells within 3 tiles of the window are exactly
    // the entity capture's, and it lists only wells.
    const key = (e: readonly (string | number)[]): string => JSON.stringify(e.slice(0, 3));
    const near = (e: readonly (string | number)[]): boolean =>
      [e[1], e[2]].every((v) => Math.floor(v as number) >= -515 && Math.floor(v as number) < 515);
    const wells = new Set(["crude-oil", "lithium-brine", "fluorine-vent"]);
    expect(wellTiles.wells.filter(near).map(key).sort()).toEqual(
      realEntities.entities
        .filter((e) => wells.has(e[0] as string))
        .map(key)
        .sort(),
    );
    // And realEntities' rewrite count agrees with this capture's list.
    expect(realEntities.wellTileRewrite.tiles).toBe(wellTiles.rewrite.length);
  });

  /**
   * Our terrain is the run with no rewrite: the colour of every tile around
   * every well matches the stripped run, and the whole window's colour counts
   * match its name counts. (Against the full stripped windows, measured once
   * on 2026-12-04 and not committed, the terrain matched at all 1,048,576
   * tiles at each of the four seeds.) That is what lets `withGameRewrite`
   * build the shipped surface from our terrain.
   */
  it.each([
    [123456, wellTiles],
    [987654, wellTilesOther],
  ] as const)(
    "at seed %i the terrain view is the surface before the rewrite",
    async (mapSeed, fx) => {
      const terrain = await terrainAt(mapSeed);
      let checked = 0;
      let wrong = 0;
      const nb = fx.neighbourhood;
      const side = 2 * nb + 1;
      for (const [, x, y, stripped] of fx.wells) {
        const tx = Math.floor(x as number);
        const ty = Math.floor(y as number);
        for (let k = 0; k < side * side; k++) {
          const px = tx + (k % side) - nb - fx.window.x0;
          const py = ty + Math.floor(k / side) - nb - fx.window.y0;
          if (px < 0 || py < 0 || px >= SIZE || py >= SIZE) continue;
          const name = fx.legend[(stripped as string).charCodeAt(k) - 97] as string;
          const [r, g, b] = nameColor(name);
          checked++;
          const i = (py * SIZE + px) * 4;
          if (terrain[i] !== r || terrain[i + 1] !== g || terrain[i + 2] !== b) wrong++;
        }
      }
      expect(checked).toBeGreaterThan(10000);
      expect(wrong).toBe(0);
      const byColour = (counts: Record<string, number>): Map<number, number> => {
        const m = new Map<number, number>();
        for (const [name, n] of Object.entries(counts)) {
          const k = colorKey(...nameColor(name));
          m.set(k, (m.get(k) ?? 0) + n);
        }
        return m;
      };
      const ours = new Map<number, number>();
      for (let i = 0; i < SIZE * SIZE; i++) {
        const k = oursKey(terrain, i);
        ours.set(k, (ours.get(k) ?? 0) + 1);
      }
      expect(ours).toEqual(byColour(fx.strippedTileCounts));
    },
    300000,
  );

  /**
   * **Seed 987654, a map the calibration's first seed did not draw.** The
   * `rocks` view shows every tile, so where it shows a tile it is graded
   * against the shipped run: 1,004 tiles differ with the rewrite drawn,
   * against 1,741 with none (all of them the rewrite). Those are the Rust
   * test's counts for this seed. The ring was calibrated on four seeds,
   * this one among them; leaving it out picks the same rule.
   */
  it("at seed 987654 the rocks view's tiles differ from the real surface at the frozen count", async () => {
    const terrain = await terrainAt(987654);
    const rocks = renderThroughWasm(await engine(), {
      ...PNG_WINDOW,
      seed0: surfaceSeedForPlanet("aquilo", 987654),
      view: "rocks",
    }).slice();
    const want = withGameRewrite(terrain, wellTilesOther);
    const iceberg = colorKey(...ENTITY_COLORS.iceberg);
    let drawn = 0;
    let undrawn = 0;
    let icebergPx = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      if (oursKey(rocks, i) === iceberg) {
        icebergPx++;
        continue;
      }
      if (oursKey(rocks, i) !== oursKey(want, i)) drawn++;
      if (oursKey(terrain, i) !== oursKey(want, i)) undrawn++;
    }
    expect(icebergPx, "the view draws icebergs, so they are skipped, not missed").toBeGreaterThan(
      0,
    );
    expect({ drawn, undrawn }).toEqual({ drawn: 1004, undrawn: 1741 });
  }, 300000);
});

/**
 * Pixels where each Fast view differs from the real surface over the 1024
 * window, the wells' rewrite included. High differs at the rewrite's residual
 * alone (`REWRITE_TILE_PX`: 1,427, 1,427, 1,493), so Fast's own cost is the
 * same 10, 3 and 7 pixels it was before #586.
 */
const FAST_DIFFERING_PX = { all: 1437, resources: 1430, rocks: 1500 } as const;

/**
 * Pixels where sixty-four Fast 128-pixel tiles differ from one Fast render:
 * 432 before #586. A Fast tile places no well outside its own chunks, so it
 * also draws no rewrite from a well just past its edge.
 */
const FAST_SEAM_PX_128 = 520;

/**
 * **The app's Fast setting (#589).** Fast places only the window's own
 * chunks, with no ring of chunks and no correction margin. Every test above
 * grades High; these freeze what Fast gives up against the same real surface.
 */
describe("the Fast accuracy setting", () => {
  /**
   * Frozen per view: pixels where Fast differs from the real surface over
   * the whole 1024 window, where High differs only by the wells' rewrite
   * (above).
   */
  it.each([
    ["all", FAST_DIFFERING_PX.all],
    ["resources", FAST_DIFFERING_PX.resources],
    ["rocks", FAST_DIFFERING_PX.rocks],
  ] as const)(
    "the %s view differs from the real surface at its frozen count",
    async (view, frozen) => {
      const terrain = await pngWindowRender("terrain, levers neutral", { view: "terrain" });
      const fast = await pngWindowRender(`${view}, levers neutral, fast`, {
        view,
        accuracy: "fast",
      });
      expect(countDiffering(terrainWithGameEntities(withGameRewrite(terrain), view), fast)).toBe(
        frozen,
      );
    },
    300000,
  );

  /** Terrain draws no entity, so it is the same picture at either setting. */
  it("leaves the terrain view as it is", async () => {
    const e = await engine();
    const req = { ...PNG_WINDOW, view: "terrain", width: 256, height: 256 } as const;
    const high = renderThroughWasm(e, req).slice();
    const fast = renderThroughWasm(e, { ...req, accuracy: "fast" }).slice();
    expect(fast).toEqual(high);
  });

  /**
   * Frozen: the seams. The app's 128-pixel tiles stitch to the whole render
   * byte for byte at High (above); at Fast they differ at this many pixels.
   */
  it("the app's 128-pixel tiles stitch to the whole render to the frozen seam count", async () => {
    const whole = await pngWindowRender("all, levers neutral, fast", {
      view: "all",
      accuracy: "fast",
    });
    const e = await engine();
    const full: ImageBox = {
      originX: PNG_WINDOW.originX,
      originY: PNG_WINDOW.originY,
      width: SIZE,
      height: SIZE,
      tilesPerPixel: 1,
    };
    const tiles = planTiles(full, 128).map((t) => ({
      ...t,
      data: renderThroughWasm(e, {
        ...PNG_WINDOW,
        view: "all",
        accuracy: "fast",
        originX: t.originX,
        originY: t.originY,
        width: t.width,
        height: t.height,
      }).slice(),
    }));
    expect(tiles).toHaveLength(64);
    const stitched = stitchTiles(full, tiles);
    let n = 0;
    for (let i = 0; i < stitched.length; i += 4) {
      if (stitched[i] !== whole[i] || stitched[i + 1] !== whole[i + 1]) n++;
      else if (stitched[i + 2] !== whole[i + 2]) n++;
    }
    expect(n).toBe(FAST_SEAM_PX_128);
  }, 300000);
});

describe("the wells and icebergs a PACED game holds, for reference only (#589)", () => {
  /**
   * **A reference, not a target. These counts say how far a player's paced
   * generation sits from the preview, and nothing here grades the engine.
   * Do not bend the engine to lower them.** The target is the forced capture
   * above, and this block checks that it is still exact.
   *
   * A real game forces nothing: it queues the request and the engine finishes
   * it over ticks, one chunk after another in columns order. Captured that
   * way over the same window (`oracle-aquilo-real-surface-entities-unforced`,
   * `FMW_UNFORCED=1` in `scripts/probes/aquilo-real-surface-entities`), the
   * map is deterministic (two runs are byte-identical) and differs from the
   * forced one only through the wells' tile rewrite, the random snow and ice
   * explosions of #586: with the rewrite removed, paced equals forced
   * exactly. A later chunk's queue sees the tiles an earlier well rewrote,
   * which shifts the iceberg and crude-oil draws, so the paced game has 18
   * entities the engine does not draw and the engine draws 19 the paced game
   * does not (about 3% of 634). The engine cannot reproduce the explosions,
   * and a player who explores on foot gets a different order again: a
   * walking arm measured 95 to 122 of 637 entities differing (#589).
   *
   * Frozen on 2026-11-28 at 2.1.23, from the engine as it ships:
   *
   * - 616 of the game's 634 window entities are ours, 635 are drawn (the Rust
   *   test `aquilo_entities_whole_window_unforced_reference` holds those);
   * - pixels where our view and our terrain with the paced game's entities
   *   painted on it disagree on the entity shown: `all` 140, `resources` 45,
   *   `rocks` 95, of 1,048,576 (since #586 the tiles are left out, because
   *   the views draw the wells' rewrite and this capture keeps no tiles);
   * - the wells' rewrite touched 2,797 tiles of the window paced, 2,756
   *   forced. Since #586 the engine draws its expected outcome, graded
   *   against the forced capture above.
   */
  const PACED_DIFFERING_PX = { all: 140, resources: 45, rocks: 95 } as const;

  const inWindow = (e: readonly (string | number)[]): boolean =>
    Math.floor(e[1] as number) >= -512 &&
    Math.floor(e[1] as number) < 512 &&
    Math.floor(e[2] as number) >= -512 &&
    Math.floor(e[2] as number) < 512;

  it("the paced capture is the same surface at 2.1.23, generated unforced", () => {
    expect(unforcedEntities.surfaceSeed).toBe(SEED0);
    expect(unforcedEntities.buildLine).toContain("Version: 2.1.23 ");
    expect(unforcedEntities.window).toEqual(realEntities.window);
    expect(unforcedEntities.generation.forced).toBe(false);
    expect(unforcedEntities.generatedChunks).toEqual(realEntities.generatedChunks);
    expect(unforcedEntities.totals).toEqual({
      "crude-oil": 59,
      "fluorine-vent": 16,
      "lithium-brine": 51,
      "lithium-iceberg-big": 460,
      "lithium-iceberg-huge": 48,
    });
    // The rewrite is the only difference, and it touches more tiles paced.
    expect(unforcedEntities.wellTileRewrite.tiles).toBe(2797);
    expect(realEntities.wellTileRewrite.tiles).toBe(2756);
  });

  it("the paced game holds 18 entities the forced one does not, and lacks 19 it has", () => {
    const key = (e: readonly (string | number)[]): string => JSON.stringify(e);
    const forced = realEntities.entities.filter(inWindow);
    const paced = unforcedEntities.entities.filter(inWindow);
    const forcedKeys = new Set(forced.map(key));
    const pacedKeys = new Set(paced.map(key));
    expect(forced).toHaveLength(635);
    expect(paced).toHaveLength(634);
    expect(forced.filter((e) => pacedKeys.has(key(e)))).toHaveLength(616);
    expect(paced.filter((e) => !forcedKeys.has(key(e)))).toHaveLength(18);
    expect(forced.filter((e) => !pacedKeys.has(key(e)))).toHaveLength(19);
  });

  it.each(["all", "resources", "rocks"] as const)(
    "the %s view: still exact against the forced capture, and the paced game's distance from it",
    async (view) => {
      const terrain = await pngWindowRender("terrain, levers neutral", { view: "terrain" });
      const ours = await pngWindowRender(`${view}, levers neutral`, { view });
      // The target stays exact. Without this the block could pass while the
      // engine had drifted, because the paced count is only a distance.
      // Entities only: since #586 the views also draw the wells' tile
      // rewrite, whose tiles neither capture's entity list grades.
      expect(splitDiffering(terrainWithGameEntities(terrain, view), ours).entity).toBe(0);
      const paced = splitDiffering(
        terrainWithGameEntities(terrain, view, unforcedEntities.entities),
        ours,
      ).entity;
      expect(paced).toBe(PACED_DIFFERING_PX[view]);
    },
    300000,
  );
});

describe("the game's full preview PNG, for reference only", () => {
  /**
   * **The preview is not the target, and it holds far more entities.** It
   * runs the generator on the raw argmax and never applies the queue, so
   * overlapping icebergs all stay: the game's own `--report-quantities`
   * queues 1,501 entities in this window where a real surface holds 635
   * (551 against 198 over -256..255, `scripts/probes/real-surface-counts`,
   * 2026-11-27). Its PNG draws 5,692 entity pixels and our `all` view, the
   * real surface's, 4,716: the pixel gap is smaller than the count gap
   * because the preview's extra icebergs mostly overlap each other.
   *
   * **Where both images show a tile, they differ at 2,756 pixels.** Before
   * #586 it was 1,036, the tile correction's footprint at neutral levers
   * where neither image draws an entity (1,064 before #553, when our
   * entities were the preview's and covered the same pixels as the PNG's).
   * Against an uncommitted 1024 x 1024 real surface at neutral levers with
   * every entity autoplace removed (2026-11-26), the corrected terrain
   * matches `get_tile` at all 1,048,576 tiles. Since #586 our view also
   * draws the wells' tile rewrite, which the preview does not: it moved
   * 1,821 pixels of this view, 1,745 of which matched the PNG before and 25
   * of which match it now (1,036 + 1,745 - 25 = 2,756; that this equals the
   * rewrite's own tile count is a coincidence).
   */
  const PREVIEW_ENTITY_PX = 5692;
  const OUR_ENTITY_PX = 4716;
  const TERRAIN_PX = 2756;

  it("draws far more entities than a real surface, and the terrain differs by the correction", async () => {
    const game = fullPng();
    const ours = await pngWindowRender("all, levers neutral", { view: "all" });
    let terrainOnly = 0;
    let gameEntityPx = 0;
    let ourEntityPx = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      const g = gameKey(game, i);
      const o = oursKey(ours, i);
      if (ENTITY_BY_KEY.has(g)) gameEntityPx++;
      if (ENTITY_BY_KEY.has(o)) ourEntityPx++;
      if (g !== o && TILE_KEYS.has(g) && TILE_KEYS.has(o)) terrainOnly++;
    }
    expect(gameEntityPx).toBe(PREVIEW_ENTITY_PX);
    expect(ourEntityPx).toBe(OUR_ENTITY_PX);
    expect(terrainOnly).toBe(TERRAIN_PX);
  }, 300000);
});

describe("the WASM engine's entity footprint contains every entity the game drew", () => {
  /**
   * A SUPERSET check. The footprint is white where any well, or an iceberg on a
   * land tile, has a probability above 0; no roll and no collision test. Every
   * entity pixel the game drew should sit on or next to a white pixel.
   *
   * **Grown by one pixel, 7 game pixels fall outside, all iceberg.** The game
   * draws a huge iceberg at its own size, 3.7 x 2.5 tiles, so its far edge can
   * sit two pixels from the tile it was rolled on. Grown by two pixels the
   * footprint holds every one. Both numbers are frozen, so a footprint that
   * shrinks shows at once at either radius.
   */
  it("the footprint contains every entity pixel the game drew", async () => {
    const game = fullPng();
    const footprint = await pngWindowRender("footprint", { view: "entityFootprint" });
    const white = (i: number): boolean => footprint[i * 4] !== 0;
    const outsideAt = (radius: number): Record<EntityName, number> => {
      const out = { crudeOil: 0, lithiumBrine: 0, fluorineVent: 0, iceberg: 0 };
      for (let y = 0; y < SIZE; y++) {
        for (let x = 0; x < SIZE; x++) {
          const n = ENTITY_BY_KEY.get(gameKey(game, y * SIZE + x));
          if (!n) continue;
          if (!anyWithin(x, y, radius, SIZE, SIZE, white)) out[n]++;
        }
      }
      return out;
    };
    let gameEntityPx = 0;
    for (let i = 0; i < SIZE * SIZE; i++) if (ENTITY_BY_KEY.has(gameKey(game, i))) gameEntityPx++;
    expect(gameEntityPx).toBe(5692);
    expect(outsideAt(1)).toEqual({
      crudeOil: 0,
      lithiumBrine: 0,
      fluorineVent: 0,
      iceberg: 7,
    });
    expect(outsideAt(2)).toEqual({
      crudeOil: 0,
      lithiumBrine: 0,
      fluorineVent: 0,
      iceberg: 0,
    });
  }, 300000);

  it("the footprint is neither empty nor more than 10% of the window, so the superset is not free", async () => {
    const footprint = await pngWindowRender("footprint", { view: "entityFootprint" });
    let painted = 0;
    for (let i = 0; i < SIZE * SIZE; i++) if (footprint[i * 4] !== 0) painted++;
    const share = painted / (SIZE * SIZE);
    expect(share).toBeGreaterThan(0.01);
    expect(share).toBeLessThan(0.1);
  }, 300000);
});

/**
 * The tier-3 freeze section for this spec. See `tier3Frozen.ts`.
 *
 * Every Aquilo render is graded against values recorded on 2026-10-23, the
 * day the terrain gap above was measured at 0. There is no TypeScript arm and
 * never was, so these rows are the only thing that notices a byte moving.
 */
const SECTION = "aquilo:render";

interface Window {
  readonly label: string;
  readonly originX: number;
  readonly originY: number;
}

/**
 * Two 128 x 128 windows, each chosen from a sweep of the composite to hold
 * at least one well and one iceberg (asserted below, not assumed).
 *
 * - **spawn**: the tiny fluorine vent near spawn at (-41, -68), crude oil and
 *   dense icebergs.
 * - **lithium, north-east**: a lithium brine field with icebergs, at an origin
 *   off the 32-tile chunk grid, where lithium brine and icebergs overlap.
 *
 * Between them the two windows carry all three well colours.
 */
const WINDOWS: readonly Window[] = [
  { label: "spawn", originX: -64, originY: -128 },
  { label: "lithium, north-east", originX: 131, originY: -447 },
];
const WINDOW_SIDE = 128;
const VIEWS = ["terrain", "resources", "rocks", "all"] as const;

/**
 * Rows this spec must record: 4 views x 2 windows, plus one slider case per
 * lever. Kept as a literal so a record run that falls short drops the section
 * rather than writing a short table.
 */
const ROWS = 14;

expectRecordedRows(SECTION, ROWS);
afterAll(flushRecording);

function windowRequest(w: Window, over: Partial<AquiloRenderRequest> = {}): AquiloRenderRequest {
  return {
    planet: "aquilo",
    seed0: SEED0,
    width: WINDOW_SIDE,
    height: WINDOW_SIDE,
    originX: w.originX,
    originY: w.originY,
    tilesPerPixel: 1,
    ...over,
  };
}

describe("the WASM engine renders Aquilo's views to their frozen bytes", () => {
  it.each(VIEWS)("renders %s to its frozen bytes on every window", async (view) => {
    const e = await engine();
    for (const w of WINDOWS) {
      const px = renderThroughWasm(e, windowRequest(w, { view }));
      expect(px.length, `${w.label}: length`).toBe(WINDOW_SIDE * WINDOW_SIDE * 4);
      expectFrozen(SECTION, w.label, view, foldPixels(px));
    }
  });

  /**
   * "A window must contain the thing it grades." Each window's composite holds
   * a well and an iceberg, and its rocks view really paints `ICEBERG_COLOR`.
   * The rocks view can show MORE iceberg pixels than the composite, never
   * fewer: in the composite an earlier-queued well keeps a tile both cover
   * (see the overlap test below).
   */
  it("every window holds a well and an iceberg, and the rocks view paints icebergs", async () => {
    const e = await engine();
    const seen = new Set<EntityName>();
    for (const w of WINDOWS) {
      const all = entityCounts(renderThroughWasm(e, windowRequest(w, { view: "all" })));
      const wells = WELL_NAMES.reduce((s, n) => s + all[n], 0);
      expect(wells, `${w.label}: well pixels`).toBeGreaterThanOrEqual(9);
      expect(all.iceberg, `${w.label}: iceberg pixels`).toBeGreaterThanOrEqual(9);
      for (const n of WELL_NAMES) if (all[n] > 0) seen.add(n);
      const rocks = entityCounts(renderThroughWasm(e, windowRequest(w, { view: "rocks" })));
      expect(rocks.iceberg, `${w.label}: rocks view iceberg pixels`).toBeGreaterThan(0);
      expect(
        rocks.iceberg,
        `${w.label}: the composite hides no iceberg pixel the rocks view lacks`,
      ).toBeGreaterThanOrEqual(all.iceberg);
    }
    expect([...seen].sort(), "all three wells across the two windows").toEqual(
      [...WELL_NAMES].sort(),
    );
  });

  /**
   * Where a well and an iceberg cover the same tile, the one of the earlier
   * autoplace group is drawn. The groups queue in `order`: fluorine vent and
   * lithium brine before the icebergs, crude oil after them. So the composite
   * shows brine or vent over an iceberg, and an iceberg over crude oil. Both
   * kinds of overlap are found from the two single-layer views over both
   * windows; each must occur, so neither half of the rule is vacuous.
   *
   * This is the preview's rule (the first queued wins), measured on its PNG
   * in #492. A real surface lets a well and an iceberg overlap, because their
   * collision masks share no layer, but how a player's map draws two such
   * entities on one tile was not measured; the real-surface test above paints
   * both sides by this rule, so it cannot grade it.
   */
  it("an overlap shows whichever entity the game queued first", async () => {
    const e = await engine();
    const iceberg = colorKey(...ENTITY_COLORS.iceberg);
    const seen = { earlyWellOverIceberg: 0, icebergOverCrude: 0 };
    for (const w of WINDOWS) {
      const resources = renderThroughWasm(e, windowRequest(w, { view: "resources" })).slice();
      const rocks = renderThroughWasm(e, windowRequest(w, { view: "rocks" })).slice();
      const all = renderThroughWasm(e, windowRequest(w, { view: "all" }));
      for (let i = 0; i < WINDOW_SIDE * WINDOW_SIDE; i++) {
        const well = ENTITY_BY_KEY.get(oursKey(resources, i));
        if (!well || oursKey(rocks, i) !== iceberg) continue;
        if (well === "crudeOil") {
          seen.icebergOverCrude++;
          expect(oursKey(all, i), `${w.label}: iceberg over crude oil`).toBe(iceberg);
        } else {
          seen.earlyWellOverIceberg++;
          expect(oursKey(all, i), `${w.label}: ${well} over an iceberg`).toBe(
            oursKey(resources, i),
          );
        }
      }
    }
    expect(seen.earlyWellOverIceberg).toBeGreaterThan(0);
    expect(seen.icebergOverCrude).toBeGreaterThan(0);
  });

  it("the windows are not the same picture", async () => {
    const e = await engine();
    const digests = WINDOWS.map((w) =>
      foldPixels(renderThroughWasm(e, windowRequest(w, { view: "all" }))),
    );
    expect(new Set(digests).size).toBe(WINDOWS.length);
  });
});

describe("tiled equals whole for the all view", () => {
  /**
   * 256 x 256 as one request against the same window cut into tiles. Since
   * #553 each request places its own chunks plus one ring
   * (`AQUILO_ENTITY_RING_CHUNKS`), so a tile needs no halo from the worker
   * pool, and the pool's `placementSweepBox` is not read for Aquilo.
   *
   * The tiles are 100 pixels wide, so their seams at x = -28 and x = 72 cut
   * through chunks rather than along chunk lines. That is the case a
   * chunk-local cache could get wrong, and the control below shows entities
   * really are drawn across those seams. The app's own 128-pixel tiles over
   * the whole 1024 window are stitched in the real-surface tests above.
   */
  const FULL: ImageBox = {
    originX: -128,
    originY: -128,
    width: 256,
    height: 256,
    tilesPerPixel: 1,
  };
  const base: AquiloRenderRequest = {
    planet: "aquilo",
    seed0: SEED0,
    view: "all",
    ...FULL,
  };
  const TILE_PX = 100;

  it("tiled equals whole for the all view, with seams inside chunks", async () => {
    const e = await engine();
    const whole = renderThroughWasm(e, base).slice();
    const counts = entityCounts(whole);
    for (const n of ENTITY_NAMES) expect(counts[n], `${n} pixels in the window`).toBeGreaterThan(0);
    const tiles = planTiles(FULL, TILE_PX).map((t) => {
      const sub: AquiloRenderRequest = {
        ...base,
        originX: t.originX,
        originY: t.originY,
        width: t.width,
        height: t.height,
      };
      return { ...t, data: renderThroughWasm(e, sub).slice() };
    });
    expect(stitchTiles(FULL, tiles)).toEqual(whole);
  });

  it("entities are drawn across the tile seams, so the test above can fail", async () => {
    const e = await engine();
    const whole = renderThroughWasm(e, base);
    // Entity pixels on both sides of a vertical seam, in the same row.
    let straddling = 0;
    for (const seam of [TILE_PX, 2 * TILE_PX]) {
      for (let y = 0; y < FULL.height; y++) {
        const left = ENTITY_BY_KEY.get(oursKey(whole, y * FULL.width + seam - 1));
        const right = ENTITY_BY_KEY.get(oursKey(whole, y * FULL.width + seam));
        if (left && right) straddling++;
      }
    }
    expect(straddling).toBeGreaterThan(0);
  });
});

describe("each slider crosses the ABI", () => {
  /**
   * Moving any one of the six levers changes the composite. One lever at a
   * time, because moving two together lets a module that ignores one of them
   * pass.
   *
   * **The windows were swept for, because most windows are dead to most
   * levers.** Measured 2026-10-23 on 256 x 256 composites, one lever at a time:
   * the window around spawn does not move for a size of 0.25, 0.5, 2 or 4 on
   * any of the three wells, only for 0, and a
   * window moves only for the wells whose fields reach it. The crude-and-lithium window
   * below moves 2,048 / 1,585 / 1,391 / 2,481 pixels for crude frequency, crude
   * size, lithium frequency and lithium size at 2; the fluorine window moves
   * 2,307 and 3,092 for fluorine frequency and size at 2.
   */
  const CRUDE_LITHIUM: Window = { label: "crude and lithium, west", originX: -512, originY: -192 };
  const FLUORINE: Window = { label: "fluorine, north-west", originX: -192, originY: -448 };
  const SLIDER_SIDE = 256;
  const CASES: readonly {
    label: string;
    window: Window;
    controls: AquiloResourceControls;
  }[] = [
    {
      label: "crude oil frequency",
      window: CRUDE_LITHIUM,
      controls: { crudeOil: { frequency: 2 } },
    },
    { label: "crude oil size", window: CRUDE_LITHIUM, controls: { crudeOil: { size: 2 } } },
    {
      label: "lithium brine frequency",
      window: CRUDE_LITHIUM,
      controls: { lithiumBrine: { frequency: 2 } },
    },
    { label: "lithium brine size", window: CRUDE_LITHIUM, controls: { lithiumBrine: { size: 2 } } },
    {
      label: "fluorine vent frequency",
      window: FLUORINE,
      controls: { fluorineVent: { frequency: 2 } },
    },
    { label: "fluorine vent size", window: FLUORINE, controls: { fluorineVent: { size: 2 } } },
  ];

  const request = (w: Window, controls?: AquiloResourceControls): AquiloRenderRequest =>
    windowRequest(w, {
      view: "all",
      width: SLIDER_SIDE,
      height: SLIDER_SIDE,
      ...(controls ? { aquiloResourceControls: controls } : {}),
    });

  // Two windows, three cases each: render each neutral picture once.
  const neutralByWindow = new Map<string, Uint8ClampedArray>();

  it.each(CASES)("$label changes the picture and renders to its frozen bytes", async (c) => {
    const e = await engine();
    let neutral = neutralByWindow.get(c.window.label);
    if (!neutral) {
      neutral = renderThroughWasm(e, request(c.window)).slice();
      neutralByWindow.set(c.window.label, neutral);
    }
    const moved = renderThroughWasm(e, request(c.window, c.controls));
    expect(Array.from(moved)).not.toEqual(Array.from(neutral));
    expectFrozen(SECTION, `slider ${c.label}`, "all", foldPixels(moved));
  });
});

describe("the tier-3 freeze covers this spec rather than merely existing", () => {
  it.skipIf(RECORDING)("consults every frozen row exactly once", () => {
    expect(frozenCount(SECTION), "rows in the committed table").toBe(ROWS);
    expect(consultedCount(SECTION), "distinct rows this run looked up").toBe(ROWS);
  });
});
