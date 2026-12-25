import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { inflateSync } from "node:zlib";
import { beforeAll, describe, expect, it } from "vite-plus/test";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/**
 * What the app draws at one tile per pixel, against the game's own map: the order
 * of entities that share a tile (#535, `crates/fmw-wasm/src/chart.rs`), and the
 * tiles a cliff covers (#84, `StandingCliff::footprint`).
 *
 * The chunks are ones where the rule the app had before gets a pixel wrong. The
 * four planets' whole windows, and what differs there, are in
 * `scripts/probes/chart-draw-order/README.md`.
 */
interface Fixture {
  arms: {
    planet: "nauvis" | "vulcanus" | "fulgora" | "gleba";
    surfaceSeed: number;
    chunks: { x: number; y: number; rgb565: string }[];
  }[];
}

const load = (name: string): Fixture =>
  JSON.parse(readFileSync(resolve(__dirname, `fixtures/${name}.json`), "utf8")) as Fixture;

const FIXTURES = {
  "the draw order": load("oracle-chart-draw-order"),
  "the tiles of a cliff": load("oracle-cliff-chart-tiles"),
};

/**
 * The most a channel may differ by, in RGB565 steps: red, green, blue. The game
 * blends in RGB565 and rounds there; the app blends in 8 bits.
 */
const STEPS = [1, 2, 2] as const;

const CHUNK = 32;

function farPixels(game: Uint8Array, ours: Uint8ClampedArray): string[] {
  const far: string[] = [];
  for (let i = 0; i < CHUNK * CHUNK; i++) {
    const v = (game[2 * i] ?? 0) | ((game[2 * i + 1] ?? 0) << 8);
    const want = [v >> 11, (v >> 5) & 63, v & 31];
    const got = [3, 2, 3].map((shift, c) => (ours[4 * i + c] ?? 0) >> shift);
    if (want.some((w, c) => Math.abs(w - (got[c] ?? 0)) > (STEPS[c] ?? 0))) {
      far.push(`${i % CHUNK}, ${Math.floor(i / CHUNK)}: game ${want.join()} ours ${got.join()}`);
    }
  }
  return far;
}

describe.each(Object.entries(FIXTURES))("%s, against the game's map", (_, fixture) => {
  let engine: EngineExports;
  beforeAll(async () => {
    const bytes = readFileSync(resolve(__dirname, "../src/noise/wasm/engine.wasm"));
    engine = await instantiateEngine(await compileEngine(bytes));
  });

  for (const { planet, surfaceSeed, chunks } of fixture.arms) {
    it(`draws ${planet} as the map does`, () => {
      for (const { x, y, rgb565 } of chunks) {
        const game = new Uint8Array(inflateSync(Buffer.from(rgb565, "base64")));
        expect(game.length).toBe(2 * CHUNK * CHUNK);
        const request = {
          id: 0,
          seed0: surfaceSeed,
          width: CHUNK,
          height: CHUNK,
          originX: x * CHUNK,
          originY: y * CHUNK,
          tilesPerPixel: 1,
          waterLevel: 0,
          segmentationMultiplier: 1,
          startingPositions: [{ x: 0, y: 0 }],
          mapType: "nauvis",
          planet,
          view: "all",
          accuracy: "high",
        } as ElevationRenderRequest;
        const { buffer } = runRenderRequest(request, engine);
        expect(farPixels(game, new Uint8ClampedArray(buffer)), `chunk ${x}, ${y}`).toEqual([]);
      }
    });
  }
});
