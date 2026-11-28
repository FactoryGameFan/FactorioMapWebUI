import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { withDiffArtifacts } from "./diffArtifacts";
import treesArm from "./fixtures/oracle-nauvis-real-surface-trees.seed123456.json";
import defaultArm from "./fixtures/oracle-nauvis-real-surface-entities-default.seed123456.json";
import enemiesArm from "./fixtures/oracle-nauvis-real-surface-enemies.seed123456.json";
import { planTiles, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
  type EngineExports,
} from "../src/noise/wasm/engine";
import type { NauvisRenderRequest } from "../src/noise/wasm/request";

/**
 * **Tier 3 for Nauvis's rocks and trees (#16), against a REAL surface.**
 *
 * The reference is `oracle-nauvis-real-surface-trees.seed123456.json`: every
 * fish, rock and tree on a generated Nauvis surface at map seed 123456 over
 * -512..511, at its exact position, with the resources, enemies and cliffs
 * switched off so that nothing later in the stream can take their place
 * (`scripts/probes/nauvis-real-surface-entities`). The engine places them with
 * the game's per-chunk generator and the apply step's collision, in columns
 * order, which the game's map preview skips.
 *
 * The render paints each tree and rock over the tiles of its collision box,
 * so the expected picture is OUR terrain render with the GAME's trees and
 * rocks painted on it by the same rule. A pixel that differs is an entity in
 * the wrong place, a missing one or an extra one. The terrain itself is graded
 * in `wasmNauvisRenderParity.spec.ts`. By position the Rust tests replay the
 * same surface: `nauvis_trees_replay_the_real_surface` in
 * `crates/fmw-noise/src/fixtures/nauvis_entities.rs`.
 *
 * The enemies arm, `oracle-nauvis-real-surface-enemies.seed123456.json`, is
 * the same surface with the enemy control at its default (#16, slice 2): the
 * spawners and worms too, painted solid over their collision boxes. Its
 * trees differ from the trees arm's by one: a spawner of an earlier chunk
 * blocks a tree-09, and a dead-dry-hairy-tree stands there instead.
 *
 * The default arm, `oracle-nauvis-real-surface-entities-default.seed123456.json`,
 * is the map a player gets. Its trees and rocks differ from the trees arm
 * where its cliffs block them and its ores remove trees, neither of which the
 * engine does yet, so against it the counts below are frozen, not zero. So do
 * four of its spawners and worms, which stand where an ore removed the trees
 * that block them in the enemies arm.
 */
const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");

let cachedEngine: EngineExports | undefined;
async function engine(): Promise<EngineExports> {
  cachedEngine ??= await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
  return cachedEngine;
}

const SEED0 = 123456;
const SIDE = treesArm.window.width;
const X0 = treesArm.window.x0;

/** Every lever at the game's default: the map a player gets. */
const DEFAULT_WINDOW = {
  planet: "nauvis",
  view: "trees",
  seed0: SEED0,
  width: SIDE,
  height: SIDE,
  originX: X0,
  originY: X0,
  tilesPerPixel: 1,
  waterLevel: 0,
  segmentationMultiplier: 1,
  moistureFrequency: 1,
  moistureBias: 0,
  auxFrequency: 1,
  auxBias: 0,
  startingAreaMoistureSize: 1,
  startingAreaMoistureFrequency: 1,
  startingAreaRadius: 150,
  temperatureFrequency: 1,
  temperatureBias: 0,
  treesFrequency: 1,
  treesSize: 1,
  rocksFrequency: 1,
  rocksSize: 1,
  enemyFrequency: 1,
  enemySize: 1,
  cliffFrequency: 1,
  cliffContinuity: 1,
  cliffElevation0: 10,
  cliffElevationInterval: 40,
  cliffRichness: 1,
  resourceLevers: [
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
  ],
} as const satisfies NauvisRenderRequest;

