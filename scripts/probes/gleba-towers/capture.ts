/**
 * Real agricultural towers on real Gleba surfaces, for grading the Map Tools
 * tower finder (#581).
 *
 *   node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-towers/capture.ts
 *
 * Run from the repository root. Read `README.md` beside this file for what it
 * found. It writes `test/fixtures/oracle-gleba-towers.json` (`FMW_OUT` writes
 * somewhere else; `FMW_ARMS=default,seed2` runs only those arms, and then
 * `FMW_OUT` is required).
 *
 * ## What it does, per arm
 *
 * 1. Scores every tile of the window -512..511 through the committed
 *    `engine.wasm`, the code the app runs, and picks the towers to place:
 *    the tool's best listed spots, listed spots with a cliff-blocked cell,
 *    low ones, standing spots that score 0 beside soil, and spots the tool
 *    says a tower cannot stand on.
 * 2. Starts Factorio 2.1.23 through `factorio-oracle` (`--create`). On a
 *    fresh Gleba surface it generates the window and two chunks around it
 *    with one radius request, the way a game start does, then reads:
 *    every natural soil tile and every cliff around the window; whether a
 *    tower can be built (`can_place_entity`, manual) at every placed tower
 *    and at a fixed sample of 2,048 tiles, each after clearing the plants
 *    under the tower's box, which a player would do; then it builds the
 *    towers with `create_entity` (which does not test tiles, so the
 *    can't-stand spots get a tower too and still grade their cells).
 * 3. Runs the save for `TICKS` ticks with `factorio --benchmark`, feeding
 *    each tower seeds and power, and records every seed each tower plants
 *    (`on_tower_planted_seed`).
 *
 * The fixture keeps only what the game said. The spec
 * (`test/wasmGlebaTowerParity.spec.ts`) re-scores the towers through the
 * module and compares cell by cell, and checks the module's cells against the
 * rule applied to the game's own tiles and cliffs over the whole window.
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
  type TowerScoreMap,
} from "../../../src/noise/towers/findTowerSpots.ts";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
} from "../../../src/noise/wasm/engine.ts";
import { TOWER_BITS, type GlebaControls } from "../../../src/noise/wasm/request.ts";

const run = promisify(execFile);

const REPO = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const INSTALL = {
  root: process.env.FMW_FACTORIO_2_1_23 ?? "/home/eric/factorio-headless/2.1.23/factorio",
  version: "2.1.23",
};
const BIN = join(INSTALL.root, "bin", "x64", "factorio");
const FIXTURE = join(REPO, "test", "fixtures", "oracle-gleba-towers.json");

/** The window: tiles X0 .. X0 + SIDE - 1 on both axes. */
const X0 = -512;
const SIDE = 1024;
/** Chunks generated past the window on each side. */
const MARGIN_CHUNKS = 2;
/** Soil and cliffs are read this far past the window, in tiles. */
const RING = 16;
/** Ticks the towers run: about 4,000 ticks of planting at most, plus harvesting the wild plants first. */
const TICKS = 30000;
/** Tiles sampled for the stand check. */
const STAND_SAMPLE = 2048;

interface Arm {
  readonly name: string;
  readonly mapSeed: number;
  /** Map-gen controls set on the surface, by control name. */
  readonly controls: Readonly<Record<string, { frequency: number; size: number }>>;
  /** The same levers, as the app sends them. */
  readonly glebaControls: GlebaControls;
  /**
   * Place cliffs by script beside the towers' cells (see `placeCliffs`). An
   * unedited Gleba puts almost no cliff beside a cell of whole soil, so the
   * natural arms cannot grade how a cliff blocks one.
   */
  readonly placeCliffs?: boolean;
}

