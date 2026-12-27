/**
 * Every autoplaced entity on a REAL Fulgora surface, for grading the engine's
 * Fulgora entity views against what a player's map really holds (#400).
 */

import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);

const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const INSTALL = {
  root: process.env.FMW_FACTORIO_2_1_28 ?? "",
  version: "2.1.28",
};
if (INSTALL.root === "") {
  throw new Error("set FMW_FACTORIO_2_1_28 to the 2.1.28 headless install's `factorio` folder");
}
/** 123456 for the fixtures; any other is an out-of-sample check. */
const MAP_SEED = Number(process.env.FMW_MAP_SEED ?? 123456);
/** The planet's own offset, crc32("fulgora"), wrapped to 32 bits. */
const SURFACE_SEED = (MAP_SEED + 2967579010) >>> 0;

interface Lever {
  frequency: number;
  size: number;
  richness: number;
}

interface Arm {
  /** The window: tiles x0 .. x0 + side - 1, y0 .. y0 + side - 1. Chunk aligned. */
  x0: number;
  y0: number;
  side: number;
  controls: Record<string, Lever>;
  about: string;
}

const ARMS: Record<string, Arm> = {
  default: {
    x0: -512,
    y0: -512,
    side: 1024,
    controls: {},
    about: "with every control as the planet ships it (the map a player gets)",
  },
  moved: {
    x0: -2048,
    y0: -1536,
    side: 1024,
    controls: {
      scrap: { frequency: 3, size: 2, richness: 1 },
      fulgora_islands: { frequency: 0.5, size: 1.5, richness: 1 },
      fulgora_cliff: { frequency: 2, size: 0.5, richness: 1 },
    },
    about: "with all three controls moved (see `controls`) and the window far from spawn",
  },
  sliders: {
    x0: -512,
    y0: -512,
    side: 1024,
    controls: {
      scrap: { frequency: 2, size: 0.5, richness: 1 },
      fulgora_islands: { frequency: 1.5, size: 0.75, richness: 1 },
      fulgora_cliff: { frequency: 0.5, size: 1.5, richness: 1 },
    },
    about: "with all three controls moved (see `controls`) and the window round spawn",
  },
  "no-scrap": {
    x0: -512,
    y0: -512,
    side: 1024,
    controls: { scrap: { frequency: 1, size: 0, richness: 1 } },
    about: "with scrap at size 0 and every other control at its default",
  },
};
const ARM = process.env.FMW_ARM ?? "default";
const arm = ARMS[ARM];
if (arm === undefined) throw new Error(`FMW_ARM must be one of ${Object.keys(ARMS).join(", ")}`);
/** Scratch switch, never for a fixture: also dump every tile's name index. */
const TILES = process.env.FMW_TILES === "1";
/**
 * Take away the fulgurite's `created_effect`, which rolls twelve small ones from
 * the map's shared random stream. Nothing else on the surface changes, and what
 * is left does not depend on what the map did before.
 */
const NO_SMALL = process.env.FMW_NO_SMALL === "1";
/**
 * Scratch switch, never for a fixture: create this many fulgurites on Nauvis
 * first, so that Fulgora meets the shared stream at another place.
 */
const HISTORY = Number(process.env.FMW_HISTORY ?? 0);
const OUT = process.env.FMW_OUT;
if (OUT === undefined) throw new Error("FMW_OUT must name the file to write");

const MARGIN_CHUNKS = 2;
/** How far past the window an entity's tile may be and still be listed. */
const RING = 4;

/** The fixture's `names`, in the generator's sorted order, then the cliff. */
const NAMES: readonly string[] = [
  "fulgurite",
  "fulgoran-ruin-vault",
  "fulgoran-ruin-attractor",
  "fulgoran-ruin-colossal",
  "fulgoran-ruin-huge",
  "fulgoran-ruin-big",
  "fulgoran-ruin-stonehenge",
  "fulgoran-ruin-medium",
  "fulgoran-ruin-small",
  "scrap",
  "fulgora-sunk-ruin-medium-tall",
  "fulgora-sunk-ruin-big",
  "big-fulgora-rock",
  "cliff-fulgora",
];

/**
 * The fields read for tier 1. The two sunk ruins' own probabilities hold a
 * `random_penalty`, whose value depends on the batch, so they are graded by
 * the replay instead.
 */