/** The trees arm: the resources, enemies and cliffs off. */
const TREES_WINDOW = {
  ...DEFAULT_WINDOW,
  enemySize: 0,
  cliffContinuity: 0,
  cliffRichness: 0,
  resourceLevers: [
    [1, 0, 1],
    [1, 0, 1],
    [1, 0, 1],
    [1, 0, 1],
    [1, 0, 1],
    [1, 0, 1],
  ],
} as const satisfies NauvisRenderRequest;

/** The enemies arm: the resources and cliffs off, the enemies on. */
const ENEMIES_WINDOW = { ...TREES_WINDOW, enemySize: 1 } as const satisfies NauvisRenderRequest;

/** The chart's default tree colour, blended at 102 / 256 once per tree. */
const TREE_BLEND: readonly number[] = [48, 99, 48];
/** The three rocks' `map_color`, painted solid. */
const ROCK: readonly number[] = [129, 105, 78];
/** The Nauvis enemy colour, `ENEMY_MAP_COLOR`, painted solid over a spawner or worm. */
const ENEMY: readonly number[] = [255, 26, 26];

type Autoplacer = { name: string; type: string; collisionBox: number[] };
type Fixture = { names: string[]; entities: number[][]; autoplacers: Autoplacer[] };

/** Each tree's and rock's collision box, in 1/256 tile, from the game's facts. */
const BOXES = new Map(
  (treesArm.autoplacers as Autoplacer[]).map((a) => [
    a.name,
    { box: a.collisionBox.map((v) => Math.round(v * 256)), tree: a.type === "tree" },
  ]),
);
const isTree = (name: string) => BOXES.get(name)?.tree === true;
const isRock = (name: string) => ["huge-rock", "big-rock", "big-sand-rock"].includes(name);
const isEnemy = (name: string) => name.endsWith("-spawner") || name.endsWith("-worm-turret");

/**
 * `terrain` with a fixture's trees (when `trees`), then rocks (when `rocks`),
 * then spawners and worms (when `enemies`) painted on it, each over the tiles
 * `floor(left)` to `ceil(right) - 1` of its collision box, as the module
 * paints them: trees first, blended, then rocks and enemies, solid.
 */
function expectedFrom(
  f: Fixture,
  terrain: Uint8ClampedArray,
  { trees, rocks, enemies = false }: { trees: boolean; rocks: boolean; enemies?: boolean },
): Uint8ClampedArray {
  const out = terrain.slice();
  const paint = (keep: (name: string) => boolean, blend: boolean, solid = ROCK) => {
    for (const [k, x, y] of f.entities) {
      const name = f.names[k as number] as string;
      if (!keep(name)) continue;
      const [l, t, r, b] = BOXES.get(name)!.box as [number, number, number, number];
      const fx0 = Math.floor(((x as number) + l) / 256);
      const fx1 = Math.floor(((x as number) + r - 1) / 256);
      const fy0 = Math.floor(((y as number) + t) / 256);
      const fy1 = Math.floor(((y as number) + b - 1) / 256);
      for (let ty = Math.max(fy0, X0); ty <= Math.min(fy1, X0 + SIDE - 1); ty++) {
        for (let tx = Math.max(fx0, X0); tx <= Math.min(fx1, X0 + SIDE - 1); tx++) {
          const p = ((ty - X0) * SIDE + (tx - X0)) * 4;
          for (let c = 0; c < 3; c++) {
            const want = (blend ? TREE_BLEND : solid)[c] as number;
            out[p + c] = blend ? ((256 - 102) * (out[p + c] as number) + 102 * want) >> 8 : want;
          }
        }
      }
    }
  };
  if (trees) paint(isTree, true);
  if (rocks) paint(isRock, false);
  if (enemies) paint(isEnemy, false, ENEMY);
  return out;
}

function differing(a: ArrayLike<number>, b: ArrayLike<number>): number {
  let n = 0;
  for (let i = 0; i < a.length; i += 4) {
    if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++;
  }
  return n;
}

