import { readFileSync } from "node:fs";
import { join } from "node:path";

import { beforeAll, describe, it, expect } from "vite-plus/test";
import {
  cliffCellQueryBox,
  runRenderRequest,
  type ElevationRenderRequest,
} from "../src/noise/preview/elevationRenderRequest";
import { compileEngine, instantiateEngine, type EngineExports } from "../src/noise/wasm/engine";
import { ACCURACY, ACCURACY_OFFSET, COMMON_BYTES, VIEW } from "../src/noise/wasm/request";
import { RESOURCE_CATALOG } from "../src/noise/resources/resourceCatalog";
import { ENEMY_MAP_COLOR } from "../src/noise/enemies/enemyCatalog";
import { CLIFF_MAP_COLOR } from "../src/noise/cliffs/cliffCatalog";
import { ROCK_MAP_COLOR } from "../src/noise/rocks/rockCatalog";
import { SCRAP_MAP_COLOR } from "../src/noise/resources/fulgoraResourceCatalog";
import { PLANET_CAPABILITIES, type PlanetCapability } from "../src/model/planetCapabilities";
import type { Planet } from "../src/model/planets";

const REQ: ElevationRenderRequest = {
  id: 7,
  seed0: 123456,
  width: 8,
  height: 6,
  originX: -16,
  originY: -16,
  tilesPerPixel: 4,
  waterLevel: 0,
  segmentationMultiplier: 1,
  startingPositions: [{ x: 0, y: 0 }],
};

/**
 * The engine every Nauvis and Vulcanus render below needs as of #227.
 *
 * These are behavioural rows rather than parity rows - they ask what the
 * renderer draws, not whether two renderers agree - so they simply move onto
 * the surviving path. Fulgora still renders in TypeScript (#363), and passing
 * an engine to a Fulgora request is harmless: only the branches that need one
 * ask for it.
 */
let engine: EngineExports;

beforeAll(async () => {
  const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");
  engine = await instantiateEngine(await compileEngine(readFileSync(wasmPath)));
});

