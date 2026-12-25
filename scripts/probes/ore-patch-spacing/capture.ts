/**
 * Does the game keep a candidate ore patch that is exactly 32 * sqrt(2) tiles
 * from another? (#535)
 *
 * Writes `test/fixtures/oracle-ore-patch-spacing.json`. See the README beside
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
const COMMITTED = "test/fixtures/oracle-ore-patch-spacing.json";
const OUT = process.argv[2] ?? COMMITTED;
if (resolve(OUT) === resolve(COMMITTED) && VERSION !== "2.1.28") {
  throw new Error("the committed fixture is a 2.1.28 capture; give another output path");
}

const notch = (percent: number): number => {
  const s = PERCENT_STEPS.find((p) => p.percent === percent);
  if (!s) throw new Error(`${String(percent)}% is not a notch`);
  return s.value;
};

/**
 * Maps where a squared spacing in f32 and one in f64 keep different patches.
 * `x`, `y` is a patch only one of them has: `kept` by f32, or not. Found by
 * running the port both ways; the README has the counts.
 */
const cases = [
  { resource: "iron-ore", seed: 1358, frequency: 1, size: 1, x: -650, y: 1173, kept: true },
  { resource: "copper-ore", seed: 1402, frequency: 1, size: 1, x: -441, y: 5, kept: true },
  { resource: "copper-ore", seed: 1202, frequency: 1, size: 1, x: -1127, y: 247, kept: false },
  { resource: "stone", seed: 2024, frequency: 1, size: 1, x: -528, y: -462, kept: false },
  { resource: "iron-ore", seed: 1402, frequency: 2, size: 2, x: 374, y: 149, kept: true },
  { resource: "coal", seed: 1402, frequency: 2, size: 2, x: 495, y: -405, kept: false },
  { resource: "iron-ore", seed: 1034, percent: [600, 33], x: -359, y: -791, kept: true },
  { resource: "uranium-ore", seed: 1202, percent: [600, 33], x: -1046, y: -411, kept: false },
].map(({ percent, ...c }) => ({
  ...c,
  frequency: percent ? notch(percent[0]) : (c.frequency ?? 1),
  size: percent ? notch(percent[1]) : (c.size ?? 1),
}));

/** A 13 x 13 grid of tiles, 3 apart, centred on the patch. */
const around = (c: { x: number; y: number }): { x: number; y: number }[] =>
  Array.from({ length: 169 }, (_, i) => ({
    x: c.x + ((i % 13) - 6) * 3,
    y: c.y + (Math.floor(i / 13) - 6) * 3,
  }));

const control = `
script.on_init(function()
  local out = {}
  for i, c in ipairs(helpers.json_to_table([==[${JSON.stringify(cases.map((c) => ({ ...c, positions: around(c) })))}]==])) do
    local m = game.surfaces["nauvis"].map_gen_settings
    m.seed = c.seed
    m.autoplace_controls[c.resource] = { frequency = c.frequency, size = c.size, richness = 1 }
    local s = game.create_surface("spacing-" .. i, m)
    assert(s.map_gen_settings.seed == c.seed, "surface seed")
    local field = "default-" .. c.resource .. "-patches"
    -- Unknown names are dropped without an error, so check it came back.
    local got = s.calculate_tile_properties({ field }, c.positions)[field]
    assert(got and #got == #c.positions, "no values for " .. field)
    out[i] = {}
    for k, v in ipairs(got) do out[i][k] = string.format("%.9g", v) end
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json(out))
  error("DUMPED-OK")
end)
`;

async function capture(): Promise<{ dump: string[][]; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "ops-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, control);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "ore_patch_spacing_probe",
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

const f32 = new Float32Array(1);
const u32 = new Uint32Array(f32.buffer);
const bits = (text: string): string => {
  f32[0] = Number(text);
  if (Number.isNaN(f32[0])) throw new Error(`cannot read "${text}"`);
  return u32[0].toString(16).padStart(8, "0");
};

const { dump, buildLine } = await capture();
const fixture = {
  _comment:
    `Ground truth from Factorio ${VERSION}. 'bits' is the game's default-<resource>-patches as the hex of ` +
    "its f32, on a 13 x 13 grid of tiles 3 apart centred on (x, y). (x, y) is a patch whose existence " +
    "depends on whether the squared candidate spacing is an f32 or an f64: 'kept' if the f32 one has it. " +
    "Regenerate: scripts/probes/ore-patch-spacing/capture.ts",
  cases: cases.map((c, i) => ({ ...c, bits: dump[i].map(bits) })),
};
await writeFile(OUT, `${JSON.stringify(fixture)}\n`);
console.log(`${buildLine}\nwrote ${OUT}`);
