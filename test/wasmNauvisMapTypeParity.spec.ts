import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { withDiffArtifacts } from "./diffArtifacts";
import islandArm from "./fixtures/oracle-nauvis-map-type-island.seed123456.json";
import islandPresetArm from "./fixtures/oracle-nauvis-map-type-island-preset.seed123456.json";
import lakesArm from "./fixtures/oracle-nauvis-map-type-lakes.seed123456.json";
import lakesPresetArm from "./fixtures/oracle-nauvis-map-type-lakes-preset.seed123456.json";
import ribbonArm from "./fixtures/oracle-nauvis-map-type-ribbon.seed123456.json";
import tileFacts from "./fixtures/oracle-nauvis-real-surface.seed123456.json";
import { differing, expectedFrom, type Fixture } from "./nauvisEntityPaint";
import { getBuiltinPreset } from "../src/model/builtins";
import { elevationCtxFromPreset } from "../src/model/elevationPreviewCtx";
import { writeMapType } from "../src/model/mapType";
import type { Preset } from "../src/model/types";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/**
 * **Tier 3 for the Nauvis map types (#486), against REAL surfaces.**
 *
 * Each arm starts from the PRESET a player would pick and goes down the app's
 * own path: `elevationCtxFromPreset`, then `runRenderRequest`. So this grades
 * the reading of the preset and the request encoding as well as the engine. The
 * reference is a generated surface at map seed 123456 with the same property
 * overrides (`scripts/probes/nauvis-map-types`), every tile and every entity of
 * a 512 by 512 window.
 *
 * By position and field, the Rust tests grade the same captures:
 * `crates/fmw-noise/src/fixtures/nauvis_map_types.rs`.
 */
const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");
let cachedEngine: EngineExports | undefined;
async function engine(): Promise<EngineExports> {
  cachedEngine ??= await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
  return cachedEngine;
}

const SEED0 = 123456;
const SIDE = 512;

type View = NonNullable<ElevationRenderRequest["view"]>;
type Arm = Fixture & {
  window: { x0: number; y0: number; width: number; height: number };
  properties: Record<string, string | number>;
  alphabet: string;
  tileNames: string[];
  rows: string[];
  surfaceSeed: number;
  buildLine: string;
};

/** The Default preset with the map-type dropdown moved. */
function dropdown(id: string): Preset {
  const preset = getBuiltinPreset("Default");
  writeMapType(preset.propertyExpressionNames, id);
  return preset;
}

/** Ribbon world's two overrides on the Default preset: the arm leaves out the
 * preset's own map size, starting area and resource settings. */
function ribbon(): Preset {
  const preset = getBuiltinPreset("Default");
  preset.propertyExpressionNames = getBuiltinPreset("Ribbon world").propertyExpressionNames;
  return preset;
}

/** The entity views, and the layers each paints. */
const LAYERS = {
  cliffs: { cliffs: true },
  resources: { resources: true },
  rocks: { rocks: true },
  trees: { trees: true },
  enemies: { enemies: true },
  all: { cliffs: true, resources: true, rocks: true, trees: true, enemies: true },
} as const;

/**
 * Each arm, its preset, and how many pixels of each entity view differ from
 * the game. The tiles are exact on every arm, and so are the cliffs, the
 * resources and the rocks. What is left is the ores' tree-removal roll, which
 * no preview can reproduce (`docs/rust-wasm-port.md`): on the two Island arms
 * one tree the game kept also moves a spawner and its worms. Every pixel an
 * `all` view gets wrong is wrong in its `trees` or `enemies` view too.
 *
 * Every arm draws the composite, which reads every override. The single views
 * go through the same wiring, so two arms draw them, one dropdown arm and one
 * preset arm.
 */
