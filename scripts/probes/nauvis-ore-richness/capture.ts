/**
 * Which ore a REAL Nauvis surface puts on each tile when the resource sliders
 * are moved so that a winning ore can have a richness below 1 (#632).
 *
 *   node --experimental-strip-types scripts/probes/nauvis-ore-richness/capture.ts
 *
 * Run from the repository root. It needs a 2.1.28 headless install, named by
 * `FMW_FACTORIO_2_1_28` (the folder that holds `bin/`). It starts Factorio once
 * per arm, through `factorio-oracle`, and takes about 10 seconds an arm. Read
 * `README.md` beside this file for what it found.
 *
 * Every arm turns off what is not graded: cliffs, trees, rocks and enemies.
 * None of them collides with an ore, and an ore draws nothing from the chunk's
 * random stream but its one roll, so the ores do not depend on them.
 *
 * `FMW_SET=overlap` captures the second fixture instead,
 * `oracle-nauvis-ore-overlap.seed123456.json` (#635): which ore the game keeps
 * where two of them share a tile. See `OVERLAP_ARMS`.
 *
 * `FMW_ARM` runs one arm, and `FMW_X0`, `FMW_Y0`, `FMW_SIDE` move the window.
 * Any of them needs `FMW_OUT`, so a scouting run overwrites no fixture.
 */

import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);

const REPO = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const VERSION = "2.1.28";
const INSTALL = process.env.FMW_FACTORIO_2_1_28;
if (INSTALL === undefined) throw new Error("set FMW_FACTORIO_2_1_28 to a 2.1.28 install");

/** The six resources, in the fixture's `names` order. */
const NAMES = ["iron-ore", "copper-ore", "coal", "stone", "uranium-ore", "crude-oil"] as const;
type Name = (typeof NAMES)[number];
interface Levers {
  frequency: number;
  size: number;
  richness: number;
}

const LOW = Math.fround(1 / 6);
const all = (l: Levers): Record<Name, Levers> =>
  Object.fromEntries(NAMES.map((n) => [n, l])) as Record<Name, Levers>;
const OIL_OFF = { "crude-oil": { frequency: 1, size: 0, richness: 1 } };

const ARMS: Record<string, Record<Name, Levers>> = {
  /** The default map. */
  default: all({ frequency: 1, size: 1, richness: 1 }),
  /** The lowest richness the sliders give, on the default patches. */
  poor: all({ frequency: 1, size: 1, richness: LOW }),
  /** The same on the most and biggest patches, so ores overlap. Oil is off: a
   * well would block the ores under it. */
  "poor-overlap": { ...all({ frequency: 6, size: 6, richness: LOW }), ...OIL_OFF },
  /** Poor iron and coal over rich copper, stone and uranium: a tile where the
   * first ore in order has no amount and the next one does. */
  "mixed-overlap": {
    ...all({ frequency: 6, size: 6, richness: 6 }),
    ...OIL_OFF,
    "iron-ore": { frequency: 6, size: 6, richness: LOW },
    coal: { frequency: 6, size: 6, richness: LOW },
  },
  /** A richness of 0, which no slider gives but an imported string can hold. */
  zero: all({ frequency: 1, size: 1, richness: 0 }),
};

/** The four ores of the autoplace group `b` at frequency and size 6. */
const solids = (richness: number): Record<Name, Levers> => ({
  ...all({ frequency: 6, size: 6, richness }),
  ...OIL_OFF,
});
/** `rich` alone at a huge richness, over poor ones: far past the sliders, so
 * that a tile at the thin edge of a patch is still richer than the middle of
 * another ore's. */
const edge = (rich: Name): Record<Name, Levers> => ({
  ...solids(0.01),
  "uranium-ore": { frequency: 6, size: 0, richness: 1 },
  [rich]: { frequency: 6, size: 6, richness: 10000 },
});

/**
 * The arms of `FMW_SET=overlap` (#635). `uranium-rich` is a whole window that
 * holds uranium over the other ores, with uranium the richer on 634 of the 637
 * tiles they share. An `edge-*` arm lists single tiles: there the named ore's probability
 * is between 0 and 1 and another's is 1, and the named ore is the richer.
 * Found by sweeping the port's fields over -3072..3071.
 */
const OVERLAP_ARMS: Record<string, { levers: Record<Name, Levers>; tiles?: [number, number][] }> = {
  "uranium-rich": {
    levers: { ...solids(LOW), "uranium-ore": { frequency: 6, size: 6, richness: 6 } },
  },
  "edge-iron": {
    levers: edge("iron-ore"),
    // prettier-ignore
    tiles: [[1139, -1231], [-83, 30], [-2293, -2501], [-375, -1259], [-2212, -2609]],
  },
  "edge-copper": {
    levers: edge("copper-ore"),
    // prettier-ignore
    tiles: [[2141, 1641], [1191, 264], [-2431, 181], [-2764, -814]],
  },
  "edge-coal": {
    levers: edge("coal"),
    // prettier-ignore
    tiles: [[-1735, 2720], [-52, -2536], [3040, 238], [2034, -2860], [30, 68], [-1629, 1092], [67, -1150]],
  },
  "edge-stone": {
    levers: edge("stone"),
    // prettier-ignore
    tiles: [[2171, -880], [-330, 1115], [-1062, 881], [1784, -2976], [872, 419], [1889, -711], [55, -2823], [-1277, 1076]],
  },
};

