/**
 * What do the game's `^`, `%` and `clamp` return at their edges, and which
 * power does it use for the cliff cutoff and the enemy spot density? (#532)
 *
 * Writes `test/fixtures/oracle-noise-op-edges.json`. See the README beside this
 * file.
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
const COMMITTED = "test/fixtures/oracle-noise-op-edges.json";
const OUT = process.argv[2] ?? COMMITTED;
if (resolve(OUT) === resolve(COMMITTED) && VERSION !== "2.1.28") {
  throw new Error("the committed fixture is a 2.1.28 capture; give another output path");
}
const SEED = 123456;

// ---------------------------------------------------------------------------
// The operators. `x` is the value and `y` the second operand, so nothing here
// is a constant the compiler could fold, except where the row says so.
// ---------------------------------------------------------------------------

/** NaN and -0 as run-time values. A literal `-0` is read as +0. */
const NAN = "((x - x) / (x - x))";
const NEG_ZERO = "((x - x) / -abs(y))";

const OPS: readonly string[] = [
  // A constant whole exponent, of either sign.
  "x ^ (-3)",
  "x ^ (-2)",
  "x ^ (-1)",
  "x ^ 0",
  "x ^ 3",
  "x ^ 4",
  // A constant exponent that is not whole. 0.5 becomes an exact sqrt.
  "x ^ (-1.5)",
  "x ^ (-0.5)",
  "x ^ (1/3)",
  "x ^ 0.5",
  "x ^ 1.5",
  "x ^ 2.5",
  `${NEG_ZERO} ^ (1/3)`,
  `${NEG_ZERO} ^ (-3)`,
  `${NEG_ZERO} ^ 3`,
  `${NAN} ^ (1/3)`,
  `${NAN} ^ 2`,
  // `%`, with a dividend and a divisor of either sign.
  "x % 1",
  "(x * 8) % 1",
  "x % y",
  "x % 0.1",
  `${NEG_ZERO} % 3`,
  // The two dividends of `place_every_n`, at the spacings the port draws.
  "((x + 1) + (y + 1) * 0.93819) / 1.41983 % 15",
  "((x + 1) / 4.1875839 - (y + 1)) * 0.913853883 % 15",
  "(x + y * 0.93819) / 1.41983 % 21",
  "(x / 4.1875839 - y) * 0.913853883 % 21",
  "clamp(x, 0, 1)",
  "clamp(x, 1, -1)",
  `clamp(${NAN}, 0, 1)`,
  `clamp(${NAN}, -2, 3)`,
  `clamp(${NEG_ZERO}, 0, 1)`,
  `clamp(${NEG_ZERO}, -1, 0)`,
  `clamp(${NEG_ZERO}, -1, 1)`,
];

const XS = [
  -1000.75,
  -300.5,
  -47.25,
  -21,
  -15,
  -8,
  -3,
  -2.5,
  -1.75,
  -1,
  -0.75,
  -0.125,
  -1 / 256,
  0,
  1 / 256,
  0.125,
  0.5,
  0.75,
  1,
  1.75,
  2.5,
  3,
  8,
  21,
  47.25,
  300.5,
  1000.75,
];
const YS = [-37.5, -3, -1.5, -1, -0.5, 0.5, 1, 1.5, 3, 7.25, 37.5];
const opPositions = XS.flatMap((x) => YS.map((y) => ({ x, y })));

// ---------------------------------------------------------------------------
// The cliff cutoff, exactly as `cliffiness_nauvis` writes it.
// ---------------------------------------------------------------------------

const cutoffOf = (richness: string): string =>
  `2 * (0.5 - 0.5 * slider_to_linear(${richness}, -1, 1)) ^ 1.5`;
/**
 * Every notch and every 64th up to 6. Past 6 the gap is negative and its power
 * is NaN, and the game CRASHES on a named expression that folds to NaN. The
 * map with richness 12 below reads the same NaN without a crash.
 */
