/**
 * Fulgora's fields at every notch of the islands frequency slider (#535).
 *
 * Writes `test/fixtures/oracle-fulgora-island-sliders.seed123456.json`. See the
 * README beside this file.
 */
import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

import { PERCENT_STEPS } from "../../../src/model/controlScale.ts";

const run = promisify(execFile);
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
/** The version the committed fixture and its provenance entry name. */
const FIXTURE_VERSION = "2.1.28";
const VERSION = process.env.FACTORIO_PROBE_VERSION ?? FIXTURE_VERSION;
const ROOT = process.env.FACTORIO_PROBE_ROOT;
if (!ROOT) throw new Error("set FACTORIO_PROBE_ROOT to an unpacked Factorio folder");
const FIXTURE = "test/fixtures/oracle-fulgora-island-sliders.seed123456.json";
const OUT = process.argv[2] ?? FIXTURE;
// Only the fixtures' own version may replace a file. This also covers a link to one.
if (VERSION !== FIXTURE_VERSION && existsSync(OUT)) {
  throw new Error(`${OUT} exists, and only a ${FIXTURE_VERSION} capture may replace a file`);
}
const SEED = 123456;

/**
 * A frequency no notch reaches but an imported exchange string can. Its grid
 * makes an f64 `* 0.07`, `/ 1.8` and `/ 7.5` all come out wrong at once; no
 * notch can show the first.
 */
const OFF_NOTCH = 2.76;

/** Every frequency notch, then the one above. The size slider stays at 1. */
const FREQUENCIES = [...PERCENT_STEPS.map(({ value }) => value), OFF_NOTCH].map(Math.fround);

/** A 20 x 20 lattice out to about 1,900 tiles, on the game's 1/256 grid. */
const positions: { x: number; y: number }[] = [];
for (let i = 0; i < 20; i++)
  for (let j = 0; j < 20; j++)
    positions.push({ x: -1900 + i * 197 + (i % 4) / 4, y: -1700 + j * 181 + (j % 8) / 8 });

const FIELDS = [
  "fulgora_grid",
  "fulgora_wobble_influence",
  "fulgora_wobble_mask",
  "fulgora_wobble_x",
  "fulgora_wobble_y",
  "fulgora_ox",
  "fulgora_oy",
  "fulgora_wx",
  "fulgora_wy",
  "fulgora_starting_cone",
  "fulgora_starting_vault_cone",
  "fulgora_basis",
];

const control = `
script.on_init(function()
  local ps = helpers.json_to_table([==[${JSON.stringify(positions)}]==])
  local frequencies = helpers.json_to_table([==[${JSON.stringify(FREQUENCIES)}]==])
  local fields = helpers.json_to_table([==[${JSON.stringify(FIELDS)}]==])
  local out = {}
  for i, f in ipairs(frequencies) do
    local s = game.create_surface("fis-" .. i, {
      seed = ${String(SEED)},
      autoplace_controls = { fulgora_islands = { frequency = f, size = 1, richness = 1 } },
    })
    local got = s.calculate_tile_properties(fields, ps)
    for _, n in ipairs(fields) do assert(got[n] and #got[n] == #ps, "no values for " .. n) end
    out[i] = {
      seed = s.map_gen_settings.seed,
      control = s.map_gen_settings.autoplace_controls["fulgora_islands"],
      fields = got,
    }
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json(out))
  error("DUMPED-OK")
end)
`;

interface CaseDump {
  seed: number;
  control: { frequency: number; size: number };
  fields: Record<string, number[]>;
}

async function capture(): Promise<{ dump: CaseDump[]; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "fis-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, control);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "fulgora_island_sliders_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
        },
        seed: 1,
        timeout_seconds: 300,
      }),
    );
    const workDir = join(dir, "work");
    let stdout = "";
    try {
      const args = ["run", "--probe", probePath, "--work-dir", workDir];
      stdout = (
        await run(ORACLE, [...args, "--factorio", ROOT ?? "", "--version", VERSION], {
          maxBuffer: 64 * 1024 * 1024,
        })
      ).stdout;
    } catch (e) {
      // `error("DUMPED-OK")` exits non-zero on success; the report is on stdout.
      stdout = (e as { stdout?: string }).stdout ?? "";
      if (!stdout) throw e;
    }
    const report = JSON.parse(stdout) as { provenance?: { buildLine?: string } };
    const buildLine = report.provenance?.buildLine ?? "";
    // Without this check a bad path silently runs another install with exit 0.
    if (!buildLine.includes(`Version: ${VERSION} `)) {
      throw new Error(`ran "${buildLine}", wanted ${VERSION}`);
    }
    const dumpPath = join(workDir, "write", "script-output", "oracle-dump.json");
    return { dump: JSON.parse(await readFile(dumpPath, "utf8")) as CaseDump[], buildLine };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const { dump, buildLine } = await capture();
if (dump.length !== FREQUENCIES.length) throw new Error(`${String(dump.length)} cases came back`);
const cases = FREQUENCIES.map((frequency, i) => {
  const got = dump[i];
  if (got?.seed !== SEED || got.control.frequency !== frequency || got.control.size !== 1)
    throw new Error(`case ${String(i)} came back as ${JSON.stringify(got?.control)}`);
  // The grid is one number per map, so the fixture holds it once.
  const { fulgora_grid: grids = [], ...fields } = got.fields;
  if (new Set(grids).size !== 1) throw new Error(`fulgora_grid varies in case ${String(i)}`);
  return { frequency, grid: grids[0], fields };
});

const fixture = {
  _comment:
    `Ground truth from Factorio ${VERSION}. Fulgora's shared layer and fulgora_basis at every notch of ` +
    "control:fulgora_islands:frequency and at 2.76, on surfaces made with seed 123456. " +
    "Regenerate: scripts/probes/fulgora-island-sliders/capture.ts",
  seed0: SEED,
  positions,
  cases,
};
await writeFile(OUT, `${JSON.stringify(fixture)}\n`, {
  flag: VERSION === FIXTURE_VERSION ? "w" : "wx",
});
console.log(`${buildLine}\nwrote ${OUT}`);
