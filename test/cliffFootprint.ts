/**
 * Each cliff orientation's box AABB relative to the cell centre, in 1/256
 * tile: left, top, right, bottom. Printed from `StandingCliff::oriented` and
 * `get_aabb`; `CLIFF_FOOTPRINT_AABB` in `crates/fmw-noise/src/cliffs/standing.rs`
 * holds the same table and its test pins it to the geometry. Every cell centre
 * sits at the same tile fraction, so these are constants, and the engine paints
 * a cliff over the tiles `floor(low)` to `ceil(high) - 1` of them. Gleba's and
 * Nauvis's cliffs share every orientation's box.
 */
export const CLIFF_AABB: Readonly<Record<string, readonly [number, number, number, number]>> = {
  "west-to-east": [-512, -384, 512, 384],
  "north-to-south": [-256, -512, 256, 512],
  "east-to-west": [-512, -128, 512, 128],
  "south-to-north": [-256, -512, 256, 512],
  "west-to-north": [-896, -767, 256, 383],
  "north-to-east": [-255, -767, 895, 383],
  "east-to-south": [-257, -127, 639, 767],
  "south-to-west": [-639, -128, 255, 766],
  "west-to-south": [-895, -383, 255, 767],
  "north-to-west": [-640, -767, 256, 127],
  "east-to-north": [-255, -767, 639, 127],
  "south-to-east": [-257, -383, 895, 767],
  "west-to-none": [-768, -383, 0, 383],
  "none-to-east": [-1, -383, 767, 383],
  "east-to-none": [-1, -127, 639, 511],
  "none-to-west": [-640, -128, 2, 512],
  "north-to-none": [-255, -639, 511, 127],
  "none-to-south": [-256, -127, 510, 639],
  "south-to-none": [-511, -128, 255, 638],
  "none-to-north": [-511, -639, 255, 127],
};

/** A cliff's `map_color`, painted solid: Nauvis's `cliff` and Gleba's `cliff-gleba`. */
export const CLIFF_COLOR: readonly number[] = [144, 119, 87];
