import { describe, expect, it } from "vite-plus/test";
import {
  absorbBlock,
  pickSpots,
  planBlocks,
  pooled,
  reachesOverlap,
  searchArea,
  type TowerScoreMap,
} from "../src/noise/towers/findTowerSpots";
import { TOWER_BITS } from "../src/noise/wasm/request";

function emptyMap(side = 128): TowerScoreMap {
  const n = side * side;
  return {
    x0: -side / 2,
    y0: -side / 2,
    side,
    score: { yumako: new Uint8Array(n), jellynut: new Uint8Array(n) },
    bits: new Uint8Array(n),
  };
}
const put = (m: TowerScoreMap, x: number, y: number, v: number) => {
  m.score.yumako[(y - m.y0) * m.side + (x - m.x0)] = v;
};

describe("findTowerSpots", () => {
  it("stops taking jobs after the first failure and waits for running ones", async () => {
    const started: number[] = [];
    const settled: number[] = [];
    let release!: () => void;
    const slow = new Promise<void>((r) => (release = r));
    const jobs = Array.from({ length: 6 }, (_unused, i) => async () => {
      started.push(i);
      if (i === 0) {
        await slow;
        settled.push(i);
      } else if (i === 1) {
        throw new Error("boom");
      } else {
        settled.push(i);
      }
    });
    let rejected = false;
    const run = pooled(jobs, 2, undefined, () => {}).catch((e: Error) => {
      rejected = true;
      return e.message;
    });
    await new Promise((r) => setTimeout(r, 0));
    // Job 1 failed while job 0 still runs: nothing new started, and the
    // call has not rejected yet.
    expect(started).toEqual([0, 1]);
    expect(rejected).toBe(false);
    release();
    expect(await run).toBe("boom");
    expect(settled).toEqual([0]);
    expect(started).toEqual([0, 1]);
  });

  it("covers the searched square exactly once, in chunk-aligned blocks", () => {
    for (const [radius, workers] of [
      [512, 8],
      [100, 16],
      [2048, 4],
    ] as const) {
      const area = searchArea(radius);
      expect(Math.abs(area.x0 % 32)).toBe(0);
      const seen = new Uint8Array(area.side * area.side);
      for (const b of planBlocks(area, workers)) {
        expect(Math.abs(b.x0 % 32)).toBe(0);
        expect(Math.abs(b.y0 % 32)).toBe(0);
        expect(b.width).toBeLessThanOrEqual(512);
        for (let y = b.y0; y < b.y0 + b.height; y++) {
          for (let x = b.x0; x < b.x0 + b.width; x++) {
            seen[(y - area.y0) * area.side + (x - area.x0)]!++;
          }
        }
      }
      expect(seen.every((v) => v === 1)).toBe(true);
    }
  });

  it("gives every worker a block when the square allows it", () => {
    expect(planBlocks(searchArea(512), 8).length).toBeGreaterThanOrEqual(8);
  });

  it("copies a block's channels into the map", () => {
    const m = emptyMap(64);
    const rgba = new Uint8ClampedArray([7, 9, TOWER_BITS.stand, 255]);
    absorbBlock(m, { x0: 3, y0: -2, width: 1, height: 1 }, rgba);
    const i = (-2 - m.y0) * m.side + (3 - m.x0);
    expect([m.score.yumako[i], m.score.jellynut[i], m.bits[i]]).toEqual([7, 9, 1]);
  });

  it("lists no two towers whose 21 x 21 reaches overlap, best first", () => {
    const m = emptyMap();
    put(m, 0, 0, 30);
    put(m, 20, 0, 29); // reaches overlap by one column: dropped
    put(m, 21, 0, 28); // touching but not overlapping: listed
    put(m, -5, 30, 10);
    const spots = pickSpots(m, "yumako", 10);
    expect(spots.map((s) => [s.x, s.y, s.cells])).toEqual([
      [0, 0, 30],
      [21, 0, 28],
      [-5, 30, 10],
    ]);
    expect(spots[0]!.fruitPer5Min).toBe(1500);
    expect(reachesOverlap({ x: 0, y: 0 }, { x: 20, y: -20 })).toBe(true);
    expect(reachesOverlap({ x: 0, y: 0 }, { x: 21, y: 0 })).toBe(false);
  });

  it("breaks ties toward spawn, then by y and x, whatever the scan order", () => {
    const m = emptyMap();
    put(m, 40, 0, 12);
    put(m, -30, 0, 12);
    put(m, 0, -40, 12);
    expect(pickSpots(m, "yumako", 10).map((s) => [s.x, s.y])).toEqual([
      [-30, 0],
      [0, -40],
      [40, 0],
    ]);
  });

  it("lists only towers whose whole reach was searched", () => {
    const m = emptyMap(64);
    put(m, m.x0 + 9, 0, 40);
    put(m, m.x0 + 10, 20, 5);
    expect(pickSpots(m, "yumako", 10).map((s) => s.x)).toEqual([m.x0 + 10]);
  });

  it("reads each listed tower's cells from the bits", () => {
    const m = emptyMap();
    put(m, 0, 0, 1);
    const set = (x: number, y: number, b: number) => {
      m.bits[(y - m.y0) * m.side + (x - m.x0)] = b;
    };
    set(-9, -9, TOWER_BITS.yumakoCell | TOWER_BITS.yumakoSoil);
    set(9, 9, TOWER_BITS.yumakoSoil);
    set(3, 0, TOWER_BITS.jellynutCell);
    const [s] = pickSpots(m, "yumako", 1);
    expect(s!.grid[0]).toBe("plants");
    expect(s!.grid[48]).toBe("blocked");
    expect(s!.grid[25]).toBe("none");
    expect(s!.grid.filter((c) => c !== "none").length).toBe(2);
  });
});
