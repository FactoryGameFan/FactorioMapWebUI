import { describe, expect, it } from "vite-plus/test";
import { pickRectangles, TAKEN, type PickOptions } from "../src/noise/buildAreas/pickRectangles";
import { largestRectangle, type Rect } from "../src/noise/islands/largestRectangle";

/** A repeatable grid of blocked specks and walls: 1 blocked, 0 clear. */
function grid(side: number, seed: number, specks: number): Uint8Array {
  let s = seed >>> 0;
  const next = (n: number) => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return Math.floor((s / 2 ** 32) * n);
  };
  const g = new Uint8Array(side * side);
  for (let k = 0; k < specks; k++) {
    const [x, y, w, h] = [next(side), next(side), 1 + next(6), 1 + next(6)];
    for (let j = y; j < Math.min(side, y + h); j++)
      g.fill(1, j * side + x, j * side + Math.min(side, x + w));
  }
  return g;
}

function pick(bits: Uint8Array, side: number, over: Partial<PickOptions> = {}): Promise<Rect[]> {
  return pickRectangles({
    bits,
    side,
    mask: 1,
    want: 0,
    window: { x: 0, y: 0, width: side, height: side },
    limit: 12,
    minSide: 1,
    pause: () => Promise.resolve(),
    ...over,
  });
}

/** The plain way: search the whole grid again after every rectangle. */
function plainly(bits: Uint8Array, side: number, limit: number): Rect[] {
  const mask = bits.map((b) => (b ? 0 : 1));
  const out: Rect[] = [];
  while (out.length < limit) {
    const r = largestRectangle(mask, side, side);
    if (r.width === 0) break;
    out.push(r);
    for (let y = r.y; y < r.y + r.height; y++)
      mask.fill(0, y * side + r.x, y * side + r.x + r.width);
  }
  return out;
}

/** The largest area with both sides at least `minSide`, by trying every rectangle. */
function bruteArea(bits: Uint8Array, side: number, minSide: number): number {
  let best = 0;
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      let w = side - x;
      for (let h = 1; y + h <= side && w > 0; h++) {
        let run = 0;
        while (run < w && !bits[(y + h - 1) * side + x + run]) run++;
        w = run;
        if (w >= minSide && h >= minSide) best = Math.max(best, w * h);
      }
    }
  }
  return best;
}

describe("pickRectangles", () => {
  it("lists what searching the whole grid again each time would list", async () => {
    // 200 rows, so the saved column heights (every 64 rows) are used. The
    // sparse grids are the ones whose clear runs go on far below a rectangle.
    for (const [seed, specks] of [
      [1, 20],
      [2, 60],
      [3, 200],
      [4, 900],
      [5, 0],
    ] as const) {
      const bits = grid(200, seed, specks);
      const want = plainly(bits, 200, 12);
      expect(await pick(bits, 200), `seed ${seed}`).toEqual(want);
    }
  });

  it("finds the largest rectangle that is wide and tall enough", async () => {
    for (let seed = 1; seed <= 12; seed++) {
      const bits = grid(40, seed, 25);
      const [r] = await pick(bits, 40, { minSide: 8, limit: 1 });
      expect((r?.width ?? 0) * (r?.height ?? 0), `seed ${seed}`).toBe(bruteArea(bits, 40, 8));
    }
  });

  it("stays inside the window and names tiles of the whole grid", async () => {
    const bits = new Uint8Array(100 * 100);
    const window = { x: 30, y: 40, width: 20, height: 10 };
    expect(await pick(bits, 100, { window })).toEqual([window]);
  });

  it("leaves the grid as it found it", async () => {
    const bits = grid(200, 2, 60);
    const before = bits.slice();
    await pick(bits, 200);
    expect(bits).toEqual(before);
    expect(bits.some((b) => (b & TAKEN) !== 0)).toBe(false);
  });

  it("gives the thread back during a long sweep, and stops there when cancelled", async () => {
    const side = 2048;
    const bits = grid(side, 7, 4000);
    let pauses = 0;
    await pick(bits, side, { pause: () => (pauses++, Promise.resolve()) });
    expect(pauses).toBeGreaterThan(1);

    const aborter = new AbortController();
    const cancelled = pick(bits, side, {
      signal: aborter.signal,
      pause: () => (aborter.abort(), Promise.resolve()),
    });
    await expect(cancelled).rejects.toThrow();
    expect(bits.some((b) => (b & TAKEN) !== 0)).toBe(false);
  });
});
