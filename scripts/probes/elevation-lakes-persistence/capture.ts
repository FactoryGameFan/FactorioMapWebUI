/**
 * Does the game agree with the old or the new persistence noise inside
 * `elevation_lakes` and `elevation_island`? (#254)
 *
 * The two forms of `amplitude_corrected_multioctave_noise` agree at all 26
 * positions of both older elevation fixtures, so those cannot choose between
 * them. The positions here were picked by evaluating our own tree both ways
 * over three grids around spawn and keeping points where the two answers
 * differ: 256 for lakes and 256 for island. The game's value is then the
 * judge, and either form (or neither) can win.
 *
 * It also captures the four `checksum_nauvis` (tier 2) windows whose frozen
 * `elevationLakes` or `elevationIsland` folds moved with the change. The fold
 * sweeps positions that are not on the game's 1/256 grid, so each position is
 * rounded to that grid here and both sides read the same point.
 *
 * Usage:
 *
 *   node --experimental-strip-types \
 *     scripts/probes/elevation-lakes-persistence/capture.ts [positions.json]
 *
 * Without an argument it re-reads the positions from the committed fixture.
 * `FACTORIO_2_1_25` points at another install.
 */
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const INSTALL = {
  root: process.env.FACTORIO_2_1_25 ?? "/home/eric/factorio-headless/2.1.25/factorio",
  version: "2.1.25",
};
const FIXTURE = join(
  import.meta.dirname,
  "../../../test/fixtures/oracle-elevation-lakes-persistence.seed123456.json",
);
const SEED = 123456;
const PROPS = ["elevation_lakes", "elevation_island"];

/** The tier 2 windows, as `test/wasmNauvisParity.spec.ts` writes them. */
const WINDOWS = [
  { label: "far field", x0: 4801.3, y0: -3902.7, step: 11.9, startingPoints: [{ x: 0, y: 0 }] },
  {
    label: "wide north-west",
    x0: -1798.7,
    y0: 2201.3,
    step: 63.7,
    startingPoints: [{ x: 0, y: 0 }],
  },
  { label: "wide south", x0: 301.3, y0: -2498.7, step: 91.3, startingPoints: [{ x: 0, y: 0 }] },
  {
    label: "moved spawn",
    x0: 301.7,
    y0: -173.3,
    step: 6.7,
    startingPoints: [
      { x: 512, y: -256 },
      { x: -300.5, y: 96.25 },
    ],
  },
];
const WINDOW_SIDE = 22;
const snap = (v: number): number => Math.round(v * 256) / 256;

interface Position {
  x: number;
  y: number;
}
interface Dump {
  seed: number;
  values: Record<string, number[]>;
  windows: Record<string, number[]>[];
}

const source = process.argv[2];
const parsed = JSON.parse(await readFile(source ?? FIXTURE, "utf8")) as
  | Position[]
  | { positions: Position[] };
const positions = Array.isArray(parsed) ? parsed : parsed.positions;

const windows = WINDOWS.map((w) => ({
  label: w.label,
  startingPoints: w.startingPoints,
  positions: Array.from({ length: WINDOW_SIDE * WINDOW_SIDE }, (_, i) => ({
    x: snap(w.x0 + (i % WINDOW_SIDE) * w.step),
    y: snap(w.y0 + Math.floor(i / WINDOW_SIDE) * w.step),
  })),
}));

const control = `
local PROPS = helpers.json_to_table([==[${JSON.stringify(PROPS)}]==])
local POSITIONS = helpers.json_to_table([==[${JSON.stringify(positions)}]==])
local WINDOWS = helpers.json_to_table([==[${JSON.stringify(windows)}]==])
local function read(s, positions)
  local r = s.calculate_tile_properties(PROPS, positions)
  for _, n in ipairs(PROPS) do assert(r[n] and #r[n] == #positions, "no values for " .. n) end
  return r
end
script.on_init(function()
  local s = game.create_surface("lakes-persistence", game.surfaces["nauvis"].map_gen_settings)
  local values = read(s, POSITIONS)
  local out = {}
  for i, w in ipairs(WINDOWS) do
    local mgs = s.map_gen_settings
    mgs.starting_points = w.startingPoints
    local ws = game.create_surface("lakes-window-" .. i, mgs)
    assert(#ws.map_gen_settings.starting_points == #w.startingPoints, "starting points")
    out[i] = read(ws, w.positions)
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json({ seed = s.map_gen_settings.seed, values = values, windows = out }))
  error("DUMPED-OK")
end)
`;

const dir = await mkdtemp(join(tmpdir(), "lakes-persistence-"));
try {
  const controlPath = join(dir, "control.lua");
  await writeFile(controlPath, control);
  const probePath = join(dir, "probe.json");
  await writeFile(
    probePath,
    JSON.stringify({
      mode: "create",
      mod: {
        name: "lakes_persistence_probe",
        version: "0.0.1",
        dependencies: ["base"],
        control_lua_file: controlPath,
      },
      seed: SEED,
      timeout_seconds: 300,
    }),
  );
  const workDir = join(dir, "work");
  const { stdout } = await run(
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
    { maxBuffer: 64 * 1024 * 1024 },
  );
  const dump = JSON.parse(
    await readFile(join(workDir, "write", "script-output", "oracle-dump.json"), "utf8"),
  ) as Dump;
  if (dump.seed !== SEED) throw new Error(`surface seed ${String(dump.seed)}`);
  console.log(stdout);
  await writeFile(
    FIXTURE,
    `${JSON.stringify(
      {
        _comment: `Ground truth from Factorio ${INSTALL.version} headless. elevation_lakes and elevation_island where the two forms of the persistence noise differ (#254). Regenerate: node --experimental-strip-types scripts/probes/elevation-lakes-persistence/capture.ts`,
        seed0: SEED,
        positions,
        elevationLakes: dump.values.elevation_lakes,
        elevationIsland: dump.values.elevation_island,
        windows: windows.map((w, i) => ({
          ...w,
          elevationLakes: dump.windows[i]?.elevation_lakes,
          elevationIsland: dump.windows[i]?.elevation_island,
        })),
      },
      null,
      2,
    )}\n`,
  );
} finally {
  await rm(dir, { recursive: true, force: true });
}
