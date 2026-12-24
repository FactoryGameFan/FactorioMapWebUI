/**
 * Stone inside the planting cells of real agricultural towers (#607).
 *
 *   node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-tower-stone/capture.ts
 *
 * Run from the repository root. Read `README.md` beside this file first. It
 * writes `test/fixtures/oracle-gleba-tower-stone.json` (`FMW_OUT` writes
 * somewhere else).
 *
 * No natural stone comes near a planting cell, so this puts stone there by
 * script, on the surface the game generated. Beside the stone cells, the same
 * towers get cells holding things that DO block (a chest, a stromatolite, a
 * small nest) and cells left alone. If a planted cell and a blocked cell
 * looked the same here, the capture would show it.
 */

import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

import { surfaceSeedForPlanet } from "../../../src/model/planetSurfaceSeed.ts";
import {
  CELL_TILES,
  FRUITS,
  pickSpots,
  REACH_TILES,
  scoreTowers,
  TOWER_RADIUS_CELLS,
  type Fruit,
} from "../../../src/noise/towers/findTowerSpots.ts";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
} from "../../../src/noise/wasm/engine.ts";

const run = promisify(execFile);

const REPO = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const VERSION = process.env.FMW_VERSION ?? "2.1.28";
const ROOT = process.env.FMW_FACTORIO ?? `/home/eric/factorio-headless/${VERSION}/factorio`;
const FIXTURE = join(REPO, "test", "fixtures", "oracle-gleba-tower-stone.json");
const OUT = resolve(process.env.FMW_OUT ?? FIXTURE);

const MAP_SEED = 123456;
/** The searched window -512..511, and the chunks generated past it. */
const RADIUS = 512;
const MARGIN_CHUNKS = 2;
/** Ticks the towers run, as in `gleba-towers`. */
const TICKS = 30000;
const TOWERS_PER_FRUIT = 6;
/** A cliff's box reaches 3.5 tiles from its position. */
const CLIFF_REACH = 4;

/** What each case puts in a cell: entity name and offset from the cell's centre, in tiles. */
const CASES: Readonly<Record<string, readonly (readonly [string, number, number])[]>> = {
  untouched: [],
  "stone-centre": [["stone", 0, 0]],
  "stone-corner": [["stone", 1, 1]],
  // Asked for on the cell's east edge. The game keeps a resource on a tile
  // centre, so it lands on the first tile past the cell.
  "stone-edge": [["stone", 1.5, 0]],
  "stone-all": [-1, 0, 1].flatMap((dy) => [-1, 0, 1].map((dx) => ["stone", dx, dy] as const)),
  // Controls: these must stay unplanted.
  chest: [["wooden-chest", 0, 0]],
  stromatolite: [["iron-stromatolite", 0, 0]],
  nest: [["gleba-spawner-small", 0, 0]],
  // A stromatolite's box is +-0.5, so at 1.4375 it overlaps the cell's +-0.95
  // square by 3/256 tile, and at 1.46875 it misses by 5/256.
  "stromatolite-graze": [["copper-stromatolite", 1.4375, 0]],
  "stromatolite-clear": [["copper-stromatolite", 1.46875, 0]],
};

interface Tower {
  x: number;
  y: number;
  fruit: Fruit;
  /** Case name by cell index in the 7 x 7 grid, rows first. */
  cases: Record<string, string>;
}

const engine = await instantiateEngine(
  await compileEngine(await readFile(join(REPO, "src", "noise", "wasm", "engine.wasm"))),
);
const seed0 = surfaceSeedForPlanet("gleba", MAP_SEED);
const map = await scoreTowers({
  seed0,
  glebaControls: {},
  radius: RADIUS,
  concurrency: 1,
  execute: (req) =>
    Promise.resolve({
      id: req.id,
      buffer: new Uint8ClampedArray(
        renderThroughWasm(engine, {
          planet: "gleba",
          view: "towerScores",
          seed0: req.seed0,
          width: req.width,
          height: req.height,
          originX: req.originX,
          originY: req.originY,
          tilesPerPixel: 1,
          glebaControls: req.glebaControls,
        }),
      ).buffer,
      width: req.width,
      height: req.height,
    }),
});