describe("runRenderRequest", () => {
  it("echoes id/width/height and returns an RGBA buffer of the right size", () => {
    const r = runRenderRequest(REQ, engine);
    expect(r.id).toBe(7);
    expect(r.width).toBe(8);
    expect(r.height).toBe(6);
    expect(r.buffer.byteLength).toBe(8 * 6 * 4);
  });

  it("view 'resources' overlays ore on the terrain (differs from terrain only where ore is)", () => {
    // 32x32 px at 16 tiles/px over world [512, 1024) - a region with patches.
    const terrainReq: ElevationRenderRequest = {
      id: 11,
      seed0: 123456,
      width: 32,
      height: 32,
      originX: 512,
      originY: 512,
      tilesPerPixel: 16,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "terrain",
    };
    const terrain = new Uint8ClampedArray(runRenderRequest(terrainReq, engine).buffer);
    const withOre = new Uint8ClampedArray(
      runRenderRequest({ ...terrainReq, view: "resources" }, engine).buffer,
    );

    const catalogColors = new Set(RESOURCE_CATALOG.map((r) => r.mapColor.join(",")));
    let differing = 0;
    for (let i = 0; i < terrain.length; i += 4) {
      const same =
        terrain[i] === withOre[i] &&
        terrain[i + 1] === withOre[i + 1] &&
        terrain[i + 2] === withOre[i + 2] &&
        terrain[i + 3] === withOre[i + 3];
      if (same) continue;
      differing++;
      // A differing pixel must be an opaque catalog color (the overlay).
      expect(withOre[i + 3]).toBe(255);
      expect(catalogColors.has(`${withOre[i]},${withOre[i + 1]},${withOre[i + 2]}`)).toBe(true);
    }
    expect(differing).toBeGreaterThan(0); // ore appears
    expect(differing).toBeLessThan(32 * 32); // but not everywhere
  });

  it("view 'resources' never paints ore over water (terrain water pixels are preserved)", () => {
    // A large view that includes open water; every pixel the terrain drew as
    // deepwater/water must be byte-identical in the resources render (ore excluded).
    const terrainReq: ElevationRenderRequest = {
      id: 13,
      seed0: 2883961880,
      width: 128,
      height: 128,
      originX: -512,
      originY: -512,
      tilesPerPixel: 8,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "terrain",
    };
    const terrain = new Uint8ClampedArray(runRenderRequest(terrainReq, engine).buffer);
    const withOre = new Uint8ClampedArray(
      runRenderRequest({ ...terrainReq, view: "resources" }, engine).buffer,
    );
    const water = new Set([
      [38, 64, 73].join(","), // deepwater
      [51, 83, 95].join(","), // water
    ]);
    let waterPixels = 0;
    for (let i = 0; i < terrain.length; i += 4) {
      if (!water.has(`${terrain[i]},${terrain[i + 1]},${terrain[i + 2]}`)) continue;
      waterPixels++;
      // unchanged: same bytes as the terrain render
      expect([withOre[i], withOre[i + 1], withOre[i + 2], withOre[i + 3]]).toEqual([
        terrain[i],
        terrain[i + 1],
        terrain[i + 2],
        terrain[i + 3],
      ]);
    }
    expect(waterPixels).toBeGreaterThan(0); // the view really does contain water
  });

  it("view 'resources' forwards resourceControls (iron size 0 removes iron pixels)", () => {
    const base: ElevationRenderRequest = {
      id: 12,
      seed0: 123456,
      width: 32,
      height: 32,
      originX: 512,
      originY: 512,
      tilesPerPixel: 16,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "resources",
    };
    const iron = RESOURCE_CATALOG.find((r) => r.name === "iron-ore")!;
    const ironColor = iron.mapColor.join(",");
    const countIron = (buf: Uint8ClampedArray): number => {
      let n = 0;
      for (let i = 0; i < buf.length; i += 4) {
        if (`${buf[i]},${buf[i + 1]},${buf[i + 2]}` === ironColor && buf[i + 3] === 255) n++;
      }
      return n;
    };
    const withIron = new Uint8ClampedArray(runRenderRequest(base, engine).buffer);
    const noIron = new Uint8ClampedArray(
      runRenderRequest(
        {
          ...base,
          resourceControls: { "iron-ore": { frequency: 1, size: 0, richness: 1 } },
        },
        engine,
      ).buffer,
    );
    expect(countIron(withIron)).toBeGreaterThan(0);
    expect(countIron(noIron)).toBe(0);
  });

  it("view 'enemies' overlays enemy-base placements on the terrain", () => {
    // 32x32 px at 1 tile/px over world [1000,1032) x [1040,1072) - inside a base
    // spot (5 placements, 45 painted pixels at seed 123456). This used to be a
    // 1x1 image at the same origin, which worked while the overlay thresholded
    // `enemy_base_probability`; a roll places ~1 spawner per few hundred tiles, so
    // a single pixel is no longer a reliable hit. Widened rather than moved, and
    // the assertion is "some pixels changed and every changed pixel is exactly
    // ENEMY_MAP_COLOR" rather than a pixel count.
    const req: ElevationRenderRequest = {
      id: 14,
      seed0: 123456,
      width: 32,
      height: 32,
      originX: 1000,
      originY: 1040,
      tilesPerPixel: 1,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "enemies",
      enemyControls: { frequency: 1, size: 1 },
    };
    const terrain = new Uint8ClampedArray(
      runRenderRequest({ ...req, view: "terrain" }, engine).buffer,
    );
    const withEnemies = new Uint8ClampedArray(runRenderRequest(req, engine).buffer);
    expect(Array.from(withEnemies)).not.toEqual(Array.from(terrain));
    let changed = 0;
    for (let i = 0; i < terrain.length; i += 4) {
      if (
        withEnemies[i] === terrain[i] &&
        withEnemies[i + 1] === terrain[i + 1] &&
        withEnemies[i + 2] === terrain[i + 2]
      )
        continue;
      changed++;
      expect([withEnemies[i], withEnemies[i + 1], withEnemies[i + 2], withEnemies[i + 3]]).toEqual([
        ...ENEMY_MAP_COLOR,
        255,
      ]);
    }
    expect(changed).toBeGreaterThan(0);
  });

  it("view 'cliffs' overlays the cliff footprint on the terrain", () => {
    // 64x64 px at 1 tile/px over world [960,1024)x[512,576) - the same dense
    // sub-window renderCliffs.spec.ts uses (~39 cliffs at seed 123456).
    const req: ElevationRenderRequest = {
      id: 15,
      seed0: 123456,
      width: 64,
      height: 64,
      originX: 960,
      originY: 512,
      tilesPerPixel: 1,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "cliffs",
      cliffControls: { frequency: 1, continuity: 1 },
      cliffSettings: { cliffElevation0: 10, cliffElevationInterval: 40, richness: 1 },
    };
    const terrain = new Uint8ClampedArray(
      runRenderRequest({ ...req, view: "terrain" }, engine).buffer,
    );
    const withCliffs = new Uint8ClampedArray(runRenderRequest(req, engine).buffer);
    expect(Array.from(withCliffs)).not.toEqual(Array.from(terrain));

    let painted = 0;
    for (let i = 0; i < withCliffs.length; i += 4) {
      if (
        withCliffs[i] === CLIFF_MAP_COLOR[0] &&
        withCliffs[i + 1] === CLIFF_MAP_COLOR[1] &&
        withCliffs[i + 2] === CLIFF_MAP_COLOR[2] &&
        withCliffs[i + 3] === 255
      ) {
        painted++;
      }
    }
    expect(painted).toBeGreaterThan(0);
  });

  it("view 'cliffs' defaults cliffControls/cliffSettings when omitted", () => {
    const req: ElevationRenderRequest = {
      id: 16,
      seed0: 123456,
      width: 64,
      height: 64,
      originX: 960,
      originY: 512,
      tilesPerPixel: 1,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "cliffs",
    };
    const withDefaults = new Uint8ClampedArray(runRenderRequest(req, engine).buffer);
    const explicit = new Uint8ClampedArray(
      runRenderRequest(
        {
          ...req,
          cliffControls: { frequency: 1, continuity: 1 },
          cliffSettings: { cliffElevation0: 10, cliffElevationInterval: 40, richness: 1 },
        },
        engine,
      ).buffer,
    );
    expect(Array.from(withDefaults)).toEqual(Array.from(explicit));
  });

  /**
   * **Explicit 120s budget: this test has no headroom under the 30s global on a
   * contended CI shard.** Measured 7540ms on a dev machine. That looks safe and is
   * not: on PR #253 a 5952ms test in test/vulcanusCliffBands.spec.ts blew the
   * 30000ms global on shard 3, so the
   * real multiplier for a contended 4-core runner is above 5x rather than the
   * ~3x a core-count comparison suggests - that shard's import time alone was
   * 514s. 7540ms x 5 lands past 30s.
   *
   * It renders six 128x128 views at 4 tiles/px - the composite plus one per
   * overlay - and diffs them pixel by pixel.
   *
   * Not `retry` if it reddens anyway: nothing here is nondeterministic, these
   * tests compare pixels against captured game output, so a retry would only
   * hide a real slowdown. Read the duration the reporter prints first.
   */
  it("view 'all' composites all five overlays onto terrain (exactly the union of the single-overlay diffs)", () => {
    // 128x128 px at 4 tiles/px over world [512, 1024) - a region with resources,
    // enemy bases, cliffs, trees, and rocks all present, which is all this test
    // needs from a window.
    //
    // The rocks-over-resources ordering used to be checked here too, and the
    // 4 tiles/px was chosen (over the 16 this test used before rocks moved above
    // resources) to make a resource pixel ever be a rock pixel at all. That no
    // longer works: when rocks thresholded a probability field they covered
    // ~0.9% of the window, but rolling the game's per-tile placement draw puts
    // them at ~0.07% of tiles, and the intersection with ore in this window is
    // now exactly zero. Re-probing found no window that carries all five
    // overlays AND a workable rocks-and-resources intersection, so that
    // assertion moved to its own test below with its own window, rather than
    // being weakened here. See the comment on that test for the probe.
    //
    // The same factor thinned the plain presence assertion below, twice. Rocks
    // moved to the roll in Task 5, and enemy bases followed in Task 6: this
    // window now holds 5 rock pixels and 5 enemy pixels, against 172 resource,
    // 1539 cliff and 5198 tree (all measured; enemies were 217 while the overlay
    // thresholded `enemy_base_probability`). `rocks.size > 0` and
    // `enemies.size > 0` therefore have far narrower margins than the other
    // three - if a future change moves either placement at all, expect those to
    // be the assertions that go first, and re-probe for a window rather than
    // dropping them.
    const req: ElevationRenderRequest = {
      id: 21,
      seed0: 123456,
      width: 128,
      height: 128,
      originX: 512,
      originY: 512,
      tilesPerPixel: 4,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "terrain",
    };
    const terrain = new Uint8ClampedArray(runRenderRequest(req, engine).buffer);
    const bufFor = (view: ElevationRenderRequest["view"]) =>
      new Uint8ClampedArray(runRenderRequest({ ...req, view }, engine).buffer);
    const diffPixels = (buf: Uint8ClampedArray): Set<number> => {
      const s = new Set<number>();
      for (let i = 0; i < terrain.length; i += 4)
        if (
          buf[i] !== terrain[i] ||
          buf[i + 1] !== terrain[i + 1] ||
          buf[i + 2] !== terrain[i + 2] ||
          buf[i + 3] !== terrain[i + 3]
        )
          s.add(i);
      return s;
    };
    const resourcesBuf = bufFor("resources");
    const allBuf = bufFor("all");
    const resources = diffPixels(resourcesBuf);
    const enemies = diffPixels(bufFor("enemies"));
    const cliffs = diffPixels(bufFor("cliffs"));
    const trees = diffPixels(bufFor("trees"));
    const rocks = diffPixels(bufFor("rocks"));
    const all = diffPixels(allBuf);

    // The chosen region actually exercises all five overlays.
    expect(resources.size).toBeGreaterThan(0);
    expect(enemies.size).toBeGreaterThan(0);
    expect(cliffs.size).toBeGreaterThan(0);
    expect(trees.size).toBeGreaterThan(0);
    expect(rocks.size).toBeGreaterThan(0);

    // "all" is exactly the union of the five: every single-overlay diff is in
    // "all", and "all" paints nothing the five don't (no phantom pixels).
    for (const i of resources) expect(all.has(i)).toBe(true);
    for (const i of enemies) expect(all.has(i)).toBe(true);
    for (const i of cliffs) expect(all.has(i)).toBe(true);
    for (const i of trees) expect(all.has(i)).toBe(true);
    for (const i of rocks) expect(all.has(i)).toBe(true);
    const union = new Set<number>([...resources, ...enemies, ...cliffs, ...trees, ...rocks]);
    expect(all.size).toBe(union.size);

    // The union assertion above is ORDER-INVARIANT - it holds just as well if
    // trees were composited LAST, washing the ore/base/cliff colors green. The
    // overlapping pixels stay in the diff set either way, they are just the
    // wrong color. So pin the order too.
    //
    // Compositing runs terrain -> trees -> resources -> rocks -> enemies ->
    // cliffs, and every overlay paints opaquely, so on any contended pixel the
    // last one to run wins. Checked here: a pixel resources paint that no LATER
    // overlay paints must equal the resources render exactly - trees underneath
    // must not show through. (Rocks-over-resources is the test below.)
    let treesUnder = 0;
    for (const i of resources) {
      // Skip anything a later overlay also paints - rocks included, even though
      // this window has no such pixel today, so the loop stays correct if one
      // ever appears.
      if (enemies.has(i) || cliffs.has(i) || rocks.has(i)) continue;
      if (trees.has(i)) treesUnder++;
      expect(
        [allBuf[i], allBuf[i + 1], allBuf[i + 2], allBuf[i + 3]],
        `pixel ${i}: trees must composite UNDER resources`,
      ).toEqual([resourcesBuf[i], resourcesBuf[i + 1], resourcesBuf[i + 2], resourcesBuf[i + 3]]);
    }
    // ...and that assertion is only meaningful where the two overlays actually
    // contend for the same pixel, so prove this window has such pixels rather
    // than passing because they never meet.
    expect(treesUnder, "window must have pixels both trees and resources paint").toBeGreaterThan(0);
  }, 120000);

  it("view 'all' composites rocks OVER resources", () => {
    // Split out of the union test above when Nauvis rocks moved from a
    // probability threshold to the game's per-tile placement roll: rocks now
    // cover ~0.07% of tiles instead of ~0.9%, so the two overlays almost never
    // contend, and the union test's window lost its last shared pixel.
    //
    // **Re-chosen in Task 8, when crude oil stopped being a threshold.** The
    // previous window (origin (0, 1024)) rested on 3-4 shared pixels, and it
    // turned out they were OIL pixels: once oil moved to a per-tile roll its
    // 1234-tile blob in that neighbourhood collapsed to a handful of wells, the
    // shared count went to exactly 0, and this test failed. That is the guard
    // working - `progress.md` had flagged the 4-pixel margin as "thin but
    // deterministic" one task earlier - but it also means the old window was
    // never really testing rocks against *ore*.
    //
    // The replacement is picked against the post-oil predicates directly rather
    // than by rendering: every tile in [-1600, 1600)^2 where
    // `makeResourceResolver` (now oil-free) returns non-null AND
    // `makeNauvisRockPlacement` places was collected - 86 of them across the
    // whole 3200x3200 area, which is how scarce this contention now is - then
    // 128x128 windows scored by how many they contain. Origin (71, 1302) holds
    // **11**, the best available, against the old window's 0.
    //
    // Nothing about this window is load-bearing except that the shared count is
    // non-zero, which the final assertion proves rather than assumes.
    const req: ElevationRenderRequest = {
      id: 22,
      seed0: 123456,
      width: 128,
      height: 128,
      originX: 71,
      originY: 1302,
      tilesPerPixel: 1,
      waterLevel: 0,
      segmentationMultiplier: 1,
      startingPositions: [{ x: 0, y: 0 }],
      view: "terrain",
    };
    const terrain = new Uint8ClampedArray(runRenderRequest(req, engine).buffer);
    const bufFor = (view: ElevationRenderRequest["view"]) =>
      new Uint8ClampedArray(runRenderRequest({ ...req, view }, engine).buffer);
    const diffPixels = (buf: Uint8ClampedArray): Set<number> => {
      const s = new Set<number>();
      for (let i = 0; i < terrain.length; i += 4)
        if (
          buf[i] !== terrain[i] ||
          buf[i + 1] !== terrain[i + 1] ||
          buf[i + 2] !== terrain[i + 2] ||
          buf[i + 3] !== terrain[i + 3]
        )
          s.add(i);
      return s;
    };
    const allBuf = bufFor("all");
    const resources = diffPixels(bufFor("resources"));
    const rocks = diffPixels(bufFor("rocks"));
    // The two overlays that composite AFTER rocks; a pixel either of them paints
    // says nothing about rock-vs-resource order. Empty in this window today, but
    // rendered rather than assumed so the exclusion stays honest.
    const enemies = diffPixels(bufFor("enemies"));
    const cliffs = diffPixels(bufFor("cliffs"));

    let rocksOver = 0;
    for (const i of resources) {
      if (enemies.has(i) || cliffs.has(i) || !rocks.has(i)) continue;
      rocksOver++;
      expect(
        [allBuf[i], allBuf[i + 1], allBuf[i + 2]],
        `pixel ${i}: rocks must composite OVER resources`,
      ).toEqual([...ROCK_MAP_COLOR]);
    }
    expect(rocksOver, "window must have pixels both rocks and resources paint").toBeGreaterThan(0);
  });
});

