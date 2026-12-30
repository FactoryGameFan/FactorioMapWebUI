/**
 * Grades the build area finder's lists against real maps (#666): how many tiles
 * inside a listed area does the game not let a player build on?
 *
 *   FMW_FULL=<folder> node --experimental-strip-types scripts/probes/vulcanus-build-tiles/capture.ts
 *   node --experimental-strip-types scripts/probes/vulcanus-build-tiles/check.ts <folder>
 *
 * It runs the finder itself, at its default radius, on the maps `capture.ts`
 * wrote there, and prints the blocked tiles. It also compares the engine's
 * blocked tiles with the game's over the whole square. A map takes about 90
 * seconds; name map seeds after the folder to run fewer in one process.
 */

import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { join } from "node:path";

// The app's modules import each other without an extension.
registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context);
    } catch (e) {
      if (!specifier.startsWith(".")) throw e;
      return next(`${specifier}.ts`, context);
    }
  },
});
const src = (path: string) => import(new URL(`../../../src/noise/${path}`, import.meta.url).href);
const { findBuildAreas, LAVA, CLIFF, CRATER } = await src("buildAreas/findBuildAreas.ts");
const { runRenderRequest } = await src("preview/elevationRenderRequest.ts");
const { compileEngine, instantiateEngine } = await src("wasm/engine.ts");

const [folder, ...only] = process.argv.slice(2);
if (!folder)
  throw new Error("usage: check.ts <folder capture.ts wrote with FMW_FULL> [map seed ...]");
const R = 1024;
const SIDE = 2 * R;
const wasm = new URL("../../../src/noise/wasm/engine.wasm", import.meta.url);
const engine = await instantiateEngine(await compileEngine(readFileSync(wasm)));

for (const mapSeed of only.length ? only.map(Number) : [123456, 777001, 1000003]) {
  // Bits as `capture.ts` writes them: 1 lava, 2 no wall, 4 only a crater ring, 8 no belt.
  const game = readFileSync(join(folder, `${mapSeed}.bin`));
  const ours = new Uint8Array(SIDE * SIDE);
  const found = await findBuildAreas({
    seed0: (mapSeed + 1249812791) >>> 0,
    noEnemies: false,
    radius: R,
    concurrency: 1,
    execute: (req: any) => {
      const res = runRenderRequest(req, engine);
      const px = new Uint8Array(res.buffer);
      for (let i = 0; i < req.width * req.height; i++) {
        const x = req.originX + (i % req.width) + R;
        const y = req.originY + Math.floor(i / req.width) + R;
        if (x >= 0 && y >= 0 && x < SIDE && y < SIDE) ours[y * SIDE + x] = px[4 * i] as number;
      }
      return Promise.resolve(res);
    },
  });

  const tiles = { gameWall: 0, gameBelt: 0, ours: 0, missedWall: 0, missedBelt: 0, extra: 0 };
  let lavaWrong = 0;
  const missed: string[] = [];
  for (let i = 0; i < ours.length; i++) {
    const [g, o] = [game[i] as number, ours[i] as number];
    if (((g & 1) !== 0) !== ((o & LAVA) !== 0)) lavaWrong++;
    if (g & 1) continue;
    const solid = (o & (CLIFF | CRATER)) !== 0;
    if (g & 2) tiles.gameWall++;
    if (g & 8) tiles.gameBelt++;
    if (solid) tiles.ours++;
    if (g & 2 && !solid) tiles.missedWall++;
    if (g & 8 && !solid) {
      tiles.missedBelt++;
      missed.push(`${(i % SIDE) - R},${Math.floor(i / SIDE) - R}`);
    }
    if (solid && !(g & 8)) tiles.extra++;
  }
  console.log(`map ${mapSeed}: lava wrong ${lavaWrong}; cliffs and rings ${JSON.stringify(tiles)}`);
  console.log(`  missed: ${missed.join(" ")}`);

  for (const [name, lists, blocks] of [
    ["cliffs in the way", found.withCliffs, 1 | 2 | 8],
    ["cliffs removed", found.cliffsRemoved, 1],
  ] as const) {
    const sum = { areas: 0, tiles: 0, wall: 0, belt: 0, lava: 0 };
    const where: string[] = [];
    for (const a of [...lists.safe, ...lists.demolisher]) {
      sum.areas++;
      sum.tiles += a.width * a.height;
      for (let y = a.y; y < a.y + a.height; y++) {
        for (let x = a.x; x < a.x + a.width; x++) {
          const g = (game[(y + R) * SIDE + x + R] as number) & blocks;
          if (g === 0) continue;
          if (g & 1) sum.lava++;
          if (g & 2) sum.wall++;
          if (g & 8) sum.belt++;
          where.push(`${x},${y}`);
        }
      }
    }
    console.log(`  ${name}: ${JSON.stringify(sum)} ${where.slice(0, 20).join(" ")}`);
  }
}
