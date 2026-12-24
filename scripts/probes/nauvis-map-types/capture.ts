/**
 * What a REAL Nauvis surface holds for the Lakes and Island map types: every
 * tile, every autoplaced entity, and the terrain and cliff fields (#486).
 *
 *   FMW_ARM=lakes node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
 *
 * Run from the repository root, once per arm. It needs a 2.1.28 headless
 * install, named by `FMW_FACTORIO_2_1_28` (the folder that holds `bin/`).
 * Each run starts Factorio once, through `factorio-oracle`, and takes about 10
 * seconds. Read `README.md` beside this file for what it found.
 *
 * ## The arms
 *
 * - `lakes` and `island`: only the `elevation` property changes. This is what
 *   the map type dropdown does, in the game and in this app.
 * - `lakes-preset` and `island-preset`: the overrides of the game's own Lakes
 *   and Island presets (`base/prototypes/map-gen-presets.lua`), which also
 *   change the moisture, the aux, both cliff fields, the forest paths and the
 *   tree size. The presets also ask for a cliff smoothing of 1, which a real
 *   game does not use: the Nauvis planet sets it to 0 (README).
 * - `ribbon`: Ribbon world's two property overrides, without its narrow map
 *   or its control changes, which the engine already takes as levers.
 *
 * Every other setting is the game's default. The surface is a fresh
 * `game.create_surface()` with map seed 123456, because the game's own
 * `nauvis` surface generates its spawn chunks before `on_init` runs.
 *
 * `FMW_X0`, `FMW_Y0` and `FMW_SIDE` move the window and `FMW_OUT` names
 * another output file; a moved window needs `FMW_OUT`, so no fixture is
 * overwritten by a scouting run.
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

/** The game presets' property overrides, apart from `elevation`. */
const PRESET = {
  moisture: "moisture_basic",
  aux: "aux_basic",
  cliffiness: "cliffiness_basic",
  cliff_elevation: "cliff_elevation_from_elevation",
  trees_forest_path_cutout: 1,
};

interface Arm {
  properties: Record<string, string | number>;
  treesSize: number;
  /** The committed window's first tile on each axis. */
  x0: number;
  y0: number;
}

/**
 * Each window holds a coast, both spawners, worms, cliffs, five or six of the
 * resources and a starting patch or more of each ore near spawn.
 */
const ARMS: Record<string, Arm> = {
  lakes: {
    properties: { elevation: "elevation_lakes" },
    treesSize: 1,
    x0: -320,
    y0: -64,
  },
  island: {
    properties: { elevation: "elevation_island" },
    treesSize: 1,
    x0: -512,
    y0: -64,
  },
  "lakes-preset": {
    properties: { elevation: "elevation_lakes", ...PRESET },
    treesSize: 0.5,
    x0: -320,
    y0: -64,
  },
  "island-preset": {
    properties: { elevation: "elevation_island", ...PRESET },
    treesSize: 0.5,
    x0: -512,
    y0: -64,
  },
  ribbon: {
    properties: { elevation: "elevation_lakes", trees_forest_path_cutout: 1 },
    treesSize: 1,
    x0: -320,
    y0: -64,
  },
};
const ARM = process.env.FMW_ARM ?? "";
const arm = ARMS[ARM];
if (arm === undefined) throw new Error(`FMW_ARM must be one of ${Object.keys(ARMS).join(", ")}`);

const DEFAULT_SIDE = 512;
const X0 = Number(process.env.FMW_X0 ?? arm.x0);
const Y0 = Number(process.env.FMW_Y0 ?? arm.y0);
const SIDE = Number(process.env.FMW_SIDE ?? DEFAULT_SIDE);
if (X0 % 32 !== 0 || Y0 % 32 !== 0 || SIDE % 64 !== 0) {
  throw new Error("the window must be chunk aligned");
}
const MOVED = X0 !== arm.x0 || Y0 !== arm.y0 || SIDE !== DEFAULT_SIDE;
if (MOVED && process.env.FMW_OUT === undefined) throw new Error("a moved window needs FMW_OUT");
const OUT =
  process.env.FMW_OUT ??
  join(REPO, "test", "fixtures", `oracle-nauvis-map-type-${ARM}.seed123456.json`);