const OVERLAP = process.env.FMW_SET === "overlap";
if (process.env.FMW_SET !== undefined && !OVERLAP) throw new Error("FMW_SET is overlap or unset");
const ONLY = process.env.FMW_ARM;
const X0 = Number(process.env.FMW_X0 ?? (OVERLAP ? 768 : -128));
const Y0 = Number(process.env.FMW_Y0 ?? (OVERLAP ? -512 : -128));
const SIDE = Number(process.env.FMW_SIDE ?? 256);
if (X0 % 32 !== 0 || Y0 % 32 !== 0 || SIDE % 64 !== 0) {
  throw new Error("the window must be chunk aligned");
}
const MOVED = ["FMW_ARM", "FMW_X0", "FMW_Y0", "FMW_SIDE"].some((k) => process.env[k] !== undefined);
if (MOVED && process.env.FMW_OUT === undefined) throw new Error("a scouting run needs FMW_OUT");
const OUT =
  process.env.FMW_OUT ??
  join(
    REPO,
    "test",
    "fixtures",
    `oracle-nauvis-ore-${OVERLAP ? "overlap" : "richness"}.seed123456.json`,
  );

const MAP_SEED = 123456;
const MARGIN_CHUNKS = 2;

/** Generate the window, or only the chunks around `tiles`. */
const generateLua = (tiles: [number, number][] | undefined): string =>
  tiles === undefined
    ? "  s.request_to_generate_chunks({ x = X0 + SIDE / 2 + 16, y = Y0 + SIDE / 2 + 16 }, SIDE / 64 + MARGIN)"
    : tiles
        .map(([x, y]) => `  s.request_to_generate_chunks({ ${String(x)}, ${String(y)} }, MARGIN)`)
        .join("\n");

const controlLua = (levers: Record<Name, Levers>, tiles?: [number, number][]): string => `
local X0, Y0, SIDE, MARGIN = ${String(X0)}, ${String(Y0)}, ${String(SIDE)}, ${String(MARGIN_CHUNKS)}
local LEVERS = helpers.json_to_table([==[${JSON.stringify(levers)}]==])

script.on_init(function()
  local m = game.surfaces["nauvis"].map_gen_settings
  m.seed = ${String(MAP_SEED)}
  for n, l in pairs(LEVERS) do m.autoplace_controls[n] = l end
  for _, n in ipairs({ "trees", "rocks", "enemy-base", "nauvis_cliff" }) do
    m.autoplace_controls[n] = { frequency = 1, size = 0, richness = 1 }
  end
  m.cliff_settings.richness = 0
  local s = game.create_surface("fmw-ore-richness", m)
  local mgs = s.map_gen_settings
  local controls = {}
  for n, c in pairs(mgs.autoplace_controls) do
    controls[n] = { frequency = c.frequency, size = c.size, richness = c.richness }
  end
  local pregenerated = 0
  for cy = Y0 / 32 - MARGIN, (Y0 + SIDE) / 32 - 1 + MARGIN do
    for cx = X0 / 32 - MARGIN, (X0 + SIDE) / 32 - 1 + MARGIN do
      if s.is_chunk_generated({ cx, cy }) then pregenerated = pregenerated + 1 end
    end
  end
${generateLua(tiles)}
  s.force_generate_chunk_requests()
  local found = {}
  for _, e in pairs(s.find_entities_filtered({
    ${tiles === undefined ? "area = { { X0, Y0 }, { X0 + SIDE, Y0 + SIDE } }, " : ""}type = "resource",
  })) do
    local tx, ty = math.floor(e.position.x), math.floor(e.position.y)
    if ${tiles === undefined ? "tx >= X0 and tx < X0 + SIDE and ty >= Y0 and ty < Y0 + SIDE" : "true"} then
      found[#found + 1] = { e.name, tx, ty, e.amount }
    end
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    surfaceSeed = mgs.seed, controls = controls, pregenerated = pregenerated, found = found,
  }))
  error("DUMPED-OK")
end)
`;

interface Dump {
  surfaceSeed: number;
  controls: Record<string, Levers>;
  pregenerated: number;
  found: [string, number, number, number][] | Record<string, never>;
}

