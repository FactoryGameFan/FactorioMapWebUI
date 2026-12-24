/**
 * Which cube roots in `resource_autoplace_all_patches` does the game fold at
 * compile time, and what does the fold compute? (#261)
 *
 * Writes `test/fixtures/oracle-resource-controls.seed123456.json`. See the
 * README beside this file.
 */
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

import { PERCENT_STEPS } from "../../../src/model/controlScale.ts";

const run = promisify(execFile);
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const VERSION = process.env.FACTORIO_PROBE_VERSION ?? "2.1.28";
const ROOT = process.env.FACTORIO_PROBE_ROOT;
if (!ROOT) throw new Error("set FACTORIO_PROBE_ROOT to an unpacked Factorio folder");
const OUT = process.argv[2] ?? "test/fixtures/oracle-resource-controls.seed123456.json";
const SEED = 123456;

const f = Math.fround;
const THIRD = f(1 / 3);

/**
 * One moved slider pair per resource, so one map grades all six. Every value is
 * a notch the app offers. Frequency 6 and 3 give the starting set several spots
 * per region, most of them NOT cut by the hard target, which the default
 * controls never do.
 */
const step = (v: number): number => {
  const s = PERCENT_STEPS.find((p) => Math.abs(p.value - v) < 1e-3);
  if (!s) throw new Error(`${String(v)} is not a slider notch`);
  return s.value;
};
const CONTROLS: Record<string, { frequency: number; size: number; richness: number }> = {
  "iron-ore": { frequency: step(3), size: step(2), richness: 1 },
  "copper-ore": { frequency: step(6), size: step(1 / 2), richness: 1 },
  coal: { frequency: step(1 / 3), size: step(3), richness: 1 },
  stone: { frequency: step(2), size: step(6), richness: 1 },
  "crude-oil": { frequency: step(1.5), size: step(1 / 6), richness: 1 },
  "uranium-ore": { frequency: step(1 / 2), size: step(4), richness: 1 },
};

/**
 * Every constant the port takes a cube root of, over every pair of slider
 * notches: `starting_area_spot_quantity` for the solids, and the mean regular
 * spot quantity at the maximum distance for all six.
 */
function reachableQuantities(): number[] {
  const out = new Set<number>();
  // [base_density, spots per km2, mean spot size, has a starting set]
  const catalog: [number, number, number][] = [
    [10, 2.5, 1.125],
    [8, 2.5, 1.125],
    [4, 2.5, 1.125],
    [8.2, 1.8, 1],
    [0.9, 1.25, 3],
  ];
  for (const [density, spots, mean] of catalog)
    for (const { value: freq } of PERCENT_STEPS)
      for (const { value: size } of PERCENT_STEPS) {
        const amount = f(f(f(20000 * f(density)) * f(freq + 1)) * size);
        out.add(f(f(amount / 0.5) / freq));
        const base = f(f(1_000_000 / f(spots)) / freq);
        const at = f(f(f(f(density) * freq) * size) * 2);
        out.add(f(mean * f(base * at)));
      }
  return [...out].sort((a, b) => a - b);
}
const quantities = reachableQuantities();

const positions: { x: number; y: number }[] = [];
for (let y = -234; y <= 234; y += 12)
  for (let x = -234; x <= 234; x += 12) positions.push({ x: x + 0.5, y: y + 0.25 });
for (let y = -2400; y <= 2400; y += 240)
  for (let x = -2400; x <= 2400; x += 240) positions.push({ x: x + 0.5, y: y + 0.75 });