const renders = new Map<string, Uint8ClampedArray>();
async function render(req: NauvisRenderRequest): Promise<Uint8ClampedArray> {
  const key = JSON.stringify(req);
  let got = renders.get(key);
  if (got === undefined) {
    got = renderThroughWasm(await engine(), req).slice();
    renders.set(key, got);
  }
  return got;
}

/** Compare one render against a painted fixture, with diff artifacts on failure. */
function grade(label: string, want: Uint8ClampedArray, ours: Uint8ClampedArray, n: number): void {
  const d = differing(want, ours);
  withDiffArtifacts(
    {
      spec: "wasmNauvisEntityParity",
      case: label,
      game: { width: SIDE, height: SIDE, rgba: want },
      ours: { width: SIDE, height: SIDE, rgba: ours },
    },
    () => {
      expect(d).toBe(n);
    },
  );
}

describe("Nauvis rocks and trees against a real surface", () => {
  it("is a fresh surface at the map seed with the resources, enemies and cliffs off", () => {
    expect(treesArm.surfaceSeed).toBe(SEED0);
    expect(treesArm.buildLine).toContain("Version: 2.1.23 ");
    for (const n of ["enemy-base", "nauvis_cliff", "coal", "copper-ore", "iron-ore", "stone"]) {
      expect((treesArm.controls as Record<string, { size: number }>)[n]?.size, n).toBe(0);
    }
    expect(defaultArm.surfaceSeed).toBe(SEED0);
  });

  it("draws every tree the game placed, at every pixel", async () => {
    const terrain = await render({ ...TREES_WINDOW, view: "terrain" });
    const ours = await render(TREES_WINDOW);
    const want = expectedFrom(treesArm as Fixture, terrain, { trees: true, rocks: false });
    // Non-vacuity: the trees cover a large part of the window.
    expect(differing(terrain, want)).toBeGreaterThan(30_000);
    grade("trees-arm-trees", want, ours, 0);
  }, 300000);

  it("draws every rock the game placed, at every pixel", async () => {
    const terrain = await render({ ...TREES_WINDOW, view: "terrain" });
    const ours = await render({ ...TREES_WINDOW, view: "rocks" });
    const want = expectedFrom(treesArm as Fixture, terrain, { trees: false, rocks: true });
    expect(differing(terrain, want)).toBeGreaterThan(2_000);
    grade("trees-arm-rocks", want, ours, 0);
  }, 300000);

  it("draws both in the all view, trees under rocks", async () => {
    const terrain = await render({ ...TREES_WINDOW, view: "terrain" });
    const ours = await render({ ...TREES_WINDOW, view: "all" });
    const want = expectedFrom(treesArm as Fixture, terrain, { trees: true, rocks: true });
    grade("trees-arm-all", want, ours, 0);
  }, 300000);

  /**
   * The map a player gets: the same engine output (it does not yet model the
   * cliffs or the ores' tree removal) against the default arm's trees and
   * rocks. The differing pixels are where a default-map cliff stands or an
   * ore removed a tree; `docs/rust-wasm-port.md` has the breakdown.
   */
  it("differs from the default map only where its cliffs and ores take trees and rocks", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    const trees = await render(DEFAULT_WINDOW);
    const rocks = await render({ ...DEFAULT_WINDOW, view: "rocks" });
    const f = defaultArm as unknown as Fixture;
    grade(
      "default-arm-trees",
      expectedFrom(f, terrain, { trees: true, rocks: false }),
      trees,
      DEFAULT_TREE_PX,
    );
    grade(
      "default-arm-rocks",
      expectedFrom(f, terrain, { trees: false, rocks: true }),
      rocks,
      DEFAULT_ROCK_PX,
    );
  }, 300000);

  it("is the same surface with the enemies on", () => {
    expect(enemiesArm.surfaceSeed).toBe(SEED0);
    expect(enemiesArm.buildLine).toContain("Version: 2.1.23 ");
    const controls = enemiesArm.controls as Record<string, { size: number }>;
    expect(controls["enemy-base"]?.size).toBe(1);
    for (const n of ["nauvis_cliff", "coal", "copper-ore", "iron-ore", "stone", "crude-oil"]) {
      expect(controls[n]?.size, n).toBe(0);
    }
  });

  it("draws every spawner and worm the game placed, at every pixel", async () => {
    const terrain = await render({ ...ENEMIES_WINDOW, view: "terrain" });
    const ours = await render({ ...ENEMIES_WINDOW, view: "enemies" });
    const want = expectedFrom(enemiesArm as Fixture, terrain, {
      trees: false,
      rocks: false,
      enemies: true,
    });
    // Non-vacuity: 46 spawners and 45 worms.
    expect(differing(terrain, want)).toBe(ENEMY_ARM_ENEMY_PX);
    grade("enemies-arm-enemies", want, ours, 0);
  }, 300000);

  it("draws the trees, rocks and enemies of the enemies arm in the all view", async () => {
    const terrain = await render({ ...ENEMIES_WINDOW, view: "terrain" });
    const ours = await render({ ...ENEMIES_WINDOW, view: "all" });
    const want = expectedFrom(enemiesArm as Fixture, terrain, {
      trees: true,
      rocks: true,
      enemies: true,
    });
    grade("enemies-arm-all", want, ours, 0);
    // The trees view places the enemies too: one of its trees is the one a
    // spawner's earlier chunk leaves room for.
    const trees = await render({ ...ENEMIES_WINDOW, view: "trees" });
    grade(
      "enemies-arm-trees",
      expectedFrom(enemiesArm as Fixture, terrain, { trees: true, rocks: false }),
      trees,
      0,
    );
    expect(differing(trees, await render(TREES_WINDOW))).toBeGreaterThan(0);
  }, 300000);

  it("differs from the default map's spawners and worms only where its ores removed trees", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    const ours = await render({ ...DEFAULT_WINDOW, view: "enemies" });
    const want = expectedFrom(defaultArm as unknown as Fixture, terrain, {
      trees: false,
      rocks: false,
      enemies: true,
    });
    grade("default-arm-enemies", want, ours, DEFAULT_ENEMY_PX);
  }, 300000);

  it("draws no spawner or worm with the enemy control at size 0", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    expect(
      differing(terrain, await render({ ...DEFAULT_WINDOW, view: "enemies", enemySize: 0 })),
    ).toBe(0);
  }, 300000);

  it("draws no tree with the trees control at size 0, and no rock with the rocks control at size 0", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    expect(differing(terrain, await render({ ...DEFAULT_WINDOW, treesSize: 0 }))).toBe(0);
    expect(
      differing(terrain, await render({ ...DEFAULT_WINDOW, view: "rocks", rocksSize: 0 })),
    ).toBe(0);
  }, 300000);
});