const richnesses = [
  ...new Set([
    ...PERCENT_STEPS.map((s) => s.value),
    ...Array.from({ length: 384 }, (_, i) => (i + 1) / 64),
  ]),
].sort((a, b) => a - b);
/** Real maps, to show that `cliff_richness` is folded like the literal. */
const cliffMaps = [
  ...PERCENT_STEPS.map((s) => ({ richness: 1, continuity: s.value })),
  { richness: 2, continuity: PERCENT_STEPS[11].value },
  { richness: 0, continuity: 1 },
];

/**
 * Maps where the game's cutoff and the port's old f64 one put a corner of the
 * cliff grid on opposite sides, all at cliff continuity 50%. Found by running
 * the port both ways over 1.2 billion corners; the README has the counts.
 */
const cliffDeciding = [
  { seed: 123578, continuity: 0.5, x: 1088, y: -172 },
  { seed: 123638, continuity: 0.5, x: 748, y: 656 },
  { seed: 123665, continuity: 0.5, x: -732, y: 1548 },
];
/** A 9 x 9 patch of the cliff grid, centred on the corner. */
const corners = (c: { x: number; y: number }): { x: number; y: number }[] =>
  Array.from({ length: 81 }, (_, i) => ({
    x: c.x + ((i % 9) - 4) * 4,
    y: c.y + (Math.floor(i / 9) - 4) * 4,
  }));

// ---------------------------------------------------------------------------
// The enemy spot density, and the maps where its last bits decide a base.
// ---------------------------------------------------------------------------

/** Every size notch, each with a different frequency notch. */
const enemySliders = PERCENT_STEPS.map((s, i) => ({
  frequency: PERCENT_STEPS[(i * 5 + 2) % 12].value,
  size: s.value,
}));
const enemyPositions = Array.from({ length: 200 }, (_, i) => ({
  x: ((i * 7919) % 5200) - 2600,
  y: ((i * 104729) % 3000) - 1500,
}));
const notch = (percent: number): number => {
  const s = PERCENT_STEPS.find((p) => p.percent === percent);
  if (!s) throw new Error(`${String(percent)}% is not a notch`);
  return s.value;
};
/**
 * Maps where a density in f64 and one in f32 steps keep a different number of
 * spots in one region. `x`, `y` is the spot in question. Found by running the
 * port both ways over 96.8 million regions; the README has the counts.
 */
const deciding = [
  { seed: 104962, frequency: 1, size: 1, x: -827, y: -1031 },
  { seed: 177704, frequency: 1, size: 1, x: 1827, y: -584 },
  { seed: 373648, frequency: 1, size: 1, x: -1336, y: -1053 },
  { seed: 379876, frequency: 1, size: 1, x: -1770, y: 1418 },
  { seed: 13700, frequency: notch(200), size: notch(200), x: -804, y: -1232 },
  { seed: 170840, frequency: notch(200), size: notch(200), x: 1117, y: 232 },
  { seed: 18890, frequency: notch(600), size: notch(33), x: -848, y: 952 },
  { seed: 20748, frequency: notch(600), size: notch(33), x: -1244, y: -1928 },
];
/** A 13 x 13 grid of tiles, 3 apart, centred on the spot. */
const around = (c: { x: number; y: number }): { x: number; y: number }[] =>
  Array.from({ length: 169 }, (_, i) => ({
    x: c.x + ((i % 13) - 6) * 3,
    y: c.y + (Math.floor(i / 13) - 6) * 3,
  }));

/** Four distances on a default map: the start, two between, and the cap. */
const scalarDistances = [0, 325, 1000, 2400];

const QUANTITY = "pi/90 * max(0, enemy_base_radius) ^ 3";
const DENSITY = `(${QUANTITY}) * max(0, enemy_base_frequency)`;

const dataFinalFixes = `
local function add(name, expression)
  data:extend{ { type = "noise-expression", name = name, expression = expression } }
end
for i, e in ipairs(helpers.json_to_table([==[${JSON.stringify(OPS)}]==])) do add("noe-op-" .. i, e) end
for i, r in ipairs(helpers.json_to_table([==[${JSON.stringify(richnesses.map((r) => cutoffOf(String(r))))}]==])) do
  add("noe-cutoff-" .. i, r)
end
add("noe-cutoff", "${cutoffOf("cliff_richness")}")
add("noe-richness", "cliff_richness")
add("noe-radius", "max(0, enemy_base_radius)")
add("noe-quantity", "${QUANTITY}")
add("noe-density", "${DENSITY}")
`;

