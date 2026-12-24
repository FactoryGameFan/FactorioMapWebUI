/**
 * Cut the two 64 by 64 tile windows of
 * `test/fixtures/oracle-vulcanus-real-surface-ore-tiles.seed123456.json` out of
 * two `FMW_TILES=1` captures. Each sits on the edge of a tungsten patch, where
 * the ground depends on the ore's own `random_penalty` draw.
 *
 *   node --experimental-strip-types scripts/probes/vulcanus-real-surface-entities/cutTiles.ts \
 *     <default capture> <moved capture>
 */

import { readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SIDE = 64;
const CORNERS: Record<string, readonly [number, number]> = {
  default: [128, 448],
  moved: [-1600, -960],
};
const OUT = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../../test/fixtures/oracle-vulcanus-real-surface-ore-tiles.seed123456.json",
);

interface Capture {
  buildLine: string;
  mapSeed: number;
  surfaceSeed: number;
  arm: string;
  window: { x0: number; y0: number };
  controls: unknown;
  tileNames: string[];
  tiles: string[];
}

const captures = await Promise.all(
  process.argv.slice(2).map(async (p) => JSON.parse(await readFile(p, "utf8")) as Capture),
);
const [first] = captures;
if (first === undefined || captures.map((c) => c.arm).join() !== "default,moved") {
  throw new Error("give the default capture, then the moved one");
}
const cases = captures.map((c) => {
  const [x0, y0] = CORNERS[c.arm]!;
  const rows = c.tiles
    .slice(y0 - c.window.y0, y0 - c.window.y0 + SIDE)
    .map((row) => row.slice(x0 - c.window.x0, x0 - c.window.x0 + SIDE));
  const { surfaceSeed } = c;
  return {
    arm: c.arm,
    surfaceSeed,
    x0,
    y0,
    side: SIDE,
    controls: c.controls,
    tileNames: c.tileNames,
    rows,
  };
});
await writeFile(
  OUT,
  `${JSON.stringify(
    {
      about:
        "Every tile of two 64 x 64 windows of real Vulcanus surfaces, each on the edge of a tungsten patch, cut from FMW_TILES=1 captures of scripts/probes/vulcanus-real-surface-entities. rows[j][i] is tile (x0 + i, y0 + j), as the letter whose code minus 65 indexes tileNames.",
      buildLine: first.buildLine,
      mapSeed: first.mapSeed,
      cases,
    },
    null,
    1,
  )}\n`,
);
