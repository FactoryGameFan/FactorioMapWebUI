/**
 * Every entity on a REAL Nauvis surface over the app's default window, for
 * grading the engine's Nauvis entity overlays against what a player's map
 * really holds (#16).
 *
 *   node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
 *   FMW_ARM=default node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
 *
 * Run from the repository root. Each run starts Factorio 2.1.23 once, through
 * `factorio-oracle`, and takes about 10 seconds. Read `README.md` beside this
 * file for what it found.
 *
 * ## The two arms
 *
 * - `trees` (the default) writes
 *   `test/fixtures/oracle-nauvis-real-surface-trees.seed123456.json`. Every
 *   control whose entities are NOT graded is off: `enemy-base`,
 *   `nauvis_cliff` and the six resource controls at size 0, and the cliff
 *   richness 0. What is left is the fish, the three rocks and the twenty
 *   trees, the first groups each chunk's random stream serves, so nothing
 *   another group draws or places can move them. It also holds every
 *   autoplacer's facts and every tile's collision layers as the prototypes
 *   report them at runtime, and the rock and tree probabilities at a pool of
 *   positions (`calculate_tile_properties`) for the tier-1 grade.
 * - `default` writes `...-entities-default.seed123456.json`: every control at
 *   its default, the map a player gets, every autoplaced entity listed (cliffs
 *   with their orientation). The later slices grade against it.
 *
 * ## What it reads
 *
 * A fresh `game.create_surface()` with the `nauvis` surface's settings and map
 * seed 123456. The game's own `nauvis` surface generates its spawn chunks
 * before `on_init` runs, so the controls set here would not reach them; the
 * fresh surface holds no chunk yet (`pregenerated` checks it). One
 * `request_to_generate_chunks` around chunk (0, 0) covers the window and a
 * two-chunk margin, the way a game start asks for its spawn area.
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
const INSTALL = {
  root: process.env.FMW_FACTORIO_2_1_23 ?? "/home/eric/factorio-headless/2.1.23/factorio",
  version: "2.1.23",
};

const ARM = process.env.FMW_ARM ?? "trees";
if (!["trees", "enemies", "default", "resources", "oil", "cliffs", "far"].includes(ARM)) {
  throw new Error(
    `FMW_ARM must be trees, enemies, default, resources, oil, cliffs or far, not ${ARM}`,
  );
}
/**
 * Scratch switches for #584's open question, never used for a fixture:
 * `FMW_OIL_TILES=1` adds every tile within 6 of each crude-oil well to the
 * dump, and `FMW_STRIP_OIL_EFFECT=1` removes crude oil's `created_effect`
 * (the `aquilo-tiles-*` explosions) at the data stage. Comparing the two
 * runs' tiles says whether that effect changes any Nauvis tile.
 */
const OIL_TILES = process.env.FMW_OIL_TILES === "1";
const STRIP_OIL_EFFECT = process.env.FMW_STRIP_OIL_EFFECT === "1";
if ((OIL_TILES || STRIP_OIL_EFFECT) && process.env.FMW_OUT === undefined) {
  throw new Error("the scratch switches need FMW_OUT, so no fixture is overwritten");
}
const OUT =
  process.env.FMW_OUT ??
  join(
    REPO,
    "test",
    "fixtures",
    {
      trees: "oracle-nauvis-real-surface-trees.seed123456.json",
      enemies: "oracle-nauvis-real-surface-enemies.seed123456.json",
      default: "oracle-nauvis-real-surface-entities-default.seed123456.json",
      resources: "oracle-nauvis-real-surface-resources.seed123456.json",
      oil: "oracle-nauvis-real-surface-oil.seed123456.json",
      cliffs: "oracle-nauvis-real-surface-cliffs.seed123456.json",
      far: "oracle-nauvis-real-surface-far.seed123456.json",
    }[ARM] as string,
  );

const MAP_SEED = 123456;
/**
 * The window: tiles X0 .. X0 + SIDE - 1 on both axes. Chunk aligned. The
 * `oil` arm's window is the one of six 1024 windows that holds the most
 * crude-oil wells (26, #584), past every worm's distance threshold and the
 * resources' tree-removal distance.
 */
