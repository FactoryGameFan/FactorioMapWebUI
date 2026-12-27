/**
 * Cuts the committed fixtures out of `capture.ts`'s 1024 x 1024 captures: one
 * small window an arm, picked because it holds nearly every prototype.
 *
 *     node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/cut.ts <folder>
 *
 * `<folder>` holds `default.json`, `moved.json`, `no-scrap.json` and
 * `default-no-small.json`.
 */
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";

const REPO = join(import.meta.dirname, "..", "..", "..");

/** The window of each arm, its map seed, and whether its tier-1 fields are kept. */
const WINDOWS = {
  // Every prototype and the cliffs, two vaults included.
  default: { x0: -192, y0: -32, side: 256, seed: 123456, fields: true },
  // Holds vault tiles whose scrap richness is below 1, and so no scrap.
  moved: { x0: -1600, y0: -896, side: 256, seed: 123456, fields: true },
  "no-scrap": { x0: -256, y0: 288, side: 128, seed: 123456, fields: false },
  // Where a small fulgurite destroyed a cliff in a capture that had them.
  "default-no-small": { x0: -32, y0: 0, side: 64, seed: 314159265, fields: false },
} as const;

const folder = process.argv[2];
if (folder === undefined) throw new Error("usage: cut.ts <folder of captures>");

for (const [arm, w] of Object.entries(WINDOWS)) {
  const f = JSON.parse(await readFile(join(folder, `${arm}.json`), "utf8"));
  if (f.arm !== arm || f.mapSeed !== w.seed) throw new Error(`${arm}.json is not that capture`);
  const inside = ([, x, y]: number[], ring: number) =>
    x! >= (w.x0 - ring) * 256 &&
    x! < (w.x0 + w.side + ring) * 256 &&
    y! >= (w.y0 - ring) * 256 &&
    y! < (w.y0 + w.side + ring) * 256;
  f.entities = f.entities.filter((e: number[]) => inside(e, f.ring));
  const census: Record<string, number> = {};
  for (const e of f.entities as number[][]) {
    const name = f.names[e[0]!] as string;
    if (inside(e, 0)) census[name] = (census[name] ?? 0) + 1;
  }
  f.about += ` Cut to this window by cut.ts beside it; census is the cut window's.`;
  f.window = { x0: w.x0, y0: w.y0, width: w.side, height: w.side };
  f.census = census;
  delete f.tiles;
  delete f.tileNames;
  if (!w.fields) {
    f.positions = [];
    f.fields = {};
  }
  const text = JSON.stringify(f, null, 1).replace(
    /\[\n\s*([^[\]{}]*?)\n\s*\]/g,
    (_m, body: string) => `[${body.replace(/,\n\s*/g, ",")}]`,
  );
  const out = join(
    REPO,
    "test",
    "fixtures",
    `oracle-fulgora-real-surface-entities-${arm}.seed${String(w.seed)}.json`,
  );
  await writeFile(out, `${text}\n`);
  console.log(`wrote ${out}: ${JSON.stringify(census)}`);
}