const ARMS = [
  { label: "lakes", arm: lakesArm, preset: dropdown("lakes"), px: { all: 6 } },
  {
    label: "island",
    arm: islandArm,
    preset: dropdown("island"),
    px: { cliffs: 0, resources: 0, rocks: 0, trees: 16, enemies: 48, all: 60 },
  },
  {
    label: "lakes-preset",
    arm: lakesPresetArm,
    preset: getBuiltinPreset("Lakes"),
    px: { all: 11 },
  },
  {
    label: "island-preset",
    arm: islandPresetArm,
    preset: getBuiltinPreset("Island"),
    px: { cliffs: 0, resources: 0, rocks: 0, trees: 32, enemies: 56, all: 83 },
  },
  { label: "ribbon", arm: ribbonArm, preset: ribbon(), px: { all: 1 } },
] satisfies {
  label: string;
  arm: unknown;
  preset: Preset;
  px: { [V in keyof typeof LAYERS]?: number };
}[];

async function render(arm: Arm, preset: Preset, view: View): Promise<Uint8ClampedArray> {
  const { ctx, ...info } = elevationCtxFromPreset(preset);
  const result = runRenderRequest(
    {
      id: 1,
      planet: "nauvis",
      view,
      seed0: SEED0,
      width: SIDE,
      height: SIDE,
      originX: arm.window.x0,
      originY: arm.window.y0,
      tilesPerPixel: 1,
      ...ctx,
      ...info,
    },
    await engine(),
  );
  return new Uint8ClampedArray(result.buffer);
}

/** The game's tiles in their `map_color`. */
function gameTerrain(arm: Arm): Uint8ClampedArray {
  const facts = tileFacts.tiles as Record<string, { mapColor: number[] }>;
  const colour = new Map(
    arm.alphabet.split("").map((symbol, i) => [symbol, facts[arm.tileNames[i]!]?.mapColor]),
  );
  const out = new Uint8ClampedArray(SIDE * SIDE * 4);
  arm.rows.forEach((row, j) => {
    row.split("").forEach((symbol, i) => {
      const [r, g, b] = colour.get(symbol)!;
      out.set([r!, g!, b!, 255], (j * SIDE + i) * 4);
    });
  });
  return out;
}

function grade(label: string, want: Uint8ClampedArray, ours: Uint8ClampedArray, n: number): void {
  withDiffArtifacts(
    {
      spec: "wasmNauvisMapTypeParity",
      case: label,
      game: { width: SIDE, height: SIDE, rgba: want },
      ours: { width: SIDE, height: SIDE, rgba: ours },
    },
    () => {
      expect(differing(want, ours), label).toBe(n);
    },
  );
}

describe.each(ARMS)("the $label map against a real surface", ({ label, arm: raw, preset, px }) => {
  const arm = raw as unknown as Arm;
  const { x0, y0 } = arm.window;

  it("carries the property overrides the surface had", () => {
    expect(arm.surfaceSeed).toBe(SEED0);
    expect(arm.buildLine).toContain("Version: 2.1.28 ");
    expect([arm.window.width, arm.window.height]).toEqual([SIDE, SIDE]);
    const asText = Object.fromEntries(
      Object.entries(arm.properties).map(([k, v]) => [k, String(v)]),
    );
    expect(preset.propertyExpressionNames).toEqual(asText);
  });

  it("draws every tile the game placed", async () => {
    grade(`${label}-terrain`, gameTerrain(arm), await render(arm, preset, "terrain"), 0);
  }, 120000);

  it("draws the entities the game placed, but for the ores' roll", async () => {
    const terrain = gameTerrain(arm);
    for (const [view, n] of Object.entries(px)) {
      const layers = LAYERS[view as keyof typeof LAYERS];
      const want = expectedFrom(arm, SIDE, terrain, {
        trees: false,
        rocks: false,
        ...layers,
        x0,
        y0,
      });
      expect(differing(terrain, want), `${view} are on the map`).toBeGreaterThan(300);
      grade(`${label}-${view}`, want, await render(arm, preset, view as View), n);
    }
  }, 120000);
});