/** Pixels where the default map's trees differ from ours. */
const DEFAULT_TREE_PX = 3034;
/** Pixels where the default map's rocks differ from ours. */
const DEFAULT_ROCK_PX = 78;
/** Pixels the enemies arm's 91 spawners and worms cover. */
const ENEMY_ARM_ENEMY_PX = 1466;
/** Pixels where the default map's spawners and worms differ from ours. */
const DEFAULT_ENEMY_PX = 65;

/**
 * Pixels where each Fast view differs from the real surface (#589): the
 * trees arm's `trees`, `rocks` and `all` (High: 0 each), and the default
 * map's trees (High: `DEFAULT_TREE_PX`).
 */
const FAST_PX = { trees: 307, rocks: 35, all: 329, defaultTrees: 3335 } as const;
/** The same for the enemies arm's `enemies` and `all` views (High: 0 each). */
const FAST_ENEMY_PX = { enemies: 8, all: 329 } as const;
/** Pixels where sixteen Fast 256-pixel tiles differ from one Fast render. */
const FAST_SEAM_PX_256 = { trees: 1273, rocks: 155 } as const;

/**
 * **The app's Fast setting (#589).** Fast places only the window's own
 * chunks, with no ring and no correction margin. Every test above grades
 * High; these freeze what Fast gives up against the same captures.
 */
