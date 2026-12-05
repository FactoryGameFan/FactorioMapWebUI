import type {
  ElevationRenderRequest,
  ElevationRenderResult,
} from "../preview/elevationRenderRequest";
import { TOWER_BITS, type GlebaControls } from "../wasm/request";

/**
 * The Gleba tower finder (#581): where an agricultural tower plants the most
 * yumako or jellynut fruit on the map a player gets.
 *
 * The engine scores every tile of the searched square (`towerScores`, see
 * `crates/fmw-noise/src/placement/gleba_towers.rs` for the rules and how they
 * were measured). This module cuts the square into worker requests, collects
 * the scores, and picks the spots to list.
 *
 * ## Which spots are listed
 *
 * **Greedy, best score first, and no two listed towers' reaches overlap.** A
 * tower reaches 21 x 21 tiles, so a listed tower rules out every candidate
 * whose centre is within 20 tiles of it on both axes. A raw top list would
 * repeat one good patch many times over: every tile next to the best spot
 * scores nearly as well. Two towers whose reaches overlap also compete for the
 * same ground, whether or not their cells line up, because a plant in one
 * tower's cell blocks the overlapping cell of the other. With no overlap, the
 * listed fruit adds up: a player can build every listed tower and get the sum.
 *
 * Ties go to the spot nearer spawn, then to the lower `y`, then the lower `x`,
 * so the list does not depend on the order the workers answer in.
 *
 * Only towers whose whole reach lies inside the searched square are listed.
 * The engine scores the edge towers correctly too (it reads tiles and cliffs a
 * chunk past the window), but the panel draws each listed tower's cells from
 * the cell bits, which it has only inside the square.
 */

/** The two fruits, in the order the engine writes them (R, then G). */
export const FRUITS = ["yumako", "jellynut"] as const;
export type Fruit = (typeof FRUITS)[number];

/** Cells a tower plants: a 7 x 7 grid of 3 x 3-tile cells less its own. */
export const TOWER_CELLS = 48;
/** Cells on each side of the tower's own (`radius = 3`). */
export const TOWER_RADIUS_CELLS = 3;
/** A growth cell's side in tiles. */
export const CELL_TILES = 3;
/** How far a tower's cells reach from its centre tile: 9 tiles to the last centre, one more to its edge. */
export const REACH_TILES = TOWER_RADIUS_CELLS * CELL_TILES + 1;
/** Fruit per harvest, measured in the game for both fruits and every soil. */
export const FRUIT_PER_HARVEST = 50;
/** Growth time in minutes (18,000 ticks). A tower keeps up with all 48 cells. */
export const GROWTH_MINUTES = 5;

/** What one of a tower's 48 cells does. */
export type CellState =
  /** All 9 tiles are the fruit's soil and nothing blocks the cell. */
  | "plants"
  /** All 9 tiles are the fruit's soil, but a cliff blocks the cell. */
  | "blocked"
  /** At least one tile is not the fruit's soil. */
  | "none";

export interface TowerSpot {
  readonly fruit: Fruit;
  /** The tower's centre tile; the tower's centre is at `x + 0.5, y + 0.5`. */
  readonly x: number;
  readonly y: number;
  /** Cells that plant, 0 to 48. */
  readonly cells: number;
  /** `cells * 50` fruit every 5 minutes. */
  readonly fruitPer5Min: number;
  /** Distance from the map origin to the tower's centre, in tiles. */
  readonly distance: number;
  /**
   * The 49 cells of the 7 x 7 grid, rows first, cell `(i, j)` at index
   * `(j + 3) * 7 + (i + 3)`, its centre tile at `(x + 3i, y + 3j)`. The middle
   * one, index 24, is the tower's own and is always `"none"`.
   */
  readonly grid: readonly CellState[];
}

export interface TowerSearchResult {
  readonly yumako: readonly TowerSpot[];
  readonly jellynut: readonly TowerSpot[];
  /** The searched square: tiles `x0 .. x0 + side - 1` on both axes. */
  readonly area: { readonly x0: number; readonly y0: number; readonly side: number };
  /** Tiles a tower can stand on with at least one planting cell, per fruit. */
  readonly candidates: Readonly<Record<Fruit, number>>;
}

export interface TowerSearchOptions {
  /** The GLEBA surface seed (`surfaceSeedForPlanet("gleba", mapSeed)`). */
  readonly seed0: number;
  /** Gleba's levers, passed through to the engine undefaulted. */
  readonly glebaControls?: GlebaControls;
  /** Half the searched square's side, in tiles, around the map origin. */
  readonly radius: number;
  /** Most spots listed per fruit. */
  readonly limit?: number;
  /** Same shape as `WorkerHost.execute`. */
  readonly execute: (req: ElevationRenderRequest, slot: number) => Promise<ElevationRenderResult>;
  /** Requests in flight at once; one per worker. */
  readonly concurrency: number;
  readonly signal?: AbortSignal;
  readonly onProgress?: (done: number, total: number) => void;
}

/** Spots listed per fruit by default. */
export const DEFAULT_LIMIT = 20;

