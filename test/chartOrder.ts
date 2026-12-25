/**
 * Painting the GAME's entities on a terrain render in the order the game's own
 * map draws them (#535), so a render can be compared pixel for pixel with a
 * captured real surface. This is a second writing of
 * `crates/fmw-wasm/src/chart.rs`, whose header has the rule;
 * `wasmChartDrawOrder.spec.ts` grades the engine against the game's charts.
 */

/** One entity to paint. */
export interface ChartMark {
  /** Its position, in 1/256 tile. */
  readonly x: number;
  readonly y: number;
  /** Left, top, right, bottom from the position, in 1/256 tile. */
  readonly box: readonly number[];
  /** Painted solid, unless there is a `blend`. */
  readonly color: readonly number[];
  /** Blended toward the colour at `blend[0] / blend[1]`, rounding down. */
  readonly blend?: readonly [number, number];
  readonly kind?: "ore" | "enemy";
  /**
   * Its prototype's place in the generator's list, which is the order a chunk
   * creates its entities in. A cliff comes before all of them: -1.
   */
  readonly rank: number;
}

export interface ChartWindow {
  readonly x0: number;
  readonly y0: number;
  readonly side: number;
}

const CHUNK = 32;
const chunkOf = (tile: number): number => Math.floor(tile / CHUNK);

/** Paint `marks` on the RGBA `out`, the window at one tile per pixel. */
export function paintInChartOrder(
  out: Uint8ClampedArray,
  { x0, y0, side }: ChartWindow,
  marks: readonly ChartMark[],
): void {
  const pieces: { sort: number[]; mark: ChartMark; tiles: [number, number, number, number] }[] = [];
  marks.forEach((mark, index) => {
    const [l, t, r, b] = mark.box as [number, number, number, number];
    const left = Math.floor((mark.x + l) / 256);
    const top = Math.floor((mark.y + t) / 256);
    const right = Math.floor((mark.x + r - 1) / 256);
    const bottom = Math.floor((mark.y + b - 1) / 256);
    // The newest entity of a cell is drawn first. The game creates chunks in
    // columns order, and a chunk's entities by rank.
    const newest = [-chunkOf(mark.x / 256), -chunkOf(mark.y / 256), -mark.rank, -index];
    for (let cx = chunkOf(left); cx <= chunkOf(right); cx++) {
      for (let cy = chunkOf(top); cy <= chunkOf(bottom); cy++) {
        const fx = Math.max(left, cx * CHUNK);
        const fy = Math.max(top, cy * CHUNK);
        const cell = [Math.floor(fx / 2), Math.floor(fy / 2)] as const;
        const leftOut = mark.kind === "ore" && (cell[0] + cell[1]) % 2 === 0;
        pieces.push({
          sort: [cx, cy, leftOut ? 0 : 1, mark.kind === "enemy" ? 1 : 0, ...cell, ...newest],
          mark,
          tiles: [
            Math.max(fx, x0),
            Math.max(fy, y0),
            Math.min(right, cx * CHUNK + CHUNK - 1, x0 + side - 1),
            Math.min(bottom, cy * CHUNK + CHUNK - 1, y0 + side - 1),
          ],
        });
      }
    }
  });
  pieces.sort((a, b) => {
    const i = a.sort.findIndex((v, k) => v !== b.sort[k]);
    return i < 0 ? 0 : (a.sort[i] as number) - (b.sort[i] as number);
  });
  for (const { mark, tiles } of pieces) {
    const [a, unit] = mark.blend ?? [1, 1];
    for (let ty = tiles[1]; ty <= tiles[3]; ty++) {
      for (let tx = tiles[0]; tx <= tiles[2]; tx++) {
        const p = ((ty - y0) * side + (tx - x0)) * 4;
        for (let c = 0; c < 3; c++) {
          const [was, to] = [out[p + c] as number, mark.color[c] as number];
          out[p + c] = Math.floor((was * (unit - a) + to * a) / unit);
        }
      }
    }
  }
}

/** Autoplacers in the generator's order: by the Lua's `order`, then by name. */
export function inStreamOrder<T extends { name: string; order: string }>(autoplacers: T[]): T[] {
  const key = (a: T) => `${a.order}\0${a.name}`;
  return autoplacers.toSorted((a, b) => (key(a) < key(b) ? -1 : 1));
}
