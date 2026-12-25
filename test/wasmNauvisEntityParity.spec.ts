import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { withDiffArtifacts } from "./diffArtifacts";
import { differing, expectedFrom as paintEntities, type Fixture } from "./nauvisEntityPaint";
import cliffsArm from "./fixtures/oracle-nauvis-real-surface-cliffs.seed123456.json";
import farArm from "./fixtures/oracle-nauvis-real-surface-far.seed123456.json";
import treesArm from "./fixtures/oracle-nauvis-real-surface-trees.seed123456.json";
import defaultArm from "./fixtures/oracle-nauvis-real-surface-entities-default.seed123456.json";
import enemiesArm from "./fixtures/oracle-nauvis-real-surface-enemies.seed123456.json";
import resourcesArm from "./fixtures/oracle-nauvis-real-surface-resources.seed123456.json";
import oreRichness from "./fixtures/oracle-nauvis-ore-richness.seed123456.json";
import oreOverlap from "./fixtures/oracle-nauvis-ore-overlap.seed123456.json";
import oilArm from "./fixtures/oracle-nauvis-real-surface-oil.seed123456.json";
import { planTiles, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
  type EngineExports,
} from "../src/noise/wasm/engine";
import type { NauvisRenderRequest } from "../src/noise/wasm/request";
import { RESOURCE_CATALOG } from "../src/noise/resources/resourceCatalog";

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
 * The resources arm, `oracle-nauvis-real-surface-resources.seed123456.json`,
 * is the map a player gets with the cliffs off (#16, slice 3, and #584):
 * the six resources too, each painted solid in its `map_color` over its
 * collision box. Every resource stands where the game's does. Its trees
 * differ from the game's by a few dozen: an ore removes the trees on its
 * tile with a roll from a random generator the whole surface shares, which
 * no preview can reproduce, and the engine takes the expected outcome. The
 * oil arm, `oracle-nauvis-real-surface-oil.seed123456.json`, is the same
 * over -2048..-1025, past the distance where a resource removes any tree,
 * and the engine draws all of it exactly.
 *
 * The cliffs arm, `oracle-nauvis-real-surface-cliffs.seed123456.json`, is
 * the trees arm with the cliffs on (#16, slice 4): each cliff painted solid
 * in its `map_color` over the tiles of its orientation's box AABB, after
 * the trees' blend. The cliffs block the trees and rocks, and the engine
 * draws all of it exactly. The far arm,
 * `oracle-nauvis-real-surface-far.seed123456.json`, is the map a player gets
 * over the oil arm's window, where spawners and worms of earlier chunks
 * destroy later chunks' cliffs; past the tree-removal distance, the engine
 * draws all of it exactly too.
 *
 * The default arm, `oracle-nauvis-real-surface-entities-default.seed123456.json`,
 * is the map a player gets. Every cliff stands where the game's does; a few
 * dozen trees differ, where the ores' tree-removal roll came out the other
 * way, so against it the counts below are frozen, not zero.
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

/** The resources arm: the cliffs off, everything else on. */
const RESOURCES_WINDOW = {
  ...DEFAULT_WINDOW,
  cliffContinuity: 0,
  cliffRichness: 0,
} as const satisfies NauvisRenderRequest;

/** The oil arm: the resources arm over -2048..-1025. */
const OIL_X0 = oilArm.window.x0;
const OIL_WINDOW = {
  ...RESOURCES_WINDOW,
  originX: OIL_X0,
  originY: OIL_X0,
} as const satisfies NauvisRenderRequest;

/** The cliffs arm: the trees arm with the cliffs on. */
const CLIFFS_WINDOW = {
  ...TREES_WINDOW,
  cliffContinuity: 1,
  cliffRichness: 1,
} as const satisfies NauvisRenderRequest;

/** The far arm: the map a player gets over -2048..-1025. */
const FAR_X0 = farArm.window.x0;
const FAR_WINDOW = {
  ...DEFAULT_WINDOW,
  originX: FAR_X0,
  originY: FAR_X0,
} as const satisfies NauvisRenderRequest;

/** The game's entities on `terrain`, over a window at `x0` on both axes. */
const expectedFrom = (
  f: Fixture,
  terrain: Uint8ClampedArray,
  layers: Omit<Parameters<typeof paintEntities>[3], "x0"> & { x0?: number },
): Uint8ClampedArray => paintEntities(f, SIDE, terrain, { x0: X0, ...layers });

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

  it("draws both in the all view", async () => {
    const terrain = await render({ ...TREES_WINDOW, view: "terrain" });
    const ours = await render({ ...TREES_WINDOW, view: "all" });
    const want = expectedFrom(treesArm as Fixture, terrain, { trees: true, rocks: true });
    grade("trees-arm-all", want, ours, 0);
  }, 300000);

  /**
   * The map a player gets: the default arm's trees and rocks. The differing
   * pixels are where the ores' tree-removal roll came out the other way;
   * `docs/rust-wasm-port.md` has the breakdown.
   */
  it("differs from the default map only where the ores' roll takes trees and rocks", async () => {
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

  it("differs from the default map's spawners and worms only where the ores' roll removed trees", async () => {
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

describe("Nauvis cliffs against a real surface", () => {
  it("grades the trees arm with the cliffs on, and the map a player gets far out", () => {
    for (const arm of [cliffsArm, farArm]) {
      expect(arm.surfaceSeed).toBe(SEED0);
      expect(arm.buildLine).toContain("Version: 2.1.23 ");
      expect(arm.cliffSettings).toEqual({
        name: "cliff",
        elevation0: 10,
        interval: 40,
        richness: 1,
        smoothing: 0,
        control: "nauvis_cliff",
      });
      expect((arm.controls as Record<string, { size: number }>)["nauvis_cliff"]?.size).toBe(1);
    }
    const controls = cliffsArm.controls as Record<string, { size: number }>;
    for (const n of ["enemy-base", "coal", "copper-ore", "iron-ore", "stone", "crude-oil"]) {
      expect(controls[n]?.size, n).toBe(0);
    }
    expect(cliffsArm.counts.cliff).toBe(1077);
    expect(farArm.counts.cliff).toBe(776);
    expect(cliffsArm.window.x0).toBe(X0);
    expect(farArm.window).toEqual(oilArm.window);
  });

  it.each([
    ["cliffs", CLIFFS_WINDOW, cliffsArm, X0],
    ["far", FAR_WINDOW, farArm, FAR_X0],
    ["default", DEFAULT_WINDOW, defaultArm, X0],
  ] as const)(
    "draws every cliff of the %s arm the game placed, at every pixel",
    async (label, window, arm, x0) => {
      const terrain = await render({ ...window, view: "terrain" });
      const ours = await render({ ...window, view: "cliffs" });
      const want = expectedFrom(arm as unknown as Fixture, terrain, {
        trees: false,
        rocks: false,
        cliffs: true,
        x0,
      });
      // Non-vacuity: the cliffs cover thousands of pixels.
      expect(differing(terrain, want)).toBe(CLIFF_PX[label]);
      grade(`${label}-arm-cliffs`, want, ours, 0);
    },
    300000,
  );

  it.each([
    ["cliffs", CLIFFS_WINDOW, cliffsArm, X0],
    ["far", FAR_WINDOW, farArm, FAR_X0],
    ["default", DEFAULT_WINDOW, defaultArm, X0],
  ] as const)(
    "draws the %s arm's all view, every pixel but where the ores' roll went the other way",
    async (label, window, arm, x0) => {
      const terrain = await render({ ...window, view: "terrain" });
      const ours = await render({ ...window, view: "all" });
      const on = label !== "cliffs";
      const want = expectedFrom(arm as unknown as Fixture, terrain, {
        trees: true,
        rocks: true,
        cliffs: true,
        enemies: on,
        resources: on,
        x0,
      });
      grade(`${label}-arm-all`, want, ours, CLIFF_ALL_PX[label]);
    },
    300000,
  );

  it("draws the cliffs arm's trees, which the cliffs block", async () => {
    const terrain = await render({ ...CLIFFS_WINDOW, view: "terrain" });
    const ours = await render(CLIFFS_WINDOW);
    grade(
      "cliffs-arm-trees",
      expectedFrom(cliffsArm as unknown as Fixture, terrain, { trees: true, rocks: false }),
      ours,
      0,
    );
    // The cliffs take 565 of the trees arm's trees.
    expect(differing(ours, await render(TREES_WINDOW))).toBe(2077);
  }, 300000);

  it("draws no cliff with the cliff control at size 0", async () => {
    const terrain = await render({ ...DEFAULT_WINDOW, view: "terrain" });
    expect(
      differing(terrain, await render({ ...DEFAULT_WINDOW, view: "cliffs", cliffContinuity: 0 })),
    ).toBe(0);
  }, 300000);
});

describe("Nauvis resources against a real surface", () => {
  it("is the map a player gets with the cliffs off, near spawn and far from it", () => {
    for (const arm of [resourcesArm, oilArm]) {
      expect(arm.surfaceSeed).toBe(SEED0);
      expect(arm.buildLine).toContain("Version: 2.1.23 ");
      const controls = arm.controls as Record<string, { size: number }>;
      expect(controls["nauvis_cliff"]?.size).toBe(0);
      for (const n of ["enemy-base", "coal", "copper-ore", "iron-ore", "stone", "crude-oil"]) {
        expect(controls[n]?.size, n).toBe(1);
      }
    }
    expect(resourcesArm.window.x0).toBe(X0);
    expect(oilArm.window.width).toBe(SIDE);
  });

  it.each([
    ["resources", RESOURCES_WINDOW, resourcesArm, X0],
    ["oil", OIL_WINDOW, oilArm, OIL_X0],
  ] as const)(
    "draws every resource of the %s arm the game placed, at every pixel",
    async (label, window, arm, x0) => {
      const terrain = await render({ ...window, view: "terrain" });
      const ours = await render({ ...window, view: "resources" });
      const want = expectedFrom(arm as unknown as Fixture, terrain, {
        trees: false,
        rocks: false,
        resources: true,
        x0,
      });
      // Non-vacuity: the ores and wells cover thousands of pixels.
      expect(differing(terrain, want)).toBe(RESOURCE_PX[label]);
      grade(`${label}-arm-resources`, want, ours, 0);
    },
    300000,
  );

  it.each([
    ["resources", RESOURCES_WINDOW, resourcesArm, X0],
    ["oil", OIL_WINDOW, oilArm, OIL_X0],
  ] as const)(
    "draws the %s arm's all view, every pixel but where the ores' roll went the other way",
    async (label, window, arm, x0) => {
      const terrain = await render({ ...window, view: "terrain" });
      const ours = await render({ ...window, view: "all" });
      const want = expectedFrom(arm as unknown as Fixture, terrain, {
        trees: true,
        rocks: true,
        enemies: true,
        resources: true,
        x0,
      });
      grade(`${label}-arm-all`, want, ours, ALL_PX[label]);
    },
    300000,
  );

  it("draws no resource with every resource control at size 0", async () => {
    const terrain = await render({ ...RESOURCES_WINDOW, view: "terrain" });
    expect(differing(terrain, await render({ ...TREES_WINDOW, view: "resources" }))).toBe(0);
  }, 300000);
});

/** The levers of one captured ore arm, by control name. */
type OreLevers = (typeof oreRichness.arms)["default"]["levers"];

/**
 * Tiles where our ore pass and the game hold the same ore; every other count is
 * zero. Beside each, what the arm counted without a rule: "extra" is ore drawn
 * where the game has none, without the richness rule of #632, and "wrong" is
 * another ore than the game's, when the pass kept the first in order (#635).
 */
const ORE_ARMS = [
  // 1 extra.
  ["default", oreRichness.window, oreRichness.arms.default, 1645],
  // 9 extra.
  ["poor", oreRichness.window, oreRichness.arms.poor, 1637],
  // 42 extra; 903 wrong.
  ["poor-overlap", oreRichness.window, oreRichness.arms["poor-overlap"], 16275],
  // 29 extra; 1,297 wrong.
  ["mixed-overlap", oreRichness.window, oreRichness.arms["mixed-overlap"], 16288],
  // 1,646 extra: every ore tile.
  ["zero", oreRichness.window, oreRichness.arms.zero, 0],
  // 634 wrong if uranium, the richer ore, could take a tile from the others.
  ["uranium-rich", oreOverlap.window, oreOverlap.arms["uranium-rich"], 11213],
] as const;

/**
 * The ore passes against real surfaces at chosen resource sliders
 * (`scripts/probes/nauvis-ore-richness`): an ore whose `floor(richness)` is 0
 * is not on the map (#632), and where ores overlap the game's one is drawn
 * (#635).
 *
 * Every tile of a window is graded: at 4 tiles per pixel, one render from each
 * of the 16 origins that a pixel's tile can have. At one tile per pixel, which
 * runs the game's own generator instead, one render holds every tile.
 */
describe("the Nauvis ores against a real surface, tile by tile", () => {
  const { names } = oreRichness;
  const colours = names.map((n) => RESOURCE_CATALOG.find((r) => r.name === n)!.mapColor);
  interface Box {
    x0: number;
    y0: number;
    width: number;
    height: number;
  }

  /** The ore we draw on each tile, as an index into `names`, or "." for none. */
  async function drawn(levers: OreLevers, box: Box, step: number): Promise<string[][]> {
    const rows = Array.from({ length: box.height }, () => Array<string>(box.width).fill("."));
    for (let oy = 0; oy < step; oy++) {
      for (let ox = 0; ox < step; ox++) {
        const req: NauvisRenderRequest = {
          ...RESOURCES_WINDOW,
          width: box.width / step,
          height: box.height / step,
          originX: box.x0 + ox,
          originY: box.y0 + oy,
          tilesPerPixel: step,
          resourceLevers: RESOURCE_CATALOG.map((entry) => {
            const l = levers[entry.controlName as keyof OreLevers];
            // Oil rolls and paints a 3 by 3 mark, so it cannot be graded by tile.
            const size = entry.name === "crude-oil" ? 0 : l.size;
            return [l.frequency, size, l.richness] as const;
          }),
        };
        const terrain = await render({ ...req, view: "terrain" });
        const ours = await render({ ...req, view: "resources" });
        for (let i = 0; i < ours.length; i += 4) {
          if ([0, 1, 2].every((k) => ours[i + k] === terrain[i + k])) continue;
          const c = colours.findIndex((rgb) => rgb.every((v, k) => v === ours[i + k]));
          const px = i / 4;
          const y = Math.floor(px / req.width) * step + oy;
          rows[y]![(px % req.width) * step + ox] = String(c);
        }
      }
    }
    return rows;
  }

  for (const step of [4, 1]) {
    it.each(ORE_ARMS)(
      `draws the game's ore on every tile of the %s arm at ${String(step)} tiles per pixel`,
      async (_, window, arm, same) => {
        for (const f of [oreRichness, oreOverlap]) {
          expect(f.buildLine).toContain("Version: 2.1.28 ");
          expect(f.mapSeed).toBe(SEED0);
          expect(f.names).toEqual(names);
        }
        const ours = await drawn(arm.levers, window, step);
        const got = { extra: 0, missing: 0, wrong: 0, same: 0 };
        // A short capture would leave tiles ungraded.
        expect(arm.rows).toHaveLength(window.height);
        for (const row of arm.rows) expect(row).toHaveLength(window.width);
        arm.rows.forEach((row, y) => {
          row.split("").forEach((game, x) => {
            const mine = ours[y]![x]!;
            if (mine === game) got.same += game === "." ? 0 : 1;
            else got[game === "." ? "extra" : mine === "." ? "missing" : "wrong"] += 1;
          });
        });
        expect(got).toEqual({ extra: 0, missing: 0, wrong: 0, same });
      },
      120000,
    );
  }

  /**
   * At the edge of a patch the probability is between 0 and 1, and the game
   * gives the tile to the ore at 1 even where the other is far richer.
   */
  it("gives a tile to the higher probability before the higher richness", async () => {
    const wrong: unknown[] = [];
    let graded = 0;
    for (const name of ["edge-iron", "edge-copper", "edge-coal", "edge-stone"] as const) {
      const arm = oreOverlap.arms[name];
      for (const [x, y, ore] of arm.tiles as [number, number, string | null, number][]) {
        for (const step of [4, 1]) {
          const side = step * 32;
          // A chunk-aligned box, with the tile on a pixel of the first origin.
          const box = {
            x0: Math.floor(x / 32) * 32 + (((x % step) + step) % step),
            y0: Math.floor(y / 32) * 32 + (((y % step) + step) % step),
            width: side,
            height: side,
          };
          const mine = (await drawn(arm.levers, box, step))[y - box.y0]![x - box.x0]!;
          const got = mine === "." ? null : names[Number(mine)];
          if (got !== ore) wrong.push([name, step, x, y, got, ore]);
          graded += ore === null ? 0 : 1;
        }
      }
    }
    expect(wrong).toEqual([]);
    expect(graded).toBe(2 * 20);
  }, 120000);

  it("draws no ore and no well with every richness at 0, as the game places none", async () => {
    expect(oreRichness.arms.zero.census).toEqual({});
    const zoomed = {
      ...RESOURCES_WINDOW,
      width: SIDE / 2,
      height: SIDE / 2,
      tilesPerPixel: 2,
    } as const;
    const terrain = await render({ ...zoomed, view: "terrain" });
    // Non-vacuity: at the default richness the window holds ores and wells.
    const oil = RESOURCE_CATALOG.find((r) => r.name === "crude-oil")!.mapColor;
    const normal = await render({ ...zoomed, view: "resources" });
    let oilPx = 0;
    for (let i = 0; i < normal.length; i += 4) {
      if (oil.every((v, k) => normal[i + k] === v)) oilPx++;
    }
    expect(oilPx).toBe(27);
    const none = await render({
      ...zoomed,
      view: "resources",
      resourceLevers: RESOURCE_CATALOG.map(() => [1, 1, 0] as const),
    });
    expect(differing(terrain, none)).toBe(0);
  }, 120000);
});

/** Pixels where the default map's trees differ from ours: the ores' roll. */
const DEFAULT_TREE_PX = 104;
/** Pixels where the default map's rocks differ from ours. */
const DEFAULT_ROCK_PX = 0;
/** Pixels each arm's cliffs cover, painted on its terrain, over the tiles the map paints (#84). */
const CLIFF_PX = { cliffs: 12477, far: 8318, default: 12365 } as const;
/**
 * Pixels where each arm's `all` view differs from the game at High: the
 * trees the ores' roll removed or kept against the expected outcome, and
 * what that moved (none on the cliffs arm, which has no resource, or far
 * out, past the removal distance). The default was 75 until #535: the ore used
 * to be painted over those trees, and the map draws some of them on top. Each
 * of the 124 also differs in the `trees` or `enemies` view.
 */
const CLIFF_ALL_PX = { cliffs: 0, far: 0, default: 124 } as const;
/** Pixels the enemies arm's 91 spawners and worms cover. */
const ENEMY_ARM_ENEMY_PX = 1466;
/** Pixels where the default map's spawners and worms differ from ours. */
const DEFAULT_ENEMY_PX = 40;
/** Pixels each resources view covers: the arm's resources painted on its terrain. */
const RESOURCE_PX = { resources: 9321, oil: 12742 } as const;
/**
 * Pixels where each arm's `all` view differs from the game at High: the trees
 * the ores' roll removed or kept against the expected outcome, and what
 * that moved (0 for the oil arm, past the removal distance).
 */
const ALL_PX = { resources: 147, oil: 0 } as const;

/**
 * Pixels where each Fast view differs from the real surface (#589): the
 * trees arm's `trees`, `rocks` and `all` (High: 0 each), and the default
 * map's trees (High: `DEFAULT_TREE_PX`).
 */
const FAST_PX = { trees: 307, rocks: 35, all: 329, defaultTrees: 405 } as const;
/** The same for the enemies arm's `enemies` and `all` views (High: 0 each). */
const FAST_ENEMY_PX = { enemies: 8, all: 329 } as const;
/**
 * The same for the `resources` and `all` views of the resources and oil arms
 * (High: 0 for `resources`, `ALL_PX` for `all`).
 */
const FAST_RESOURCE_PX = {
  resources: { resources: 8, all: 470 },
  oil: { resources: 7, all: 1075 },
} as const;
/**
 * The same for the cliffs arm's `cliffs` and `all` views and the far arm's
 * `all` (High: 0 each), and the default map's `cliffs` and `all` (High: 0
 * and `CLIFF_ALL_PX.default`). All five fell with #606 (from 150, 475, 1122,
 * 150 and 544): Fast no longer places cliffs with no tiles under them past the
 * window, which trimmed the cliffs at its edge. Each moved by two with #84, from
 * 128, 449, 1119, 128 and 567: the same cliffs are wrong, over the map's tiles.
 */
const FAST_CLIFF_PX = {
  cliffs: 126,
  all: 447,
  far: 1121,
  defaultCliffs: 126,
  defaultAll: 565,
} as const;
/** Pixels where sixteen Fast 256-pixel tiles differ from one Fast render. */
const FAST_SEAM_PX_256 = { trees: 1278, rocks: 155, cliffs: 224 } as const;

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

  it.each([
    ["resources", RESOURCES_WINDOW, resourcesArm, X0],
    ["oil", OIL_WINDOW, oilArm, OIL_X0],
  ] as const)(
    "the resources and all views differ from the %s arm at their frozen counts",
    async (label, window, arm, x0) => {
      const terrain = await render({ ...window, view: "terrain" });
      const got = [];
      for (const view of ["resources", "all"] as const) {
        const fast = await render({ ...window, view, accuracy: "fast" });
        const all = view === "all";
        const want = expectedFrom(arm as unknown as Fixture, terrain, {
          trees: all,
          rocks: all,
          enemies: all,
          resources: true,
          x0,
        });
        got.push(differing(want, fast));
      }
      expect(got).toEqual([FAST_RESOURCE_PX[label].resources, FAST_RESOURCE_PX[label].all]);
    },
    300000,
  );

  it("the cliffs and all views differ from the cliffs, far and default arms at their frozen counts", async () => {
    const got = [];
    for (const [window, arm, x0, view, all] of [
      [CLIFFS_WINDOW, cliffsArm, X0, "cliffs", false],
      [CLIFFS_WINDOW, cliffsArm, X0, "all", true],
      [FAR_WINDOW, farArm, FAR_X0, "all", true],
      [DEFAULT_WINDOW, defaultArm, X0, "cliffs", false],
      [DEFAULT_WINDOW, defaultArm, X0, "all", true],
    ] as const) {
      const terrain = await render({ ...window, view: "terrain" });
      const fast = await render({ ...window, view, accuracy: "fast" });
      const on = all && arm !== cliffsArm;
      const want = expectedFrom(arm as unknown as Fixture, terrain, {
        trees: all,
        rocks: all,
        cliffs: true,
        enemies: on,
        resources: on,
        x0,
      });
      got.push(differing(want, fast));
    }
    expect(got).toEqual([
      FAST_CLIFF_PX.cliffs,
      FAST_CLIFF_PX.all,
      FAST_CLIFF_PX.far,
      FAST_CLIFF_PX.defaultCliffs,
      FAST_CLIFF_PX.defaultAll,
    ]);
  }, 300000);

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

  for (const view of ["trees", "rocks", "cliffs"] as const) {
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
    ["resources", 256],
    ["cliffs", 128],
    ["all", 256],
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
