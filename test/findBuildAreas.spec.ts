import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";
import surface from "./fixtures/oracle-vulcanus-real-surface.seed123456.json";
import {
  absorbGround,
  CLIFF,
  CRATER,
  findBuildAreas,
  LAVA,
  listBuildAreas,
  MIN_SIDE,
  SAFE,
  type BuildArea,
  type BuildAreaOptions,
  type GroundMap,
} from "../src/noise/buildAreas/findBuildAreas";
import { demolisherFreeChunks } from "../src/noise/buildAreas/demolisherStart";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");
let cachedEngine: EngineExports | undefined;
async function engine(): Promise<EngineExports> {
  cachedEngine ??= await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
  return cachedEngine;
}

const now = () => Promise.resolve();

function ground(side: number, paint: (x: number, y: number) => number): GroundMap {
  const bits = new Uint8Array(side * side);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) bits[y * side + x] = paint(x - side / 2, y - side / 2);
  }
  return { x0: -side / 2, y0: -side / 2, side, bits };
}
const shape = (a: BuildArea | undefined) => a && [a.x, a.y, a.width, a.height];

describe("listBuildAreas", () => {
  // Safe chunks are x 0..63, y 0..127, and a cliff runs down x = 100 through open
  // ground, over lava on one tile.
  const map = () =>
    ground(256, (x, y) => {
      const safe = x >= 0 && x < 64 && y >= 0 ? SAFE : 0;
      const lava = y < -64 || (x === 100 && y === 60) ? LAVA : 0;
      return safe | (x === 100 ? CLIFF : 0) | lava;
    });

  it("cuts open ground at the demolisher border, each part in its own list", async () => {
    const { withCliffs, cliffsRemoved } = await listBuildAreas(map(), 10, undefined, now);
    expect(shape(withCliffs.safe[0])).toEqual([0, 0, 64, 128]);
    expect(withCliffs.safe).toHaveLength(1);
    // Open from x = -128, but the safe chunks start at x = 0.
    expect(shape(withCliffs.demolisher[0])).toEqual([-128, -64, 128, 192]);
    for (const a of [...withCliffs.demolisher, ...cliffsRemoved.demolisher]) {
      const crosses = a.x < 64 && a.x + a.width > 0 && a.y + a.height > 0;
      expect(crosses, JSON.stringify(a)).toBe(false);
    }
  });

  it("counts a cliff as in the way until it is removed, and lava always", async () => {
    const { withCliffs, cliffsRemoved } = await listBuildAreas(map(), 10, undefined, now);
    const over = (a: BuildArea, x: number) => a.x <= x && a.x + a.width > x;
    expect(withCliffs.demolisher.some((a) => over(a, 100))).toBe(false);
    expect(cliffsRemoved.demolisher.some((a) => over(a, 100))).toBe(true);
    const holds = (a: BuildArea, x: number, y: number) =>
      over(a, x) && a.y <= y && a.y + a.height > y;
    for (const a of cliffsRemoved.demolisher) {
      expect(a.y).toBeGreaterThanOrEqual(-64);
      expect(holds(a, 100, 60)).toBe(false);
    }
  });

  it("counts a crater ring as in the way until cliffs are removed", async () => {
    const ring = ground(128, (x, y) => (x === 0 && y === 0 ? CRATER : 0));
    const { withCliffs, cliffsRemoved } = await listBuildAreas(ring, 10, undefined, now);
    expect(shape(withCliffs.demolisher[0])).toEqual([-64, -64, 128, 64]);
    expect(shape(cliffsRemoved.demolisher[0])).toEqual([-64, -64, 128, 128]);
  });

  it("measures the distance to the centre and flags an area at the search edge", async () => {
    const { withCliffs } = await listBuildAreas(
      ground(256, (x, y) => (Math.abs(x + 0.5) < 50 && y >= 20 && y < 60 ? 0 : LAVA)),
      10,
      undefined,
      now,
    );
    expect(withCliffs.demolisher).toEqual([
      { x: -50, y: 20, width: 100, height: 40, distance: 40, clipped: false },
    ]);
    const open = await listBuildAreas(
      ground(256, () => SAFE),
      10,
      undefined,
      now,
    );
    expect(open.withCliffs.safe.map((a) => a.clipped)).toEqual([true]);
    expect(open.withCliffs.demolisher).toEqual([]);
  });

  it("does not list a strip narrower than a chunk", async () => {
    const strip = (w: number) =>
      listBuildAreas(
        ground(256, (x) => (x >= 0 && x < w ? 0 : LAVA)),
        10,
        undefined,
        now,
      );
    expect((await strip(MIN_SIDE - 1)).withCliffs.demolisher).toEqual([]);
    expect((await strip(MIN_SIDE)).withCliffs.demolisher).toHaveLength(1);
  });
});

describe("absorbGround", () => {
  it("keeps every bit of a tile, with its chunk's safety", () => {
    const map: GroundMap = { x0: -32, y0: 0, side: 64, bits: new Uint8Array(64 * 64) };
    const rgba = new Uint8ClampedArray(64 * 32 * 4);
    rgba[0] = LAVA | CLIFF;
    rgba[33 * 4] = CRATER;
    absorbGround(map, { x0: -32, y0: 32, width: 64, height: 32 }, rgba, (cx, cy) => {
      expect(cy).toBe(1);
      return cx === 0;
    });
    const row = 32 * 64;
    expect(Array.from(map.bits.slice(row, row + 2))).toEqual([LAVA | CLIFF, 0]);
    expect(Array.from(map.bits.slice(row + 32, row + 35))).toEqual([SAFE, SAFE | CRATER, SAFE]);
    expect(map.bits.slice(0, row).every((b) => b === 0)).toBe(true);
  });
});