describe("view: trees", () => {
  // World window (420, -280) at 4 tiles/px over a 12x12 image, seed 123456.
  // NOTE: the origin (0, 0) that a naive test would reach for sits inside the
  // game's starting-area clearing (tree density is genuinely 0 within 60 tiles
  // of a spawn point - see treeField.ts's `distance / 20 - 3` term), so a
  // "renders differ" assertion there would pass for the wrong reason (nothing
  // painted at all). This window was chosen because sampling it directly with
  // makeTreeDensity shows real, non-zero cover; the assertion below proves that
  // in-line so the test cannot silently pass while exercising an empty forest.
  const base = {
    id: 1,
    seed0: 123456,
    width: 12,
    height: 12,
    originX: 420,
    originY: -280,
    tilesPerPixel: 4,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [{ x: 0, y: 0 }],
    mapType: "nauvis" as const,
  };

  it("renders terrain with the tree overlay composited on top", () => {
    const terrain = runRenderRequest({ ...base, view: "terrain" }, engine);
    const trees = runRenderRequest({ ...base, view: "trees" }, engine);
    expect(Array.from(new Uint8ClampedArray(trees.buffer))).not.toEqual(
      Array.from(new Uint8ClampedArray(terrain.buffer)),
    );
  });

  // Trees are the only consumer of `temperature`, and there is no UI for
  // control:temperature:* - it reaches the render only from an imported exchange
  // string. So this is the one assertion standing between a dropped field and a
  // silently wrong forest layout. A bias this large pushes temperature out of
  // every species' ramp, so the overlay must vanish back to bare terrain.
  it("forwards temperatureBias through to the tree overlay", () => {
    const terrain = runRenderRequest({ ...base, view: "terrain" }, engine);
    const trees = runRenderRequest({ ...base, view: "trees" }, engine);
    const frozen = runRenderRequest({ ...base, view: "trees", temperatureBias: -1000 }, engine);
    // The overlay is doing something to begin with...
    expect(Array.from(new Uint8ClampedArray(trees.buffer))).not.toEqual(
      Array.from(new Uint8ClampedArray(terrain.buffer)),
    );
    // ...and the lever turns it off, which it cannot do if the field is dropped.
    expect(Array.from(new Uint8ClampedArray(frozen.buffer))).toEqual(
      Array.from(new Uint8ClampedArray(terrain.buffer)),
    );
  });

  it("forwards temperatureFrequency through to the tree overlay", () => {
    const trees = runRenderRequest({ ...base, view: "trees" }, engine);
    const warped = runRenderRequest({ ...base, view: "trees", temperatureFrequency: 4 }, engine);
    expect(Array.from(new Uint8ClampedArray(warped.buffer))).not.toEqual(
      Array.from(new Uint8ClampedArray(trees.buffer)),
    );
  });

  it("includes trees in the all-composite", () => {
    const withoutTrees = runRenderRequest({ ...base, view: "cliffs" }, engine);
    const all = runRenderRequest({ ...base, view: "all" }, engine);
    expect(Array.from(new Uint8ClampedArray(all.buffer))).not.toEqual(
      Array.from(new Uint8ClampedArray(withoutTrees.buffer)),
    );
  });

  it("honors treeControls", () => {
    const a = runRenderRequest({ ...base, view: "trees" }, engine);
    const b = runRenderRequest(
      {
        ...base,
        view: "trees",
        treeControls: { frequency: 3, size: 2 },
      },
      engine,
    );
    expect(Array.from(new Uint8ClampedArray(a.buffer))).not.toEqual(
      Array.from(new Uint8ClampedArray(b.buffer)),
    );
  });

  it("defaults treeControls to 1/1 when omitted", () => {
    const implicit = runRenderRequest({ ...base, view: "trees" }, engine);
    const explicit = runRenderRequest(
      {
        ...base,
        view: "trees",
        treeControls: { frequency: 1, size: 1 },
      },
      engine,
    );
    expect(Array.from(new Uint8ClampedArray(implicit.buffer))).toEqual(
      Array.from(new Uint8ClampedArray(explicit.buffer)),
    );
  });
});