// The strongest listed spots of each fruit, two tiles clear of each other's
// reach, their planting cells dealt the cases in turn.
const towers: Tower[] = [];
const place: [string, number, number][] = [];
const names = Object.keys(CASES);
let deal = 0;
for (const fruit of FRUITS) {
  let n = 0;
  for (const s of pickSpots(map, fruit, 200)) {
    if (n >= TOWERS_PER_FRUIT) break;
    const gap = 2 * REACH_TILES + 4;
    if (!towers.every((t) => Math.abs(t.x - s.x) >= gap || Math.abs(t.y - s.y) >= gap)) continue;
    n++;
    const cases: Record<string, string> = {};
    s.grid.forEach((state, k) => {
      if (state !== "plants") return;
      const name = names[deal++ % names.length] as string;
      cases[k] = name;
      const cx = s.x + 0.5 + CELL_TILES * ((k % 7) - TOWER_RADIUS_CELLS);
      const cy = s.y + 0.5 + CELL_TILES * (Math.floor(k / 7) - TOWER_RADIUS_CELLS);
      for (const [entity, dx, dy] of CASES[name] ?? []) place.push([entity, cx + dx, cy + dy]);
    });
    towers.push({ x: s.x, y: s.y, fruit, cases });
  }
}
console.log(`${towers.length} towers, ${deal} planting cells, ${place.length} placed entities`);

const lua = `-- GENERATED by scripts/probes/gleba-tower-stone/capture.ts.
local TOWERS = helpers.json_to_table([==[${JSON.stringify(towers.map(({ x, y, fruit }) => ({ x, y, fruit })))}]==])
local PLACE = helpers.json_to_table([==[${JSON.stringify(place)}]==])
local REACH, CLIFF_REACH, TICKS = ${REACH_TILES}, ${CLIFF_REACH}, ${TICKS}
local KINDS = { "stone", "wooden-chest", "iron-stromatolite", "copper-stromatolite", "gleba-spawner", "gleba-spawner-small" }

local function area(t, more)
  local r = REACH + more
  return { { t.x - r, t.y - r }, { t.x + 1 + r, t.y + 1 + r } }
end

-- Every entity of KINDS around the towers, placed or natural, where the game has it.
local function objects(s)
  local out = {}
  for _, t in ipairs(TOWERS) do
    for _, e in pairs(s.find_entities_filtered({ name = KINDS, area = area(t, 1) })) do
      out[#out + 1] = { e.name, e.position.x, e.position.y }
    end
  end
  return out
end

script.on_init(function()
  local s = game.planets["gleba"].create_surface()
  s.request_to_generate_chunks({ x = 16, y = 16 }, ${RADIUS / 32 + MARGIN_CHUNKS})
  s.force_generate_chunk_requests()

  local soil = { yumako = {}, jellynut = {} }
  local cliffs = {}
  for _, t in ipairs(TOWERS) do
    for name, key in pairs({ ["natural-yumako-soil"] = "yumako", ["natural-jellynut-soil"] = "jellynut" }) do
      for _, tile in pairs(s.find_tiles_filtered({ name = name, area = area(t, 0) })) do
        soil[key][#soil[key] + 1] = { tile.position.x, tile.position.y }
      end
    end
    for _, e in pairs(s.find_entities_filtered({ type = "cliff", area = area(t, CLIFF_REACH) })) do
      cliffs[#cliffs + 1] = { e.position.x, e.position.y, e.cliff_orientation }
    end
  end

  local natural = objects(s)
  game.forces["enemy"].set_cease_fire("player", true)
  local created = 0
  for _, p in ipairs(PLACE) do
    local def = { name = p[1], position = { p[2], p[3] } }
    if p[1] == "stone" then def.amount = 1000 end
    if p[1] == "wooden-chest" then def.force = "player" end
    if p[1] == "gleba-spawner-small" then def.force = "enemy" end
    local e = s.create_entity(def)
    if e then
      created = created + 1
      if e.type == "unit-spawner" then e.disabled_by_script = true end
    end
  end

  storage.seed, storage.planted = {}, {}
  local units = {}
  for i, t in ipairs(TOWERS) do
    for _, e in pairs(s.find_entities_filtered({
      area = { { t.x - 0.7, t.y - 0.7 }, { t.x + 1.7, t.y + 1.7 } }, type = { "tree", "plant" } })) do
      e.destroy()
    end
    local e = s.create_entity({ name = "agricultural-tower", position = { t.x + 0.5, t.y + 0.5 }, force = "player" })
    units[i] = e and e.unit_number or 0
    if e then storage.seed[e.unit_number] = t.fruit .. "-seed" end
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    stage = 1, surfaceSeed = s.map_gen_settings.seed, created = created, natural = #natural,
    soil = soil, cliffs = cliffs, objects = objects(s), units = units,
  }))
end)

script.on_event(defines.events.on_tower_planted_seed, function(e)
  local unit = e.tower.unit_number
  local list = storage.planted[unit] or {}
  storage.planted[unit] = list
  list[#list + 1] = { game.tick, e.plant.name, e.plant.position.x, e.plant.position.y }
end)

script.on_event(defines.events.on_tick, function(e)
  storage.t0 = storage.t0 or e.tick
  local n = e.tick - storage.t0
  local s = game.surfaces["gleba"]
  local live = s.find_entities_filtered({ name = "agricultural-tower" })
  for _, t in pairs(live) do
    if n % 60 == 0 then
      t.get_inventory(defines.inventory.agricultural_tower_input).insert({ name = storage.seed[t.unit_number], count = 100 })
      t.get_inventory(defines.inventory.agricultural_tower_output).clear()
    end
    t.energy = t.electric_buffer_size
  end
  if n == TICKS then
    local planted = {}
    for unit, list in pairs(storage.planted) do planted[tostring(unit)] = list end
    helpers.write_file("oracle-dump.json", helpers.table_to_json({
      stage = 2, ticks = n, live = #live, planted = planted, objects = objects(s) }))
  end
end)
`;

