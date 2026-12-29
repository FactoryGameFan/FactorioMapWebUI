/**
 * Largest axis-aligned all-land rectangle in a binary mask.
 *
 * Axis-aligned is not an approximation of a better answer - Factorio builds on
 * an axis-aligned grid, so a rotated rectangle would be the wrong shape even if
 * it were larger.
 *
 * Method: treat each row as the base of a histogram whose bar heights are the
 * runs of land ending at that row, then sweep each histogram with a monotonic
 * stack. O(width * height) overall, one pass per row.
 */

export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

const EMPTY: Rect = { x: 0, y: 0, width: 0, height: 0 };

/**
 * The largest rectangle standing on one row, given how many clear tiles run up
 * from that row in each column. Its area is returned, 0 when there is none, and
 * its left edge, width and height go into `out`, so a sweep allocates nothing
 * per row. On a tie the first one found wins.
 *
 * `minSide` skips rectangles narrower or shorter than that. Every rectangle
 * considered is as wide as it can be for its height, so the largest one that
 * passes is the true answer to "largest with both sides at least `minSide`".
 *
 * `stack` is scratch of at least `width + 1` entries.
 */
export function largestInRow(
  heights: Int32Array,
  width: number,
  stack: Int32Array,
  minSide: number,
  out: Int32Array,
): number {
  let bestArea = 0;
  // `stack` holds column indices whose bar heights are strictly increasing.
  let top = 0;
  for (let x = 0; x <= width; x++) {
    // A sentinel height of 0 past the right edge flushes the whole stack.
    const hx = x === width ? 0 : (heights[x] as number);
    while (top > 0 && (heights[stack[top - 1] as number] as number) >= hx) {
      const h = heights[stack[--top] as number] as number;
      // Left edge: one past the bar still on the stack, or 0 if none.
      const left = top === 0 ? 0 : (stack[top - 1] as number) + 1;
      const w = x - left;
      if (w * h > bestArea && w >= minSide && h >= minSide) {
        bestArea = w * h;
        out[0] = left;
        out[1] = w;
        out[2] = h;
      }
    }
    stack[top++] = x;
  }
  return bestArea;
}

export function largestRectangle(mask: Uint8Array, width: number, height: number): Rect {
  if (width <= 0 || height <= 0) return EMPTY;

  const heights = new Int32Array(width);
  const stack = new Int32Array(width + 1);
  const out = new Int32Array(3);
  let best = EMPTY;
  let bestArea = 0;

  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      heights[x] = mask[y * width + x] ? (heights[x] as number) + 1 : 0;
    }
    const area = largestInRow(heights, width, stack, 1, out);
    if (area > bestArea) {
      bestArea = area;
      const h = out[2] as number;
      best = { x: out[0] as number, y: y - h + 1, width: out[1] as number, height: h };
    }
  }

  return best;
}