/** A worker request's side in tiles, at most. Chunk aligned. */
const BLOCK_TILES = 512;

/** The searched square for `radius`: chunk aligned, centred on the origin. */
export function searchArea(radius: number): { x0: number; y0: number; side: number } {
  const half = Math.max(32, Math.ceil(radius / 32) * 32);
  return { x0: -half, y0: -half, side: 2 * half };
}

/**
 * The worker requests that cover the square: about one per worker, each
 * chunk aligned and at most {@link BLOCK_TILES} on a side. Each request also
 * corrects and places cliffs one chunk past its own edge, so fewer, larger
 * requests waste less; but a request per worker keeps them all busy.
 */
export function planBlocks(
  area: { x0: number; y0: number; side: number },
  concurrency: number,
): { x0: number; y0: number; width: number; height: number }[] {
  const chunks = area.side / 32;
  // The fewest blocks per axis that both fit BLOCK_TILES and give every
  // worker one, rounded to whole chunks.
  let per = Math.ceil(area.side / BLOCK_TILES);
  while (per * per < concurrency && per < chunks) per++;
  const edges = Array.from(
    { length: per + 1 },
    (_unused, i) => Math.round((i * chunks) / per) * 32,
  );
  const out: { x0: number; y0: number; width: number; height: number }[] = [];
  for (let j = 0; j < per; j++) {
    for (let i = 0; i < per; i++) {
      out.push({
        x0: area.x0 + (edges[i] as number),
        y0: area.y0 + (edges[j] as number),
        width: (edges[i + 1] as number) - (edges[i] as number),
        height: (edges[j + 1] as number) - (edges[j] as number),
      });
    }
  }
  return out;
}

/** The per-tile results of a whole search, before any spot is picked. */
export interface TowerScoreMap {
  readonly x0: number;
  readonly y0: number;
  readonly side: number;
  /** Per fruit, each tile's score (0 where a tower cannot stand). */
  readonly score: Readonly<Record<Fruit, Uint8Array>>;
  /** Each tile's `TOWER_BITS`. */
  readonly bits: Uint8Array;
}

/** Copy one request's pixels into the map. */
export function absorbBlock(
  map: TowerScoreMap,
  block: { x0: number; y0: number; width: number; height: number },
  rgba: Uint8ClampedArray,
): void {
  for (let j = 0; j < block.height; j++) {
    const row = (block.y0 + j - map.y0) * map.side + (block.x0 - map.x0);
    for (let i = 0; i < block.width; i++) {
      const p = (j * block.width + i) * 4;
      map.score.yumako[row + i] = rgba[p] as number;
      map.score.jellynut[row + i] = rgba[p + 1] as number;
      map.bits[row + i] = rgba[p + 2] as number;
    }
  }
}

const CELL_BIT: Record<Fruit, number> = {
  yumako: TOWER_BITS.yumakoCell,
  jellynut: TOWER_BITS.jellynutCell,
};
const SOIL_BIT: Record<Fruit, number> = {
  yumako: TOWER_BITS.yumakoSoil,
  jellynut: TOWER_BITS.jellynutSoil,
};

/** The 49 cell states of a tower at `(x, y)`, which must have its reach in the map. */
export function towerGrid(map: TowerScoreMap, fruit: Fruit, x: number, y: number): CellState[] {
  const out: CellState[] = [];
  for (let j = -TOWER_RADIUS_CELLS; j <= TOWER_RADIUS_CELLS; j++) {
    for (let i = -TOWER_RADIUS_CELLS; i <= TOWER_RADIUS_CELLS; i++) {
      if (i === 0 && j === 0) {
        out.push("none");
        continue;
      }
      const b =
        map.bits[(y + CELL_TILES * j - map.y0) * map.side + (x + CELL_TILES * i - map.x0)] ?? 0;
      out.push(
        (b & CELL_BIT[fruit]) !== 0 ? "plants" : (b & SOIL_BIT[fruit]) !== 0 ? "blocked" : "none",
      );
    }
  }
  return out;
}

/** Whether two towers' 21 x 21 reaches share a tile. */
export function reachesOverlap(a: { x: number; y: number }, b: { x: number; y: number }): boolean {
  const span = 2 * REACH_TILES + 1;
  return Math.abs(a.x - b.x) < span && Math.abs(a.y - b.y) < span;
}

/**
 * The listed spots for one fruit: greedy by score, no two reaches overlapping
 * (see the module header).
 */
