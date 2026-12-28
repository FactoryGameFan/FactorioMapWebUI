/**
 * Stage 4: group islands into the chains a power pole can wire together.
 *
 * Gaps are measured between LAND, not between centroids or bounding boxes. Two
 * islands can have near-touching bounding boxes and distant land, and a chain
 * built on bounding boxes would promise a connection that is not there.
 */

/** Big electric pole wire reach, in tiles. */
export const BIG_POLE_REACH_TILES = 30;

export interface PlacedMask {
  readonly mask: Uint8Array;
  readonly width: number;
  readonly height: number;
  /** World tile coordinate of the mask's top-left pixel. */
  readonly originX: number;
  readonly originY: number;
  readonly tilesPerPixel: number;
}

/**
 * The land of one mask, cropped to its own box, with a running count
 * (`counts`, one row and column larger) that says in one step whether any land
 * lies in a rectangle of pixels.
 */
interface Land {
  readonly m: PlacedMask;
  /** The land's own box in pixels of the mask, inclusive. */
  readonly px0: number;
  readonly py0: number;
  readonly px1: number;
  readonly py1: number;
  readonly counts: Int32Array;
}

/** `undefined` for a mask with no land, which is in reach of nothing. */
function landOf(m: PlacedMask): Land | undefined {
  let px0 = m.width;
  let py0 = m.height;
  let px1 = -1;
  let py1 = -1;
  for (let y = 0; y < m.height; y++)
    for (let x = 0; x < m.width; x++)
      if (m.mask[y * m.width + x]) {
        if (x < px0) px0 = x;
        if (x > px1) px1 = x;
        if (y < py0) py0 = y;
        py1 = y;
      }
  if (px1 < 0) return undefined;
  const stride = px1 - px0 + 2;
  const counts = new Int32Array(stride * (py1 - py0 + 2));
  for (let y = py0; y <= py1; y++) {
    let row = 0;
    const at = (y - py0 + 1) * stride;
    for (let x = px0; x <= px1; x++) {
      if (m.mask[y * m.width + x]) row++;
      const i = at + (x - px0 + 1);
      counts[i] = (counts[i - stride] as number) + row;
    }
  }
  return { m, px0, py0, px1, py1, counts };
}

/** Whether `b` has land within `reach` tiles of `(x, y)`, by Chebyshev distance. */
function hasLandNear(b: Land, x: number, y: number, reach: number): boolean {
  const { originX, originY, tilesPerPixel: tpp } = b.m;
  const x0 = Math.max(b.px0, Math.ceil((x - reach - originX) / tpp)) - b.px0;
  const x1 = Math.min(b.px1, Math.floor((x + reach - originX) / tpp)) - b.px0 + 1;
  const y0 = Math.max(b.py0, Math.ceil((y - reach - originY) / tpp)) - b.py0;
  const y1 = Math.min(b.py1, Math.floor((y + reach - originY) / tpp)) - b.py0 + 1;
  if (x0 >= x1 || y0 >= y1) return false;
  const stride = b.px1 - b.px0 + 2;
  const c = (cx: number, cy: number) => b.counts[cy * stride + cx] as number;
  return c(x1, y1) - c(x0, y1) - c(x1, y0) + c(x0, y0) > 0;
}

/**
 * Whether the nearest land of `a` and `b` is at most `reach` tiles apart, by
 * Chebyshev distance. A big pole sits on a land tile, so reach is measured
 * tile-centre to tile-centre: two poles up to 30 tiles apart connect.
 *
 * One lookup per land pixel of `a`, so the cost grows with one island's area.
 * Comparing every tile of one with every tile of the other grows with the
 * PRODUCT, and the refined masks made that 17 of a search's 19 seconds, on the
 * page's own thread (#661).
 */
function withinReach(a: Land, b: Land, reach: number): boolean {
  const { originX, originY, tilesPerPixel: tpp, mask, width } = a.m;
  // Only the part of `a` within reach of `b`'s own box can hold the answer.
  const near = (o: number, lo: number, hi: number, bo: number, blo: number, bhi: number) => [
    Math.max(lo, Math.ceil((bo + blo * b.m.tilesPerPixel - reach - o) / tpp)),
    Math.min(hi, Math.floor((bo + bhi * b.m.tilesPerPixel + reach - o) / tpp)),
  ];
  const [x0, x1] = near(originX, a.px0, a.px1, b.m.originX, b.px0, b.px1) as [number, number];
  const [y0, y1] = near(originY, a.py0, a.py1, b.m.originY, b.py0, b.py1) as [number, number];
  if (x0 > x1) return false; // before the row loop, which would run for nothing
  for (let y = y0; y <= y1; y++)
    for (let x = x0; x <= x1; x++)
      if (mask[y * width + x] && hasLandNear(b, originX + x * tpp, originY + y * tpp, reach))
        return true;
  return false;
}

/**
 * For each island, the later ones whose land box comes within `reach` tiles of
 * its own, in index order. Walks the islands from left to right, so an island
 * meets only the ones beside it. Asking about every pair instead took 10 s for
 * the 30,000 islands of the widest search, on the page's own thread.
 */
function neighbours(lands: readonly (Land | undefined)[], reach: number): number[][] {
  const near: number[][] = lands.map(() => []);
  const boxes = lands
    .flatMap((l, i) => {
      if (!l) return [];
      const { originX, originY, tilesPerPixel: tpp } = l.m;
      return {
        i,
        x0: originX + l.px0 * tpp,
        x1: originX + l.px1 * tpp,
        y0: originY + l.py0 * tpp,
        y1: originY + l.py1 * tpp,
      };
    })
    .sort((a, b) => a.x0 - b.x0);
  for (const [k, a] of boxes.entries())
    for (let next = k + 1; next < boxes.length; next++) {
      const b = boxes[next] as (typeof boxes)[number];
      if (b.x0 - a.x1 > reach) break;
      if (b.y0 - a.y1 > reach || a.y0 - b.y1 > reach) continue;
      near[Math.min(a.i, b.i)]?.push(Math.max(a.i, b.i));
    }
  for (const list of near) list.sort((a, b) => a - b);
  return near;
}

/** The islands joined by gaps of at most `reachTiles`: one id per chain. */
export function chainComponents(
  masks: readonly PlacedMask[],
  reachTiles: number = BIG_POLE_REACH_TILES,
): number[] {
  const n = masks.length;
  const parent = Array.from({ length: n }, (_, i) => i);
  const find = (i: number): number => {
    while (parent[i] !== i) {
      parent[i] = parent[parent[i] as number] as number;
      i = parent[i] as number;
    }
    return i;
  };

  const lands = masks.map(landOf);
  for (const [i, later] of neighbours(lands, reachTiles).entries())
    for (const j of later) {
      const [a, b] = [lands[i], lands[j]];
      const [ri, rj] = [find(i), find(j)];
      if (a && b && ri !== rj && withinReach(a, b, reachTiles)) parent[rj] = ri;
    }

  return Array.from({ length: n }, (_, i) => find(i));
}
