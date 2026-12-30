import type { VulcanusResourceControls } from "../eval/ctx";
import type {
  ElevationRenderRequest,
  ElevationRenderResult,
} from "../preview/elevationRenderRequest";
import { planBlocks, pooled, searchArea } from "../towers/findTowerSpots";
import type { Rect } from "../islands/largestRectangle";
import { BUILD_BITS } from "../wasm/request";
import { demolisherFreeChunks, type ChunkIsSafe } from "./demolisherStart";
import { pauseForPage, pickRectangles } from "./pickRectangles";

/**
 * The Vulcanus build area finder (#304): the largest rectangles near spawn with
 * nothing in the way of building.
 *
 * ## What is in the way
 *
 * Lava, always: it is the only Vulcanus tile a building cannot stand on. Cliffs
 * and crater rings, unless the reader asks for them to be counted as removed:
 * cliff explosives clear both, but need Vulcanus's own science pack, so a new
 * arrival has to build around them. Ore can be built on and rocks can be mined,
 * so neither counts. The engine's `buildTiles` view reports all three a tile at
 * a time (#666), lava under a cliff included.
 *
 * ## The two lists
 *
 * `safe` holds rectangles in chunks with no demolisher, `demolisher` the ones
 * in a demolisher's territory. **No rectangle crosses the border**: an open
 * stretch that does is cut there, and each part competes in its own list. So
 * nothing in the second list is safe, everything in the first one is, and no
 * two rectangles overlap in either list or between them.
 *
 * Each list is greedy, largest area first: take the largest rectangle, then the
 * largest in what is left.
 */

export interface BuildArea {
  /** The top-left tile. */
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  /** Distance from the map origin to the rectangle's centre, in tiles. */
  readonly distance: number;
  /** It touches the edge of the searched square, so it may really be larger. */
  readonly clipped: boolean;
}

export interface BuildAreaLists {
  readonly safe: readonly BuildArea[];
  readonly demolisher: readonly BuildArea[];
}

export interface BuildAreaResult {
  /** Cliffs and crater rings in the way. */
  readonly withCliffs: BuildAreaLists;
  /** Both counted as removed. */
  readonly cliffsRemoved: BuildAreaLists;
}

export interface BuildAreaOptions {
  /** The VULCANUS surface seed (`surfaceSeedForPlanet("vulcanus", mapSeed)`). */
  readonly seed0: number;
  readonly volcanismControls?: { readonly frequency: number; readonly size: number };
  /** Ore moves cliffs too: the game removes a cliff that an ore patch covers. */
  readonly resourceControls?: VulcanusResourceControls;
  /** The preset's "no enemies" mode: no demolishers, so every chunk is safe. */
  readonly noEnemies: boolean;
  /** Half the searched square's side, in tiles, around the map origin. */
  readonly radius: number;
  /** Most rectangles per list. */
  readonly limit?: number;
  /** Same shape as `WorkerHost.execute`. */
  readonly execute: (req: ElevationRenderRequest, slot: number) => Promise<ElevationRenderResult>;
  /** Requests in flight at once; one per worker. */
  readonly concurrency: number;
  readonly signal?: AbortSignal;
  readonly onProgress?: (done: number, total: number) => void;
}

export const DEFAULT_LIMIT = 10;
/** One chunk. Anything narrower is a corridor, however long. */
export const MIN_SIDE = 32;

/**
 * What a tile holds. The first three are the engine's own bits, copied as they
 * are; bit 7 belongs to `pickRectangles`.
 */
export const LAVA = BUILD_BITS.lava;
export const CLIFF = BUILD_BITS.cliff;
/** A `crater-cliff`, one segment of a small crater's ring. */
export const CRATER = BUILD_BITS.crater;
export const SAFE = 8;
const IN_THE_WAY = LAVA | CLIFF | CRATER;

export interface GroundMap {
  readonly x0: number;
  readonly y0: number;
  readonly side: number;
  readonly bits: Uint8Array;
}

type Block = { x0: number; y0: number; width: number; height: number };