const control = `
local function json(s) return helpers.json_to_table(s) end
-- %.9g reads back as the same f32, and prints NaN, infinity and -0 too.
local function text(values)
  local out = {}
  for i, v in ipairs(values) do out[i] = string.format("%.9g", v) end
  return out
end
local made = 0
local function surface(change)
  local m = game.surfaces["nauvis"].map_gen_settings
  change(m)
  made = made + 1
  return game.create_surface("noe-" .. made, m)
end
local function read(s, names, ps)
  local got = s.calculate_tile_properties(names, ps)
  local out = {}
  for i, n in ipairs(names) do
    -- Unknown names are dropped without an error, so check each one.
    assert(got[n] and #got[n] == #ps, "no values for " .. n)
    out[i] = text(got[n])
  end
  return out
end
script.on_init(function()
  local origin = { { x = 0, y = 0 } }
  local out = { seed = game.surfaces["nauvis"].map_gen_settings.seed }

  local names = {}
  for i = 1, ${String(OPS.length)} do names[i] = "noe-op-" .. i end
  out.ops = read(game.surfaces["nauvis"], names, json([==[${JSON.stringify(opPositions)}]==]))

  names = {}
  for i = 1, ${String(richnesses.length)} do names[i] = "noe-cutoff-" .. i end
  out.cutoffs = read(game.surfaces["nauvis"], names, origin)

  out.cliff_maps = {}
  for i, c in ipairs(json([==[${JSON.stringify(cliffMaps)}]==])) do
    local s = surface(function(m)
      m.cliff_settings.richness = c.richness
      m.autoplace_controls["nauvis_cliff"].size = c.continuity
    end)
    out.cliff_maps[i] = read(s, { "noe-richness", "noe-cutoff" }, origin)
  end

  out.cliff_deciding = {}
  for i, c in ipairs(json([==[${JSON.stringify(cliffDeciding.map((d) => ({ ...d, positions: corners(d) })))}]==])) do
    local s = surface(function(m)
      m.seed = c.seed
      m.autoplace_controls["nauvis_cliff"].size = c.continuity
    end)
    assert(s.map_gen_settings.seed == c.seed, "surface seed")
    out.cliff_deciding[i] = read(s, { "cliffiness_nauvis" }, c.positions)[1]
  end

  local function enemies(m, c)
    m.autoplace_controls["enemy-base"] = { frequency = c.frequency, size = c.size, richness = 1 }
  end
  out.scalars = read(
    game.surfaces["nauvis"],
    { "noe-radius", "noe-quantity", "noe-density" },
    json([==[${JSON.stringify(scalarDistances.map((x) => ({ x, y: 0 })))}]==])
  )
  out.densities = {}
  for i, c in ipairs(json([==[${JSON.stringify(enemySliders)}]==])) do
    local s = surface(function(m) enemies(m, c) end)
    out.densities[i] = read(s, { "noe-density" }, json([==[${JSON.stringify(enemyPositions)}]==]))[1]
  end
  out.deciding = {}
  for i, c in ipairs(json([==[${JSON.stringify(deciding.map((d) => ({ ...d, positions: around(d) })))}]==])) do
    local s = surface(function(m) m.seed = c.seed; enemies(m, c) end)
    assert(s.map_gen_settings.seed == c.seed, "surface seed")
    out.deciding[i] = read(s, { "enemy_base_probability" }, c.positions)[1]
  end

  helpers.write_file("oracle-dump.json", helpers.table_to_json(out))
  error("DUMPED-OK")
end)
`;

interface Dump {
  seed: number;
  ops: string[][];
  cutoffs: string[][];
  cliff_maps: string[][][];
  cliff_deciding: string[][];
  scalars: string[][];
  densities: string[][];
  deciding: string[][];
}