const FIELDS = Object.keys(CONTROLS).map((name) => `default-${name}-patches`);
const dataFinalFixes = `
for i, q in ipairs(helpers.json_to_table([==[${JSON.stringify(quantities)}]==])) do
  local c = string.format("%.17g", q)
  data:extend{
    { type = "noise-expression", name = "npf-folded-" .. i, expression = c .. " ^ (1/3)" },
    { type = "noise-expression", name = "npf-running-" .. i, expression = "(x + " .. c .. ") ^ (1/3)" },
  }
end
`;
const control = `
script.on_init(function()
  local s = game.surfaces["nauvis"]
  local ps = helpers.json_to_table([==[${JSON.stringify(positions)}]==])
  local names = helpers.json_to_table([==[${JSON.stringify(FIELDS)}]==])
  local fields = s.calculate_tile_properties(names, ps)
  for _, n in ipairs(names) do assert(fields[n] and #fields[n] == #ps, "no values for " .. n) end
  local props = {}
  for i = 1, ${String(quantities.length)} do
    props[#props + 1] = "npf-folded-" .. i
    props[#props + 1] = "npf-running-" .. i
  end
  local r = s.calculate_tile_properties(props, { { x = 0, y = 0 } })
  local folded, running = {}, {}
  for i = 1, ${String(quantities.length)} do
    folded[i] = r["npf-folded-" .. i][1]
    running[i] = r["npf-running-" .. i][1]
  end
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    seed = s.map_gen_settings.seed, controls = s.map_gen_settings.autoplace_controls,
    fields = fields, folded = folded, running = running,
  }))
  error("DUMPED-OK")
end)
`;

interface Dump {
  seed: number;
  controls: Record<string, { frequency: number; size: number }>;
  fields: Record<string, number[]>;
  folded: number[];
  running: number[];
}

async function capture(): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "npf-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, control);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "nauvis_patch_folding_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
          data_final_fixes_lua: dataFinalFixes,
        },
        seed: SEED,
        map_gen_settings: { autoplace_controls: CONTROLS },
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
    }
    const report = JSON.parse(stdout) as { provenance?: { buildLine?: string } };
    const buildLine = report.provenance?.buildLine ?? "";
    // Without this check a bad path silently runs another install with exit 0.
    if (!buildLine.includes(`Version: ${VERSION} `)) {
      throw new Error(`ran "${buildLine}", wanted ${VERSION}`);
    }
    const dumpPath = join(workDir, "write", "script-output", "oracle-dump.json");
    return { dump: JSON.parse(await readFile(dumpPath, "utf8")) as Dump, buildLine };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const { dump, buildLine } = await capture();
if (dump.seed !== SEED) throw new Error(`surface seed ${String(dump.seed)}`);
for (const [name, want] of Object.entries(CONTROLS)) {
  const got = dump.controls[name];
  if (got?.frequency !== want.frequency || got.size !== want.size) {
    throw new Error(`${name} controls came back ${JSON.stringify(got)}`);
  }
}

const third = 1 / 3;
const count = (values: number[], form: (q: number) => number): number =>
  values.filter((v, i) => v === f(form(quantities[i] ?? NaN))).length;
console.log(
  `${buildLine}\n${String(quantities.length)} quantities, exact in the game's folded form:`,
);
console.log(`  q ^ f32(1/3)  ${String(count(dump.folded, (q) => q ** THIRD))}`);
console.log(`  q ^ f64(1/3)  ${String(count(dump.folded, (q) => q ** third))}`);
console.log(`  cbrt(q)       ${String(count(dump.folded, Math.cbrt))}`);
console.log(
  `  the running form agrees with the folded one at ${String(dump.folded.filter((v, i) => v === dump.running[i]).length)}`,
);

const fixture = {
  _comment:
    `Ground truth from Factorio ${VERSION}. 'cases' holds the game's own default-<resource>-patches ` +
    "expressions on a Nauvis surface with every resource's sliders moved, so the patch sets are " +
    "partitioned as on a real map. 'cubeRoots' holds q ^ (1/3) for every constant quantity the slider " +
    "notches reach: 'folded' written as a constant, 'running' as (x + q) ^ (1/3) at x = 0. " +
    "Regenerate: scripts/probes/nauvis-patch-folding/capture.ts",
  seed0: SEED,
  positions,
  cases: Object.entries(CONTROLS).map(([resource, { frequency, size }]) => ({
    resource,
    frequency,
    size,
    values: dump.fields[`default-${resource}-patches`],
  })),
  cubeRoots: { q: quantities, folded: dump.folded, running: dump.running },
};
await writeFile(OUT, `${JSON.stringify(fixture)}\n`);
console.log(`wrote ${OUT}`);