/** Copy one rendered block into the map, with its chunks' safety. */
export function absorbGround(
  map: GroundMap,
  block: Block,
  rgba: Uint8ClampedArray,
  isSafe: ChunkIsSafe,
): void {
  const chunks = Math.ceil(block.width / 32);
  const safe = new Uint8Array(chunks);
  for (let j = 0; j < block.height; j++) {
    const y = block.y0 + j;
    if (j % 32 === 0) {
      for (let c = 0; c < chunks; c++) safe[c] = isSafe(block.x0 / 32 + c, y / 32) ? SAFE : 0;
    }
    const row = (y - map.y0) * map.side + (block.x0 - map.x0);
    for (let i = 0; i < block.width; i++) {
      const tile = (rgba[(j * block.width + i) * 4] as number) & IN_THE_WAY;
      map.bits[row + i] = tile | (safe[i >> 5] as number);
    }
  }
}

/** The request for one block. */
export function groundRequest(
  id: number,
  block: Block,
  opts: Pick<BuildAreaOptions, "seed0" | "volcanismControls" | "resourceControls">,
): ElevationRenderRequest {
  return {
    id,
    seed0: opts.seed0,
    planet: "vulcanus",
    view: "buildTiles",
    accuracy: "high",
    width: block.width,
    height: block.height,
    originX: block.x0,
    originY: block.y0,
    tilesPerPixel: 1,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [],
    vulcanusVolcanismControls: opts.volcanismControls,
    vulcanusResourceControls: opts.resourceControls,
  };
}

/** The smallest window holding every safe chunk, in the map's own tiles. */
function safeWindow(map: GroundMap): Rect {
  const chunks = map.side / 32;
  let [x0, y0, x1, y1] = [chunks, chunks, 0, 0];
  for (let cy = 0; cy < chunks; cy++) {
    for (let cx = 0; cx < chunks; cx++) {
      if (((map.bits[(cy * map.side + cx) * 32] as number) & SAFE) === 0) continue;
      x0 = Math.min(x0, cx);
      y0 = Math.min(y0, cy);
      x1 = Math.max(x1, cx + 1);
      y1 = Math.max(y1, cy + 1);
    }
  }
  return {
    x: x0 * 32,
    y: y0 * 32,
    width: Math.max(0, x1 - x0) * 32,
    height: Math.max(0, y1 - y0) * 32,
  };
}

/** Both lists, with cliffs in the way and with them removed. */
export async function listBuildAreas(
  map: GroundMap,
  limit: number = DEFAULT_LIMIT,
  signal?: AbortSignal,
  pause: () => Promise<void> = pauseForPage,
): Promise<BuildAreaResult> {
  const everywhere: Rect = { x: 0, y: 0, width: map.side, height: map.side };
  const near = safeWindow(map);
  const list = async (blocked: number, safe: boolean): Promise<BuildArea[]> => {
    const rects = await pickRectangles({
      bits: map.bits,
      side: map.side,
      mask: blocked | SAFE,
      want: safe ? SAFE : 0,
      window: safe ? near : everywhere,
      limit,
      minSide: MIN_SIDE,
      pause,
      signal,
    });
    return rects.map((r) => {
      const x = map.x0 + r.x;
      const y = map.y0 + r.y;
      return {
        x,
        y,
        width: r.width,
        height: r.height,
        distance: Math.hypot(x + r.width / 2, y + r.height / 2),
        clipped:
          r.x === 0 || r.y === 0 || r.x + r.width === map.side || r.y + r.height === map.side,
      };
    });
  };
  // One at a time: the picks mark tiles in the one shared map as they go.
  const lists = async (blocked: number): Promise<BuildAreaLists> => ({
    safe: await list(blocked, true),
    demolisher: await list(blocked, false),
  });
  return { withCliffs: await lists(IN_THE_WAY), cliffsRemoved: await lists(LAVA) };
}

/** Render the searched square and list its largest clear rectangles. */
export async function findBuildAreas(opts: BuildAreaOptions): Promise<BuildAreaResult> {
  const area = searchArea(opts.radius);
  const map: GroundMap = { ...area, bits: new Uint8Array(area.side * area.side) };
  const isSafe = opts.noEnemies ? () => true : demolisherFreeChunks(opts.seed0);
  const blocks = planBlocks(area, opts.concurrency);
  let done = 0;
  opts.onProgress?.(0, blocks.length);
  await pooled(
    blocks.map((block, id) => async (slot: number) => {
      const res = await opts.execute(groundRequest(id, block, opts), slot);
      absorbGround(map, block, new Uint8ClampedArray(res.buffer), isSafe);
    }),
    opts.concurrency,
    opts.signal,
    () => {
      done++;
      opts.onProgress?.(done, blocks.length);
    },
  );
  opts.signal?.throwIfAborted();
  return listBuildAreas(map, opts.limit, opts.signal);
}
