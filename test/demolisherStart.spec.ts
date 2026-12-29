import { describe, expect, it } from "vite-plus/test";
import fixture from "./fixtures/oracle-vulcanus-demolisher-territories.seeds5.json";
import { demolisherFreeChunks } from "../src/noise/buildAreas/demolisherStart";

/**
 * The safe rule against real Vulcanus surfaces
 * (`scripts/probes/vulcanus-demolisher-territories`): five map seeds, 64 x 64
 * chunks each.
 */
const R = fixture.radiusChunks;

function ourRows(surfaceSeed: number): string[] {
  const isSafe = demolisherFreeChunks(surfaceSeed);
  return Array.from({ length: 2 * R }, (_u, j) =>
    Array.from({ length: 2 * R }, (_v, i) => (isSafe(i - R, j - R) ? "." : "#")).join(""),
  );
}

describe("demolisherFreeChunks", () => {
  const maps = fixture.arms.filter((a) => a.name === "default");

  it("covers five maps, both starting directions among them", () => {
    expect(maps).toHaveLength(5);
    expect(new Set(maps.map((a) => a.surfaceSeed & 1)).size).toBe(2);
  });

  it("is the game's demolisher_starting_area on every chunk", () => {
    for (const a of fixture.arms)
      expect(ourRows(a.surfaceSeed), String(a.mapSeed)).toEqual(a.startRows);
  });

  it("never calls a demolisher's chunk safe, and misses 4 safe ones of 779", () => {
    let free = 0;
    let missed = 0;
    let wronglySafe = 0;
    for (const a of maps) {
      const ours = ourRows(a.surfaceSeed).join("");
      const game = a.freeRows.join("");
      for (let i = 0; i < game.length; i++) {
        if (game[i] === ".") free++;
        if (game[i] === "." && ours[i] === "#") missed++;
        if (game[i] === "#" && ours[i] === ".") wronglySafe++;
      }
    }
    expect({ free, missed, wronglySafe }).toEqual({ free: 779, missed: 4, wronglySafe: 0 });
  });

  it("rests on the game making no demolishers with no enemies, and all of them in peaceful mode", () => {
    const arm = (name: string) => fixture.arms.find((a) => a.name === name)!;
    expect(arm("no-enemies").noEnemiesMode).toBe(true);
    expect(arm("no-enemies").territories).toBe(57);
    expect(arm("no-enemies").demolishers).toBe(0);
    expect(arm("peaceful").peacefulMode).toBe(true);
    expect(arm("peaceful").demolishers).toBe(57);
  });
});
