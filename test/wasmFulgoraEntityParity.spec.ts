import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { CLIFF_AABB, CLIFF_COLOR } from "./cliffFootprint";
import { withDiffArtifacts } from "./diffArtifacts";
import defaultArm from "./fixtures/oracle-fulgora-real-surface-entities-default.seed123456.json";
import movedArm from "./fixtures/oracle-fulgora-real-surface-entities-moved.seed123456.json";
import {
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { planForPool, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";

/**
 * **Tier 3 for Fulgora's scrap, ruins, rocks and cliffs (#400), against a REAL
 * surface.**
 *
 * The references are two captures at 2.1.28 of every autoplaced entity on a
 * generated Fulgora surface (`scripts/probes/fulgora-real-surface-entities`):
 * the default map near spawn, and one with all three controls moved, far from
 * it. The expected picture is OUR terrain render with the GAME's entities
 * painted on it over the tiles of their collision boxes, so a pixel that
 * differs is an entity in the wrong place, a missing one or an extra one. The
 * same replay by position is `crates/fmw-noise/src/fixtures/fulgora_entities.rs`.
 *
 * The paint rules come from the game's own preview PNG of this map: each
 * entity's `map_color` is blended by its alpha, cliffs lie under everything,
 * and an earlier autoplace group lies on top.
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
  window: { x0: number; y0: number };
  names: string[];
  orientations: string[];
  entities: number[][];
  autoplacers: { name: string; collisionBox: number[]; mapColor: number[] }[];
  controls: Record<string, { frequency: number; size: number }>;
}
type View = "terrain" | "resources" | "all";

const SIDE = 256;
const ARMS = {
  default: defaultArm as unknown as Capture,
  moved: movedArm as unknown as Capture,
};

/** The prototypes whose `map_color` is not opaque, from their Lua. */
const alphaOf = (name: string) =>
  name === "fulgurite" ? 64 : /^fulgoran-ruin-(?!attractor)/.test(name) ? 128 : 255;

function request(f: Capture, view: View, extra: Partial<ElevationRenderRequest> = {}) {
  const lever = (name: string) => {
    const { frequency, size } = f.controls[name]!;
    return { frequency, size };
  };
  const cliff = lever("fulgora_cliff");
  return {
    id: 1,
    planet: "fulgora",
    view,
    seed0: f.surfaceSeed,
    width: SIDE,
    height: SIDE,
    originX: f.window.x0,
    originY: f.window.y0,
    tilesPerPixel: 1,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [{ x: 0, y: 0 }],
    fulgoraIslandControls: lever("fulgora_islands"),
    fulgoraScrapControls: lever("scrap"),
    fulgoraCliffControls: { frequency: cliff.frequency, continuity: cliff.size },
    ...extra,
  } satisfies ElevationRenderRequest;
}

async function render(
  f: Capture,
  view: View,
  extra: Partial<ElevationRenderRequest> = {},
): Promise<Uint8ClampedArray> {
  return new Uint8ClampedArray(
    runRenderRequest(request(f, view, extra), await engine()).buffer as ArrayBuffer,
  );
}

/** `terrain` with the game's entities painted on it: scrap alone, or all. */
function expectedFrom(f: Capture, terrain: Uint8ClampedArray, view: View) {
  const out = terrain.slice();
  const paint = (
    x: number,
    y: number,
    [l, t, r, b]: readonly number[],
    color: readonly number[],
    alpha: number,
  ) => {
    for (let ty = Math.floor((y + t!) / 256); ty <= Math.floor((y + b! - 1) / 256); ty++) {
      for (let tx = Math.floor((x + l!) / 256); tx <= Math.floor((x + r! - 1) / 256); tx++) {
        const [px, py] = [tx - f.window.x0, ty - f.window.y0];
        if (px < 0 || py < 0 || px >= SIDE || py >= SIDE) continue;
        const o = (py * SIDE + px) * 4;
        for (let c = 0; c < 3; c++) {
          out[o + c] = Math.floor((color[c]! * alpha + out[o + c]! * (255 - alpha)) / 255);
        }
      }
    }
  };
  if (view === "all") {
    const cliff = f.names.indexOf("cliff-fulgora");
    for (const [k, x, y, o] of f.entities as [number, number, number, number][]) {
      if (k === cliff) paint(x, y, CLIFF_AABB[f.orientations[o]!]!, CLIFF_COLOR, 255);
    }
  }
  for (const a of f.autoplacers.toReversed()) {
    if (view === "resources" && a.name !== "scrap") continue;
    const proto = f.names.indexOf(a.name);
    const box = a.collisionBox.map((v) => Math.round(v * 256));
    for (const [k, x, y] of f.entities as [number, number, number][]) {
      if (k === proto) paint(x, y, box, a.mapColor, alphaOf(a.name));
    }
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

/** Pixels wrong per view in the 256 window: at High, and at Fast. */
const FROZEN: Record<keyof typeof ARMS, Record<"resources" | "all", [number, number]>> = {
  default: { resources: [0, -1], all: [0, -1] },
  moved: { resources: [0, -1], all: [0, -1] },
};

describe("Fulgora's entities against a real surface", () => {
  it("is captured at 2.1.28 on the planet's derived seed", () => {
    for (const f of Object.values(ARMS)) {
      expect(f.surfaceSeed).toBe(2967702466);
      expect(f.buildLine).toContain("Version: 2.1.28 ");
    }
  });

  for (const name of ["default", "moved"] as const) {
    it(`draws the ${name} capture's entities where the game put them`, async () => {
      const f = ARMS[name];
      const terrain = await render(f, "terrain");
      const wrong: Record<string, number[]> = {};
      for (const view of ["resources", "all"] as const) {
        const want = expectedFrom(f, terrain, view);
        // Non-vacuity: the entities cover hundreds of pixels or thousands.
        expect(differing(terrain, want), view).toBeGreaterThan(view === "all" ? 3_000 : 400);
        wrong[view] = [];
        for (const [i, accuracy] of (["high", "fast"] as const).entries()) {
          const ours = await render(f, view, { accuracy });
          const d = differing(want, ours);
          wrong[view].push(d);
          withDiffArtifacts(
            {
              spec: "wasmFulgoraEntityParity",
              case: `${name}-${view}-${accuracy}`,
              game: { width: SIDE, height: SIDE, rgba: want },
              ours: { width: SIDE, height: SIDE, rgba: ours },
            },
            () => {
              if (process.env.SCRATCH) console.log(name, view, accuracy, d);
              else expect(d, `${name} ${view} ${accuracy}`).toBe(FROZEN[name][view][i]);
            },
          );
        }
      }
    }, 300000);
  }

  it("draws no cliff at continuity 0 and no scrap at size 0", async () => {
    const f = ARMS.default;
    const terrain = await render(f, "terrain");
    const off = { fulgoraScrapControls: { frequency: 1, size: 0 } };
    expect(await render(f, "resources", off)).toEqual(terrain);
    const has = (px: Uint8ClampedArray, [r, g, b]: readonly number[]) => {
      let n = 0;
      for (let i = 0; i < px.length; i += 4) {
        n += Number(px[i] === r && px[i + 1] === g && px[i + 2] === b);
      }
      return n;
    };
    expect(has(await render(f, "all"), CLIFF_COLOR)).toBeGreaterThan(1_000);
    const flat = { fulgoraCliffControls: { frequency: 1, continuity: 0 } };
    expect(has(await render(f, "all", flat), CLIFF_COLOR)).toBe(0);
  }, 120000);

  it("draws the same terrain and land mask at either accuracy", async () => {
    for (const view of ["terrain", "landmask"] as const) {
      const at = (accuracy: "high" | "fast") =>
        render(ARMS.default, view as View, { width: 128, height: 128, accuracy });
      expect(await at("fast")).toEqual(await at("high"));
    }
  }, 120000);

  it("stitches to the whole High render when cut into the app's tiles", async () => {
    const f = ARMS.moved;
    const full: ImageBox = {
      originX: f.window.x0,
      originY: f.window.y0,
      width: SIDE,
      height: SIDE,
      tilesPerPixel: 1,
    };
    const tiles = [];
    for (const t of planForPool(full, 6)) {
      const { dx, dy, ...box } = t;
      const data = await render(f, "all", { ...box, fullImage: full });
      tiles.push({ dx, dy, width: t.width, height: t.height, data });
    }
    expect(differing(stitchTiles(full, tiles), await render(f, "all"))).toBe(0);
  }, 300000);
});