type Obj = [string, number, number];
interface Stage1 {
  surfaceSeed: number;
  created: number;
  natural: number;
  soil: Record<Fruit, [number, number][]>;
  cliffs: [number, number, string][] | Record<string, never>;
  objects: Obj[];
  units: number[];
}
interface Stage2 {
  ticks: number;
  live: number;
  planted: Record<string, [number, string, number, number][]>;
  objects: Obj[];
}

async function runGame(): Promise<{ one: Stage1; two: Stage2; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "gleba-tower-stone-"));
  try {
    const control = join(dir, "control.lua");
    await writeFile(control, lua);
    const probe = join(dir, "probe.json");
    await writeFile(
      probe,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "gleba_tower_stone_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: control,
        },
        seed: MAP_SEED,
        timeout_seconds: 900,
      }),
    );
    const work = join(dir, "work");
    const args = ["run", "--probe", probe, "--work-dir", work];
    const big = { maxBuffer: 256 * 1024 * 1024 };
    let stdout: string;
    try {
      stdout = (await run(ORACLE, [...args, "--factorio", ROOT, "--version", VERSION], big)).stdout;
    } catch (e) {
      stdout = (e as { stdout?: string }).stdout ?? "";
      if (!stdout) throw e;
    }
    const report = JSON.parse(stdout) as { ok?: boolean; provenance?: { buildLine?: string } };
    const buildLine = report.provenance?.buildLine ?? "";
    if (!report.ok || !buildLine.includes(`Version: ${VERSION} `)) {
      throw new Error(`wanted ${VERSION}, ran "${buildLine}": ${stdout.slice(-2500)}`);
    }
    const dump = join(work, "write", "script-output", "oracle-dump.json");
    const one = JSON.parse(await readFile(dump, "utf8")) as Stage1;
    await rm(dump);
    await run(
      join(ROOT, "bin", "x64", "factorio"),
      [
        "--benchmark",
        join(work, "write", "probe.zip"),
        "--benchmark-ticks",
        String(TICKS + 5),
        "--benchmark-sanitize",
        "--mod-directory",
        join(work, "mods"),
        "--config",
        join(work, "config.ini"),
      ],
      { ...big, timeout: 1_800_000 },
    );
    return { one, two: JSON.parse(await readFile(dump, "utf8")) as Stage2, buildLine };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