describe("cliffCellQueryBox", () => {
  const full = { originX: -64, originY: -64, width: 128, height: 128 };
  const req = (over: Partial<ElevationRenderRequest>): ElevationRenderRequest => ({
    id: 0,
    seed0: 1,
    width: 32,
    height: 32,
    originX: -64,
    originY: -64,
    tilesPerPixel: 1,
    waterLevel: 0,
    segmentationMultiplier: 1,
    startingPositions: [{ x: 0, y: 0 }],
    ...over,
  });

  it("is the plain pixel box when the request is the whole image", () => {
    expect(cliffCellQueryBox(req({}))).toEqual({ x0: -64, y0: -64, x1: -32, y1: -32 });
  });

  it("widens an interior tile ASYMMETRICALLY, matching the 4x4 mark", () => {
    // Interior tile at pixel offset (32, 32) of the 128x128 image.
    //
    // The cliff block spans `px - 2 .. px + 1`, so the two sides need different
    // halos and the directions CROSS: a cell reaches in from the low side only
    // when it is within its FORWARD extent (1), and from the high side within
    // its BACKWARD extent (2). A symmetric 2/2 halo is correct but enumerates a
    // surplus tile at the low edge, which the cliff pass's 32-tile chunk
    // quantization turns into a whole extra chunk per axis - 1.40x the field
    // evaluations for zero pixels of difference (test/cliffCellBounds.spec.ts).
    const box = cliffCellQueryBox(req({ originX: -32, originY: -32, fullImage: full }));
    expect(box).toEqual({ x0: -33, y0: -33, x1: 2, y1: 2 });
  });

  it("clamps to the image edge instead of widening past it", () => {
    // Top-left tile: the low sides must NOT be widened past the image origin,
    // because the untiled render drops cells centered outside the image.
    const box = cliffCellQueryBox(req({ fullImage: full }));
    expect(box.x0).toBe(full.originX);
    expect(box.y0).toBe(full.originY);
    expect(box.x1).toBe(-30); // interior side still widened
    expect(box.y1).toBe(-30);
  });

  it("clamps the far edge of the last tile", () => {
    const box = cliffCellQueryBox(req({ originX: 32, originY: 32, fullImage: full }));
    expect(box.x1).toBe(full.originX + full.width); // tpp 1
    expect(box.y1).toBe(full.originY + full.height);
  });

  it("scales the halo by tilesPerPixel", () => {
    const box = cliffCellQueryBox(
      req({ originX: -32, originY: -32, tilesPerPixel: 4, fullImage: full }),
    );
    // Low side takes the mark's FORWARD extent (1 px), scaled: 1 * 4.
    expect(box.x0).toBe(-32 - 4);
    // High side takes its BACKWARD extent (CLIFF_MARK_BACK_PX = 2): 2 * 4.
    expect(box.x1).toBe(-32 + 32 * 4 + 8);
  });
});

