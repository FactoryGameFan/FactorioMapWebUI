# The two numbers the cliff generator reads at each corner (#535)

The game evaluates noise at single points or over a chunk's grid, and the two
round differently. The cliff generator reads `cliff_elevation` and `cliffiness`
at corners 4 tiles apart. This probe reads both out of the running game, to see
which way it evaluates them.

```bash
export FMW_FACTORIO_2_1_28=<unpacked factorio folder>
node --experimental-strip-types scripts/probes/cliff-lattice/capture.ts
```

It needs `factorio-oracle` and `gdb`, and takes 1.5 to 3 minutes, most of it gdb
reading debug info. It writes `test/fixtures/oracle-cliff-lattice.json`: eight
arms (four planets, each at default and at moved sliders) with the two chunks per
arm where the two ways place different cliffs. The tests are in
`crates/fmw-noise/src/fixtures/cliff_lattice.rs`.

## What it showed, on 2.1.28

**The generator uses the grid.** Corners that match the game bit for bit, of
110,889 per arm (1,369 chunks of 81 corners):

| arm             | elevation, grid | elevation, points | cliffiness, grid | cliffiness, points |
| --------------- | --------------- | ----------------- | ---------------- | ------------------ |
| Nauvis          | 110,889         | 31,292            | 110,889          | 110,888            |
| Nauvis, moved   | 110,889         | 4,925             | 110,889          | 110,889            |
| Vulcanus        | 110,807         | 34,658            | 110,889          | 100,755            |
| Vulcanus, moved | 110,662         | 24,198            | 110,889          | 101,893            |
| Fulgora         | 110,889         | 58,544            | 110,889          | 109,394            |
| Fulgora, moved  | 110,889         | 44,110            | 110,889          | 109,145            |
| Gleba           | 110,889         | 44,473            | 110,889          | 102,755            |
| Gleba, moved    | 110,889         | 24,889            | 110,889          | 102,421            |

The 82 and 227 Vulcanus corners are off by 1 to 19 of the last f32 step, the same
from both chunks that share a corner. So it is not a matter of grid or points. It
moves no cell in these windows and is open.

**It rarely moves a cliff.** Cells that differ between the two, over 90,000 chunks:

| planet   | default sliders | moved sliders  |
| -------- | --------------- | -------------- |
| Nauvis   | 15 of 89,229    | 34 of 145,234  |
| Vulcanus | 88 of 854,108   | 202 of 872,485 |
| Fulgora  | 19 of 266,628   | 15 of 284,883  |
| Gleba    | 22 of 300,445   | 43 of 695,423  |

On the 16 chunks in the fixture, which were picked because the two differ there,
the grid gives the game's cells on all 16.

**It does not explain the cliffs still missing or extra on Vulcanus (#84) and
Fulgora.** The whole-window scores did not change. At those spots the game's own
numbers give the same cells as ours, so the difference is made later, when the
surface is built.