const ARMS: readonly Arm[] = [
  { name: "default", mapSeed: 123456, controls: {}, glebaControls: {} },
  { name: "seed2", mapSeed: 2026, controls: {}, glebaControls: {} },
  {
    name: "cliffs",
    mapSeed: 123456,
    controls: { gleba_cliff: { frequency: 2, size: 2 } },
    glebaControls: { cliffFrequency: 2, cliffContinuity: 2 },
  },
  { name: "placed", mapSeed: 123456, controls: {}, glebaControls: {}, placeCliffs: true },
];

/** The game's 20 cliff orientations, in enum order (`CLIFF_ORIENTATION_NAMES` in the crate). */
const ORIENTATIONS = [
  "west-to-east",
  "north-to-south",
  "east-to-west",
  "south-to-north",
  "west-to-north",
  "north-to-east",
  "east-to-south",
  "south-to-west",
  "west-to-south",
  "north-to-west",
  "east-to-north",
  "south-to-east",
  "west-to-none",
  "none-to-east",
  "east-to-none",
  "none-to-west",
  "north-to-none",
  "none-to-south",
  "south-to-none",
  "none-to-north",
] as const;

/** A small fixed LCG: the same numbers on every run. */
function lcg(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

/**
 * `FMW_ARMS` picks arms by name; unset runs all four. An unknown name is
 * refused before anything runs, so a typo cannot write an empty fixture. A
 * run of some arms must name its own `FMW_OUT`, so it cannot replace the
 * committed four-arm fixture with fewer arms.
 */
const wanted = process.env.FMW_ARMS?.split(",").map((s) => s.trim());
const unknown = wanted?.filter((n) => !ARMS.some((a) => a.name === n)) ?? [];
if (unknown.length > 0) {
  throw new Error(
    `unknown FMW_ARMS ${unknown.join(", ")}; the arms are ${ARMS.map((a) => a.name).join(", ")}`,
  );
}
const subset = !!wanted && ARMS.some((a) => !wanted.includes(a.name));
if (subset && !process.env.FMW_OUT) {
  throw new Error("FMW_ARMS leaves out an arm, so set FMW_OUT to a file other than the fixture");
}
// Resolved, so a relative path to the fixture cannot slip past the check below.
const OUT = resolve(process.env.FMW_OUT ?? FIXTURE);
if (subset && OUT === FIXTURE) {
  throw new Error("FMW_ARMS leaves out an arm, so FMW_OUT must not be the committed fixture");
}

/** A placed tower: its centre tile, the fruit it farms, why it was picked. */
interface Pick {
  x: number;
  y: number;
  fruit: Fruit;
  kind: "top" | "blocked" | "low" | "zero" | "nostand" | "placed";
}

/** A cliff the probe places: position and orientation name. */
type PlacedCliff = [number, number, string];

/** A fixed sample of tiles for the stand check. */
function sample(n: number): [number, number][] {
  const next = lcg(0x2545f491);
  const out: [number, number][] = [];
  for (let i = 0; i < n; i++) {
    out.push([X0 + Math.floor(next() * SIDE), X0 + Math.floor(next() * SIDE)]);
  }
  return out;
}

const STAND_BIT = TOWER_BITS.stand;

/** Pick the towers to place, no two reaches within a tile of each other. */
function pickTowers(map: TowerScoreMap): Pick[] {
  const picks: Pick[] = [];
  const gap = 2 * REACH_TILES + 2;
  const free = (x: number, y: number) =>
    picks.every((p) => Math.abs(p.x - x) >= gap || Math.abs(p.y - y) >= gap);
  const at = (x: number, y: number) => (y - map.y0) * map.side + (x - map.x0);
  const inner = (x: number, y: number) =>
    x >= map.x0 + REACH_TILES &&
    y >= map.y0 + REACH_TILES &&
    x < map.x0 + map.side - REACH_TILES &&
    y < map.y0 + map.side - REACH_TILES;
  const take = (p: Pick) => {
    if (!free(p.x, p.y)) return false;
    picks.push(p);
    return true;
  };
  for (const fruit of FRUITS) {
    const listed = pickSpots(map, fruit, 200);
    let n = 0;
    for (const s of listed) if (n < 5 && take({ x: s.x, y: s.y, fruit, kind: "top" })) n++;
    n = 0;
    for (const s of listed) {
      if (n < 4 && s.grid.includes("blocked") && take({ x: s.x, y: s.y, fruit, kind: "blocked" }))
        n++;
    }
    n = 0;
    for (const s of listed) {
      if (n < 2 && s.cells <= 4 && take({ x: s.x, y: s.y, fruit, kind: "low" })) n++;
    }
  }
  // Scan in a fixed order for the rest. `zero`: standing spots with no
  // planting cell but whole 3 x 3 soil squares in reach off the cell grid,
  // so only the cell anchor decides they score 0. `blocked`: standing spots
  // where a cliff blocks some of the fruit's soil cells, when the listed
  // spots had too few. `nostand`: spots the tool says a tower cannot stand
  // on, with the most planting cells.
  for (const fruit of FRUITS) {
    const cellBit = fruit === "yumako" ? TOWER_BITS.yumakoCell : TOWER_BITS.jellynutCell;
    const soilBit = fruit === "yumako" ? TOWER_BITS.yumakoSoil : TOWER_BITS.jellynutSoil;
    const zero: { x: number; y: number; n: number }[] = [];
    const blocked: { x: number; y: number; n: number }[] = [];
    const nostand: { x: number; y: number; n: number }[] = [];
    for (let y = map.y0; y < map.y0 + map.side; y++) {
      for (let x = map.x0; x < map.x0 + map.side; x++) {
        if (!inner(x, y)) continue;
        const bits = map.bits[at(x, y)] as number;
        let cells = 0;
        let soil = 0;
        for (let j = -TOWER_RADIUS_CELLS; j <= TOWER_RADIUS_CELLS; j++) {
          for (let i = -TOWER_RADIUS_CELLS; i <= TOWER_RADIUS_CELLS; i++) {
            if (i === 0 && j === 0) continue;
            const b = map.bits[at(x + CELL_TILES * i, y + CELL_TILES * j)] as number;
            if (b & cellBit) cells++;
            if (b & soilBit) soil++;
          }
        }
        if (!(bits & STAND_BIT)) {
          if (cells >= 6) nostand.push({ x, y, n: cells });
          continue;
        }
        if (soil > cells) blocked.push({ x, y, n: soil - cells });
        if (cells > 0) continue;
        let off = 0;
        const r = CELL_TILES * TOWER_RADIUS_CELLS;
        for (let dy = -r; dy <= r; dy++) {
          for (let dx = -r; dx <= r; dx++) {
            if (dx % CELL_TILES === 0 && dy % CELL_TILES === 0) continue;
            if ((map.bits[at(x + dx, y + dy)] as number) & cellBit) off++;
          }
        }
        if (off > 0) zero.push({ x, y, n: off });
      }
    }
    const order = (
      a: { x: number; y: number; n: number },
      b: { x: number; y: number; n: number },
    ) => b.n - a.n || a.y - b.y || a.x - b.x;
    zero.sort(order);
    blocked.sort(order);
    nostand.sort(order);
    let n = picks.filter((p) => p.fruit === fruit && p.kind === "blocked").length;
    for (const s of blocked) if (n < 4 && take({ x: s.x, y: s.y, fruit, kind: "blocked" })) n++;
    n = 0;
    for (const s of zero) if (n < 3 && take({ x: s.x, y: s.y, fruit, kind: "zero" })) n++;
    n = 0;
    for (const s of nostand) if (n < 3 && take({ x: s.x, y: s.y, fruit, kind: "nostand" })) n++;
  }
  return picks;
}

/**
 * The placed arm: strong listed spots for both fruits, and beside each, six
 * cliffs at random orientations whose positions sit up to 3.5 tiles from a
 * random planting cell's centre on a 1/8-tile grid, none within 4 tiles of
 * the tower. Many graze a cell's growth square, which is what grades its
 * shape and each cliff's box.
 */
function pickPlaced(map: TowerScoreMap): { picks: Pick[]; cliffs: PlacedCliff[] } {
  const picks: Pick[] = [];
  const cliffs: PlacedCliff[] = [];
  const gap = 2 * REACH_TILES + 6;
  const next = lcg(0x5eed581);
  for (const fruit of FRUITS) {
    let n = 0;
    for (const s of pickSpots(map, fruit, 200)) {
      if (n >= 8 || s.cells < 10) continue;
      if (!picks.every((p) => Math.abs(p.x - s.x) >= gap || Math.abs(p.y - s.y) >= gap)) continue;
      picks.push({ x: s.x, y: s.y, fruit, kind: "placed" });
      n++;
      const planting = s.grid.flatMap((c, k) => (c === "plants" ? [k] : []));
      for (let placed = 0; placed < 6;) {
        const k = planting[Math.floor(next() * planting.length)] as number;
        const cx = s.x + 0.5 + CELL_TILES * ((k % 7) - TOWER_RADIUS_CELLS);
        const cy = s.y + 0.5 + CELL_TILES * (Math.floor(k / 7) - TOWER_RADIUS_CELLS);
        const x = Math.round((cx + (next() * 7 - 3.5)) * 8) / 8;
        const y = Math.round((cy + (next() * 7 - 3.5)) * 8) / 8;
        const o = ORIENTATIONS[Math.floor(next() * ORIENTATIONS.length)] as string;
        if (Math.max(Math.abs(x - s.x - 0.5), Math.abs(y - s.y - 0.5)) < 4) continue;
        cliffs.push([x, y, o]);
        placed++;
      }
    }
  }
  return { picks, cliffs };
}

function controlLua(
  arm: Arm,
  picks: Pick[],
  stand: [number, number][],
  placed: PlacedCliff[],
): string {
  return `-- GENERATED by scripts/probes/gleba-towers/capture.ts.
local X0, SIDE, MARGIN, RING, TICKS = ${X0}, ${SIDE}, ${MARGIN_CHUNKS}, ${RING}, ${TICKS}
local CONTROLS = helpers.json_to_table([==[${JSON.stringify(arm.controls)}]==])
local TOWERS = helpers.json_to_table([==[${JSON.stringify(picks)}]==])
local STAND = helpers.json_to_table([==[${JSON.stringify(stand)}]==])
local PLACED = helpers.json_to_table([==[${JSON.stringify(placed)}]==])

local function towerBox(x, y)
  return { { x + 0.5 - 1.2, y + 0.5 - 1.2 }, { x + 0.5 + 1.2, y + 0.5 + 1.2 } }
end

-- A player clears the plants under a tower before building it.
local function clearPlants(s, x, y)
  for _, e in pairs(s.find_entities_filtered({ area = towerBox(x, y), type = { "tree", "plant" } })) do
    e.destroy()
  end
end

script.on_init(function()
  storage.seed = {}
  local s = game.planets["gleba"].create_surface()
  local mgs = s.map_gen_settings
  for name, c in pairs(CONTROLS) do
    mgs.autoplace_controls[name] = { frequency = c.frequency, size = c.size, richness = 1 }
  end
  s.map_gen_settings = mgs
  local controls = {}
  for n, c in pairs(s.map_gen_settings.autoplace_controls) do
    controls[n] = { frequency = c.frequency, size = c.size, richness = c.richness }
  end
  local c0, c1 = math.floor(X0 / 32) - MARGIN, math.floor((X0 + SIDE - 1) / 32) + MARGIN
  s.request_to_generate_chunks({ x = 16, y = 16 }, math.max(-c0, c1))
  s.force_generate_chunk_requests()

  -- Placed cliffs go in before anything is read. create_entity tests no
  -- collision, and the cliffs are read back below, so the fixture holds
  -- where the game put them.
  local placedOk = 0
  for _, c in ipairs(PLACED) do
    if s.create_entity({ name = "cliff-gleba", position = { c[1], c[2] }, cliff_orientation = c[3] }) then
      placedOk = placedOk + 1
    end
  end

  local area = { { X0 - RING, X0 - RING }, { X0 + SIDE + RING, X0 + SIDE + RING } }
  local soil = { yumako = {}, jellynut = {} }
  for name, key in pairs({ ["natural-yumako-soil"] = "yumako", ["natural-jellynut-soil"] = "jellynut" }) do
    for _, t in pairs(s.find_tiles_filtered({ name = name, area = area })) do
      local l = soil[key]
      l[#l + 1] = { t.position.x, t.position.y }
    end
  end
  local cliffs = {}
  for _, e in pairs(s.find_entities_filtered({ type = "cliff", area = area })) do
    cliffs[#cliffs + 1] = { e.position.x, e.position.y, e.cliff_orientation }
  end

  local function canPlace(x, y)
    clearPlants(s, x, y)
    return s.can_place_entity({
      name = "agricultural-tower",
      position = { x + 0.5, y + 0.5 },
      force = "player",
      build_check_type = defines.build_check_type.manual,
    })
  end
  local stand = {}
  for i, p in ipairs(STAND) do stand[i] = canPlace(p[1], p[2]) end
  local towers = {}
  for i, t in ipairs(TOWERS) do
    local can = canPlace(t.x, t.y)
    local e = s.create_entity({ name = "agricultural-tower", position = { t.x + 0.5, t.y + 0.5 }, force = "player" })
    towers[i] = { canPlace = can, created = e ~= nil, unit = e and e.unit_number or nil }
    -- Only this tower's own fruit, so a cell of the other fruit's soil in
    -- its reach stays empty rather than grading the wrong fruit.
    if e then storage.seed[e.unit_number] = t.fruit == "yumako" and "yumako-seed" or "jellynut-seed" end
  end
  storage.planted = {}
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    stage = 1,
    placedOk = placedOk,
    surfaceSeed = s.map_gen_settings.seed,
    controls = controls,
    soil = soil,
    cliffs = cliffs,
    stand = stand,
    towers = towers,
  }))
end)

script.on_event(defines.events.on_tower_planted_seed, function(e)
  local list = storage.planted[e.tower.unit_number]
  if not list then
    list = {}
    storage.planted[e.tower.unit_number] = list
  end
  list[#list + 1] = { game.tick, e.plant.name, e.plant.position.x, e.plant.position.y }
end)

script.on_event(defines.events.on_tick, function(e)
  storage.t0 = storage.t0 or e.tick
  local n = e.tick - storage.t0
  local s = game.surfaces["gleba"]
  local live = s.find_entities_filtered({ name = "agricultural-tower" })
  if n % 60 == 0 then
    for _, t in pairs(live) do
      t.get_inventory(defines.inventory.agricultural_tower_input).insert({ name = storage.seed[t.unit_number], count = 100 })
      t.get_inventory(defines.inventory.agricultural_tower_output).clear()
    end
  end
  for _, t in pairs(live) do t.energy = t.electric_buffer_size end
  if n == TICKS then
    local planted = {}
    for unit, list in pairs(storage.planted) do planted[tostring(unit)] = list end
    helpers.write_file("oracle-dump.json", helpers.table_to_json({ stage = 2, ticks = n, planted = planted }))
  end
end)
`;
}

interface Stage1 {
  placedOk: number;
  surfaceSeed: number;
  controls: Record<string, { frequency: number; size: number; richness: number }>;
  soil: Record<Fruit, [number, number][] | Record<string, never>>;
  cliffs: [number, number, string][] | Record<string, never>;
  stand: boolean[];
  towers: { canPlace: boolean; created: boolean; unit?: number }[];
}

interface Stage2 {
  ticks: number;
  planted: Record<string, [number, string, number, number][]> | [];
}

async function runGame(arm: Arm, picks: Pick[], stand: [number, number][], placed: PlacedCliff[]) {
  const dir = await mkdtemp(join(tmpdir(), "gleba-towers-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua(arm, picks, stand, placed));
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "gleba_towers_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
        },
        seed: arm.mapSeed,
        timeout_seconds: 900,
      }),
    );
    const work = join(dir, "work");
    let stdout = "";
    try {
      stdout = (
        await run(
          ORACLE,
          [
            "run",
            "--probe",
            probePath,
            "--work-dir",
            work,
            "--factorio",
            INSTALL.root,
            "--version",
            INSTALL.version,
          ],
          { maxBuffer: 256 * 1024 * 1024 },
        )
      ).stdout;
    } catch (e) {
      stdout = (e as { stdout?: string }).stdout ?? "";
    }
    const report = JSON.parse(stdout) as { ok?: boolean; provenance?: { buildLine?: string } };
    const buildLine = report.provenance?.buildLine ?? "";
    if (!buildLine.includes(`Version: ${INSTALL.version} `)) {
      throw new Error(`ran "${buildLine}", wanted ${INSTALL.version}: ${stdout.slice(0, 2000)}`);
    }
    if (!report.ok) throw new Error(`stage 1 failed: ${stdout.slice(0, 2000)}`);
    const dumpPath = join(work, "write", "script-output", "oracle-dump.json");
    const stage1 = JSON.parse(await readFile(dumpPath, "utf8")) as Stage1;
    await rm(dumpPath);
    await run(
      BIN,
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
      { maxBuffer: 256 * 1024 * 1024, timeout: 1_800_000 },
    );
    const stage2 = JSON.parse(await readFile(dumpPath, "utf8")) as Stage2;
    return { stage1, stage2, buildLine };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

