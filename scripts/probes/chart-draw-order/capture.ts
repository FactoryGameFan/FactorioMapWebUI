/**
 * What does the game's own map show where a cliff, a tree, an ore and a rock
 * share a tile (#535), and which tiles does it paint for a cliff (#84)?
 *
 *   node --experimental-strip-types scripts/probes/chart-draw-order/capture.ts [whole-window-dir]
 *
 * Run from the repository root, with `FACTORIO_PROBE_ROOT` set to an unpacked
 * Factorio folder and gdb on the PATH. It writes the fixture of one of `SETS`,
 * `FMW_SET` or `order`: the charts of that set's chunks. Given a folder, it also
 * writes each planet's whole window there, with its cliffs and the boxes of its
 * other entities, for `cliff-tiles.ts`.
 * See the README beside this file.
 */
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const HERE = dirname(fileURLToPath(import.meta.url));
const ORACLE = join(process.env.HOME ?? "", ".cargo", "bin", "factorio-oracle");
const VERSION = process.env.FACTORIO_PROBE_VERSION ?? "2.1.28";
const ROOT = process.env.FACTORIO_PROBE_ROOT;
const WHOLE = process.argv[2];
if (!ROOT) throw new Error("set FACTORIO_PROBE_ROOT to an unpacked Factorio folder");

interface CaptureSet {
  fixture: string;
  about: string;
  seed: number;
  /** Half the window, in chunks: the window is -half * 32 to half * 32. */
  half: number;
  /** Charting is queued and runs a few chunks a tick. */
  ticks: number;
  chunks: Record<string, [number, number][]>;
}

const SETS: Record<string, CaptureSet> = {
  /**
   * Chunks where the order decides a pixel and nothing else is in the way (no
   * left-out ore, no plant or chimney the app does not draw).
   */
  order: {
    fixture: "oracle-chart-draw-order.json",
    about:
      "The game's own map of chunks where a cliff, a tree, an ore or a rock share tiles, read with LuaForce.get_chunk_chart (#535). Captured by scripts/probes/chart-draw-order.",
    seed: 123456,
    half: 8,
    ticks: 1200,
    chunks: {
      nauvis: [
        [7, -8],
        [5, -5],
        [-7, -2],
        [-5, -2],
      ],
      vulcanus: [
        [-5, 0],
        [1, -5],
      ],
      fulgora: [
        [1, 5],
        [5, 2],
        [5, 5],
        [-1, -5],
      ],
      gleba: [
        [-1, -7],
        [1, -7],
        [1, 1],
        [5, -5],
      ],
    },
  },
  /**
   * Chunks with cliffs whose tiles depend on the side of the origin they are on:
   * every orientation and quadrant where that happens.
   */
  cliffs: {
    fixture: "oracle-cliff-chart-tiles.json",
    about:
      "The game's own map of chunks with cliffs whose tiles depend on the side of the origin they are on, read with LuaForce.get_chunk_chart (#84). Captured by scripts/probes/chart-draw-order with FMW_SET=cliffs.",
    seed: 777001,
    half: 16,
    ticks: 4000,
    chunks: {
      nauvis: [
        [-5, 9],
        [11, -8],
      ],
      vulcanus: [
        [-9, -15],
        [-6, 13],
      ],
      fulgora: [
        [-14, -15],
        [-12, 4],
      ],
      gleba: [
        [-14, -15],
        [-3, -15],
      ],
    },
  },
};
const SET = SETS[process.env.FMW_SET ?? "order"];
if (!SET) throw new Error(`FMW_SET is one of ${Object.keys(SETS).join(", ")}`);
const FIXTURE = join(HERE, "..", "..", "..", "test", "fixtures", SET.fixture);
const { chunks: CHUNKS, ticks: TICKS } = SET;
const HALF = Number(process.env.FMW_HALF ?? SET.half);
const SEED = Number(process.env.FMW_SEED ?? SET.seed);

