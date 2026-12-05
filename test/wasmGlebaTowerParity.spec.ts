/**
 * The Gleba tower finder (#581) against real agricultural towers, through the
 * shipped `engine.wasm`.
 *
 * Ground truth is `test/fixtures/oracle-gleba-towers.json`, from
 * `scripts/probes/gleba-towers`: three natural surfaces graded here (map seed
 * 123456 at defaults, map seed 2026 at defaults, and 123456 with the
 * `gleba_cliff` control at frequency 2 and size 2), each with the soil and cliffs
 * around the window -512..511, a sample of tiles checked with the game's own
 * `can_place_entity`, and towers the game ran for 30,000 ticks.
 *
 * The towers were picked by the tool before the game ran: its best listed
 * spots, spots where a cliff blocks some soil cells, low ones, spots that
 * score 0 with whole soil squares in reach off the cell grid, and spots the
 * tool says a tower cannot stand on (built anyway with `create_entity`, which
 * does not test tiles, so their cells still grade).
 *
 * `crates/fmw-noise/src/fixtures/gleba_towers.rs` grades the rules alone on
 * the game's own ground. This spec grades what the app shows: the module's
 * surface, its scores and its stand bit.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeAll, describe, expect, it } from "vite-plus/test";
import {
  CELL_TILES,
  scoreTowers,
  TOWER_RADIUS_CELLS,
  type Fruit,
  type TowerScoreMap,
} from "../src/noise/towers/findTowerSpots";
import {
  compileEngine,
  instantiateEngine,
  renderThroughWasm,
  type EngineExports,
} from "../src/noise/wasm/engine";
import { TOWER_BITS, type GlebaControls } from "../src/noise/wasm/request";

interface FixtureTower {
  x: number;
  y: number;
  fruit: Fruit;
  kind: string;
  canPlace: boolean;
  plantings: number;
  planted: string;
}
interface FixtureArm {
  name: string;
  surfaceSeed: number;
  controls: Record<string, { frequency: number; size: number }>;
  window: { x0: number; y0: number; side: number; ring: number };
  soil: Record<Fruit, [number, number, number][]>;
  stand: [number, number, 0 | 1][];
  towers: FixtureTower[];
}
interface Fixture {
  factorio: string;
  buildLine: string;
  arms: FixtureArm[];
}

const fixture = JSON.parse(
  readFileSync(join(import.meta.dirname, "fixtures", "oracle-gleba-towers.json"), "utf8"),
) as Fixture;

let engine: EngineExports;
beforeAll(async () => {
  engine = await instantiateEngine(
    await compileEngine(
      readFileSync(join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm")),
    ),
  );
});

function glebaControls(arm: FixtureArm): GlebaControls {
  const c = arm.controls.gleba_cliff;
  return c ? { cliffFrequency: c.frequency, cliffContinuity: c.size } : {};
}

/** The module's scores over the arm's window, through the shipped module. */
function score(arm: FixtureArm): Promise<TowerScoreMap> {
  return scoreTowers({
    seed0: arm.surfaceSeed,
    glebaControls: glebaControls(arm),
    radius: arm.window.side / 2,
    concurrency: 1,
    execute: (req) => {
      const px = renderThroughWasm(engine, {
        planet: "gleba",
        view: "towerScores",
        seed0: req.seed0,
        width: req.width,
        height: req.height,
        originX: req.originX,
        originY: req.originY,
        tilesPerPixel: 1,
        glebaControls: req.glebaControls,
      });
      return Promise.resolve({
        id: req.id,
        buffer: new Uint8ClampedArray(px).buffer,
        width: req.width,
        height: req.height,
      });
    },
  });
}

const CELL_BIT: Record<Fruit, number> = {
  yumako: TOWER_BITS.yumakoCell,
  jellynut: TOWER_BITS.jellynutCell,
};
const SOIL_BIT: Record<Fruit, number> = {
  yumako: TOWER_BITS.yumakoSoil,
  jellynut: TOWER_BITS.jellynutSoil,
};

interface Grade {
  /** Towers whose stand bit matches `can_place_entity`. */
  standAtTowers: [number, number];
  /** Sampled tiles whose stand bit matches `can_place_entity`. */
  standSample: [number, number];
  /** Tower cells (48 per tower) where our planting flag matches the game. */
  cells: [number, number];
  /** Of those, the cells the game planted. */
  planted: number;
  /** Standing towers whose score equals the cells the game planted. */
  scores: [number, number];
  /** Cell centres in the window whose all-soil flag matches the game's soil, both fruits. */
  soilCells: [number, number];
  /** Of the cell centres, those that are all soil in the game, both fruits. */
  soilCellsInGame: number;
}

