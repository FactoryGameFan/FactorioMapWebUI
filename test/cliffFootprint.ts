/**
 * Each orientation's `collision_bounding_box`, in 1/256 tile from the cliff:
 * left, top, right, bottom. `CLIFF_ORIENTATION_COLLISION_BOX` in
 * `crates/fmw-noise/src/cliffs/catalog.rs` holds the same boxes in tiles. All
 * but the four straight ones are turned an eighth of a circle.
 */
const CLIFF_BOX: Readonly<Record<string, readonly [number, number, number, number]>> = {
  "west-to-east": [-512, -384, 512, 384],
  "north-to-south": [-256, -512, 256, 512],
  "east-to-west": [-512, -128, 512, 128],
  "south-to-north": [-256, -512, 256, 512],
  "west-to-north": [-591, -735, -48, 351],
  "north-to-east": [-223, -463, 863, 79],
  "east-to-south": [10, -132, 373, 772],
  "south-to-west": [-644, 138, 260, 501],
  "west-to-south": [-863, -79, 223, 463],
  "north-to-west": [-373, -772, -10, 132],
  "east-to-north": [-260, -501, 644, -138],
  "south-to-east": [48, -351, 591, 735],
  "west-to-none": [-565, -362, -202, 362],
  "none-to-east": [21, -181, 746, 181],
  "east-to-none": [229, -170, 410, 554],
  "none-to-west": [-682, 102, 45, 283],
  "north-to-none": [-234, -437, 490, -74],
  "none-to-south": [37, -196, 218, 708],
  "south-to-none": [-580, 165, 324, 346],
  "none-to-north": [-309, -618, 53, 106],
};

const STRAIGHT = new Set(["west-to-east", "north-to-south", "east-to-west", "south-to-north"]);

/** The sine and the cosine of an eighth turn as the game stores them: 1.15 fixed point, as f32. */
const SCALE = Math.fround(2 ** -15 * (1 + 2 ** -15));
const SIN = Math.fround(0x5a82 * SCALE);

/**
 * The bounds the game's map paints a cliff over, in 1/256 tile from the cliff:
 * left, top, right, bottom. `x` and `y` are its position in 1/256 tile.
 *
 * They depend on the position. The game (`BoundingBox::getAABB`) truncates the
 * box's centre toward zero, so they move by a unit or two where the centre is
 * negative, and that can cross a tile line. This is a second writing of
 * `StandingCliff::footprint` in `crates/fmw-noise/src/cliffs/standing.rs`;
 * `scripts/probes/chart-draw-order/cliff-tiles.ts` grades it on the game's maps.
 */
export function cliffBounds(orientation: string, x: number, y: number): number[] {
  const box = CLIFF_BOX[orientation];
  if (!box) throw new Error(`no cliff orientation "${orientation}"`);
  if (STRAIGHT.has(orientation)) return [...box];
  const [left, top, right, bottom] = [x + box[0], y + box[1], x + box[2], y + box[3]];
  const cx = Math.trunc((left + right) / 2);
  const cy = Math.trunc((top + bottom) / 2);
  // How far a corner reaches from the centre on each axis once it is turned.
  const turned = (px: number, py: number): [number, number] => [
    Math.abs(Math.trunc((px - cx) * SIN - (py - cy) * SIN)),
    Math.abs(Math.trunc((px - cx) * SIN + (py - cy) * SIN)),
  ];
  const [a, b] = [turned(left, top), turned(right, top)];
  const [w, h] = [Math.max(a[0], b[0]), Math.max(a[1], b[1])];
  return [cx - w - x, cy - h - y, cx + w - x, cy + h - y];
}

/** A cliff's `map_color`, painted solid: Nauvis's `cliff` and Gleba's `cliff-gleba`. */
export const CLIFF_COLOR: readonly number[] = [144, 119, 87];