const FIELDS: readonly string[] = [
  "entity:fulgurite:probability",
  "entity:fulgoran-ruin-vault:probability",
  "entity:fulgoran-ruin-attractor:probability",
  "entity:fulgoran-ruin-colossal:probability",
  "entity:fulgoran-ruin-huge:probability",
  "entity:fulgoran-ruin-big:probability",
  "entity:fulgoran-ruin-stonehenge:probability",
  "entity:fulgoran-ruin-medium:probability",
  "entity:fulgoran-ruin-small:probability",
  "entity:scrap:probability",
  "entity:big-fulgora-rock:probability",
  "fulgora_cliffiness",
];
const POOL = 32768;
const POOL_RADIUS = 1500;
const QUOTA = 128;
const FIELD_QUOTA = 32;

/** A small fixed LCG over whole tiles, so the pool is the same on every run. */
function pool(): [number, number][] {
  let s = 0x9e3779b9;
  const next = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  const cx = arm.x0 + arm.side / 2;
  const cy = arm.y0 + arm.side / 2;
  const out: [number, number][] = [];
  while (out.length < POOL) {
    const x = cx + Math.round((next() * 2 - 1) * POOL_RADIUS);
    const y = cy + Math.round((next() * 2 - 1) * POOL_RADIUS);
    out.push([x, y]);
  }
  return out;
}

function controlLua(positions: [number, number][]): string {
  return `-- GENERATED by scripts/probes/fulgora-real-surface-entities/capture.ts.
local X0, Y0, SIDE, MARGIN, RING = ${arm.x0}, ${arm.y0}, ${arm.side}, ${MARGIN_CHUNKS}, ${RING}
local TILES = ${String(TILES)}
local CONTROLS = helpers.json_to_table([==[${JSON.stringify(arm.controls)}]==])
local GRADED = helpers.json_to_table([==[${JSON.stringify(NAMES)}]==])
local FIELDS = helpers.json_to_table([==[${JSON.stringify(FIELDS)}]==])
local POSITIONS = helpers.json_to_table([==[${JSON.stringify(positions.map(([x, y]) => ({ x, y })))}]==])

local function layers(mask)
  local out = {}
  for name in pairs(mask.layers) do out[#out + 1] = name end
  table.sort(out)
  return out
end

script.on_init(function()
  for _ = 1, ${HISTORY} do
    game.surfaces[1].create_entity({ name = "fulgurite", position = { 0, 0 } })
  end
  local s = game.planets["fulgora"].create_surface()
  local m = s.map_gen_settings
  for n, c in pairs(CONTROLS) do m.autoplace_controls[n] = c end
  s.map_gen_settings = m
  local mgs = s.map_gen_settings
  local controls = {}
  for n, c in pairs(mgs.autoplace_controls) do
    controls[n] = { frequency = c.frequency, size = c.size, richness = c.richness }
  end

  local cx0, cx1 = math.floor(X0 / 32) - MARGIN, math.floor((X0 + SIDE - 1) / 32) + MARGIN
  local cy0, cy1 = math.floor(Y0 / 32) - MARGIN, math.floor((Y0 + SIDE - 1) / 32) + MARGIN
  local pregenerated = 0
  for cy = cy0, cy1 do
    for cx = cx0, cx1 do
      if s.is_chunk_generated({ cx, cy }) then pregenerated = pregenerated + 1 end
    end
  end

  -- Fields first, before any chunk exists: calculate_tile_properties needs none.
  local got = s.calculate_tile_properties(FIELDS, POSITIONS)
  local fields = {}
  for _, n in ipairs(FIELDS) do fields[n] = got[n] end

  local mx, my = math.floor((X0 + SIDE / 2) / 32), math.floor((Y0 + SIDE / 2) / 32)
  s.request_to_generate_chunks({ x = mx * 32 + 16, y = my * 32 + 16 }, math.max(mx - cx0, cx1 - mx))
  s.force_generate_chunk_requests()

  local graded = {}
  for _, n in ipairs(GRADED) do graded[n] = true end
  local entities, census = {}, {}
  local area = { { X0 - 8, Y0 - 8 }, { X0 + SIDE + 8, Y0 + SIDE + 8 } }
  for _, e in pairs(s.find_entities_filtered({ area = area })) do
    local tx, ty = math.floor(e.position.x), math.floor(e.position.y)
    local inside = tx >= X0 and tx < X0 + SIDE and ty >= Y0 and ty < Y0 + SIDE
    if inside then census[e.name] = (census[e.name] or 0) + 1 end
    if graded[e.name] and tx >= X0 - RING and tx < X0 + SIDE + RING and ty >= Y0 - RING and ty < Y0 + SIDE + RING then
      entities[#entities + 1] = { e.name, e.position.x, e.position.y, e.type == "cliff" and e.cliff_orientation or nil }
    end
  end

  -- The autoplacers this surface runs, and the facts the generator reads.
  local autoplacers = {}
  for name in pairs(mgs.autoplace_settings.entity.settings) do
    local p = prototypes.entity[name]
    local a = p.autoplace_specification
    local restrictions = {}
    for _, r in pairs(a.tile_restriction or {}) do
      restrictions[#restrictions + 1] = r.first and (r.second and (r.first .. "|" .. r.second) or r.first) or tostring(r)
    end
    table.sort(restrictions)
    local cb, mb = p.collision_box, p.map_generator_bounding_box
    autoplacers[#autoplacers + 1] = {
      name = name,
      type = p.type,
      order = a.order,
      control = a.control or "",
      placementDensity = a.placement_density,
      offGrid = p.flags and p.flags["placeable-off-grid"] or false,
      collisionBox = { cb.left_top.x, cb.left_top.y, cb.right_bottom.x, cb.right_bottom.y },
      mapColor = p.map_color and { p.map_color.r, p.map_color.g, p.map_color.b } or p.friendly_map_color and { p.friendly_map_color.r, p.friendly_map_color.g, p.friendly_map_color.b },
      mapGenBox = { mb.left_top.x, mb.left_top.y, mb.right_bottom.x, mb.right_bottom.y },
      collisionLayers = layers(p.collision_mask),
      tileRestriction = restrictions,
    }
  end
  table.sort(autoplacers, function(a, b)
    if a.order ~= b.order then return a.order < b.order end
    return a.name < b.name
  end)

  local tiles, tileIndex, tileNames = nil, {}, {}
  if TILES then
    tiles = {}
    for ty = Y0, Y0 + SIDE - 1 do
      local row = {}
      for tx = X0, X0 + SIDE - 1 do
        local n = s.get_tile(tx, ty).name
        if not tileIndex[n] then
          tileNames[#tileNames + 1] = n
          tileIndex[n] = string.char(64 + #tileNames)
        end
        row[#row + 1] = tileIndex[n]
      end
      tiles[#tiles + 1] = table.concat(row)
    end
  end

  local cliff = prototypes.entity["cliff-fulgora"]
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    surfaceSeed = mgs.seed,
    controls = controls,
    cliffSettings = mgs.cliff_settings,
    cliffLayers = layers(cliff.collision_mask),
    cliffColor = { cliff.map_color.r, cliff.map_color.g, cliff.map_color.b },
    pregenerated = pregenerated,
    entities = entities,
    census = census,
    autoplacers = autoplacers,
    fields = fields,
    tiles = tiles,
    tileNames = tileNames,
  }))
  error("DUMPED-OK")
end)
`;
}