const X0 = ARM === "oil" || ARM === "far" ? -2048 : -512;
const SIDE = 1024;
const MARGIN_CHUNKS = 2;
/**
 * How far past the window an entity's tile may be and still be listed: a
 * spawner's map-gen box reaches 3.7 tiles from its position, a cliff's about
 * 2.5, anything else's at most 2.4.
 */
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
] as const;
const ROCKS = ["big-rock", "big-sand-rock", "huge-rock"] as const;
const RESOURCES = ["coal", "copper-ore", "crude-oil", "iron-ore", "stone", "uranium-ore"] as const;
const ENEMIES = [
  "biter-spawner",
  "spitter-spawner",
  "behemoth-worm-turret",
  "big-worm-turret",
  "medium-worm-turret",
  "small-worm-turret",
] as const;

/** The entities each arm lists, in the fixture's `names` order. */
const GRADED: readonly string[] = {
  trees: ["fish", ...ROCKS, ...TREES],
  enemies: ["fish", ...ROCKS, ...TREES, ...ENEMIES],
  default: ["fish", ...ROCKS, ...TREES, ...RESOURCES, ...ENEMIES, "cliff"],
  resources: ["fish", ...ROCKS, ...TREES, ...RESOURCES, ...ENEMIES],
  oil: ["fish", ...ROCKS, ...TREES, ...RESOURCES, ...ENEMIES],
  cliffs: ["fish", ...ROCKS, ...TREES, "cliff"],
  far: ["fish", ...ROCKS, ...TREES, ...RESOURCES, ...ENEMIES, "cliff"],
}[ARM] as string[];
/** Controls an arm turns off: everything that places something it does not grade. */
const OFF: readonly string[] = {
  trees: ["enemy-base", "nauvis_cliff", ...RESOURCES],
  enemies: ["nauvis_cliff", ...RESOURCES],
  default: [],
  resources: ["nauvis_cliff"],
  oil: ["nauvis_cliff"],
  cliffs: ["enemy-base", ...RESOURCES],
  far: [],
}[ARM] as string[];
/**
 * Entities the census may hold that no arm lists: each crude-oil well's
 * `created_effect` makes one of each, and they place nothing.
 */
const IGNORED: readonly string[] = ["aquilo-tiles-inner-explosion", "aquilo-tiles-outer-explosion"];
/** Whether a resource's entry carries its `amount` as a fourth element. */
const AMOUNTS = ARM === "resources" || ARM === "oil";
/** Whether the arm turns the cliffs off with the cliff richness too. */
const NO_CLIFFS = !["default", "cliffs", "far"].includes(ARM);
/** Whether the arm lists cliffs, each with its orientation as an index. */
const CLIFFS = ["default", "cliffs", "far"].includes(ARM);

/**
 * The fields the `trees` arm reads for tier 1, by property name: each
 * autoplacer's probability, and the shared terms the tree species read.
 */
const FIELDS: readonly string[] = [
  "temperature",
  "moisture",
  "aux",
  "tree_small_noise",
  "trees_forest_path_cutout_faded",
  "rock_density",
  ...ROCKS.map((n) => `entity:${n}:probability`),
  ...TREES.map((n) => `entity:${n}:probability`),
];
/** Fields that get a quota of positions where they are above 0. */
const QUOTA_FIELDS: readonly string[] = [
  ...ROCKS.map((n) => `entity:${n}:probability`),
  ...TREES.map((n) => `entity:${n}:probability`),
];

/**
 * The fields the `enemies` arm reads for tier 1: the two shared terms and
 * each spawner's and worm's probability. The probabilities read
 * `random_penalty`, so tier 1 grades them only where its source is `<= 0`;
 * the replay grades the rest.
 */
