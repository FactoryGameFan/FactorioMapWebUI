/**
 * Which Vulcanus tiles refuse a cliff, a rock and a geyser, as the game's own
 * prototypes say it (#369).
 *
 *   FMW_FACTORIO=/path/to/factorio FMW_VERSION=2.1.28 \
 *     node --experimental-strip-types scripts/probes/vulcanus-tile-gates/capture.ts
 *
 * Run from the repository root. `FMW_FACTORIO` is the folder that holds `bin/`.
 * It starts Factorio once, through `factorio-oracle`, generates no chunk, and
 * takes a few seconds. `FMW_OUT` writes somewhere other than the fixture.
 *
 * Everything is read at RUNTIME, after every data stage has finished, so a
 * default collision mask (the geyser and the cliff declare none) comes back
 * filled in. The tile and entity lists are the planet's own autoplace settings,
 * so a tile or a rock the game adds shows up without an edit here.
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
const INSTALL = process.env.FMW_FACTORIO;
const VERSION = process.env.FMW_VERSION;
if (INSTALL === undefined || VERSION === undefined) {
  throw new Error("set FMW_FACTORIO to an install and FMW_VERSION to its version");
}
const OUT =
  process.env.FMW_OUT ?? join(REPO, "test", "fixtures", "oracle-vulcanus-tile-gates.json");

const CONTROL_LUA = `
local function layers(mask)
  local out = {}
  for name in pairs(mask.layers) do out[#out + 1] = name end
  table.sort(out)
  return out
end

script.on_init(function()
  local mgs = game.planets["vulcanus"].prototype.map_gen_settings
  local tiles = {}
  for name in pairs(mgs.autoplace_settings.tile.settings) do
    tiles[name] = layers(prototypes.tile[name].collision_mask)
  end
  local entities = {}
  local function add(name)
    local p = prototypes.entity[name]
    local restriction = nil
    local a = p.autoplace_specification
    if a and a.tile_restriction then
      restriction = {}
      for _, r in pairs(a.tile_restriction) do
        -- A pair is a transition between two tiles. None of ours has one, and
        -- a reader that took it for a single tile would be wrong.
        if type(r) ~= "table" or not r.first or r.second then error("tile pair on " .. name) end
        restriction[#restriction + 1] = r.first
      end
      table.sort(restriction)
    end
    entities[name] = {
      type = p.type,
      collisionLayers = layers(p.collision_mask),
      tileRestriction = restriction,
    }
  end
  for name in pairs(mgs.autoplace_settings.entity.settings) do add(name) end
  add(mgs.cliff_settings.name)
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    cliff = mgs.cliff_settings.name, tiles = tiles, entities = entities,
  }))
  error("DUMPED-OK")
end)
`;

interface Entity {
  type: string;
  collisionLayers: string[];
  tileRestriction?: string[];
}
interface Dump {
  cliff: string;
  tiles: Record<string, string[]>;
  entities: Record<string, Entity>;
}

const byName = <T>(o: Record<string, T>): Record<string, T> =>
  Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : 1)));

const dir = await mkdtemp(join(tmpdir(), "vulcanus-tile-gates-"));
try {
  const controlPath = join(dir, "control.lua");
  await writeFile(controlPath, CONTROL_LUA);
  const probePath = join(dir, "probe.json");
  await writeFile(
    probePath,
    JSON.stringify({
      mode: "create",
      mod: {
        name: "vulcanus_tile_gates_probe",
        version: "0.0.1",
        dependencies: ["base", "space-age"],
        control_lua_file: controlPath,
      },
      seed: 123456,
      timeout_seconds: 300,
    }),
  );
  const workDir = join(dir, "work");
  const args = ["run", "--probe", probePath, "--work-dir", workDir];
  args.push("--factorio", INSTALL, "--version", VERSION);
  let oracleError: unknown;
  let stdout = "";
  try {
    stdout = (await run(ORACLE, args, { maxBuffer: 64 * 1024 * 1024 })).stdout;
  } catch (e) {
    // A successful run ends in error("DUMPED-OK"), so it lands here too.
    oracleError = e;
    stdout = (e as { stdout?: string }).stdout ?? "";
  }
  let buildLine = "";
  try {
    const report = JSON.parse(stdout) as { provenance?: { buildLine?: string } };
    buildLine = report.provenance?.buildLine ?? "";
  } catch {
    // Left empty; the check below names the failure.
  }
  // A bad --factorio path silently runs another install with exit 0.
  if (!buildLine.includes(`Version: ${VERSION} `)) {
    throw new Error(`ran "${buildLine}", wanted ${VERSION}`, { cause: oracleError });
  }
  const dumpPath = join(workDir, "write", "script-output", "oracle-dump.json");
  const text = await readFile(dumpPath, "utf8").catch((e: unknown) => {
    throw new Error(`no dump at ${dumpPath}`, { cause: oracleError ?? e });
  });
  const dump = JSON.parse(text) as Dump;
  const fixture = {
    about:
      "What decides which Vulcanus tiles refuse a cliff, a rock and a geyser, read from the prototypes at runtime. tiles: every tile in the planet's autoplace settings and the layers of its collision mask. entities: the same for every autoplaced entity plus the planet's cliff, with the tiles its autoplace is restricted to (no key = no restriction). An entity cannot stand on a tile it shares a layer with, or one its restriction leaves out. Written by scripts/probes/vulcanus-tile-gates/capture.ts (#369).",
    buildLine,
    cliff: dump.cliff,
    tiles: byName(dump.tiles),
    entities: byName(dump.entities),
  };
  await writeFile(OUT, `${JSON.stringify(fixture, null, 1)}\n`);
  console.log(`wrote ${OUT}: ${buildLine}`);
} finally {
  await rm(dir, { recursive: true, force: true });
}