const MAP_SEED = 123456;
const MARGIN_CHUNKS = 2;
/** How far past the window an entity's tile may be and still be listed. */
const RING = 4;

const TREES = [
  "tree-01",
  "tree-02",
  "tree-02-red",
  "tree-03",
  "tree-04",
  "tree-05",
  "tree-06",
  "tree-06-brown",
  "tree-07",
  "tree-08",
  "tree-08-brown",
  "tree-08-red",
  "tree-09",
  "tree-09-brown",
  "tree-09-red",
  "dead-dry-hairy-tree",
  "dead-grey-trunk",
  "dead-tree-desert",
  "dry-hairy-tree",
  "dry-tree",
];
/** Every entity an arm lists, in the fixture's `names` order. */
const GRADED = [
  "fish",
  "big-rock",
  "big-sand-rock",
  "huge-rock",
  ...TREES,
  "coal",
  "copper-ore",
  "crude-oil",
  "iron-ore",
  "stone",
  "uranium-ore",
  "biter-spawner",
  "spitter-spawner",
  "behemoth-worm-turret",
  "big-worm-turret",
  "medium-worm-turret",
  "small-worm-turret",
  "cliff",
];

/** The fields read for tier 1, by property name. */
const FIELDS = [
  "elevation",
  "moisture",
  "aux",
  "cliff_elevation",
  "cliffiness",
  "trees_forest_path_cutout_faded",
  "entity:tree-01:probability",
  "entity:big-rock:probability",
];

/**
 * Field positions: 512 on the 1/256 grid within 600 tiles, then 512 corners
 * (4 i, 4 j + 0.5) of the cliff lattice within 600 tiles. A fixed LCG, so a
 * re-run asks for the same ones.
 */
function fieldPositions(): [number, number][] {
  let s = 0x9e3779b9;
  const next = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  const out: [number, number][] = [];
  while (out.length < 512) {
    const x = Math.round((next() * 2 - 1) * 600 * 256) / 256;
    const y = Math.round((next() * 2 - 1) * 600 * 256) / 256;
    out.push([x, y]);
  }
  while (out.length < 1024) {
    const i = Math.floor((next() * 2 - 1) * 150);
    const j = Math.floor((next() * 2 - 1) * 150);
    out.push([4 * i, 4 * j + 0.5]);
  }
  return out;
}
const POSITIONS = fieldPositions();

/** One character per tile, indexing `tileNames`. */
const ALPHABET = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ+/";