async function capture(): Promise<{ dump: Dump; buildLine: string }> {
  const dir = await mkdtemp(join(tmpdir(), "noe-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, control);
    const probePath = join(dir, "probe.json");
    await writeFile(
      probePath,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "noise_op_edges_probe",
          version: "0.0.1",
          dependencies: ["base", "space-age"],
          control_lua_file: controlPath,
          data_final_fixes_lua: dataFinalFixes,
        },
        seed: SEED,
        timeout_seconds: 300,
      }),
    );
    const workDir = join(dir, "work");
    let stdout = "";
    let oracleError: unknown;
    try {
      const args = ["run", "--probe", probePath, "--work-dir", workDir];
      stdout = (
        await run(ORACLE, [...args, "--factorio", ROOT ?? "", "--version", VERSION], {
          maxBuffer: 64 * 1024 * 1024,
        })
      ).stdout;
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
    const dumpPath = join(workDir, "write", "script-output", "oracle-dump.json");
    try {
      return { dump: JSON.parse(await readFile(dumpPath, "utf8")) as Dump, buildLine };
    } catch (e) {
      throw new Error(`no dump:\n${stdout.slice(-2000)}`, { cause: oracleError ?? e });
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const f32 = new Float32Array(1);
const u32 = new Uint32Array(f32.buffer);
/** The f32 as hex, or `nan`: a NaN has many bit patterns and no meaning in them. */
function bits(text: string): string {
  if (/nan/i.test(text)) return "nan";
  const v = /inf/i.test(text) ? (text.startsWith("-") ? -Infinity : Infinity) : Number(text);
  if (Number.isNaN(v)) throw new Error(`cannot read "${text}"`);
  f32[0] = v;
  return u32[0].toString(16).padStart(8, "0");
}
const only = (v: string[]): string => {
  if (v.length !== 1) throw new Error("wanted one value");
  return bits(v[0]);
};

const { dump, buildLine } = await capture();
if (dump.seed !== SEED) throw new Error(`surface seed ${String(dump.seed)}`);

const fixture = {
  _comment:
    `Ground truth from Factorio ${VERSION}. Every value is the hex of its f32, or 'nan'. 'ops' holds ` +
    "the game's '^', '%' and 'clamp' at their edges, each row over the same 'positions' [x, y]. " +
    "'cliffCutoffs' holds the cutoff of cliffiness_nauvis for a literal richness, and 'cliffMaps' the " +
    "same on maps with that cliff richness and continuity. 'cliffDeciding' holds cliffiness_nauvis on a " +
    "9 x 9 patch of the cliff grid centred on a corner that the cutoff's last bits decide. 'enemyScalars' holds the spot radius, quantity and density of a default map at four distances. 'enemyDensities' holds the density_expression " +
    "of enemy_base_probability, one row per slider pair. 'enemyDeciding' holds enemy_base_probability on " +
    "a 13 x 13 grid of tiles, 3 apart, centred on a spot whose existence depends on that density's last " +
    "bits. Regenerate: scripts/probes/noise-op-edges/capture.ts",
  ops: {
    positions: opPositions.map((p) => [p.x, p.y]),
    rows: OPS.map((expression, i) => ({ expression, bits: dump.ops[i].map(bits) })),
  },
  cliffCutoffs: { richness: richnesses, bits: dump.cutoffs.map(only) },
  cliffMaps: cliffMaps.map((c, i) => ({
    ...c,
    cliffRichness: only(dump.cliff_maps[i][0]),
    cutoff: only(dump.cliff_maps[i][1]),
  })),
  cliffDeciding: cliffDeciding.map((c, i) => ({ ...c, bits: dump.cliff_deciding[i].map(bits) })),
  enemyScalars: {
    distance: scalarDistances,
    radius: dump.scalars[0].map(bits),
    quantity: dump.scalars[1].map(bits),
    density: dump.scalars[2].map(bits),
  },
  enemyDensities: {
    positions: enemyPositions.map((p) => [p.x, p.y]),
    cases: enemySliders.map((c, i) => ({ ...c, bits: dump.densities[i].map(bits) })),
  },
  enemyDeciding: deciding.map((c, i) => ({ ...c, bits: dump.deciding[i].map(bits) })),
};
await writeFile(OUT, `${JSON.stringify(fixture)}\n`);
console.log(`${buildLine}\nwrote ${OUT}`);
