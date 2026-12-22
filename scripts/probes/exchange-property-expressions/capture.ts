/**
 * Capture exchange strings that carry `property_expressions`, the field Factorio
 * 2.1.28 added to MapGenSettings.
 *
 *   FACTORIO_BIN=<install>/bin/x64/factorio node --experimental-strip-types \
 *     scripts/probes/exchange-property-expressions/capture.ts 2.1.28
 *
 * The five standard cases (`scripts/probes/exchange-format/capture.ts`) leave the
 * field empty, so they show one zero byte and not where it belongs or what a
 * filled one looks like. These cases fill it.
 *
 * **The oracle here is the LIVE surface, not the game's string parser.** 2.1.28
 * drops the field when it reads a string: `parse_map_exchange_string` returns `{}`
 * for it. So each case records what `game.surfaces[1].map_gen_settings` holds on
 * the map that wrote the string, and the parser's answer beside it.
 */

import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const REPO = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ORACLE = join(homedir(), ".cargo", "bin", "factorio-oracle");

const numbered = (count: number): Record<string, string> =>
  Object.fromEntries(
    Array.from({ length: count }, (_, i) => [
      `entity:x${String(i).padStart(3, "0")}:probability`,
      String(i),
    ]),
  );

const CASES: Record<string, Record<string, unknown>> = {
  "expression-only": { property_expressions: { elevation: "elevation_lakes - 10" } },
  "name-only": { property_expression_names: { elevation: "elevation_island" } },
  // Both dictionaries filled with different sizes, which fixes their order.
  "name-and-expressions": {
    property_expression_names: { elevation: "elevation_island" },
    property_expressions: { elevation: "elevation_lakes - 10", aux: "0.5" },
  },
  // Keys given out of order, to show the order the game writes.
  "unsorted-keys": {
    property_expressions: { moisture: "0.1", aux: "0.2", temperature: "15", cliffiness: "0" },
  },
  "number-and-boolean": { property_expressions: { moisture: 0.25, aux: true } },
  // Over 254 characters, so the string length takes its 0xff + u32 form.
  "long-expression": {
    property_expressions: { elevation: `elevation_lakes - 10${" + 0".repeat(80)}` },
  },
  // The entry count has the same escape, in both dictionaries.
  "254-expressions": { property_expressions: numbered(254) },
  "255-expressions": { property_expressions: numbered(255) },
  "255-names": { property_expression_names: numbered(255) },
};

const CONTROL_LUA = `script.on_init(function()
  local produced = game.get_map_exchange_string()
  local parsed = helpers.parse_map_exchange_string(produced)
  local live = game.surfaces[1].map_gen_settings
  helpers.write_file("oracle-dump.json", helpers.table_to_json({
    string = produced,
    live = {
      property_expression_names = live.property_expression_names,
      property_expressions = live.property_expressions,
    },
    parsed = {
      property_expression_names = parsed.map_gen_settings.property_expression_names,
      property_expressions = parsed.map_gen_settings.property_expressions,
    },
    parsed_map_settings = parsed.map_settings,
  }))
  error("DUMPED-OK")
end)
`;

async function capture(settings: Record<string, unknown>, version: string): Promise<unknown> {
  const dir = await mkdtemp(join(tmpdir(), "property-expressions-"));
  try {
    const control = join(dir, "control.lua");
    const probe = join(dir, "probe.json");
    await writeFile(control, CONTROL_LUA);
    await writeFile(
      probe,
      JSON.stringify({
        mode: "create",
        mod: {
          name: "property_expressions_probe",
          version: "0.0.1",
          dependencies: ["base"],
          control_lua_file: control,
        },
        timeout_seconds: 300,
        seed: 123456,
        map_gen_settings: settings,
      }),
    );
    const work = join(dir, "work");
    let failure: unknown;
    await run(ORACLE, ["run", "--probe", probe, "--work-dir", work, "--version", version], {
      maxBuffer: 64 * 1024 * 1024,
    }).catch((e: unknown) => {
      // A good run also exits non-zero (DUMPED-OK), so the dump is the check.
      failure = e;
    });
    const text = await readFile(
      join(work, "write", "script-output", "oracle-dump.json"),
      "utf8",
    ).catch(() => {
      throw new Error("the game wrote no dump", { cause: failure });
    });
    return JSON.parse(text) as unknown;
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const version = process.argv[2];
if (!version) {
  console.error("usage: capture.ts <version>   e.g. 2.1.28");
  process.exit(2);
}
const cases: Record<string, unknown> = {};
for (const [label, settings] of Object.entries(CASES)) {
  cases[label] = await capture(settings, version);
  console.log(`captured ${label}`);
}
const out = join(REPO, "test", "fixtures", `map-exchange-property-expressions.${version}.json`);
await writeFile(
  out,
  `${JSON.stringify(
    {
      _comment:
        `Exchange strings written by Factorio ${version} for maps with property_expressions set, seed 123456. ` +
        `live is the map's own map_gen_settings; parsed is helpers.parse_map_exchange_string of the string. ` +
        `Regenerate: node --experimental-strip-types scripts/probes/exchange-property-expressions/capture.ts ${version}`,
      _factorioVersion: version,
      cases,
    },
    null,
    1,
  )}\n`,
);
console.log(`wrote ${out}`);