const controlLua = `-- GENERATED by scripts/probes/nauvis-map-types/capture.ts.
local X0, Y0, SIDE = ${String(X0)}, ${String(Y0)}, ${String(SIDE)}
local MARGIN, RING = ${String(MARGIN_CHUNKS)}, ${String(RING)}
local GRADED = helpers.json_to_table([==[${JSON.stringify(GRADED)}]==])
local FIELDS = helpers.json_to_table([==[${JSON.stringify(FIELDS)}]==])
local POSITIONS = helpers.json_to_table([==[${JSON.stringify(POSITIONS.map(([x, y]) => ({ x, y })))}]==])
local PROPERTIES = helpers.json_to_table([==[${JSON.stringify(arm.properties)}]==])

local function encode(vs)
  local out = {}
  for i, v in ipairs(vs) do
    if v ~= v then out[i] = "nan"
    elseif v == math.huge then out[i] = "inf"
    elseif v == -math.huge then out[i] = "-inf"
    elseif v == 0 and 1 / v < 0 then out[i] = "-0"
    else out[i] = v end
  end
  return out
end

script.on_init(function()
  local m = game.surfaces["nauvis"].map_gen_settings
  m.seed = ${String(MAP_SEED)}
  for k, v in pairs(PROPERTIES) do m.property_expression_names[k] = v end
  m.autoplace_controls["trees"] = { frequency = 1, size = ${String(arm.treesSize)}, richness = 1 }
  local s = game.create_surface("fmw-map-type", m)
  local mgs = s.map_gen_settings
  local controls = {}
  for n, c in pairs(mgs.autoplace_controls) do
    controls[n] = { frequency = c.frequency, size = c.size, richness = c.richness }
  end
  local cs = mgs.cliff_settings

  local cx0, cx1 = X0 / 32 - MARGIN, (X0 + SIDE) / 32 - 1 + MARGIN
  local cy0, cy1 = Y0 / 32 - MARGIN, (Y0 + SIDE) / 32 - 1 + MARGIN
  local pregenerated = 0
  for cy = cy0, cy1 do
    for cx = cx0, cx1 do
      if s.is_chunk_generated({ cx, cy }) then pregenerated = pregenerated + 1 end
    end
  end

  -- Fields first, before any chunk exists: calculate_tile_properties needs none.
  local fields = {}
  local got = s.calculate_tile_properties(FIELDS, POSITIONS)
  for _, n in ipairs(FIELDS) do
    if got[n] then fields[n] = encode(got[n]) end
  end

  -- One radius request centred on the window's middle chunk.
  local cx, cy = (X0 + SIDE / 2) / 32, (Y0 + SIDE / 2) / 32
  s.request_to_generate_chunks({ x = cx * 32 + 16, y = cy * 32 + 16 }, SIDE / 64 + MARGIN)
  s.force_generate_chunk_requests()

  local rows = {}
  for y = Y0, Y0 + SIDE - 1 do
    local row = {}
    for x = X0, X0 + SIDE - 1 do row[#row + 1] = s.get_tile(x, y).name end
    rows[#rows + 1] = table.concat(row, " ")
  end

  local graded = {}
  for _, n in ipairs(GRADED) do graded[n] = true end
  local entities, census = {}, {}
  local area = { { X0 - 8, Y0 - 8 }, { X0 + SIDE + 8, Y0 + SIDE + 8 } }
  for _, e in pairs(s.find_entities_filtered({ area = area })) do
    local tx, ty = math.floor(e.position.x), math.floor(e.position.y)
    if tx >= X0 and tx < X0 + SIDE and ty >= Y0 and ty < Y0 + SIDE then
      census[e.name] = (census[e.name] or 0) + 1
    end
    if graded[e.name] and tx >= X0 - RING and tx < X0 + SIDE + RING and ty >= Y0 - RING and ty < Y0 + SIDE + RING then
      local extra = nil
      if e.type == "cliff" then extra = e.cliff_orientation
      elseif e.type == "resource" then extra = e.amount end
      entities[#entities + 1] = { e.name, e.position.x, e.position.y, extra }
    end
  end

  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    surfaceSeed = mgs.seed,
    properties = mgs.property_expression_names,
    controls = controls,
    cliffSettings = {
      name = cs.name,
      elevation0 = cs.cliff_elevation_0,
      interval = cs.cliff_elevation_interval,
      richness = cs.richness,
      smoothing = cs.cliff_smoothing,
      control = cs.control,
    },
    pregenerated = pregenerated,
    fields = fields,
    rows = rows,
    entities = entities,
    census = census,
  }))
  error("DUMPED-OK")
end)
`;

interface Dump {
  surfaceSeed: number;
  properties: Record<string, string>;
  controls: Record<string, { frequency: number; size: number; richness: number }>;
  cliffSettings: Record<string, number | string>;
  pregenerated: number;
  fields: Record<string, (number | string)[]>;
  rows: string[];
  entities: [string, number, number, (string | number)?][];
  census: Record<string, number>;
}

async function capture(install: string): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "nauvis-map-types-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "nauvis_map_types_probe",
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

/** The f32 bits of a field value as hex, refusing anything that is not an f32. */
function f32Hex(v: number | string): string {
  const special: Record<string, number> = { nan: NaN, inf: Infinity, "-inf": -Infinity, "-0": -0 };
  const n = typeof v === "string" ? special[v] : v;
  if (n === undefined) throw new Error(`unknown field value ${String(v)}`);
  if (!Number.isNaN(n) && Math.fround(n) !== n) throw new Error(`${String(n)} is not an f32`);
  return new Uint32Array(new Float32Array([n]).buffer)[0].toString(16).padStart(8, "0");
}

const { dump, buildLine } = await capture(INSTALL);