/** Sorted, distinct tiles as runs along x: `[y, x0, x1]`, inclusive. */
function runs(tiles: [number, number][]): [number, number, number][] {
  const out: [number, number, number][] = [];
  for (const [x, y] of tiles.toSorted((a, b) => a[1] - b[1] || a[0] - b[0])) {
    const last = out.at(-1);
    if (last && last[0] === y && last[2] === x - 1) last[2] = x;
    else out.push([y, x, x]);
  }
  return out;
}

const { one, two, buildLine } = await runGame();
if (one.surfaceSeed !== seed0) throw new Error(`surface seed ${one.surfaceSeed}, wanted ${seed0}`);
if (one.created !== place.length) throw new Error(`created ${one.created} of ${place.length}`);
if (one.objects.length !== one.natural + place.length) {
  throw new Error(`${one.objects.length} objects, wanted ${one.natural} + ${place.length}`);
}
if (one.units.includes(0) || two.live !== towers.length) {
  throw new Error(`${two.live} of ${towers.length} towers live at the end`);
}
const sortObjects = (list: Obj[]) =>
  list.toSorted((a, b) => a[2] - b[2] || a[1] - b[1] || (a[0] < b[0] ? -1 : 1));
const objects = sortObjects(one.objects);
if (JSON.stringify(objects) !== JSON.stringify(sortObjects(two.objects))) {
  throw new Error("an object moved or went away while the towers ran");
}

const outTowers = towers.map((t, i) => {
  const cells = new Set<number>();
  for (const [, name, px, py] of two.planted[String(one.units[i])] ?? []) {
    if (name !== (t.fruit === "yumako" ? "yumako-tree" : "jellystem")) {
      throw new Error(`tower ${i} planted ${name}`);
    }
    const ci = Math.round((px - t.x - 0.5) / CELL_TILES) + TOWER_RADIUS_CELLS;
    const cj = Math.round((py - t.y - 0.5) / CELL_TILES) + TOWER_RADIUS_CELLS;
    cells.add(cj * 7 + ci);
  }
  return {
    ...t,
    planted: Array.from({ length: 49 }, (_, k) => (cells.has(k) ? "1" : "0")).join(""),
  };
});

console.log(
  `${buildLine}\nnatural objects in reach: ${one.natural}; ${objects.length} after placing`,
);
for (const name of names) {
  let cells = 0;
  let planted = 0;
  for (const t of outTowers) {
    for (const [k, c] of Object.entries(t.cases)) {
      if (c !== name) continue;
      cells++;
      if (t.planted[Number(k)] === "1") planted++;
    }
  }
  console.log(`${name.padEnd(20)} planted ${planted} of ${cells}`);
}

await writeFile(
  OUT,
  `${JSON.stringify({
    about:
      "Real agricultural towers with stone, and things known to block, placed by script in their planting cells (#607), from scripts/probes/gleba-tower-stone. " +
      "`soil` is every natural soil tile in the towers' reach (runs [y, x0, x1]); `cliffs` are [x, y, orientation]; " +
      "`objects` is every stone, chest, stromatolite and nest in reach as the game reads it back, [name, x, y], the same before and after the run. " +
      "Per tower: x, y is its centre tile; `cases` names what was put in each planting cell, by index in the 7 x 7 grid (rows first); `planted` is that grid after `ticks` ticks, 1 = planted.",
    factorio: VERSION,
    buildLine,
    mapSeed: MAP_SEED,
    surfaceSeed: one.surfaceSeed,
    ticks: two.ticks,
    placed: CASES,
    soil: { yumako: runs(one.soil.yumako), jellynut: runs(one.soil.jellynut) },
    cliffs: Array.isArray(one.cliffs) ? one.cliffs : [],
    objects,
    towers: outTowers,
  })}\n`,
);
console.log(`wrote ${OUT}`);
