/**
 * Which chunks near spawn have no demolisher (#304).
 *
 * Vulcanus gives every chunk to a demolisher's territory except those of one
 * circle beside spawn, where the game's `demolisher_starting_area` is above 0
 * (`space-age/prototypes/planet/planet-vulcanus-map-gen.lua`):
 *
 * ```text
 * demolisher_starting_area = 0 < starting_spot_at_angle{
 *   angle = vulcanus_mountains_angle - 5 * vulcanus_starting_direction,
 *   distance = 100 * vulcanus_starting_area_radius + 32, radius = 7 * 32, ... }
 * ```
 *
 * The game reads it once per chunk, at the chunk's top-left tile. Graded in
 * `test/demolisherStart.spec.ts` against five real surfaces: this formula
 * never calls a demolisher's chunk safe. It misses 4 chunks of 779 that are
 * safe because the game deletes a territory of under 10 chunks. That error is
 * on the careful side, so the territories themselves are not computed.
 *
 * With "no enemies" on, the game still makes the territories and puts nothing
 * in them (same fixture), so the caller treats every chunk as safe. Peaceful
 * mode keeps every demolisher.
 */
import { demolisherStartTrig } from "../wasm/request";

const f32 = Math.fround;

/** `vulcanus_starting_area_radius`, `0.7 * 0.75`. */
const STARTING_AREA_RADIUS = f32(f32(0.7) * 0.75);
const DISTANCE = f32(f32(100 * STARTING_AREA_RADIUS) + 32);
const RADIUS = 7 * 32;

/** Whether chunk `(cx, cy)` is outside every demolisher's territory. */
export type ChunkIsSafe = (cx: number, cy: number) => boolean;

/** The rule for one surface seed. Per-step f32, as `starting_spot_at_angle.rs`. */
export function demolisherFreeChunks(seed0: number): ChunkIsSafe {
  const { sin, cos } = demolisherStartTrig(seed0);
  const centreX = f32(DISTANCE * sin);
  const centreY = f32(-DISTANCE * cos);
  return (cx, cy) => {
    const dx = f32(centreX - cx * 32);
    const dy = f32(centreY - cy * 32);
    const root = f32(Math.sqrt(f32(f32(dx * dx) + f32(dy * dy))));
    return f32(1 - f32(root / RADIUS)) > 0;
  };
}