describe("fulgora scrap is gated on the view", () => {
  /**
   * Which views paint scrap is the whole reason `ElevationPreviewPanel`'s
   * `effectiveView` has a Fulgora branch, and it was pinned nowhere - so the
   * panel test asserting `view: "all"` was asserting a bare string with
   * nothing behind it. These rows are what give that string its meaning.
   */
  function fulgoraImage(view: string, extra: object = {}): Uint8ClampedArray {
    const r = runRenderRequest(
      {
        id: 1,
        seed0: 123456,
        planet: "fulgora",
        view,
        width: 256,
        height: 256,
        originX: -128,
        originY: -128,
        tilesPerPixel: 1,
        ...extra,
      } as unknown as ElevationRenderRequest,
      engine,
    );
    return new Uint8ClampedArray(r.buffer);
  }

  function scrapPixels(view: string): number {
    const px = fulgoraImage(view);
    let n = 0;
    for (let i = 0; i < px.length; i += 4) {
      if (
        px[i] === SCRAP_MAP_COLOR[0] &&
        px[i + 1] === SCRAP_MAP_COLOR[1] &&
        px[i + 2] === SCRAP_MAP_COLOR[2]
      )
        n++;
    }
    return n;
  }

  it("paints scrap for the 'all' composite and for 'resources'", () => {
    // 185 is the game's own count here (a real 2.1.28 surface at surface seed
    // 123456). The salted roll this replaced drew 177, 75 of them in the right
    // place (#400).
    expect(scrapPixels("resources")).toBe(185);
    // In `all`, half-transparent ruins lie over 126 of those 185, so count the
    // pixels scrap changes. Confirmed to discriminate by planting the break:
    // comparing the image with itself fails at "expected 0 to be greater".
    const all = fulgoraImage("all");
    const none = fulgoraImage("all", { fulgoraScrapControls: { frequency: 1, size: 0 } });
    let changed = 0;
    for (let i = 0; i < all.length; i += 4) changed += Number(all[i] !== none[i]);
    expect(changed).toBeGreaterThan(100);
    expect(scrapPixels("all")).toBeGreaterThan(0);
  }, 120000);

  it("paints NO scrap for 'terrain'", () => {
    // Confirmed to discriminate by adding `"terrain"` to the same gate.
    expect(scrapPixels("terrain")).toBe(0);
  }, 120000);

  it("refuses a planet marked not rendered rather than painting Nauvis", () => {
    // Every planet renders now (Gleba since #454 slice 2), so the `rendered`
    // guard is exercised by switching Gleba off for this one test.
    const table = PLANET_CAPABILITIES as Record<Planet, PlanetCapability>;
    const saved = table.gleba;
    table.gleba = { rendered: false, views: [], fallToTerrain: [] };
    try {
      expect(() => runRenderRequest({ ...REQ, planet: "gleba", view: "all" }, engine)).toThrow(
        "no renderer for planet gleba, view all",
      );
    } finally {
      table.gleba = saved;
    }
    expect(PLANET_CAPABILITIES.gleba.rendered).toBe(true);
  });

  describe("Gleba dispatch", () => {
    /** An engine that records the request bytes and draws nothing. */
    function recordingEngine(): { engine: EngineExports; sent: () => DataView } {
      const memory = new WebAssembly.Memory({ initial: 4 });
      let len = 0;
      const stub = {
        memory,
        scratch_ptr: () => 0,
        scratch_len: () => 65536,
        render_ptr: () => 65536,
        render_len: () => 65536,
        render_request: (n: number) => {
          len = n;
          return 0;
        },
      } as unknown as EngineExports;
      return { engine: stub, sent: () => new DataView(memory.buffer, 0, len) };
    }
    const GL = { ...REQ, planet: "gleba" as const };

    it("sends planet code 4, the terrain view and the preset's levers", () => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest(
        {
          ...GL,
          view: "terrain",
          glebaControls: {
            waterFrequency: 2,
            waterSize: 0.5,
            plantsFrequency: 3,
            stoneFrequency: 4,
            stoneSize: 0.25,
            stoneRichness: 6,
            plantsSize: 7,
            cliffFrequency: 8,
            cliffContinuity: 0.125,
            enemyFrequency: 9,
            enemySize: 0.375,
          },
        },
        stub,
      );
      const v = sent();
      expect(v.byteLength).toBe(COMMON_BYTES + 88);
      expect(v.getUint32(8, true)).toBe(4);
      expect(v.getUint32(12, true)).toBe(VIEW.terrain);
      expect(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((i) => v.getFloat64(COMMON_BYTES + i * 8, true)),
      ).toEqual([2, 0.5, 3, 4, 0.25, 6, 7, 8, 0.125, 9, 0.375]);
    });

    it("sends the entity views as themselves, and absent entity levers as 1", () => {
      for (const view of ["trees", "cliffs", "resources", "enemies", "all"] as const) {
        const { engine: stub, sent } = recordingEngine();
        runRenderRequest({ ...GL, view }, stub);
        const v = sent();
        expect(v.getUint32(12, true)).toBe(VIEW[view]);
        expect(
          [3, 4, 5, 6, 7, 8, 9, 10].map((i) => v.getFloat64(COMMON_BYTES + i * 8, true)),
        ).toEqual([1, 1, 1, 1, 1, 1, 1, 1]);
      }
    });

    it("renders absent controls at neutral 1, not 0", () => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest({ ...GL, view: "terrain" }, stub);
      for (let i = 0; i < 11; i++) {
        expect(sent().getFloat64(COMMON_BYTES + i * 8, true)).toBe(1);
      }
    });

    it.each(["rocks", "landmask"] as const)("serves view %s as terrain", (view) => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest({ ...GL, view }, stub);
      expect(sent().getUint32(12, true)).toBe(VIEW.terrain);
    });

    it("refuses the elevation view", () => {
      expect(() => runRenderRequest({ ...GL, view: "elevation" }, engine)).toThrow(
        "no renderer for planet gleba, view elevation",
      );
    });
  });

  describe("Aquilo dispatch", () => {
    /** An engine that records the request bytes and draws nothing. */
    function recordingEngine(): { engine: EngineExports; sent: () => DataView } {
      const memory = new WebAssembly.Memory({ initial: 4 });
      let len = 0;
      const stub = {
        memory,
        scratch_ptr: () => 0,
        scratch_len: () => 65536,
        render_ptr: () => 65536,
        render_len: () => 65536,
        render_request: (n: number) => {
          len = n;
          return 0;
        },
      } as unknown as EngineExports;
      return { engine: stub, sent: () => new DataView(memory.buffer, 0, len) };
    }
    const AQ = { ...REQ, planet: "aquilo" as const };

    it("sends planet code 3 and the preset's levers", () => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest(
        {
          ...AQ,
          view: "all",
          aquiloResourceControls: {
            crudeOil: { frequency: 2, size: 3 },
            lithiumBrine: { frequency: 1, size: 0 },
            fluorineVent: { frequency: 0.5, size: 1.5 },
          },
        },
        stub,
      );
      const v = sent();
      expect(v.getUint32(8, true)).toBe(3);
      expect(v.getUint32(12, true)).toBe(VIEW.all);
      const lever = (i: number) => [
        v.getFloat64(COMMON_BYTES + i * 8, true),
        v.getFloat64(COMMON_BYTES + 8 + i * 8, true),
      ];
      expect(lever(0)).toEqual([2, 3]);
      expect(lever(2)).toEqual([1, 0]);
      expect(lever(4)).toEqual([0.5, 1.5]);
    });

    it("renders absent controls at neutral 1, not 0", () => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest({ ...AQ, view: "terrain" }, stub);
      for (let i = 0; i < 6; i++) {
        expect(sent().getFloat64(COMMON_BYTES + i * 8, true)).toBe(1);
      }
    });

    it("sends a placement sweep box wider than the pixel box when the request has a full image", () => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest(
        {
          ...AQ,
          view: "all",
          originX: 0,
          originY: 0,
          width: 64,
          height: 64,
          tilesPerPixel: 1,
          fullImage: { originX: -128, originY: -128, width: 256, height: 256 },
        },
        stub,
      );
      expect(sent().getFloat64(COMMON_BYTES + 96, true)).toBe(-1);
    });

    it.each(["cliffs", "enemies", "trees"] as const)("serves view %s as terrain", (view) => {
      const { engine: stub, sent } = recordingEngine();
      runRenderRequest({ ...AQ, view }, stub);
      expect(sent().getUint32(12, true)).toBe(VIEW.terrain);
    });

    it("refuses the elevation view", () => {
      expect(() => runRenderRequest({ ...AQ, view: "elevation" }, engine)).toThrow(
        "no renderer for planet aquilo, view elevation",
      );
      expect(() => runRenderRequest({ ...AQ }, engine)).toThrow(
        "no renderer for planet aquilo, view elevation",
      );
    });
  });

  it("refuses a planet marked rendered that has no dispatch branch, rather than painting Nauvis", () => {
    // Turning a planet on in PLANET_CAPABILITIES before its branch exists must
    // fail loudly. Every real planet has a branch now, so this adds a planet
    // the app does not know for one test and removes it in `finally`.
    const table = PLANET_CAPABILITIES as Record<string, PlanetCapability>;
    table.venus = { rendered: true, views: ["terrain", "all"], fallToTerrain: [] };
    try {
      for (const view of ["terrain", "all"] as const) {
        expect(() => runRenderRequest({ ...REQ, planet: "venus" as Planet, view }, engine)).toThrow(
          `no renderer for planet venus, view ${view}`,
        );
      }
    } finally {
      delete table.venus;
    }
    expect(Object.hasOwn(PLANET_CAPABILITIES, "venus")).toBe(false);
  });

  it("refuses view 'elevation' on Fulgora rather than drawing the Nauvis field", () => {
    // **The hole this row used to pin is closed, and this is the flip its own
    // comment asked for.** It read: "It is pinned rather than fixed because
    // closing it properly means making `runRenderRequest` itself refuse a
    // Nauvis-only view for a non-Nauvis planet, which changes Vulcanus too -
    // a wider change than this fix. If that lands, this test should flip to
    // asserting the refusal."
    //
    // #227 is that wider change. The dispatch used to put the whole planet
    // test inside a view test listing terrain/resources/enemies/cliffs/trees/
    // rocks/all; "elevation" was not in that list, so a Fulgora request never
    // reached the Fulgora branch and fell through to `renderElevation`, which
    // evaluates the NAUVIS elevation field. The output was byte-identical to
    // `planet: "nauvis"` at the same seed - a wrong-planet bug, not a missing
    // overlay.
    //
    // Vulcanus had the identical hole and it closes the same way: the refusal
    // is on the pair, not on Fulgora.
    expect(() => fulgoraImage("elevation")).toThrow(/no renderer for planet fulgora/);
  }, 120000);
});