if (dump.pregenerated !== 0) throw new Error(`${String(dump.pregenerated)} chunks pregenerated`);
if (dump.surfaceSeed !== MAP_SEED) throw new Error(`surface seed ${String(dump.surfaceSeed)}`);
if (dump.cliffSettings.smoothing !== 0) throw new Error("the cliff smoothing is not 0");
if (dump.controls.trees?.size !== arm.treesSize) throw new Error("the tree size did not hold");
for (const [k, v] of Object.entries(arm.properties)) {
  if (dump.properties[k] !== String(v)) {
    throw new Error(`property ${k} read back ${String(dump.properties[k])}`);
  }
}
for (const n of FIELDS) {
  if (dump.fields[n] === undefined) throw new Error(`field ${n} did not come back`);
}

const cells = dump.rows.map((row) => row.split(" "));
if (cells.length !== SIDE || cells.some((r) => r.length !== SIDE)) throw new Error("short rows");
const tileCounts: Record<string, number> = {};
for (const row of cells) for (const n of row) tileCounts[n] = (tileCounts[n] ?? 0) + 1;
const tileNames = Object.keys(tileCounts).sort();
if (tileNames.length > ALPHABET.length) throw new Error(`${String(tileNames.length)} tile names`);

/** The cliff orientations seen, sorted, so a cliff entry holds an index. */
const orientations = [
  ...new Set(dump.entities.flatMap((e) => (typeof e[3] === "string" ? [e[3]] : []))),
].sort();
const entities = dump.entities
  .map(([n, x, y, extra]): number[] => {
    const fx = x * 256;
    const fy = y * 256;
    if (!Number.isInteger(fx) || !Number.isInteger(fy)) {
      throw new Error(`off the 1/256 grid: ${n} ${String(x)} ${String(y)}`);
    }
    const head = [GRADED.indexOf(n), fx, fy];
    if (extra === undefined) return head;
    return [...head, typeof extra === "number" ? extra : orientations.indexOf(extra)];
  })
  // Sorted so a re-run writes the same bytes: by y, then x, then name.
  .sort((a, b) => a[2] - b[2] || a[1] - b[1] || a[0] - b[0]);

const fixture = {
  about: `Every tile and every autoplaced entity on a REAL Nauvis surface (a fresh game.create_surface() with the nauvis surface's map_gen_settings and seed 123456) whose property_expression_names carry the overrides under 'properties', with trees size ${String(arm.treesSize)}, every other setting at its default, no data-stage mod; one request_to_generate_chunks radius request covering the window and 2 chunks of margin. Each entity is [name index, x * 256, y * 256], listed when floor(position) is in the window or within 'ring' tiles of it; a resource carries its amount and a cliff an index into orientations as a fourth element. The census is the window alone. Fields are calculate_tile_properties at positions, as f32 hex bits. Written by FMW_ARM=${ARM} scripts/probes/nauvis-map-types/capture.ts.`,
  buildLine,
  mapSeed: MAP_SEED,
  surfaceSeed: dump.surfaceSeed,
  arm: ARM,
  properties: arm.properties,
  window: { x0: X0, y0: Y0, width: SIDE, height: SIDE },
  marginChunks: MARGIN_CHUNKS,
  ring: RING,
  controls: dump.controls,
  cliffSettings: dump.cliffSettings,
  census: dump.census,
  tileCounts,
  alphabet: ALPHABET,
  tileNames,
  rows: cells.map((r) => r.map((n) => ALPHABET[tileNames.indexOf(n)]).join("")),
  positions: POSITIONS,
  fields: Object.fromEntries(FIELDS.map((n) => [n, dump.fields[n].map(f32Hex)])),
  names: GRADED,
  orientations,
  entities,
};
/** Indented, except that each short array stays on one line. */
const text = JSON.stringify(fixture, null, 1).replace(
  /\[\n\s*([^[\]{}]*?)\n\s*\]/g,
  (_m, body: string) => `[${body.replace(/,\n\s*/g, ",")}]`,
);
await writeFile(OUT, `${text}\n`);
console.log(`wrote ${OUT}: ${buildLine}`);
console.log(JSON.stringify(tileCounts));
console.log(JSON.stringify(dump.census));