interface Dump {
  surfaceSeed: number;
  controls: Record<string, Lever>;
  pregenerated: number;
  entities: [string, number, number, string?][];
  census: Record<string, number>;
  cliffSettings: Record<string, unknown>;
  cliffLayers: string[];
  cliffColor: number[];
  autoplacers: { name: string; order: string }[];
  fields: Record<string, number[]>;
  tiles?: string[];
  tileNames?: string[];
}

async function capture(positions: [number, number][]): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "fulgora-real-surface-entities-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua(positions));
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "fulgora_real_surface_entities_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
          ...(NO_SMALL
            ? {
                data_final_fixes_lua: 'data.raw["simple-entity"]["fulgurite"].created_effect = nil',
              }
            : {}),
        },
        seed: MAP_SEED,
        timeout_seconds: 900,
      }),
    );
    const workDir = join(dir, "work");
    const args = ["run", "--probe", probePath, "--work-dir", workDir];
    args.push("--factorio", INSTALL.root, "--version", INSTALL.version);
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
function f32Hex(v: number): string {
  if (Math.fround(v) !== v) throw new Error(`${String(v)} is not an f32`);
  return new Uint32Array(new Float32Array([v]).buffer)[0].toString(16).padStart(8, "0");
}

const scout = pool();
const { dump, buildLine } = await capture(scout);