export function pickSpots(map: TowerScoreMap, fruit: Fruit, limit: number): TowerSpot[] {
  const score = map.score[fruit];
  const lo = REACH_TILES;
  const hi = map.side - REACH_TILES;
  const candidates: { x: number; y: number; cells: number; distance: number }[] = [];
  for (let j = lo; j < hi; j++) {
    for (let i = lo; i < hi; i++) {
      const cells = score[j * map.side + i] as number;
      if (cells === 0) continue;
      const x = map.x0 + i;
      const y = map.y0 + j;
      candidates.push({ x, y, cells, distance: Math.hypot(x + 0.5, y + 0.5) });
    }
  }
  candidates.sort((a, b) => b.cells - a.cells || a.distance - b.distance || a.y - b.y || a.x - b.x);
  const span = 2 * REACH_TILES + 1;
  const bucket = (v: number) => Math.floor(v / span);
  const taken = new Map<string, { x: number; y: number }[]>();
  const out: TowerSpot[] = [];
  for (const c of candidates) {
    if (out.length >= limit) break;
    let clear = true;
    for (let dj = -1; dj <= 1 && clear; dj++) {
      for (let di = -1; di <= 1 && clear; di++) {
        for (const t of taken.get(`${bucket(c.x) + di},${bucket(c.y) + dj}`) ?? []) {
          if (reachesOverlap(c, t)) {
            clear = false;
            break;
          }
        }
      }
    }
    if (!clear) continue;
    const key = `${bucket(c.x)},${bucket(c.y)}`;
    taken.set(key, [...(taken.get(key) ?? []), c]);
    out.push({
      fruit,
      x: c.x,
      y: c.y,
      cells: c.cells,
      fruitPer5Min: c.cells * FRUIT_PER_HARVEST,
      distance: c.distance,
      grid: towerGrid(map, fruit, c.x, c.y),
    });
  }
  return out;
}

/** Tiles inside the listable part of the map with a positive score, per fruit. */
function countCandidates(map: TowerScoreMap): Record<Fruit, number> {
  const out: Record<Fruit, number> = { yumako: 0, jellynut: 0 };
  for (const fruit of FRUITS) {
    const score = map.score[fruit];
    for (let j = REACH_TILES; j < map.side - REACH_TILES; j++) {
      for (let i = REACH_TILES; i < map.side - REACH_TILES; i++) {
        if ((score[j * map.side + i] as number) > 0) out[fruit]++;
      }
    }
  }
  return out;
}

/** The request for one block. Everything but the Gleba levers is unread. */
export function towerRequest(
  id: number,
  seed0: number,
  block: { x0: number; y0: number; width: number; height: number },
  glebaControls: GlebaControls | undefined,
): ElevationRenderRequest {
  return {
    id,
    seed0,
    planet: "gleba",
    view: "towerScores",
    width: block.width,
    height: block.height,
    originX: block.x0,
    originY: block.y0,
    tilesPerPixel: 1,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [],
    glebaControls,
  };
}

/**
 * Run `jobs` with at most `limit` in flight, each runner on a fixed slot (as
 * `findIslands`). The first failure stops every runner from taking a new job,
 * and the call rejects only once the jobs already running have settled. A
 * rejection that returned at once would let the panel start a new search
 * while the old one's requests were still on the shared worker host, whose
 * request ids restart at 0 each search.
 */
export async function pooled(
  jobs: readonly ((slot: number) => Promise<void>)[],
  limit: number,
  signal: AbortSignal | undefined,
  onDone: () => void,
): Promise<void> {
  let next = 0;
  let failed = false;
  let firstError: unknown;
  const runners = Array.from({ length: Math.max(1, limit) }, async (_unused, slot) => {
    for (;;) {
      if (failed || signal?.aborted) return;
      const i = next++;
      if (i >= jobs.length) return;
      try {
        await (jobs[i] as (s: number) => Promise<void>)(slot);
      } catch (e) {
        if (!failed) {
          failed = true;
          firstError = e;
        }
        return;
      }
      onDone();
    }
  });
  await Promise.all(runners);
  if (failed) throw firstError;
}

/** Score the square through the engine. */
export async function scoreTowers(opts: TowerSearchOptions): Promise<TowerScoreMap> {
  const area = searchArea(opts.radius);
  const n = area.side * area.side;
  const map: TowerScoreMap = {
    ...area,
    score: { yumako: new Uint8Array(n), jellynut: new Uint8Array(n) },
    bits: new Uint8Array(n),
  };
  const blocks = planBlocks(area, opts.concurrency);
  let done = 0;
  opts.onProgress?.(0, blocks.length);
  await pooled(
    blocks.map((block, id) => async (slot: number) => {
      const res = await opts.execute(towerRequest(id, opts.seed0, block, opts.glebaControls), slot);
      absorbBlock(map, block, new Uint8ClampedArray(res.buffer));
    }),
    opts.concurrency,
    opts.signal,
    () => {
      done++;
      opts.onProgress?.(done, blocks.length);
    },
  );
  if (opts.signal?.aborted) throw new Error("Tower search cancelled.");
  return map;
}

/** Score the square and list the best spots for each fruit. */
export async function findTowerSpots(opts: TowerSearchOptions): Promise<TowerSearchResult> {
  const map = await scoreTowers(opts);
  const limit = opts.limit ?? DEFAULT_LIMIT;
  return {
    yumako: pickSpots(map, "yumako", limit),
    jellynut: pickSpots(map, "jellynut", limit),
    area: { x0: map.x0, y0: map.y0, side: map.side },
    candidates: countCandidates(map),
  };
}
