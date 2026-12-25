import { type ChartMark, inStreamOrder, paintInChartOrder } from "./chartOrder";
import { cliffBounds, CLIFF_COLOR } from "./cliffFootprint";
import treesArm from "./fixtures/oracle-nauvis-real-surface-trees.seed123456.json";

/**
 * Painting the GAME's Nauvis entities on a terrain render, by the rule the
 * module paints its own, so a render can be compared pixel for pixel with a
 * captured real surface. Shared by `wasmNauvisEntityParity.spec.ts` and
 * `wasmNauvisMapTypeParity.spec.ts`.
 */

/** The chart's default tree colour, blended at 102 / 256 once per tree. */
const TREE_BLEND: readonly number[] = [48, 99, 48];
/** The three rocks' `map_color`, painted solid. */
const ROCK: readonly number[] = [129, 105, 78];
/** The Nauvis enemy colour, `ENEMY_MAP_COLOR`, painted solid over a spawner or worm. */
const ENEMY: readonly number[] = [255, 26, 26];
/**
 * Each resource's `map_color` (base/prototypes/entity/resources.lua) times
 * 255, rounded half up, painted solid over its collision box.
 */
const RESOURCE_COLOR: Readonly<Record<string, readonly number[]>> = {
  coal: [0, 0, 0],
  "copper-ore": [205, 99, 55],
  "iron-ore": [106, 134, 148],
  stone: [176, 156, 109],
  "crude-oil": [199, 51, 196],
  "uranium-ore": [0, 179, 0],
};

type Autoplacer = { name: string; type: string; order: string; collisionBox: number[] };
export type Fixture = {
  names: string[];
  entities: number[][];
  autoplacers: Autoplacer[];
  orientations?: string[];
};

/** Each autoplacer's collision box, in 1/256 tile, from the game's facts, and its rank. */
const BOXES = new Map(
  inStreamOrder(treesArm.autoplacers as Autoplacer[]).map((a, rank) => [
    a.name,
    { box: a.collisionBox.map((v) => Math.round(v * 256)), tree: a.type === "tree", rank },
  ]),
);
const isTree = (name: string) => BOXES.get(name)?.tree === true;
const isRock = (name: string) => ["huge-rock", "big-rock", "big-sand-rock"].includes(name);
const isEnemy = (name: string) => name.endsWith("-spawner") || name.endsWith("-worm-turret");
const isResource = (name: string) => RESOURCE_COLOR[name] !== undefined;

/**
 * `terrain` with a fixture's entities painted on it, those of the layers asked
 * for, each over the tiles `floor(left)` to `ceil(right) - 1` of its collision
 * box (a cliff's: its orientation's box AABB), in the map's order. `side` is
 * the square window's side and `x0`, `y0` its origin.
 */
export function expectedFrom(
  f: Fixture,
  side: number,
  terrain: Uint8ClampedArray,
  {
    trees,
    rocks,
    enemies = false,
    resources = false,
    cliffs = false,
    x0,
    y0 = x0,
  }: {
    trees: boolean;
    rocks: boolean;
    enemies?: boolean;
    resources?: boolean;
    cliffs?: boolean;
    x0: number;
    y0?: number;
  },
): Uint8ClampedArray {
  const out = terrain.slice();
  const marks: ChartMark[] = [];
  for (const [k, x, y, o] of f.entities as [number, number, number, number][]) {
    const name = f.names[k] as string;
    if (name === "cliff") {
      const box = cliffBounds(f.orientations![o]!, x, y);
      if (cliffs) marks.push({ x, y, box, color: CLIFF_COLOR, rank: -1 });
      continue;
    }
    const { box, rank } = BOXES.get(name)!;
    const at = { x, y, box, rank };
    if (trees && isTree(name)) marks.push({ ...at, color: TREE_BLEND, blend: [102, 256] });
    if (rocks && isRock(name)) marks.push({ ...at, color: ROCK });
    if (enemies && isEnemy(name)) marks.push({ ...at, color: ENEMY, kind: "enemy" });
    if (resources && isResource(name)) {
      const kind = name === "crude-oil" ? undefined : "ore";
      marks.push({ ...at, color: RESOURCE_COLOR[name] as number[], kind });
    }
  }
  paintInChartOrder(out, { x0, y0, side }, marks);
  return out;
}

export function differing(a: ArrayLike<number>, b: ArrayLike<number>): number {
  let n = 0;
  for (let i = 0; i < a.length; i += 4) {
    if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++;
  }
  return n;
}