const ENEMY_FIELDS: readonly string[] = [
  "distance",
  "enemy_base_probability",
  ...ENEMIES.map((n) => `entity:${n}:probability`),
];
/**
 * Where the `enemies` arm takes a quota from the wide pool: past the distance
 * at which each worm's `distance_factor` term turns positive (the medium
 * worm's at about 524 tiles, the big worm's at about 1,610, the behemoth's at
 * about 2,584, for the default starting area), and where the field is above 0.
 */
const ENEMY_DISTANCE_QUOTAS: readonly number[] = [600, 1700, 2700];

/**
 * The fields the `cliffs` arm reads for tier 1: the two the cliff generator
 * samples at its corner lattice.
 */
const CLIFF_FIELDS: readonly string[] = ["cliff_elevation", "cliffiness"];
/**
 * The `cliffs` arm's lattice pool: corners (4 i, 4 j + 0.5) of the cliff
 * grid inside the window, where the generator samples both fields.
 */
const LATTICE_POOL = 16384;

/** Corners of the cliff lattice inside the window, from a fixed LCG. */
function latticePool(seed: number, count: number): [number, number][] {
  let s = seed;
  const next = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  const out: [number, number][] = [];
  const cells = SIDE / 4;
  while (out.length < count) {
    const i = Math.floor(next() * cells) + X0 / 4;
    const j = Math.floor(next() * cells) + X0 / 4;
    out.push([4 * i, 4 * j + 0.5]);
  }
  return out;
}

/**
 * Field positions on the 1/256 grid, a fixed pool within POOL_RADIUS tiles.
 * The fixture keeps the first QUOTA overall, then the first FIELD_QUOTA (not
 * yet kept) where each probability in QUOTA_FIELDS is above 0. A field with
 * fewer positive positions in the pool keeps what there is. A second, wider
 * DRY pool (DRY_RADIUS tiles) supplies the last quota, where the moisture is
 * low enough for `tree_dead_desert`'s `desert` local to matter: no position
 * of the first pool has it.
 */
const POOL = 131072;
const POOL_RADIUS = 600;
const DRY_POOL = 65536;
const DRY_RADIUS = 4000;
const QUOTA = 512;
const FIELD_QUOTA = 64;

/** A small fixed LCG, so the pool is the same on every run. */
function pool(seed: number, count: number, radius: number): [number, number][] {
  let s = seed;
  const next = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  const out: [number, number][] = [];
  while (out.length < count) {
    const x = Math.round((next() * 2 - 1) * radius * 256) / 256;
    const y = Math.round((next() * 2 - 1) * radius * 256) / 256;
    out.push([x, y]);
  }
  return out;
}