describe("the Fast accuracy setting", () => {
  it.each(["trees", "rocks", "all"] as const)(
    "the %s view differs from the trees arm at its frozen count",
    async (view) => {
      const terrain = await render({ ...TREES_WINDOW, view: "terrain" });
      const fast = await render({ ...TREES_WINDOW, view, accuracy: "fast" });
      const want = expectedFrom(treesArm as Fixture, terrain, {
        trees: view !== "rocks",
        rocks: view !== "trees",
      });
      expect(differing(want, fast)).toBe(FAST_PX[view]);
    },
    300000,
  );

  it.each(["enemies", "all"] as const)(
    "the %s view differs from the enemies arm at its frozen count",
    async (view) => {
      const terrain = await render({ ...ENEMIES_WINDOW, view: "terrain" });
      const fast = await render({ ...ENEMIES_WINDOW, view, accuracy: "fast" });
      const want = expectedFrom(enemiesArm as Fixture, terrain, {
        trees: view === "all",
        rocks: view === "all",
        enemies: true,
      });
      expect(differing(want, fast)).toBe(FAST_ENEMY_PX[view]);
    },
    300000,
  );

  it("the trees view differs from the default map at its frozen count", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    const fast = await render({ ...DEFAULT_WINDOW, accuracy: "fast" });
    const want = expectedFrom(defaultArm as unknown as Fixture, terrain, {
      trees: true,
      rocks: false,
    });
    expect(differing(want, fast)).toBe(FAST_PX.defaultTrees);
  }, 300000);

  it("leaves the terrain view as it is", async () => {
    const req = { ...DEFAULT_WINDOW, view: "terrain", width: 256, height: 256 } as const;
    expect(await render({ ...req, accuracy: "fast" })).toEqual(await render(req));
  }, 300000);

  for (const view of ["trees", "rocks"] as const) {
    it(`stitches sixteen 256-pixel tiles of the ${view} view to the frozen seam count`, async () => {
      const e = await engine();
      const FULL: ImageBox = {
        originX: X0,
        originY: X0,
        width: SIDE,
        height: SIDE,
        tilesPerPixel: 1,
      };
      const req = { ...DEFAULT_WINDOW, view, accuracy: "fast", ...FULL } as const;
      const whole = await render(req);
      const tiles = planTiles(FULL, 256).map((t) => ({
        ...t,
        data: renderThroughWasm(e, {
          ...req,
          originX: t.originX,
          originY: t.originY,
          width: t.width,
          height: t.height,
        }).slice(),
      }));
      expect(tiles).toHaveLength(16);
      expect(differing(stitchTiles(FULL, tiles), whole)).toBe(FAST_SEAM_PX_256[view]);
    }, 300000);
  }
});

describe("tiling the whole window at the app's tile sizes", () => {
  /**
   * The app renders in worker tiles, and each generates its own ring of
   * chunks and corrected tiles, so the whole 1024 window cut into tiles must
   * stitch to the single render byte for byte. The `all` composite's seams,
   * where the older overlays need the tiler's sweep boxes, are graded at the
   * app's own plans in `tiledEqualityAppGeometry.spec.ts`.
   */
  for (const [view, size] of [
    ["trees", 128],
    ["rocks", 256],
    ["enemies", 256],
  ] as const) {
    it(`stitches ${String(size)}-pixel tiles of the ${view} view to the whole render`, async () => {
      const e = await engine();
      const FULL: ImageBox = {
        originX: X0,
        originY: X0,
        width: SIDE,
        height: SIDE,
        tilesPerPixel: 1,
      };
      const req = { ...DEFAULT_WINDOW, view, ...FULL } as const;
      const whole = await render(req);
      const tiles = planTiles(FULL, size).map((t) => ({
        ...t,
        data: renderThroughWasm(e, {
          ...req,
          originX: t.originX,
          originY: t.originY,
          width: t.width,
          height: t.height,
        }).slice(),
      }));
      expect(stitchTiles(FULL, tiles)).toEqual(whole);
    }, 300000);
  }
});
