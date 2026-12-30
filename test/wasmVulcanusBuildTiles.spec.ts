/**
 * The engine's `buildTiles` view (#666) against real Vulcanus surfaces, through
 * the shipped `engine.wasm`.
 *
 * Ground truth is `test/fixtures/oracle-vulcanus-build-tiles.seeds3.json`: three
 * maps, the window of each with the most crater ring tiles, and for every tile
 * whether the game's own `can_place_entity` takes a wall and a belt there once
 * everything but the cliffs is gone.
 */
import { inflateSync } from "node:zlib";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeAll, describe, expect, it } from "vite-plus/test";
import fixture from "./fixtures/oracle-vulcanus-build-tiles.seeds3.json";
import { demolisherFreeChunks } from "../src/noise/buildAreas/demolisherStart";
import {
  absorbGround,
  CLIFF,
  CRATER,
  groundRequest,
  LAVA,
  listBuildAreas,
  type GroundMap,
} from "../src/noise/buildAreas/findBuildAreas";
import { runRenderRequest } from "../src/noise/preview/elevationRenderRequest";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/** The fixture's own bits. */
const GAME = { lava: 1, noWall: 2, onlyCrater: 4, noBelt: 8 };
const { side } = fixture;

interface Window {
  mapSeed: number;
  game: Uint8Array;
  ground: GroundMap;
}
const windows: Window[] = [];
let engine: EngineExports;

beforeAll(async () => {
  const wasm = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");
  engine = await instantiateEngine(await compileEngine(readFileSync(wasm)));
  for (const { mapSeed, surfaceSeed, x0, y0, grid } of fixture.maps) {
    const block = { x0, y0, width: side, height: side };
    const res = runRenderRequest(groundRequest(0, block, { seed0: surfaceSeed }), engine);
    const ground: GroundMap = { x0, y0, side, bits: new Uint8Array(side * side) };
    const isSafe = demolisherFreeChunks(surfaceSeed);
    absorbGround(ground, block, new Uint8ClampedArray(res.buffer), isSafe);
    windows.push({ mapSeed, game: inflateSync(Buffer.from(grid, "base64")), ground });
  }
}, 120000);

/** Tiles where `pick` holds of the game's bits and the engine's. */
const count = (w: Window, pick: (game: number, ours: number) => boolean) =>
  w.game.reduce((n, g, i) => n + (pick(g, w.ground.bits[i]!) ? 1 : 0), 0);

describe("the build tiles of a real surface", () => {
  it("reports lava exactly, the lava under a cliff included", () => {
    const wrong = windows.map((w) =>
      count(w, (g, o) => ((g & GAME.lava) !== 0) !== ((o & LAVA) !== 0)),
    );
    expect(wrong).toEqual([0, 0, 0]);
    // The tiles the `cliffs` view paints as cliff that are lava: the painted
    // block is wider than the box, and one colour a tile can say only one thing.
    const hidden = windows.map((w) => {
      const { x0, y0 } = w.ground;
      const block = { x0, y0, width: side, height: side };
      const { surfaceSeed } = fixture.maps.find((m) => m.mapSeed === w.mapSeed)!;
      const request = groundRequest(0, block, { seed0: surfaceSeed });
      const px = new Uint8Array(runRenderRequest({ ...request, view: "cliffs" }, engine).buffer);
      const painted = (i: number) =>
        px[4 * i] === 144 && px[4 * i + 1] === 119 && px[4 * i + 2] === 87;
      let lava = 0;
      let kept = 0;
      w.game.forEach((g, i) => {
        if (!painted(i) || (g & GAME.lava) === 0) return;
        lava++;
        if (w.ground.bits[i]! & LAVA) kept++;
      });
      return { lava, kept };
    });
    expect(hidden).toEqual([
      { lava: 5, kept: 5 },
      { lava: 1, kept: 1 },
      { lava: 1, kept: 1 },
    ]);
  });

  it("marks the tiles a cliff or a crater ring stops a building on", () => {
    const solid = CLIFF | CRATER;
    const grade = windows.map((w) => ({
      mapSeed: w.mapSeed,
      blocked: count(w, (g) => (g & GAME.noBelt) !== 0),
      // Missed: a demolisher crushed a cliff, and its neighbour then turned. On
      // the same maps with no demolishers every one of these is 0 (the probe's
      // README).
      missed: count(w, (g, o) => (g & GAME.noBelt) !== 0 && (o & solid) === 0),
      // Extra: a box reaches less than 0.1 into the tile, which a belt's own box
      // clears, or the cliff was crushed.
      extra: count(w, (g, o) => (g & (GAME.noBelt | GAME.lava)) === 0 && (o & solid) !== 0),
    }));
    expect(grade).toEqual([
      { mapSeed: 123456, blocked: 13172, missed: 0, extra: 138 },
      { mapSeed: 777001, blocked: 15910, missed: 0, extra: 129 },
      { mapSeed: 1000003, blocked: 17145, missed: 2, extra: 196 },
    ]);
  });

  it("reports the crater rings apart from the cliffs", () => {
    for (const w of windows) {
      const rings = count(w, (g) => (g & GAME.onlyCrater) !== 0);
      expect(rings).toBeGreaterThan(1000);
      expect(count(w, (g, o) => (g & GAME.onlyCrater) !== 0 && (o & CRATER) === 0)).toBe(0);
    }
  });

  it("lists no area with a blocked tile in it", async () => {
    for (const w of windows) {
      const found = await listBuildAreas(w.ground, 10, undefined, () => Promise.resolve());
      for (const [lists, blocks] of [
        [found.withCliffs, GAME.lava | GAME.noWall | GAME.noBelt],
        [found.cliffsRemoved, GAME.lava],
      ] as const) {
        const areas = [...lists.safe, ...lists.demolisher];
        expect(areas.length).toBeGreaterThan(2);
        for (const a of areas) {
          let blocked = 0;
          for (let y = a.y; y < a.y + a.height; y++) {
            for (let x = a.x; x < a.x + a.width; x++) {
              const g = w.game[(y - w.ground.y0) * side + x - w.ground.x0]!;
              if (g & blocks) blocked++;
            }
          }
          expect(blocked, `${w.mapSeed} ${JSON.stringify(a)}`).toBe(0);
        }
      }
    }
  });

  it("is High whatever the request says, and refused for another planet", () => {
    const { surfaceSeed, x0, y0 } = fixture.maps[0]!;
    const block = { x0, y0, width: side, height: side };
    const request = groundRequest(0, block, { seed0: surfaceSeed });
    // The whole window: a small one can hold no tile that Fast gets wrong.
    const fast = new Uint8Array(runRenderRequest({ ...request, accuracy: "fast" }, engine).buffer);
    const ours = windows[0]!.ground.bits;
    expect(ours.filter((o, i) => (o & (LAVA | CLIFF | CRATER)) !== fast[4 * i]).length).toBe(0);
    expect(() => runRenderRequest({ ...request, planet: "gleba" }, engine)).toThrow("buildTiles");
  });
});