function controlLua(positions: [number, number][]): string {
  return `-- GENERATED by scripts/probes/nauvis-real-surface-entities/capture.ts.
local X0, SIDE, MARGIN, RING = ${String(X0)}, ${String(SIDE)}, ${String(MARGIN_CHUNKS)}, ${String(RING)}
local ARM = "${ARM}"
local NO_CLIFFS = ${String(NO_CLIFFS)}
local AMOUNTS = ${String(AMOUNTS)}
local OIL_TILES = ${String(OIL_TILES)}
local OFF = helpers.json_to_table([==[${JSON.stringify(OFF)}]==])
local GRADED = helpers.json_to_table([==[${JSON.stringify(GRADED)}]==])
local FIELDS = helpers.json_to_table([==[${JSON.stringify(ARM === "enemies" ? ENEMY_FIELDS : ARM === "cliffs" ? CLIFF_FIELDS : FIELDS)}]==])
local POSITIONS = helpers.json_to_table([==[${JSON.stringify(positions.map(([x, y]) => ({ x, y })))}]==])

local function layers(mask)
  local out = {}
  for name in pairs(mask.layers) do out[#out + 1] = name end
  table.sort(out)
  return out
end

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
  for _, n in ipairs(OFF) do
    m.autoplace_controls[n] = { frequency = 1, size = 0, richness = 1 }
  end
  if NO_CLIFFS then m.cliff_settings.richness = 0 end
  local s = game.create_surface("fmw-real-nauvis", m)
  local mgs = s.map_gen_settings
  local controls = {}
  for n, c in pairs(mgs.autoplace_controls) do
    controls[n] = { frequency = c.frequency, size = c.size, richness = c.richness }
  end
  local cs = mgs.cliff_settings
  local cliffSettings = {
    name = cs.name,
    elevation0 = cs.cliff_elevation_0,
    interval = cs.cliff_elevation_interval,
    richness = cs.richness,
    smoothing = cs.cliff_smoothing,
    control = cs.control,
  }

  local pregenerated = 0
  local c0, c1 = math.floor(X0 / 32) - MARGIN, math.floor((X0 + SIDE - 1) / 32) + MARGIN
  for cy = c0, c1 do
    for cx = c0, c1 do
      if s.is_chunk_generated({ cx, cy }) then pregenerated = pregenerated + 1 end
    end
  end

  -- Fields first, before any chunk exists: calculate_tile_properties needs none.
  local fields = {}
  if ARM ~= "default" and ARM ~= "far" then
    local got = s.calculate_tile_properties(FIELDS, POSITIONS)
    for _, n in ipairs(FIELDS) do
      local v = got[n]
      if v then fields[n] = encode(v) end
    end
  end

  -- Centred on the window's middle chunk: chunk (0, 0) for the default window.
  local cc = math.floor((X0 + SIDE / 2) / 32)
  s.request_to_generate_chunks({ x = cc * 32 + 16, y = cc * 32 + 16 }, math.max(cc - c0, c1 - cc))
  s.force_generate_chunk_requests()

  local graded = {}
  for _, n in ipairs(GRADED) do graded[n] = true end
  local entities = {}
  local census = {}
  local area = { { X0 - 8, X0 - 8 }, { X0 + SIDE + 8, X0 + SIDE + 8 } }
  for _, e in pairs(s.find_entities_filtered({ area = area })) do
    local tx, ty = math.floor(e.position.x), math.floor(e.position.y)
    if tx >= X0 and tx < X0 + SIDE and ty >= X0 and ty < X0 + SIDE then
      census[e.name] = (census[e.name] or 0) + 1
    end
    if graded[e.name] and tx >= X0 - RING and tx < X0 + SIDE + RING and ty >= X0 - RING and ty < X0 + SIDE + RING then
      local extra = nil
      if e.type == "cliff" then extra = e.cliff_orientation
      elseif AMOUNTS and e.type == "resource" then extra = e.amount end
      entities[#entities + 1] = { e.name, e.position.x, e.position.y, extra }
    end
  end

  -- Scratch: the tiles within 6 of each crude-oil well, by name.
  local oilTiles = nil
  if OIL_TILES then
    oilTiles = {}
    for _, e in pairs(s.find_entities_filtered({ area = area, name = "crude-oil" })) do
      local tx, ty = math.floor(e.position.x), math.floor(e.position.y)
      local row = {}
      for dy = -6, 6 do
        for dx = -6, 6 do
          row[#row + 1] = s.get_tile(tx + dx, ty + dy).name
        end
      end
      oilTiles[#oilTiles + 1] = { tx, ty, table.concat(row, " ") }
    end
  end

  -- The autoplacers this surface runs, and the facts the generator reads.
  local autoplacers = {}
  local planetEntities = mgs.autoplace_settings.entity.settings or {}
  for name, p in pairs(prototypes.entity) do
    local a = p.autoplace_specification
    if a then
      local control = a.control
      local active = planetEntities[name] ~= nil
        or (control ~= nil and mgs.autoplace_controls[control] ~= nil)
      if active then
        local restrictions = {}
        for _, r in pairs(a.tile_restriction or {}) do
          restrictions[#restrictions + 1] = r.first and (r.second and (r.first .. "|" .. r.second) or r.first) or tostring(r)
        end
        local cb, mb = p.collision_box, p.map_generator_bounding_box
        autoplacers[#autoplacers + 1] = {
          name = name,
          type = p.type,
          order = a.order,
          control = control or "",
          placementDensity = a.placement_density,
          offGrid = p.flags and p.flags["placeable-off-grid"] or false,
          collisionBox = { cb.left_top.x, cb.left_top.y, cb.right_bottom.x, cb.right_bottom.y },
          mapGenBox = { mb.left_top.x, mb.left_top.y, mb.right_bottom.x, mb.right_bottom.y },
          collisionLayers = layers(p.collision_mask),
          tileRestriction = restrictions,
          maskFlags = {
            notCollidingWithItself = p.collision_mask.not_colliding_with_itself or false,
            collidingWithTilesOnly = p.collision_mask.colliding_with_tiles_only or false,
            considerTileTransitions = p.collision_mask.consider_tile_transitions or false,
          },
        }
      end
    end
  end
  table.sort(autoplacers, function(a, b) return a.name < b.name end)

  local tiles = {}
  for name in pairs(mgs.autoplace_settings.tile.settings) do
    tiles[name] = layers(prototypes.tile[name].collision_mask)
  end

  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    surfaceSeed = mgs.seed,
    controls = controls,
    cliffSettings = cliffSettings,
    pregenerated = pregenerated,
    entities = entities,
    census = census,
    autoplacers = autoplacers,
    tiles = tiles,
    fields = fields,
    oilTiles = oilTiles,
  }))
  error("DUMPED-OK")
end)
`;
}