const controlLua = (planet: string): string => `
local HALF, TICKS = ${String(HALF)}, ${String(TICKS)}
script.on_init(function()
  local s = ${planet === "nauvis" ? 'game.surfaces["nauvis"]' : `game.planets["${planet}"].create_surface()`}
  s.request_to_generate_chunks({ 0, 0 }, HALF + 3)
  s.force_generate_chunk_requests()
  -- A demolisher breaks cliffs on its way while the map is charted.
  for _, e in pairs(s.find_entities_filtered({ type = "segmented-unit" })) do e.destroy() end
  storage.surface = s.index
  helpers.write_file("oracle-dump.json", helpers.table_to_json({ seed = s.map_gen_settings.seed }))
end)
script.on_event(defines.events.on_tick, function()
  storage.n = (storage.n or 0) + 1
  local s, f = game.surfaces[storage.surface], game.forces["player"]
  if storage.n == 1 then f.chart(s, { { -HALF * 32, -HALF * 32 }, { HALF * 32 - 1, HALF * 32 - 1 } }) end
  if storage.n ~= TICKS then return end
  local chunks = {}
  for y = -HALF, HALF - 1 do
    for x = -HALF, HALF - 1 do
      local raw = f.get_chunk_chart(s, { x, y })
      assert(raw and #raw == 2048, "chunk " .. x .. ", " .. y .. " is not charted")
      chunks[#chunks + 1] = { x = x, y = y, rgb565 = helpers.encode_string(raw) }
    end
  end
  local cliffs, others = {}, {}
  for _, e in pairs(s.find_entities({ { -HALF * 32 - 8, -HALF * 32 - 8 }, { HALF * 32 + 8, HALF * 32 + 8 } })) do
    if e.type == "cliff" and e.name ~= "crater-cliff" then
      cliffs[#cliffs + 1] = { e.cliff_orientation, e.position.x, e.position.y }
    else
      local b = e.bounding_box
      others[#others + 1] = { b.left_top.x, b.left_top.y, b.right_bottom.x, b.right_bottom.y }
    end
  end
  helpers.write_file("chart.json", helpers.table_to_json({ chunks = chunks, cliffs = cliffs, others = others }))
end)
`;

interface Chart {
  x: number;
  y: number;
  /** Row-major RGB565, little-endian, zlib, base64: `helpers.encode_string`. */
  rgb565: string;
}

async function capture(planet: string) {
  const dir = await mkdtemp(join(tmpdir(), "chart-"));
  try {
    const controlPath = join(dir, "control.lua");
    await writeFile(controlPath, controlLua(planet));
    const probePath = join(dir, "probe.json");
    const mod = {
      name: "chart_draw_order_probe",
      version: "0.0.1",
      dependencies: ["base", "space-age"],
      control_lua_file: controlPath,
    };
    await writeFile(
      probePath,
      JSON.stringify({ mode: "create", mod, seed: SEED, timeout_seconds: 600 }),
    );
    const work = join(dir, "work");
    const args = ["run", "--probe", probePath, "--work-dir", work, "--factorio", ROOT ?? ""];
    const { stdout } = await run(ORACLE, [...args, "--version", VERSION], {
      maxBuffer: 64 * 1024 * 1024,
    });
    const report = JSON.parse(stdout) as {
      provenance: { buildLine: string; binaryPath: string };
    };
    const { buildLine, binaryPath } = report.provenance;
    // Without this check a bad path silently runs another install with exit 0.
    if (!buildLine.includes(`Version: ${VERSION} `)) throw new Error(`ran "${buildLine}"`);
    const written = join(work, "write", "script-output");
    const { seed } = JSON.parse(await readFile(join(written, "oracle-dump.json"), "utf8")) as {
      seed: number;
    };
    // The chart needs ticks, so load the save and let some pass, under gdb.
    const game = [binaryPath, "--benchmark", join(work, "write", "probe.zip")];
    game.push("--benchmark-ticks", String(TICKS + 5), "--mod-directory", join(work, "mods"));
    game.push("--config", join(work, "config.ini"));
    const gdb = await run("gdb", ["-batch", "-x", join(HERE, "no-player.py"), "--args", ...game], {
      maxBuffer: 64 * 1024 * 1024,
      timeout: 1800_000,
    }).catch((e: unknown) => e as { stdout: string; stderr: string });
    if (!gdb.stdout.includes("probe: charting")) {
      throw new Error(`gdb failed:\n${gdb.stdout.slice(-2000)}${gdb.stderr.slice(-2000)}`);
    }
    const { chunks, cliffs, others } = JSON.parse(
      await readFile(join(written, "chart.json"), "utf8"),
    ) as { chunks: Chart[]; cliffs: unknown[]; others: unknown[] };
    const arm = { planet, surfaceSeed: seed, chunks };
    if (WHOLE) {
      const whole = JSON.stringify({ ...arm, half: HALF, cliffs, others });
      await writeFile(join(WHOLE, `${planet}.json`), whole);
    }
    const kept = (CHUNKS[planet] ?? []).map(([x, y]) => {
      const chunk = chunks.find((c) => c.x === x && c.y === y);
      if (!chunk) throw new Error(`${planet} has no chunk ${String(x)}, ${String(y)}`);
      return chunk;
    });
    return { buildLine, arm: { ...arm, chunks: kept } };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const arms = await Promise.all(Object.keys(CHUNKS).map(capture));
await writeFile(
  FIXTURE,
  `${JSON.stringify({
    about: SET.about,
    field_notes: {
      rgb565:
        "32 x 32 pixels, row-major, RGB565 little-endian, zlib-compressed and base64-encoded by helpers.encode_string.",
    },
    buildLine: arms[0]?.buildLine,
    mapSeed: SEED,
    arms: arms.map((a) => a.arm),
  })}\n`,
);
console.log(`wrote ${FIXTURE}`);
