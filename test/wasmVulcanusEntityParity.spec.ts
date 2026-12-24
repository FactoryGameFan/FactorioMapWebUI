import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { CLIFF_AABB, CLIFF_COLOR } from "./cliffFootprint";
import { withDiffArtifacts } from "./diffArtifacts";
import defaultArm from "./fixtures/oracle-vulcanus-real-surface-entities-default.seed123456.json";
import movedArm from "./fixtures/oracle-vulcanus-real-surface-entities-moved.seed123456.json";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { planForPool, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import { ROCK_MAP_COLOR } from "../src/noise/rocks/rockCatalog";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/**
 * **Tier 3 for Vulcanus's rocks, ores, geysers and cliffs (#22 entry 1, #84),
 * against a REAL surface.**
 *
 * The references are two captures at 2.1.28 of every autoplaced entity on a
 * generated Vulcanus surface (`scripts/probes/vulcanus-real-surface-entities`):
 * the map a player gets round spawn, and one with five sliders moved, far from
 * spawn. The expected picture is OUR terrain render with the GAME's entities
 * painted on it, each solid over the tiles of its collision box, so a pixel
 * that differs is an entity in the wrong place, a missing one or an extra one.
 * The terrain is graded in `wasmVulcanusRenderParity.spec.ts`, and the same
 * replay by position in `crates/fmw-noise/src/fixtures/vulcanus_entities.rs`,
 * whose ignored test covers the whole 1024 windows.
 *
 * What still differs at High is demolishers: a real surface has them from the
 * start, and they crush a few rocks and cliffs, which no view here models.
 */
const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");

let cachedEngine: EngineExports | undefined;
async function engine(): Promise<EngineExports> {
  cachedEngine ??= await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
  return cachedEngine;
}

interface Capture {
  surfaceSeed: number;
  buildLine: string;
  names: string[];
  orientations: string[];
  entities: number[][];
  autoplacers: { name: string; collisionBox: number[] }[];
  controls: Record<string, { frequency: number; size: number }>;
}
type View = "terrain" | "rocks" | "resources" | "cliffs" | "all";

const SIDE = 512;
const ARMS = {
  // Tungsten beside lava, calcite cliffs and most of the geysers' rocks.
  default: { f: defaultArm as unknown as Capture, box: { originX: 0, originY: -512 } },
  moved: { f: movedArm as unknown as Capture, box: { originX: -1920, originY: -1280 } },
};
type Arm = (typeof ARMS)[keyof typeof ARMS];

const RESOURCE_COLOR: Readonly<Record<string, readonly number[]>> = {
  calcite: [204, 179, 179],
  coal: [0, 0, 0],
  "tungsten-ore": [98, 86, 149],
  "sulfuric-acid-geyser": [199, 199, 26],
};

function request({ f, box }: Arm, view: View, extra: Partial<ElevationRenderRequest> = {}) {
  const lever = (name: string) => {
    const { frequency, size } = f.controls[name]!;
    return { frequency, size };
  };
  return {
    id: 1,
    planet: "vulcanus",
    view,
    seed0: f.surfaceSeed,
    width: SIDE,
    height: SIDE,
    ...box,
    tilesPerPixel: 1,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [{ x: 0, y: 0 }],
    vulcanusVolcanismControls: lever("vulcanus_volcanism"),
    vulcanusResourceControls: {
      tungstenOre: lever("tungsten_ore"),
      vulcanusCoal: lever("vulcanus_coal"),
      calcite: lever("calcite"),
      sulfuricAcidGeyser: lever("sulfuric_acid_geyser"),
    },
    ...extra,
  } satisfies ElevationRenderRequest;
}

async function render(
  arm: Arm,
  view: View,
  extra: Partial<ElevationRenderRequest> = {},
): Promise<Uint8ClampedArray> {
  return new Uint8ClampedArray(
    runRenderRequest(request(arm, view, extra), await engine()).buffer as ArrayBuffer,
  );
}

/** `terrain` with the game's cliffs, then resources, then rocks painted on it. */
function expectedFrom({ f, box }: Arm, terrain: Uint8ClampedArray, view: View) {
  const out = terrain.slice();
  const boxes = new Map(
    f.autoplacers.map((a) => [a.name, a.collisionBox.map((v) => Math.round(v * 256))]),
  );
  const paint = (
    colorOf: (name: string) => readonly number[] | undefined,
    boxOf: (name: string, orientation: number) => readonly number[],
  ) => {
    for (const [k, x, y, o] of f.entities as [number, number, number, number][]) {
      const name = f.names[k]!;
      const color = colorOf(name);
      if (color === undefined) continue;
      const [l, t, r, b] = boxOf(name, o) as [number, number, number, number];
      for (let ty = Math.floor((y + t) / 256); ty <= Math.floor((y + b - 1) / 256); ty++) {
        for (let tx = Math.floor((x + l) / 256); tx <= Math.floor((x + r - 1) / 256); tx++) {
          const [px, py] = [tx - box.originX, ty - box.originY];
          if (px < 0 || py < 0 || px >= SIDE || py >= SIDE) continue;
          out.set(color, (py * SIDE + px) * 4);
        }
      }
    }
  };
  const on = (v: View) => view === v || view === "all";
  if (on("cliffs")) {
    paint(
      (n) => (n === "cliff-vulcanus" ? CLIFF_COLOR : undefined),
      (_, o) => CLIFF_AABB[f.orientations[o]!]!,
    );
  }
  if (on("resources"))
    paint(
      (n) => RESOURCE_COLOR[n],
      (n) => boxes.get(n)!,
    );
  if (on("rocks")) {
    paint(
      (n) => (n.includes("volcanic-rock") ? ROCK_MAP_COLOR : undefined),
      (n) => boxes.get(n)!,
    );
  }
  return out;
}

function differing(a: ArrayLike<number>, b: ArrayLike<number>): number {
  let n = 0;
  for (let i = 0; i < a.length; i += 4) {
    if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++;
  }
  return n;
}

function grade(label: string, want: Uint8ClampedArray, ours: Uint8ClampedArray, n: number): void {
  const d = differing(want, ours);
  withDiffArtifacts(
    {
      spec: "wasmVulcanusEntityParity",
      case: label,
      game: { width: SIDE, height: SIDE, rgba: want },
      ours: { width: SIDE, height: SIDE, rgba: ours },
    },
    () => {
      expect(d, label).toBe(n);
    },
  );
}

/** Pixels wrong per view in the 512 window: at High, and at Fast. */
const FROZEN: Record<keyof typeof ARMS, Record<Exclude<View, "terrain">, [number, number]>> = {
  default: { rocks: [0, 145], resources: [0, 69], cliffs: [0, 440], all: [0, 486] },
  // The 61 are rocks we draw and a demolisher crushed.
  moved: { rocks: [61, 324], resources: [0, 107], cliffs: [0, 748], all: [61, 925] },
};

describe("Vulcanus's entities against a real surface", () => {
  it("is captured at 2.1.28 on the planet's derived seed", () => {
    for (const { f } of Object.values(ARMS)) {
      expect(f.surfaceSeed).toBe(1249936247);
      expect(f.buildLine).toContain("Version: 2.1.28 ");
    }
  });

  for (const name of ["default", "moved"] as const) {
    it(`draws the ${name} capture's entities where the game put them`, async () => {
      const arm = ARMS[name];
      const terrain = await render(arm, "terrain");
      for (const view of ["rocks", "resources", "cliffs", "all"] as const) {
        const want = expectedFrom(arm, terrain, view);
        // Non-vacuity: every view paints thousands of pixels.
        expect(differing(terrain, want), view).toBeGreaterThan(3_000);
        const [high, fast] = FROZEN[name][view];
        grade(`${name}-${view}-high`, want, await render(arm, view), high);
        grade(`${name}-${view}-fast`, want, await render(arm, view, { accuracy: "fast" }), fast);
      }
    }, 300000);
  }

  it("draws the same terrain at either accuracy", async () => {
    const box = { width: 128, height: 128 };
    const high = await render(ARMS.default, "terrain", box);
    expect(await render(ARMS.default, "terrain", { ...box, accuracy: "fast" })).toEqual(high);
  }, 120000);

  it("stitches to the whole High render when cut into the app's tiles", async () => {
    const arm = ARMS.moved;
    const full: ImageBox = { ...arm.box, width: SIDE, height: SIDE, tilesPerPixel: 1 };
    const tiles = [];
    for (const t of planForPool(full, 6)) {
      const { dx, dy, ...box } = t;
      tiles.push({
        dx,
        dy,
        width: t.width,
        height: t.height,
        data: await render(arm, "all", { ...box, fullImage: full }),
      });
    }
    expect(differing(stitchTiles(full, tiles), await render(arm, "all"))).toBe(0);
  }, 300000);
});
