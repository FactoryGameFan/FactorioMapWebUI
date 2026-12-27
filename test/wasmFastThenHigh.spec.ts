import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeAll, describe, expect, it } from "vite-plus/test";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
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

it("holds one Fast tile, however many are drawn", async () => {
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