interface Autoplacer {
  name: string;
  type: string;
  order: string;
  control: string;
  placementDensity: number;
  offGrid: boolean;
  collisionBox: number[];
  mapGenBox: number[];
  collisionLayers: string[];
  tileRestriction: string[] | Record<string, never>;
  maskFlags: Record<string, boolean>;
}

interface Dump {
  surfaceSeed: number;
  controls: Record<string, { frequency: number; size: number; richness: number }>;
  cliffSettings: Record<string, number | string>;
  pregenerated: number;
  entities: [string, number, number, (string | number)?][];
  census: Record<string, number>;
  autoplacers: Autoplacer[];
  tiles: Record<string, string[]>;
  fields: Record<string, (number | string)[]> | [];
  oilTiles?: [number, number, string][];
}

async function capture(positions: [number, number][]): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "nauvis-real-surface-entities-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua(positions));
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "nauvis_real_surface_entities_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
          ...(STRIP_OIL_EFFECT
            ? { data_final_fixes_lua: 'data.raw.resource["crude-oil"].created_effect = nil\n' }
            : {}),
        },
        seed: MAP_SEED,
        timeout_seconds: 900,
      }),
    );
    const workDir = join(dir, "work");
    let oracleError: unknown;
    let stdout = "";
    try {
      const r = await run(
        ORACLE,
        [
          "run",
          "--probe",
          probePath,
          "--work-dir",
          workDir,
          "--factorio",
          INSTALL.root,
          "--version",
          INSTALL.version,
        ],
        { maxBuffer: 256 * 1024 * 1024 },
      );
      stdout = r.stdout;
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
    if (!buildLine.includes(`Version: ${INSTALL.version} `)) {
      throw new Error(`ran "${buildLine}", wanted ${INSTALL.version}`, { cause: oracleError });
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
  const f = new Float32Array([n]);
  return new Uint32Array(f.buffer)[0].toString(16).padStart(8, "0");
}

const scout =
  ARM === "cliffs"
    ? [...pool(0x9e3779b9, QUOTA, POOL_RADIUS), ...latticePool(0x2545f491, LATTICE_POOL)]
    : [...pool(0x9e3779b9, POOL, POOL_RADIUS), ...pool(0x85ebca6b, DRY_POOL, DRY_RADIUS)];
const { dump, buildLine } = await capture(scout);

/** The first `quota` indices below `n`, in order, not yet taken, that pass `ok`. */
function takeFirst(
  n: number,
  taken: Set<number>,
  ok: (i: number) => boolean,
  quota: number,
): number[] {
  const out: number[] = [];
  for (let i = 0; i < n && out.length < quota; i++) {
    if (!taken.has(i) && ok(i)) {
      out.push(i);
      taken.add(i);
    }
  }
  return out;
}

const positive = (v: (number | string)[] | undefined, i: number): boolean =>
  v !== undefined && typeof v[i] === "number" && v[i] > 0;

if (dump.pregenerated !== 0) throw new Error(`${String(dump.pregenerated)} chunks pregenerated`);
if (dump.surfaceSeed !== MAP_SEED) throw new Error(`surface seed ${String(dump.surfaceSeed)}`);
for (const n of OFF) {
  if (dump.controls[n]?.size !== 0) throw new Error(`control ${n} read back non-zero`);
}
if (NO_CLIFFS && dump.cliffSettings.richness !== 0) {
  throw new Error("cliff richness read back non-zero");
}
if (ARM !== "default" && ARM !== "far") {
  const others = Object.keys(dump.census).filter(
    (n) => !GRADED.includes(n) && !IGNORED.includes(n),
  );
  if (others.length > 0) throw new Error(`entities left in the window: ${others.join(", ")}`);
}

const names = [...GRADED];
/** The cliff orientations seen, sorted, so a cliff entry holds an index. */
const orientations = [
  ...new Set(dump.entities.flatMap((e) => (typeof e[3] === "string" ? [e[3]] : []))),
].sort();
type Entry = [number, number, number] | [number, number, number, number];
const entities: Entry[] = dump.entities
  .map(([n, x, y, o]): Entry => {
    const k = names.indexOf(n);
    const fx = x * 256;
    const fy = y * 256;
    if (!Number.isInteger(fx) || !Number.isInteger(fy))
      throw new Error(`off the 1/256 grid: ${n} ${String(x)} ${String(y)}`);
    if (o === undefined) return [k, fx, fy];
    // A resource's amount, or a cliff's orientation as an index.
    return [k, fx, fy, typeof o === "number" ? o : orientations.indexOf(o)];
  })
  // Sorted so a re-run writes the same bytes: by y, then x, then name.
  .sort((a, b) => a[2] - b[2] || a[1] - b[1] || a[0] - b[0]);

/** Whether an entity's tile is inside the window, not the ring around it. */
const inWindow = (e: Entry): boolean => {
  const [tx, ty] = [Math.floor(e[1] / 256), Math.floor(e[2] / 256)];
  return tx >= X0 && tx < X0 + SIDE && ty >= X0 && ty < X0 + SIDE;
};
const counts = Object.fromEntries(
  names.map((n, k) => [n, entities.filter((e) => e[0] === k && inWindow(e)).length]),
);
for (const n of names) {
  if (counts[n] !== (dump.census[n] ?? 0)) throw new Error(`${n}: list and census disagree`);
}

/**
 * The `enemies` arm's tier-1 positions: 512 anywhere within 600 tiles, then
 * 128 within 600 tiles where `enemy_base_probability` is above 0, then 128
 * from the wide pool past each of ENEMY_DISTANCE_QUOTAS, then 64 from the
 * wide pool where the medium worm's probability is above 0.
 */
function enemyFieldBlock(): Record<string, unknown> {
  const f = dump.fields as Record<string, (number | string)[]>;
  for (const n of ENEMY_FIELDS) {
    if (f[n] === undefined) throw new Error(`field ${n} did not come back`);
  }
  const taken = new Set<number>();
  const kept = takeFirst(POOL, taken, () => true, QUOTA);
  kept.push(...takeFirst(POOL, taken, (i) => positive(f["enemy_base_probability"], i), 128));
  const d = f["distance"] as (number | string)[];
  for (const far of ENEMY_DISTANCE_QUOTAS) {
    const got = takeFirst(
      scout.length,
      taken,
      (i) => i >= POOL && typeof d[i] === "number" && d[i] > far,
      128,
    );
    if (got.length < 128) throw new Error(`only ${String(got.length)} positions past ${far}`);
    kept.push(...got);
  }
  kept.push(
    ...takeFirst(
      scout.length,
      taken,
      (i) => i >= POOL && positive(f["entity:medium-worm-turret:probability"], i),
      64,
    ),
  );
  return {
    positions: kept.map((i) => scout[i]),
    fields: Object.fromEntries(
      ENEMY_FIELDS.map((n) => [n, kept.map((i) => f32Hex((f[n] as (number | string)[])[i]))]),
    ),
  };
}

/**
 * The `cliffs` arm's tier-1 positions: 512 anywhere within 600 tiles, then
 * 512 corners of the cliff lattice anywhere in the window, then 512 more
 * corners where `cliffiness` is above 0 (the gate is open).
 */
function cliffFieldBlock(): Record<string, unknown> {
  const f = dump.fields as Record<string, (number | string)[]>;
  for (const n of CLIFF_FIELDS) {
    if (f[n] === undefined) throw new Error(`field ${n} did not come back`);
  }
  const taken = new Set<number>();
  const kept = takeFirst(QUOTA, taken, () => true, QUOTA);
  kept.push(...takeFirst(scout.length, taken, (i) => i >= QUOTA, QUOTA));
  const open = takeFirst(scout.length, taken, (i) => positive(f["cliffiness"], i), QUOTA);
  if (open.length < QUOTA) throw new Error(`only ${String(open.length)} open corners`);
  kept.push(...open);
  return {
    positions: kept.map((i) => scout[i]),
    fields: Object.fromEntries(
      CLIFF_FIELDS.map((n) => [n, kept.map((i) => f32Hex((f[n] as (number | string)[])[i]))]),
    ),
  };
}

function fieldBlock(): Record<string, unknown> {
  const f = dump.fields as Record<string, (number | string)[]>;
  const taken = new Set<number>();
  const kept = takeFirst(POOL, taken, () => true, QUOTA);
  for (const q of QUOTA_FIELDS) {
    if (f[q] === undefined) throw new Error(`field ${q} did not come back`);
    kept.push(...takeFirst(POOL, taken, (i) => positive(f[q], i), FIELD_QUOTA));
  }
  // `tree_dead_desert`'s `desert` local is the only term that reads
  // `desert_noise`, and it can win only where the moisture is low, which is
  // rare near spawn. So a last quota is where the moisture is below 0.2 and
  // dead-tree-desert is above 0.
  const m = f["moisture"];
  const d = f["entity:dead-tree-desert:probability"];
  const dry = takeFirst(
    scout.length,
    taken,
    (i) => i >= POOL && typeof m?.[i] === "number" && m[i] < 0.2 && positive(d, i),
    FIELD_QUOTA,
  );
  if (dry.length < FIELD_QUOTA) throw new Error(`only ${String(dry.length)} dry positions`);
  kept.push(...dry);
  return {
    positions: kept.map((i) => scout[i]),
    fields: Object.fromEntries(
      FIELDS.map((n) => {
        const a = f[n];
        if (a === undefined) throw new Error(`field ${n} did not come back`);
        return [n, kept.map((i) => f32Hex(a[i]))];
      }),
    ),
  };
}

const fixture = {
  about: {
    trees:
      "The fish, the three rocks and the twenty trees on a REAL Nauvis surface (a fresh game.create_surface() with the nauvis surface's map_gen_settings and seed 123456) with enemy-base, nauvis_cliff and the six resource controls at size 0 and cliff richness 0, no data-stage mod; one request_to_generate_chunks radius request covering the window and 2 chunks of margin, then force_generate_chunk_requests. Each entity is [name index, x * 256, y * 256], its exact position in 1/256 tile, listed when floor(position) is in the window or within `ring` tiles of it; counts and census are the window alone. autoplacers and tiles are read from the prototypes at runtime; fields are calculate_tile_properties at positions (512 overall, then up to 64 where each rock and tree probability is above 0, then 64 from a second pool within 4,000 tiles where the moisture is below 0.2 and dead-tree-desert is above 0), as f32 hex bits. Written by scripts/probes/nauvis-real-surface-entities/capture.ts.",
    enemies:
      "The fish, the three rocks, the twenty trees, the two spawners and the four worms on a REAL Nauvis surface with nauvis_cliff and the six resource controls at size 0 and cliff richness 0, enemy-base at its default, otherwise as the trees arm. Fields are calculate_tile_properties at positions (512 overall within 600 tiles, then 128 there where enemy_base_probability is above 0, then 128 each from a second pool within 4,000 tiles past 600, 1,700 and 2,700 tiles from spawn, then up to 64 from it where the medium worm's probability is above 0), as f32 hex bits. Written by FMW_ARM=enemies scripts/probes/nauvis-real-surface-entities/capture.ts.",
    default:
      "Every autoplaced entity on a REAL Nauvis surface with every control at its default (the map a player gets), otherwise as the trees arm: fish, rocks, trees, resources, spawners, worms and cliffs. Each cliff carries a fourth element, an index into orientations (LuaEntity.cliff_orientation). Written by FMW_ARM=default scripts/probes/nauvis-real-surface-entities/capture.ts.",
    resources:
      "The fish, rocks, trees, six resources, spawners and worms on a REAL Nauvis surface with nauvis_cliff at size 0 and cliff richness 0, every other control at its default, otherwise as the trees arm. Each resource carries a fourth element, its amount (LuaEntity.amount). The census also counts each crude-oil well's two aquilo-tiles explosions, which are not listed. Written by FMW_ARM=resources scripts/probes/nauvis-real-surface-entities/capture.ts.",
    cliffs:
      "The fish, the three rocks, the twenty trees and the cliffs on a REAL Nauvis surface with enemy-base and the six resource controls at size 0, nauvis_cliff and the cliff settings at their defaults, otherwise as the trees arm. Each cliff carries a fourth element, an index into orientations (LuaEntity.cliff_orientation). Fields are calculate_tile_properties at positions (512 anywhere within 600 tiles, then 512 corners (4 i, 4 j + 0.5) of the cliff lattice in the window, then 512 more where cliffiness is above 0), as f32 hex bits. Written by FMW_ARM=cliffs scripts/probes/nauvis-real-surface-entities/capture.ts.",
    far: "The default arm (every control at its default, every autoplaced entity listed, each cliff with its orientation index) over the window -2048..-1025 on both axes, the oil arm's window, where the crude-oil wells and the far ores can meet the cliffs. Written by FMW_ARM=far scripts/probes/nauvis-real-surface-entities/capture.ts.",
    oil: "The resources arm over the window -2048..-1025 on both axes, the one of six 1024 windows with the most crude-oil wells (#584), past every worm's distance threshold and the resources' tree_removal_max_distance. Written by FMW_ARM=oil scripts/probes/nauvis-real-surface-entities/capture.ts.",
  }[ARM],
  buildLine,
  mapSeed: MAP_SEED,
  surfaceSeed: dump.surfaceSeed,
  arm: ARM,
  window: { x0: X0, y0: X0, width: SIDE, height: SIDE },
  marginChunks: MARGIN_CHUNKS,
  ring: RING,
  controls: dump.controls,
  cliffSettings: dump.cliffSettings,
  census: dump.census,
  counts,
  names,
  ...(CLIFFS ? { orientations } : {}),
  autoplacers: dump.autoplacers,
  tiles: dump.tiles,
  ...(ARM === "trees"
    ? fieldBlock()
    : ARM === "enemies"
      ? enemyFieldBlock()
      : ARM === "cliffs"
        ? cliffFieldBlock()
        : {}),
  ...(OIL_TILES ? { oilTiles: dump.oilTiles ?? [] } : {}),
  entities,
};
/**
 * Indented like the other fixtures, except that each short array (an entity,
 * a position, a box, a layer list) stays on one line, so the file reads one
 * entity per line and diffs line by line.
 */
function format(value: unknown): string {
  return JSON.stringify(value, null, 1).replace(
    /\[\n\s*([^[\]{}]*?)\n\s*\]/g,
    (_m, body: string) => `[${body.replace(/,\n\s*/g, ",")}]`,
  );
}
await writeFile(OUT, `${format(fixture)}\n`);
console.log(
  `wrote ${OUT}: ${buildLine}, surface seed ${String(dump.surfaceSeed)}, ${JSON.stringify(counts)}`,
);