function grade(arm: FixtureArm, map: TowerScoreMap): Grade {
  const at = (x: number, y: number) => (y - map.y0) * map.side + (x - map.x0);
  const g: Grade = {
    standAtTowers: [0, 0],
    standSample: [0, 0],
    cells: [0, 0],
    planted: 0,
    scores: [0, 0],
    soilCells: [0, 0],
    soilCellsInGame: 0,
  };
  for (const t of arm.towers) {
    const stands = ((map.bits[at(t.x, t.y)] as number) & TOWER_BITS.stand) !== 0;
    g.standAtTowers[1]++;
    if (stands === t.canPlace) g.standAtTowers[0]++;
    let n = 0;
    let planted = 0;
    for (let j = -TOWER_RADIUS_CELLS; j <= TOWER_RADIUS_CELLS; j++) {
      for (let i = -TOWER_RADIUS_CELLS; i <= TOWER_RADIUS_CELLS; i++) {
        const game = t.planted[n++] === "1";
        if (i === 0 && j === 0) {
          expect(game, `${arm.name} (${t.x}, ${t.y}) planted its own cell`).toBe(false);
          continue;
        }
        const b = map.bits[at(t.x + CELL_TILES * i, t.y + CELL_TILES * j)] as number;
        const ours = (b & CELL_BIT[t.fruit]) !== 0;
        g.cells[1]++;
        if (ours === game) g.cells[0]++;
        if (game) {
          g.planted++;
          planted++;
        }
      }
    }
    if (stands) {
      g.scores[1]++;
      if (map.score[t.fruit][at(t.x, t.y)] === planted) g.scores[0]++;
    }
  }
  for (const [x, y, can] of arm.stand) {
    const stands = ((map.bits[at(x, y)] as number) & TOWER_BITS.stand) !== 0;
    g.standSample[1]++;
    if (stands === (can === 1)) g.standSample[0]++;
  }
  // Every cell centre whose 9 tiles lie in the window, against the game's
  // soil: the fixture lists every natural soil tile there.
  for (const fruit of ["yumako", "jellynut"] as const) {
    const soil = new Set<number>();
    for (const [y, x0, x1] of arm.soil[fruit]) {
      // Only tiles inside the window: `at` would alias one outside onto another row.
      if (y < map.y0 || y >= map.y0 + map.side) continue;
      for (let x = Math.max(x0, map.x0); x <= Math.min(x1, map.x0 + map.side - 1); x++) {
        soil.add(at(x, y));
      }
    }
    for (let y = map.y0 + 1; y < map.y0 + map.side - 1; y++) {
      for (let x = map.x0 + 1; x < map.x0 + map.side - 1; x++) {
        let all = true;
        for (let dy = -1; dy <= 1 && all; dy++) {
          for (let dx = -1; dx <= 1 && all; dx++) all = soil.has(at(x + dx, y + dy));
        }
        const ours = ((map.bits[at(x, y)] as number) & SOIL_BIT[fruit]) !== 0;
        g.soilCells[1]++;
        if (ours === all) g.soilCells[0]++;
        if (all) g.soilCellsInGame++;
      }
    }
  }
  return g;
}

/**
 * Frozen per arm. Measured 2026-12-04 against the 2.1.23 capture. Each is an
 * exact count, not a tolerance, and all but one sampled tile (in `cliffs`) match. Each arm has 26 towers (20
 * that can stand, 6 the tool says cannot, and the game agrees on all 26) and
 * 1,248 cells, of which the game planted 322, 269 and 322; the 18 zero-score
 * towers (6 per arm) planted nothing. The `cliffs` arm moves no cell: its
 * extra cliffs block no soil cell on this map, which the Rust whole-window
 * measurement shows for the whole window.
 */
const FROZEN: Record<string, Grade> = {
  default: {
    standAtTowers: [26, 26],
    standSample: [2048, 2048],
    cells: [1248, 1248],
    planted: 322,
    scores: [20, 20],
    soilCells: [2088968, 2088968],
    soilCellsInGame: 4470,
  },
  seed2: {
    standAtTowers: [26, 26],
    standSample: [2048, 2048],
    cells: [1248, 1248],
    planted: 269,
    scores: [20, 20],
    soilCells: [2088968, 2088968],
    soilCellsInGame: 3458,
  },
  cliffs: {
    standAtTowers: [26, 26],
    // One miss, at tile (-35, 64): the game has a south-to-north cliff at
    // (-34, 62.5) whose box reaches the tower, and the module places a
    // none-to-north there. At this cliff setting the module places 5,126 of
    // the game's 5,140 window cliffs (14 game-only, 11 ours-only, mostly the
    // same position with another orientation); at defaults all 2,484 match.
    // That is the cliff port, not the tower rules (#606).
    standSample: [2047, 2048],
    cells: [1248, 1248],
    planted: 322,
    scores: [20, 20],
    soilCells: [2088968, 2088968],
    soilCellsInGame: 4470,
  },
};

describe("Gleba agricultural towers against the game", () => {
  it("records which game it was captured from", () => {
    expect(fixture.factorio).toBe("2.1.23");
    expect(fixture.buildLine).toContain("Version: 2.1.23 ");
    expect(fixture.arms.map((a) => a.name)).toEqual(["default", "seed2", "cliffs", "placed"]);
  });

  // The `placed` arm's cliffs were put there by script, and the module does not
  // place them, so it is graded on the game's own ground in
  // `crates/fmw-noise/src/fixtures/gleba_towers.rs` instead.
  for (const arm of fixture.arms.filter((a) => a.name !== "placed")) {
    it(`${arm.name}: the module's towers plant what the game's planted`, async () => {
      const g = grade(arm, await score(arm));
      expect(g).toEqual(FROZEN[arm.name]);
    }, 120_000);
  }
});
