import { describe, expect, it } from "vite-plus/test";
import { chainComponents, type PlacedMask } from "../src/noise/islands/chainGraph";

/** A solid `size` x `size` block of land whose top-left tile is at (ox, oy). */
function block(ox: number, oy: number, size: number, tpp = 1): PlacedMask {
  return {
    mask: new Uint8Array(size * size).fill(1),
    width: size,
    height: size,
    originX: ox,
    originY: oy,
    tilesPerPixel: tpp,
  };
}

/** The rule `chainComponents` follows, written the slow way: every pair of tiles. */
function gap(a: PlacedMask, b: PlacedMask): number {
  const land = (m: PlacedMask) =>
    [...m.mask].flatMap((on, i) =>
      on
        ? [
            [
              m.originX + (i % m.width) * m.tilesPerPixel,
              m.originY + Math.floor(i / m.width) * m.tilesPerPixel,
            ] as const,
          ]
        : [],
    );
  let best = Infinity;
  for (const [x, y] of land(a))
    for (const [u, v] of land(b)) best = Math.min(best, Math.max(Math.abs(x - u), Math.abs(y - v)));
  return best;
}

describe("chainComponents", () => {
  it("joins at a 30-tile gap and not at 31", () => {
    // block(0,0,4) spans x 0..3. block(33,...) starts at 33, so the nearest
    // land is 30 tiles away - exactly the reach, which must join.
    const joined = chainComponents([block(0, 0, 4), block(33, 0, 4)]);
    expect(joined[0]).toBe(joined[1]);
    // block(34,...) is 31 away - one past the reach, which must not join.
    const apart = chainComponents([block(0, 0, 4), block(34, 0, 4)]);
    expect(apart[0]).not.toBe(apart[1]);
  });

  it("chains transitively - A near B near C is one chain even if A and C are far", () => {
    const ids = chainComponents([block(0, 0, 4), block(30, 0, 4), block(60, 0, 4)]);
    expect(ids[0]).toBe(ids[1]);
    expect(ids[1]).toBe(ids[2]);
    expect(gap(block(0, 0, 4), block(60, 0, 4))).toBeGreaterThan(30);
  });

  it("gives an isolated island its own component", () => {
    const ids = chainComponents([block(0, 0, 4), block(500, 500, 4)]);
    expect(new Set(ids).size).toBe(2);
  });

  it("measures the gap in tiles, not pixels", () => {
    // At 2 tiles/px a 4px block has land at x = 0, 2, 4, 6. The other starts at
    // 17, so the nearest land is 11 tiles apart.
    const pair = [block(0, 0, 4, 2), block(17, 0, 4, 2)];
    expect(new Set(chainComponents(pair, 11)).size).toBe(1);
    expect(new Set(chainComponents(pair, 10)).size).toBe(2);
  });

  it("joins nothing to a mask with no land", () => {
    const empty = { ...block(0, 0, 4), mask: new Uint8Array(16) };
    expect(new Set(chainComponents([block(0, 0, 4), empty, block(2, 0, 4)])).size).toBe(2);
  });

  it("joins a pair exactly when the slow comparison does", () => {
    // Scattered land, both resolutions the finder mixes, and offsets that are
    // not on a shared grid.
    let state = 1;
    const rand = (n: number) => {
      state = (Math.imul(state, 1103515245) + 12345) >>> 0;
      return (state >>> 16) % n;
    };
    const mask = (): PlacedMask => {
      const [width, height] = [1 + rand(9), 1 + rand(9)];
      const density = 1 + rand(6);
      return {
        mask: Uint8Array.from({ length: width * height }, () => (rand(density) === 0 ? 1 : 0)),
        width,
        height,
        originX: rand(90) - 45,
        originY: rand(90) - 45,
        tilesPerPixel: [1, 2, 8][rand(3)] as number,
      };
    };
    const seen = { joined: 0, apart: 0 };
    for (let k = 0; k < 4000; k++) {
      const [a, b, reach] = [mask(), mask(), [0, 1, 7, 30][rand(4)] as number];
      const ids = chainComponents([a, b], reach);
      const joined = ids[0] === ids[1];
      expect(joined, JSON.stringify({ a, b, reach })).toBe(gap(a, b) <= reach);
      seen[joined ? "joined" : "apart"]++;
    }
    expect(Math.min(seen.joined, seen.apart)).toBeGreaterThan(500);
  });

  it("groups large islands without comparing every pair of tiles", () => {
    // A block in the crook of an L: the boxes overlap, the land is 40 tiles
    // apart. No pair of tiles is in reach, so comparing them all is 2.5e10
    // steps and nothing can stop it early.
    const size = 600;
    const arm = 100;
    const mask = Uint8Array.from({ length: size * size }, (_, i) =>
      i % size < arm || i >= (size - arm) * size ? 1 : 0,
    );
    const ell: PlacedMask = { ...block(0, 0, 1, 2), mask, width: size, height: size };
    const crook = block(2 * (arm - 1) + 40, 0, 480, 2);
    const start = performance.now();
    expect(new Set(chainComponents([ell, crook], 30)).size).toBe(2);
    expect(performance.now() - start).toBeLessThan(5000);
    expect(new Set(chainComponents([ell, crook], 40)).size).toBe(1);
  });

  it("groups a great many islands without asking about every pair", () => {
    // Pairs of islands 10 tiles apart, each pair far from the next: 60,000
    // islands, so 1.8e9 pairs to ask about one by one.
    const side = 173;
    const islands = Array.from({ length: 60_000 }, (_, i) => {
      const pair = i % 30_000;
      return block((pair % side) * 200 + (i < 30_000 ? 0 : 11), Math.floor(pair / side) * 200, 2);
    });
    const start = performance.now();
    const ids = chainComponents(islands);
    expect(performance.now() - start).toBeLessThan(3000);
    expect(new Set(ids).size).toBe(30_000);
    expect(ids[0]).toBe(ids[30_000]);
  });
});
