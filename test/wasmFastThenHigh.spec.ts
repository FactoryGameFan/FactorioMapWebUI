import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeAll, describe, expect, it } from "vite-plus/test";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { createRenderPool } from "../src/components/renderPool";
import { planForPool } from "../src/noise/preview/tiling";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/**
 * A High render takes over what the Fast render of the same request left in the
 * module (`crates/fmw-wasm/src/carry.rs`). Nothing it draws may show that: each
 * picture here is compared with one from a new instance, which has nothing to
 * take over.
 */
const PLANETS = ["nauvis", "vulcanus", "gleba", "fulgora", "aquilo"] as const;

let module: WebAssembly.Module;
beforeAll(async () => {
  module = await compileEngine(readFileSync(resolve(__dirname, "../src/noise/wasm/engine.wasm")));
});

/**
 * A few chunks, off the chunk grid. On Nauvis and Gleba, Fast corrects a tile
 * here differently from High, and a High picture that took over Fast's entity
 * queues without comparing the tiles they read comes out wrong.
 */
const request = (over: Partial<ElevationRenderRequest>): ElevationRenderRequest => ({
  id: 0,
  seed0: 123456,
  width: 48,
  height: 40,
  originX: 69,
  originY: -138,
  tilesPerPixel: 1,
  waterLevel: 0,
  segmentationMultiplier: 1,
  startingPositions: [{ x: 0, y: 0 }],
  mapType: "nauvis",
  view: "all",
  accuracy: "high",
  ...over,
});

const draw = (engine: EngineExports, req: ElevationRenderRequest) =>
  Buffer.from(runRenderRequest(req, engine).buffer).toString("base64");
const alone = async (req: ElevationRenderRequest) => draw(await instantiateEngine(module), req);

/**
 * One change each, on every planet; Nauvis adds a slider and a moved spawn.
 * `carry.rs` checks every byte of the request; this is the check on pictures.
 */
const CHANGES: Record<string, Partial<ElevationRenderRequest>> = {
  seed: { seed0: 987654321 },
  "origin x": { originX: 101 },
  "origin y": { originY: -106 },
};
const NAUVIS_CHANGES: typeof CHANGES = {
  ...CHANGES,
  slider: { moistureBias: 0.3 },
  spawn: { startingPositions: [{ x: 90, y: -110 }] },
};

describe.each(PLANETS)("High after Fast on %s", (planet) => {
  it("draws what High alone draws", async () => {
    const engine = await instantiateEngine(module);
    const high = await alone(request({ planet }));
    for (let round = 0; round < 2; round++) {
      draw(engine, request({ planet, accuracy: "fast" }));
      expect(draw(engine, request({ planet })) === high, `round ${round}`).toBe(true);
    }
  });

  it("takes nothing from the Fast render of another request", async () => {
    const engine = await instantiateEngine(module);
    const first = await alone(request({ planet }));
    const changes = planet === "nauvis" ? NAUVIS_CHANGES : CHANGES;
    for (const [name, change] of Object.entries(changes)) {
      const want = await alone(request({ planet, ...change }));
      expect(want === first, `${name} changes the picture`).toBe(false);
      draw(engine, request({ planet, accuracy: "fast" }));
      expect(draw(engine, request({ planet, ...change })) === want, name).toBe(true);
    }
  });
});

/**
 * The pool and the module together, with one instance per slot as in the app.
 * `held` counts the Fast tiles the instances hold, and `hits` the High tiles
 * of one picture that took one over.
 */
describe.each([1, 2, 3, 4])("Fast then High on a pool of %i", (size) => {
  const FULL = { ...request({}), width: 96, height: 96, originX: -64, originY: -96 };
  async function setup() {
    const slots: EngineExports[] = [];
    for (let i = 0; i < size; i++) slots.push(await instantiateEngine(module));
    let hits = 0;
    const pool = createRenderPool({
      size,
      plan: (full) => planForPool(full, size),
      execute: async (req, slot) => {
        const before = slots[slot].tiles_taken_over();
        const result = runRenderRequest(req, slots[slot]);
        hits += slots[slot].tiles_taken_over() - before;
        return result;
      },
    });
    const picture = async (over: Partial<ElevationRenderRequest>) => {
      hits = 0;
      const tiles: string[] = [];
      const ok = await pool.render({ ...FULL, ...over }, (t) => {
        tiles.push(`${t.dx},${t.dy} ${Buffer.from(t.buffer).toString("base64")}`);
      });
      return { ok, hits, tiles: tiles.sort().join() };
    };
    return { slots, pool, picture, held: () => slots.reduce((n, e) => n + e.held_tiles(), 0) };
  }
  const tiles = planForPool(FULL, size).length;

  it.each(PLANETS)("takes over every tile on %s", async (planet) => {
    const { picture, held } = await setup();
    const want = (await (await setup()).picture({ planet })).tiles;
    await picture({ planet, accuracy: "fast" });
    expect(held()).toBe(tiles);
    const high = await picture({ planet });
    expect(high.hits).toBe(tiles);
    expect(high.tiles === want).toBe(true);
    expect(held()).toBe(0);
  });

  it("draws the same after a replaced worker, a cut-short pass and another request", async () => {
    const { slots, pool, picture, held } = await setup();
    const planet = "gleba" as const;
    const fresh = async (over: Partial<ElevationRenderRequest>) =>
      (await (await setup()).picture({ planet, ...over })).tiles;
    const want = await fresh({});

    await picture({ planet, accuracy: "fast" });
    const lost = slots[0].held_tiles();
    slots[0] = await instantiateEngine(module);
    const replaced = await picture({ planet });
    expect(lost).toBeGreaterThan(0);
    expect(replaced.hits).toBe(tiles - lost);
    expect(replaced.tiles === want).toBe(true);

    // Cancelled after the first tiles; then the same picture again.
    const cut = picture({ planet, accuracy: "fast" });
    pool.cancel();
    expect((await cut).ok).toBe(false);
    // Each slot had finished one tile, and keeps it for the High pass.
    const afterCut = await picture({ planet });
    expect(afterCut.hits).toBe(size);
    expect(afterCut.tiles === want).toBe(true);

    const cutAgain = picture({ planet, accuracy: "fast" });
    pool.cancel();
    await cutAgain;
    await picture({ planet, accuracy: "fast" });
    expect(held()).toBe(tiles);
    expect((await picture({ planet })).tiles === want).toBe(true);

    // The seed moves between the passes.
    await picture({ planet, accuracy: "fast" });
    const moved = await picture({ planet, seed0: 7 });
    expect(held()).toBe(0);
    expect(moved.hits).toBe(0);
    expect(moved.tiles === want).toBe(false);
    expect(moved.tiles === (await fresh({ seed0: 7 }))).toBe(true);
  });
});

it("does not grow, however many pictures are drawn", async () => {
  const engine = await instantiateEngine(module);
  const sizes: number[] = [];
  for (let round = 0; round < 6; round++) {
    for (const planet of PLANETS) {
      draw(engine, request({ planet, accuracy: "fast", seed0: round }));
      if (round % 2) draw(engine, request({ planet, seed0: round }));
    }
    sizes.push(engine.memory.buffer.byteLength);
  }
  expect(sizes.slice(2)).toEqual(Array(4).fill(sizes[1]));
});