async function capture(
  install: string,
  levers: Record<Name, Levers>,
  tiles?: [number, number][],
): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "nauvis-ore-richness-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua(levers, tiles));
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "nauvis_ore_richness_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
        },
        seed: MAP_SEED,
        timeout_seconds: 900,
      }),
    );
    const workDir = join(dir, "work");
    const args = ["run", "--probe", probePath, "--work-dir", workDir];
    args.push("--factorio", install, "--version", VERSION);
    let oracleError: unknown;
    let stdout = "";
    try {
      stdout = (await run(ORACLE, args, { maxBuffer: 256 * 1024 * 1024 })).stdout;
    } catch (e) {
      // A successful run ends in error("DUMPED-OK"), so it lands here too.
      oracleError = e;
      stdout = (e as { stdout?: string }).stdout ?? "";
    }
    let report: { provenance?: { buildLine?: string } } = {};
    try {
      report = JSON.parse(stdout) as typeof report;
    } catch {
      // Left empty; the buildLine check below names the failure.
    }
    const buildLine = report.provenance?.buildLine ?? "";
    // Without --version a bad path silently runs another install with exit 0.
    if (!buildLine.includes(`Version: ${VERSION} `)) {
      throw new Error(`ran "${buildLine}", wanted ${VERSION}`, { cause: oracleError });
    }
    const dumpPath = join(workDir, "write", "script-output", "oracle-dump.json");
    const text = await readFile(dumpPath, "utf8").catch((e: unknown) => {
      throw new Error(`no dump at ${dumpPath}`, { cause: oracleError ?? e });
    });
    return { dump: JSON.parse(text) as Dump, buildLine };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const arms: Record<string, unknown> = {};
let build = "";
const RUN: typeof OVERLAP_ARMS = OVERLAP
  ? OVERLAP_ARMS
  : Object.fromEntries(Object.entries(ARMS).map(([arm, levers]) => [arm, { levers }]));
for (const [arm, { levers, tiles }] of Object.entries(RUN)) {
  if (ONLY !== undefined && ONLY !== arm) continue;
  const { dump, buildLine } = await capture(INSTALL, levers, tiles);
  build = buildLine;
  if (dump.pregenerated !== 0) throw new Error(`${String(dump.pregenerated)} chunks pregenerated`);
  if (dump.surfaceSeed !== MAP_SEED) throw new Error(`surface seed ${String(dump.surfaceSeed)}`);
  for (const n of NAMES) {
    for (const k of ["frequency", "size", "richness"] as const) {
      const got = dump.controls[n]?.[k];
      if (got === undefined || Math.fround(got) !== Math.fround(levers[n][k])) {
        throw new Error(`${arm}: ${n} ${k} read back ${String(got)}`);
      }
    }
  }
  // An empty Lua table comes back as an object.
  const found = Array.isArray(dump.found) ? dump.found : [];
  if (tiles !== undefined) {
    const at = new Map(
      found.map(([n, x, y, amount]) => [`${String(x)},${String(y)}`, [n, amount]]),
    );
    const held = tiles.map(([x, y]) => [
      x,
      y,
      ...(at.get(`${String(x)},${String(y)}`) ?? [null, 0]),
    ]);
    arms[arm] = { levers, tiles: held };
    console.log(arm, JSON.stringify(held));
    continue;
  }
  const census: Record<string, number> = {};
  /** One character a tile: the index into `names` of its ore, or `.`. */
  const rows = Array.from({ length: SIDE }, () => Array<string>(SIDE).fill("."));
  let least = Infinity;
  for (const [n, x, y, amount] of found) {
    const i = NAMES.indexOf(n as Name);
    if (i < 0) throw new Error(`unknown resource ${n}`);
    if (rows[y - Y0][x - X0] !== ".")
      throw new Error(`two resources at ${String(x)}, ${String(y)}`);
    rows[y - Y0][x - X0] = String(i);
    census[n] = (census[n] ?? 0) + 1;
    least = Math.min(least, amount);
  }
  arms[arm] = {
    levers,
    census,
    leastAmount: found.length > 0 ? least : null,
    rows: rows.map((r) => r.join("")),
  };
  console.log(arm, JSON.stringify(census), "least amount", least);
}

const fixture = {
  about: OVERLAP
    ? "Which ore a REAL Nauvis surface (a fresh game.create_surface() with the nauvis surface's map_gen_settings, seed 123456) keeps where two share a tile, with the cliffs, trees, rocks, enemies and oil off and every other setting at its default. uranium-rich holds the window, in rows of one character a tile: the index into names of its ore, or '.' for none. There uranium is the richer ore on 634 of the 637 tiles it shares. Each edge-* arm holds single tiles as [x, y, ore or null, amount]: there the named ore's probability is between 0 and 1, another's is 1, and the named ore is the richer. Written by FMW_SET=overlap scripts/probes/nauvis-ore-richness/capture.ts (#635)."
    : "The resource on every tile of a REAL Nauvis surface (a fresh game.create_surface() with the nauvis surface's map_gen_settings, seed 123456) at five sets of resource sliders, with the cliffs, trees, rocks and enemies off and every other setting at its default. Each arm's rows hold one character a tile, the index into names of the resource whose position is on that tile, or '.' for none; leastAmount is the smallest amount on the arm. Written by scripts/probes/nauvis-ore-richness/capture.ts (#632).",
  buildLine: build,
  mapSeed: MAP_SEED,
  window: { x0: X0, y0: Y0, width: SIDE, height: SIDE },
  marginChunks: MARGIN_CHUNKS,
  names: NAMES,
  arms,
};
await writeFile(OUT, `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`wrote ${OUT}: ${build}`);