/**
 * The panel's Fast / High setting reaches the engine on every planet. A
 * writer that dropped it would send High (the ABI default) and the app would
 * silently render the slow way, which no parity spec could see: they all
 * build their requests by hand.
 */
describe("the accuracy setting reaches the request on every planet", () => {
  function recordingEngine(): { engine: EngineExports; sent: () => DataView } {
    const memory = new WebAssembly.Memory({ initial: 4 });
    let len = 0;
    const stub = {
      memory,
      scratch_ptr: () => 0,
      scratch_len: () => 65536,
      render_ptr: () => 65536,
      render_len: () => 65536,
      render_request: (n: number) => {
        len = n;
        return 0;
      },
    } as unknown as EngineExports;
    return { engine: stub, sent: () => new DataView(memory.buffer, 0, len) };
  }

  it.each(["nauvis", "vulcanus", "fulgora", "gleba", "aquilo"] as const)(
    "%s sends Fast, High, and High when the request names neither",
    (planet) => {
      const code = (accuracy?: "fast" | "high") => {
        const { engine: stub, sent } = recordingEngine();
        runRenderRequest({ ...REQ, planet, view: "all", accuracy }, stub);
        return sent().getUint32(ACCURACY_OFFSET, true);
      };
      expect([code("fast"), code("high"), code()]).toEqual([
        ACCURACY.fast,
        ACCURACY.high,
        ACCURACY.high,
      ]);
    },
  );
});
