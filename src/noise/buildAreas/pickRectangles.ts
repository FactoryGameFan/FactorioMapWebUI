/**
 * The largest clear rectangles in a grid, best first, no two overlapping.
 *
 * Repeating `largestRectangle` on the whole grid for each listed row would
 * freeze the page: this runs on the main thread, over up to 4096 x 4096 tiles
 * and four lists. Two things prevent that.
 *
 * - **Each row's best rectangle is kept.** Taking a rectangle can only change
 *   rows from its top edge down to where its columns are next all blocked, so
 *   only those rows are swept again.
 * - **The sweep hands the thread back** whenever it has held it for
 *   `SLICE_MS`, through `pause`.
 */
import { largestInRow, type Rect } from "../islands/largestRectangle";

/** Set on a tile already inside a listed rectangle. Callers must not use it. */
export const TAKEN = 128;

/** Longest stretch of main-thread work between pauses, in ms. */
const SLICE_MS = 10;
/** Rows between two clock reads. */
const CLOCK_ROWS = 8;
/** Rows between two saved copies of the column heights. */
const SAVE_ROWS = 64;

export interface PickOptions {
  /** The grid, row-major, `side` tiles wide. `TAKEN` is set and cleared again. */
  readonly bits: Uint8Array;
  readonly side: number;
  /** A tile is clear when `(bits & mask) === want`. */
  readonly mask: number;
  readonly want: number;
  /** The part of the grid to search. */
  readonly window: Rect;
  readonly limit: number;
  /** Shortest side worth listing. */
  readonly minSide: number;
  /** Gives the thread back. Injected so a test can count the slices. */
  readonly pause: () => Promise<void>;
  readonly signal?: AbortSignal;
}

/** Let the page handle input and paint. Not `setTimeout`, which waits 4 ms once nested. */
export function pauseForPage(): Promise<void> {
  return new Promise((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      resolve();
    };
    port2.postMessage(null);
  });
}

export async function pickRectangles(opts: PickOptions): Promise<Rect[]> {
  const { bits, side, want, window, minSide } = opts;
  const { width, height } = window;
  const mask = opts.mask | TAKEN;
  const heights = new Int32Array(width);
  const stack = new Int32Array(width + 1);
  const out = new Int32Array(3);
  const area = new Int32Array(height);
  const left = new Int32Array(height);
  const wide = new Int32Array(height);
  const tall = new Int32Array(height);
  /** `saved[k]` is `heights` as it stood before row `k * SAVE_ROWS`. */
  const saved = Array.from({ length: Math.ceil(height / SAVE_ROWS) }, () => new Int32Array(width));
  const found: Rect[] = [];

  /** Sweep down from `from`, to the end or until `taken` no longer matters. */
  async function sweep(from: number, taken: Rect | null): Promise<void> {
    let since = performance.now();
    for (let y = from; y < height; y++) {
      if (y % SAVE_ROWS === 0) (saved[y / SAVE_ROWS] as Int32Array).set(heights);
      const row = (window.y + y) * side + window.x;
      for (let x = 0; x < width; x++) {
        heights[x] = ((bits[row + x] as number) & mask) === want ? (heights[x] as number) + 1 : 0;
      }
      area[y] = largestInRow(heights, width, stack, minSide, out);
      left[y] = out[0] as number;
      wide[y] = out[1] as number;
      tall[y] = out[2] as number;
      if (taken) {
        // A column whose clear run reaches up to the taken rectangle used to
        // run on into it. Once there is none, every later row is as it was.
        const below = y - (taken.y + taken.height - 1);
        if (below > 0) {
          let reaches = false;
          for (let x = taken.x; x < taken.x + taken.width && !reaches; x++) {
            reaches = heights[x] === below;
          }
          if (!reaches) return;
        }
      }
      if (y % CLOCK_ROWS === 0 && performance.now() - since > SLICE_MS) {
        await opts.pause();
        opts.signal?.throwIfAborted();
        since = performance.now();
      }
    }
  }

  const fill = (r: Rect, taken: boolean) => {
    for (let y = r.y; y < r.y + r.height; y++) {
      const row = (window.y + y) * side + window.x;
      for (let i = row + r.x; i < row + r.x + r.width; i++) {
        bits[i] = taken ? (bits[i] as number) | TAKEN : (bits[i] as number) & ~TAKEN;
      }
    }
  };

  try {
    await sweep(0, null);
    while (found.length < opts.limit) {
      let y = -1;
      let best = 0;
      for (let k = 0; k < height; k++) {
        if ((area[k] as number) > best) {
          best = area[k] as number;
          y = k;
        }
      }
      if (y < 0) break;
      const r: Rect = {
        x: left[y] as number,
        y: y - (tall[y] as number) + 1,
        width: wide[y] as number,
        height: tall[y] as number,
      };
      found.push(r);
      if (found.length === opts.limit) break;
      fill(r, true);
      const save = Math.floor(r.y / SAVE_ROWS);
      heights.set(saved[save] as Int32Array);
      await sweep(save * SAVE_ROWS, r);
    }
  } finally {
    // The last one may not have been filled; clearing it is harmless.
    for (const r of found) fill(r, false);
  }
  return found.map((r) => ({ ...r, x: r.x + window.x, y: r.y + window.y }));
}