if (NO_SMALL !== (dump.census["fulgurite-small"] === undefined)) {
  throw new Error(`${String(dump.census["fulgurite-small"])} small fulgurites`);
}
if (dump.pregenerated !== 0) throw new Error(`${String(dump.pregenerated)} chunks pregenerated`);
if (dump.surfaceSeed !== SURFACE_SEED) throw new Error(`surface seed ${String(dump.surfaceSeed)}`);
for (const [n, c] of Object.entries(arm.controls)) {
  const got = dump.controls[n];
  if (got === undefined || Math.fround(c.size) !== Math.fround(got.size)) {
    throw new Error(`control ${n} read back ${JSON.stringify(got)}`);
  }
}
const order = dump.autoplacers.map((a) => a.name);
if (order.join() !== NAMES.slice(0, order.length).join()) {
  throw new Error(`the generator's order moved: ${order.join(", ")}`);
}

const orientations = [
  ...new Set(dump.entities.flatMap((e) => (typeof e[3] === "string" ? [e[3]] : []))),
].sort();
type Entry = [number, number, number] | [number, number, number, number];
const entities: Entry[] = dump.entities
  .map(([n, x, y, o]): Entry => {
    const [fx, fy] = [x * 256, y * 256];
    if (!Number.isInteger(fx) || !Number.isInteger(fy)) {
      throw new Error(`off the 1/256 grid: ${n} ${String(x)} ${String(y)}`);
    }
    const k = NAMES.indexOf(n);
    return o === undefined ? [k, fx, fy] : [k, fx, fy, orientations.indexOf(o)];
  })
  // Sorted so a re-run writes the same bytes: by y, then x, then name.
  .sort((a, b) => a[2] - b[2] || a[1] - b[1] || a[0] - b[0]);

/** The first QUOTA positions, then up to FIELD_QUOTA more where each field is above 0. */
const kept = new Set<number>(scout.slice(0, QUOTA).map((_, i) => i));
for (const n of FIELDS) {
  const v = dump.fields[n];
  if (v === undefined) throw new Error(`field ${n} did not come back`);
  let left = FIELD_QUOTA;
  for (let i = 0; i < scout.length && left > 0; i++) {
    if (!kept.has(i) && v[i] > 0) {
      kept.add(i);
      left--;
    }
  }
}
const at = [...kept];

const fixture = {
  about: `Every autoplaced entity and every cliff on a REAL Fulgora surface (game.planets.fulgora.create_surface(), derived seed) ${arm.about}, ${NO_SMALL ? "with a data-stage mod that removes the fulgurite's created_effect, so that no small fulgurite stands" : "no data-stage mod"}; one request_to_generate_chunks radius request covering the window and 2 chunks of margin, then force_generate_chunk_requests. Each entity is [name index, x * 256, y * 256], its exact position in 1/256 tile, listed when floor(position) is in the window or within \`ring\` tiles of it; a cliff carries a fourth element, an index into orientations (LuaEntity.cliff_orientation). census is the window alone. autoplacers are read from the prototypes at runtime, sorted by (order, name) as the generator sorts them. fields are calculate_tile_properties at whole-tile positions (128 anywhere, then up to 32 more where each field is above 0), as f32 hex bits. Written by FMW_ARM=${ARM}${NO_SMALL ? ` FMW_NO_SMALL=1 FMW_MAP_SEED=${String(MAP_SEED)}` : ""} scripts/probes/fulgora-real-surface-entities/capture.ts.`,
  buildLine,
  mapSeed: MAP_SEED,
  surfaceSeed: dump.surfaceSeed,
  arm: NO_SMALL ? `${ARM}-no-small` : ARM,
  window: { x0: arm.x0, y0: arm.y0, width: arm.side, height: arm.side },
  marginChunks: MARGIN_CHUNKS,
  ring: RING,
  controls: dump.controls,
  census: dump.census,
  cliffSettings: dump.cliffSettings,
  cliffLayers: dump.cliffLayers,
  cliffColor: dump.cliffColor,
  names: NAMES,
  orientations,
  autoplacers: dump.autoplacers,
  positions: at.map((i) => scout[i]),
  fields: Object.fromEntries(FIELDS.map((n) => [n, at.map((i) => f32Hex(dump.fields[n][i]))])),
  ...(TILES ? { tileNames: dump.tileNames, tiles: dump.tiles } : {}),
  entities,
};
/** Indented, except that each short array stays on one line. */
const text = JSON.stringify(fixture, null, 1).replace(
  /\[\n\s*([^[\]{}]*?)\n\s*\]/g,
  (_m, body: string) => `[${body.replace(/,\n\s*/g, ",")}]`,
);
await writeFile(OUT, `${text}\n`);
console.log(`wrote ${OUT}: ${buildLine}, ${JSON.stringify(dump.census)}`);
