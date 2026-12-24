import { CLIFF_AABB, CLIFF_COLOR } from "./cliffFootprint";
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

type Autoplacer = { name: string; type: string; collisionBox: number[] };
export type Fixture = {
  names: string[];
  entities: number[][];
  autoplacers: Autoplacer[];
  orientations?: string[];
};

/** Each tree's and rock's collision box, in 1/256 tile, from the game's facts. */
const BOXES = new Map(
  (treesArm.autoplacers as Autoplacer[]).map((a) => [
    a.name,
    { box: a.collisionBox.map((v) => Math.round(v * 256)), tree: a.type === "tree" },
  ]),
);
const isTree = (name: string) => BOXES.get(name)?.tree === true;
const isRock = (name: string) => ["huge-rock", "big-rock", "big-sand-rock"].includes(name);
const isEnemy = (name: string) => name.endsWith("-spawner") || name.endsWith("-worm-turret");
const isResource = (name: string) => RESOURCE_COLOR[name] !== undefined;

/**
 * `terrain` with a fixture's trees (when `trees`), then cliffs (when
 * `cliffs`), then resources (when `resources`), then rocks (when `rocks`),
 * then spawners and worms (when `enemies`) painted on it, each over the
 * tiles `floor(left)` to `ceil(right) - 1` of its collision box (a cliff's:
 * its orientation's box AABB), as the module paints them: trees first,
 * blended, then the rest solid. `side` is the square window's side and `x0`,
 * `y0` its origin.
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
  const paint = (
    keep: (name: string) => boolean,
    blend: boolean,
    solidOf: (name: string) => readonly number[] = () => ROCK,
  ) => {
    for (const [k, x, y] of f.entities) {
      const name = f.names[k as number] as string;
      if (!keep(name)) continue;
      const solid = solidOf(name);
      const [l, t, r, b] = BOXES.get(name)!.box as [number, number, number, number];
      const fx0 = Math.floor(((x as number) + l) / 256);
      const fx1 = Math.floor(((x as number) + r - 1) / 256);
      const fy0 = Math.floor(((y as number) + t) / 256);
      const fy1 = Math.floor(((y as number) + b - 1) / 256);
      for (let ty = Math.max(fy0, y0); ty <= Math.min(fy1, y0 + side - 1); ty++) {
        for (let tx = Math.max(fx0, x0); tx <= Math.min(fx1, x0 + side - 1); tx++) {
          const p = ((ty - y0) * side + (tx - x0)) * 4;
          for (let c = 0; c < 3; c++) {
            const want = (blend ? TREE_BLEND : solid)[c] as number;
            out[p + c] = blend ? ((256 - 102) * (out[p + c] as number) + 102 * want) >> 8 : want;
          }
        }
      }
    }
  };
  if (trees) paint(isTree, true);
  if (cliffs) {
    for (const [k, x, y, o] of f.entities) {
      if (f.names[k as number] !== "cliff") continue;
      const [l, t, r, b] = CLIFF_AABB[f.orientations![o as number]!]!;
      const fx0 = Math.floor(((x as number) + l) / 256);
      const fx1 = Math.floor(((x as number) + r - 1) / 256);
      const fy0 = Math.floor(((y as number) + t) / 256);
      const fy1 = Math.floor(((y as number) + b - 1) / 256);
      for (let ty = Math.max(fy0, y0); ty <= Math.min(fy1, y0 + side - 1); ty++) {
        for (let tx = Math.max(fx0, x0); tx <= Math.min(fx1, x0 + side - 1); tx++) {
          const p = ((ty - y0) * side + (tx - x0)) * 4;
          for (let c = 0; c < 3; c++) out[p + c] = CLIFF_COLOR[c] as number;
        }
      }
    }
  }
  if (resources) paint(isResource, false, (name) => RESOURCE_COLOR[name] as number[]);
  if (rocks) paint(isRock, false);
  if (enemies) paint(isEnemy, false, () => ENEMY);
  return out;
}

export function differing(a: ArrayLike<number>, b: ArrayLike<number>): number {
  let n = 0;
  for (let i = 0; i < a.length; i += 4) {
    if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++;
  }
  return n;
}