describe("findBuildAreas", () => {
  const seed0 = surface.surfaceSeed;
  function options(over: Partial<BuildAreaOptions> = {}): BuildAreaOptions {
    return {
      seed0,
      noEnemies: false,
      radius: 256,
      concurrency: 4,
      execute: async (req) => runRenderRequest(req, await engine()),
      ...over,
    };
  }

  it("lists clear, disjoint areas on the right side of the border on a real map", async () => {
    const blocked: Record<"lava" | "cliff", [number, number][]> = { lava: [], cliff: [] };
    const execute: BuildAreaOptions["execute"] = async (req) => {
      const res = runRenderRequest(req, await engine());
      const px = new Uint8ClampedArray(res.buffer as ArrayBuffer);
      for (let i = 0; i < req.width * req.height; i++) {
        const kind = px[4 * i]! & LAVA ? "lava" : px[4 * i]! & (CLIFF | CRATER) ? "cliff" : null;
        if (kind) {
          blocked[kind].push([
            req.originX + (i % req.width),
            req.originY + Math.floor(i / req.width),
          ]);
        }
      }
      return res;
    };
    const found = await findBuildAreas(options({ execute }));
    const isSafe = demolisherFreeChunks(seed0);
    const holds =
      (a: BuildArea) =>
      ([x, y]: [number, number]) =>
        x >= a.x && x < a.x + a.width && y >= a.y && y < a.y + a.height;

    for (const [lists, inTheWay] of [
      [found.withCliffs, [...blocked.lava, ...blocked.cliff]],
      [found.cliffsRemoved, blocked.lava],
    ] as const) {
      expect(lists.safe.length).toBeGreaterThan(0);
      expect(lists.demolisher.length).toBeGreaterThan(0);
      const all = [...lists.safe, ...lists.demolisher];
      for (const a of all) {
        expect(inTheWay.some(holds(a)), JSON.stringify(a)).toBe(false);
        for (let y = a.y; y < a.y + a.height; y++) {
          for (let x = a.x; x < a.x + a.width; x++) {
            if (isSafe(Math.floor(x / 32), Math.floor(y / 32)) !== lists.safe.includes(a)) {
              throw new Error(`${x},${y} is on the wrong side of the border`);
            }
          }
        }
      }
      for (const a of all) {
        for (const b of all) {
          if (a === b) continue;
          const apart =
            a.x + a.width <= b.x ||
            b.x + b.width <= a.x ||
            a.y + a.height <= b.y ||
            b.y + b.height <= a.y;
          expect(apart).toBe(true);
        }
      }
      const areas = (l: readonly BuildArea[]) => l.map((a) => a.width * a.height);
      for (const l of [lists.safe, lists.demolisher]) {
        expect(areas(l)).toEqual([...areas(l)].sort((p, q) => q - p));
      }
    }
    // Removing cliffs opens more ground beside spawn.
    const first = (l: readonly BuildArea[]) => l[0]!.width * l[0]!.height;
    expect(first(found.cliffsRemoved.safe)).toBeGreaterThan(first(found.withCliffs.safe));
  });

  it("calls every chunk safe when the preset has no enemies", async () => {
    const found = await findBuildAreas(options({ noEnemies: true }));
    expect(found.withCliffs.demolisher).toEqual([]);
    expect(found.cliffsRemoved.demolisher).toEqual([]);
    expect(found.withCliffs.safe.length).toBeGreaterThan(1);
  });

  it("sends the preset's Vulcanus levers to a High buildTiles render", async () => {
    const seen: ElevationRenderRequest[] = [];
    const volcanismControls = { frequency: 2, size: 0.5 };
    const lever = { frequency: 1, size: 1, richness: 1 };
    const resourceControls = {
      tungstenOre: lever,
      vulcanusCoal: lever,
      calcite: { ...lever, size: 3 },
      sulfuricAcidGeyser: lever,
    };
    await findBuildAreas(
      options({
        radius: 64,
        volcanismControls,
        resourceControls,
        execute: async (req) => {
          seen.push(req);
          return runRenderRequest(req, await engine());
        },
      }),
    );
    for (const r of seen) {
      expect(r).toMatchObject({
        planet: "vulcanus",
        view: "buildTiles",
        accuracy: "high",
        tilesPerPixel: 1,
        seed0,
      });
      expect(r.vulcanusVolcanismControls).toEqual(volcanismControls);
      expect(r.vulcanusResourceControls).toEqual(resourceControls);
    }
  });

  it("rejects instead of listing part of a cancelled search", async () => {
    const aborter = new AbortController();
    const cancelled = findBuildAreas(
      options({
        signal: aborter.signal,
        concurrency: 1,
        radius: 64,
        execute: async (req) => {
          aborter.abort();
          return runRenderRequest(req, await engine());
        },
      }),
    );
    await expect(cancelled).rejects.toThrow();
  });
});