/** Sorted tiles as runs along x: `[y, x0, x1]`, inclusive. */
function runs(tiles: [number, number][]): [number, number, number][] {
  const sorted = tiles
    .map(([x, y]) => [Math.floor(x), Math.floor(y)] as const)
    .sort((a, b) => a[1] - b[1] || a[0] - b[0]);
  const out: [number, number, number][] = [];
  for (const [x, y] of sorted) {
    const last = out[out.length - 1];
    if (last && last[0] === y && last[2] === x - 1) last[2] = x;
    else out.push([y, x, x]);
  }
  return out;
}

const list = <T>(v: T[] | Record<string, never>): T[] => (Array.isArray(v) ? v : []);

const engine = await instantiateEngine(
  await compileEngine(await readFile(join(REPO, "src", "noise", "wasm", "engine.wasm"))),
);

const arms = [];
let buildLine = "";
for (const arm of ARMS) {
  if (wanted && !wanted.includes(arm.name)) continue;
  const seed0 = surfaceSeedForPlanet("gleba", arm.mapSeed);
  const map = await scoreTowers({
    seed0,
    glebaControls: arm.glebaControls,
    radius: SIDE / 2,
    concurrency: 1,
    execute: (req) => {
      const px = renderThroughWasm(engine, {
        planet: "gleba",
        view: "towerScores",
        seed0: req.seed0,
        width: req.width,
        height: req.height,
        originX: req.originX,
        originY: req.originY,
        tilesPerPixel: 1,
        glebaControls: req.glebaControls,
      });
      return Promise.resolve({
        id: req.id,
        buffer: new Uint8ClampedArray(px).buffer,
        width: req.width,
        height: req.height,
      });
    },
  });
  const { picks, cliffs: placed } = arm.placeCliffs
    ? pickPlaced(map)
    : { picks: pickTowers(map), cliffs: [] };
  const stand = sample(STAND_SAMPLE);
  console.log(`${arm.name}: ${picks.length} towers, running the game`);
  const t0 = performance.now();
  const { stage1, stage2, buildLine: line } = await runGame(arm, picks, stand, placed);
  if (stage1.placedOk !== placed.length) {
    throw new Error(`${arm.name}: placed ${stage1.placedOk} of ${placed.length} cliffs`);
  }
  buildLine = line;
  console.log(`${arm.name}: game took ${Math.round(performance.now() - t0)} ms`);
  if (stage1.surfaceSeed !== seed0)
    throw new Error(`surface seed ${stage1.surfaceSeed}, wanted ${seed0}`);
  const planted = Array.isArray(stage2.planted) ? {} : stage2.planted;
  const towers = picks.map((p, i) => {
    const t = stage1.towers[i];
    if (!t) throw new Error(`no stage-1 record for tower ${i}`);
    // A tower the game did not build would read as one that planted nothing.
    if (!t.created) throw new Error(`${arm.name}: tower ${i} at (${p.x}, ${p.y}) was not created`);
    const log = t.unit === undefined ? [] : (planted[String(t.unit)] ?? []);
    const cells = new Set<string>();
    let last = 0;
    for (const [tick, name, px, py] of log) {
      const want = p.fruit === "yumako" ? "yumako-tree" : "jellystem";
      if (name !== want) throw new Error(`tower ${i} planted ${name}`);
      const ci = Math.round((px - (p.x + 0.5)) / CELL_TILES);
      const cj = Math.round((py - (p.y + 0.5)) / CELL_TILES);
      cells.add(`${ci},${cj}`);
      last = Math.max(last, tick);
    }
    // The 7 x 7 grid, rows first: 1 where the tower planted.
    let grid = "";
    for (let j = -TOWER_RADIUS_CELLS; j <= TOWER_RADIUS_CELLS; j++) {
      for (let k = -TOWER_RADIUS_CELLS; k <= TOWER_RADIUS_CELLS; k++)
        grid += cells.has(`${k},${j}`) ? "1" : "0";
    }
    return {
      x: p.x,
      y: p.y,
      fruit: p.fruit,
      kind: p.kind,
      canPlace: t.canPlace,
      created: t.created,
      plantings: log.length,
      lastPlantTick: last,
      planted: grid,
    };
  });
  arms.push({
    name: arm.name,
    mapSeed: arm.mapSeed,
    surfaceSeed: stage1.surfaceSeed,
    controls: arm.controls,
    placedCliffs: placed.length,
    readBack: Object.fromEntries(
      Object.entries(stage1.controls)
        .filter(([n]) => n.startsWith("gleba_"))
        .sort(([a], [b]) => (a < b ? -1 : 1)),
    ),
    window: { x0: X0, y0: X0, side: SIDE, ring: RING },
    ticks: stage2.ticks,
    soil: {
      yumako: runs(list(stage1.soil.yumako)),
      jellynut: runs(list(stage1.soil.jellynut)),
    },
    cliffs: list(stage1.cliffs)
      .map(([x, y, o]) => [x, y, o] as const)
      .sort((a, b) => a[1] - b[1] || a[0] - b[0]),
    stand: stand.map(([x, y], i) => [x, y, stage1.stand[i] ? 1 : 0]),
    towers,
  });
}

await writeFile(
  OUT,
  `${JSON.stringify(
    {
      about:
        "Real agricultural towers on real Gleba surfaces (#581), from scripts/probes/gleba-towers. " +
        "Per arm: every natural soil tile (runs [y, x0, x1]) and cliff ([x, y, orientation]) within `ring` tiles of the window; " +
        "can_place_entity (manual, plants under the box cleared) at a fixed sample of tiles ([x, y, 0/1], the tile is the tower's centre tile); " +
        "and the towers placed, each with the 7 x 7 grid of cells it planted in `ticks` ticks (rows first, 1 = planted, the middle is the tower's own).",
      factorio: INSTALL.version,
      buildLine,
      arms,
    },
    null,
    0,
  )}\n`,
);
console.log(`wrote ${OUT}`);