describe("the zoomed-out overlays", () => {
  /**
   * Off one tile per pixel the engine takes its older per-overlay passes, each
   * of which builds its own fields. No capture grades those pixels, so this
   * only shows that each pass reads the map type: undo the one override an
   * overlay depends on and its marks move. The window is wide because few rocks
   * depend on it.
   */
  it.each([
    ["cliffs", { cliffiness: undefined }],
    ["resources", { elevation: undefined }],
    ["trees", { trees_forest_path_cutout: undefined }],
    ["rocks", { moisture: undefined }],
  ] as const)(
    "the %s pass reads the overrides",
    async (view, dropped) => {
      const marks = async (preset: Preset): Promise<string> => {
        const { ctx, ...info } = elevationCtxFromPreset(preset);
        const at = async (v: View) =>
          new Uint8ClampedArray(
            runRenderRequest(
              {
                id: 1,
                planet: "nauvis",
                view: v,
                seed0: SEED0,
                width: 512,
                height: 512,
                originX: -1024,
                originY: -1024,
                tilesPerPixel: 4,
                ...ctx,
                ...info,
              },
              await engine(),
            ).buffer,
          );
        const [plain, drawn] = [await at("terrain"), await at(view)];
        let out = "";
        for (let i = 0; i < plain.length; i += 4) {
          out += plain[i] === drawn[i] && plain[i + 2] === drawn[i + 2] ? "." : "#";
        }
        return out;
      };
      const without = getBuiltinPreset("Island");
      for (const key of Object.keys(dropped)) delete without.propertyExpressionNames[key];
      const withAll = await marks(getBuiltinPreset("Island"));
      expect(withAll).toContain("#");
      expect(await marks(without)).not.toBe(withAll);
    },
    120000,
  );

  /**
   * The 1:1 view is graded against the game above and reads the spawn from its
   * own path, so the zoomed-out marks must sit where its marks do. The spawn is
   * far from the origin because the island, its starting ores and its cliffs
   * all follow it: a pass that puts the spawn back at the origin draws the
   * wrong ones, or none.
   */
  it.each([
    ["resources", 0.8],
    ["cliffs", 0.8],
  ] as const)(
    "the %s pass reads the map's spawn",
    async (view, floor) => {
      const preset = getBuiltinPreset("Island");
      preset.startingPoints = [{ x: 6000, y: 0 }];
      const { ctx, ...info } = elevationCtxFromPreset(preset);
      const step = 4;
      const marked = async (
        tilesPerPixel: number,
      ): Promise<(tx: number, ty: number) => boolean> => {
        const side = 512 / tilesPerPixel;
        const at = async (v: View) =>
          new Uint8ClampedArray(
            runRenderRequest(
              {
                id: 1,
                planet: "nauvis",
                view: v,
                seed0: SEED0,
                width: side,
                height: side,
                originX: 6000 - 256,
                originY: -256,
                tilesPerPixel,
                ...ctx,
                ...info,
              },
              await engine(),
            ).buffer,
          );
        const [plain, drawn] = [await at("terrain"), await at(view)];
        return (tx, ty) => {
          const o = (Math.floor(ty / tilesPerPixel) * side + Math.floor(tx / tilesPerPixel)) * 4;
          return [0, 1, 2].some((k) => plain[o + k] !== drawn[o + k]);
        };
      };
      const [fine, coarse] = [await marked(1), await marked(step)];
      let [game, both] = [0, 0];
      for (let ty = 0; ty < 512; ty += step) {
        for (let tx = 0; tx < 512; tx += step) {
          if (!fine(tx, ty)) continue;
          game++;
          if (coarse(tx, ty)) both++;
        }
      }
      expect(game, "marks in the 1:1 view").toBeGreaterThan(50);
      expect(both / game, `${both} of ${game}`).toBeGreaterThan(floor);
    },
    120000,
  );
});
