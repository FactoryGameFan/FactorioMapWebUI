/**
 * What is the game's `water_level`, `10 * log2(control:water:size)`, to the last
 * bit? (#535)
 *
 * Writes `test/fixtures/oracle-water-level.json`. See the README beside
 * this file.
 */
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";

import { PERCENT_STEPS } from "../../../src/model/controlScale.ts";

const run = promisify(execFile);
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const VERSION = process.env.FACTORIO_PROBE_VERSION ?? "2.1.28";
const ROOT = process.env.FACTORIO_PROBE_ROOT;
if (!ROOT) throw new Error("set FACTORIO_PROBE_ROOT to an unpacked Factorio folder");
const COMMITTED = "test/fixtures/oracle-water-level.json";
const OUT = process.argv[2] ?? COMMITTED;
if (resolve(OUT) === resolve(COMMITTED) && VERSION !== "2.1.28") {
  throw new Error("the committed fixture is a 2.1.28 capture; give another output path");
}

/** Every slider notch, then 52 sizes a string or a preset file can carry. */
const sizes = [
  ...PERCENT_STEPS.map((s) => s.value),
  ...Array.from({ length: 52 }, (_, i) => Math.fround(0.1 * 1.1 ** i)),
];

const control = `
script.on_init(function()
  local out = {}
  for i, size in ipairs(helpers.json_to_table([==[${JSON.stringify(sizes)}]==])) do
    local m = game.surfaces["nauvis"].map_gen_settings
    m.autoplace_controls["water"] = { frequency = 1, size = size, richness = 1 }
    local s = game.create_surface("water-" .. i, m)
    -- Unknown names are dropped without an error, so check it came back.
    local got = s.calculate_tile_properties({ "water_level" }, { { 0, 0 } })["water_level"]
    assert(got and #got == 1, "no water_level")
    out[i] = {
      string.format("%.9g", s.map_gen_settings.autoplace_controls["water"].size),
      string.format("%.9g", got[1]),
    }
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json(out))
  error("DUMPED-OK")
end)
`;

async function capture(): Promise<{ dump: string[][]; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "wl-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, control);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "water_level_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
        },
        seed: 123456,
        timeout_seconds: 300,
      }),
    );
    const workDir = join(dir, "work");
    let stdout = "";
    let oracleError: unknown;
    try {
      const args = ["run", "--probe", probePath, "--work-dir", workDir];
      stdout = (await run(ORACLE, [...args, "--factorio", ROOT ?? "", "--version", VERSION]))
        .stdout;
    } catch (e) {
      // `error("DUMPED-OK")` exits non-zero on success; the report is on stdout.
      oracleError = e;
      stdout = (e as { stdout?: string }).stdout ?? "";
    }
    let report: { provenance?: { buildLine?: string } } = {};
    try {
      report = JSON.parse(stdout) as typeof report;
    } catch {
      // The buildLine check below names the failure.
    }
    const buildLine = report.provenance?.buildLine ?? "";
    // Without this check a bad path silently runs another install with exit 0.
    if (!buildLine.includes(`Version: ${VERSION} `)) {
      throw new Error(`ran "${buildLine}", wanted ${VERSION}`, { cause: oracleError });
    }
    try {
      const path = join(workDir, "write", "script-output", "oracle-dump.json");
      return { dump: JSON.parse(await readFile(path, "utf8")) as string[][], buildLine };
    } catch (e) {
      throw new Error(`no dump:\n${stdout.slice(-2000)}`, { cause: oracleError ?? e });
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const { dump, buildLine } = await capture();
// %.9g names one f32, so the numbers read back exactly.
dump.forEach(([size], i) => {
  if (Math.fround(Number(size)) !== sizes[i]) throw new Error(`size ${String(sizes[i])}: ${size}`);
});
const fixture = {
  _comment:
    `Ground truth from Factorio ${VERSION}: the game's water_level at each water size. The first ` +
    "12 sizes are the slider's notches. Regenerate: scripts/probes/water-level/capture.ts",
  size: sizes,
  waterLevel: dump.map(([, level]) => Math.fround(Number(level))),
};
await writeFile(OUT, `${JSON.stringify(fixture)}\n`);
console.log(`${buildLine}\nwrote ${OUT}`);
