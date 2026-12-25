# What the game's own map shows for cliffs, trees, rocks and ores (#535, #84)

A cliff's box, a tree's and a rock's can cover the same tile. This probe asks the
game which one its map shows, and which tiles it paints for a cliff at all.

```bash
export FACTORIO_PROBE_ROOT=<unpacked factorio folder>
node --experimental-strip-types scripts/probes/chart-draw-order/capture.ts [whole-window-dir]
FMW_SET=cliffs node --experimental-strip-types scripts/probes/chart-draw-order/capture.ts [whole-window-dir]
node --experimental-strip-types scripts/probes/chart-draw-order/cliff-tiles.ts <whole-window-dir>
```

It needs `factorio-oracle` and `gdb`. Each set takes about two minutes, most
of it gdb. It generates a surface of each planet,
removes the demolishers (they break cliffs on their way while the map is charted),
lets the game chart it, and reads the chart back with `LuaForce.get_chunk_chart`.
The first set writes `test/fixtures/oracle-chart-draw-order.json` (14 chunks of map
seed 123456) and the second `test/fixtures/oracle-cliff-chart-tiles.json` (8 chunks
of map seed 777001). `test/wasmChartDrawOrder.spec.ts` grades both. Given a folder,
it also writes each planet's whole window there: 512 by 512 tiles for the first set
and 1024 by 1024 for the second. `cliff-tiles.ts` grades the cliffs of those.

## Why gdb

A headless run never charts. `LuaForce.chart` queues the chunks, but the game
only works through the queue while the force has a connected player.
`no-player.py` turns that one test off in the running process. It finds the test
by its instructions and stops if it does not find exactly one.

## What it showed, on 2.1.28

The rule is in the header of `crates/fmw-wasm/src/chart.rs`. The code gave the
shape of it (a walk over cells, no layers) and the charts settled the two parts
the code left open: cells go column by column, and the oldest entity of a cell is
on top. Among pixels where the choices below disagree, the number that match:

| order                        | Nauvis | Vulcanus | Fulgora | Gleba   |
| ---------------------------- | ------ | -------- | ------- | ------- |
| a fixed order of kinds (old) | 12     | 74       | 199     | 65      |
| rows, newest on top          | 50     | 126      | 432     | 53      |
| rows, oldest on top          | 62     | 214      | 487     | 106     |
| columns, newest on top       | 57     | 160      | 449     | 66      |
| **columns, oldest on top**   | **69** | **250**  | **504** | **119** |
| pixels                       | 69     | 255      | 508     | 127     |

Tiles under an ore the map leaves out are not counted. In every miss that is left
the app showed a cliff and the map something else. The order was right there: the
app gave the cliff the wrong tiles (next section). With the right tiles no pixel of
those windows has a cliff in the app over something else the app draws.

A second Nauvis window, charted after the rule was settled, checks it on rocks over
coal (tiles 71 to 198 by 1302 to 1429): 89 tiles hold both, the rule gives the map's
colour on all 89, and the old order did on 52. `test/elevationRenderRequest.spec.ts`
pins those.

Aquilo (1024 by 1024): 21 pixels changed and all 21 now match. Icebergs over
brine and vents, and crude oil over icebergs, all showed up. It has no chunk in
the fixture, because the wells rewrite tiles near them at random and the app
draws the expected outcome (#586). `test/wasmAquiloRenderParity.spec.ts` pins
seven of those pixels.

The preview is different. It draws every cliff first and the other entities over
them (`MapPreviewGenerator::Worker::computeEntities`). The app follows the map at
one tile per pixel and the preview zoomed out.

## The tiles of a cliff

"The tiles a cliff covers" in `docs/rust-wasm-port.md` has the rule. In short, the
map paints the bounds of the cliff's turned box where the cliff stands, and those
bounds move by up to 2/256 of a tile between the two sides of the origin. The app
used one table of bounds for every position. Pixels in a cliff's colour, away from
every other entity:

| planet   | map seed | window | cliffs | now: right | only ours | only the map's | one table: right | only ours | only the map's |
| -------- | -------- | ------ | -----: | ---------: | --------: | -------------: | ---------------: | --------: | -------------: |
| Nauvis   | 123456   | 512    |     23 |         57 |         0 |              0 |               57 |         0 |              0 |
| Nauvis   | 777001   | 1024   |    822 |      7,327 |         0 |              0 |            7,309 |       112 |             18 |
| Vulcanus | 123456   | 512    |  1,689 |     14,247 |         0 |              0 |           14,069 |        86 |            178 |
| Vulcanus | 777001   | 1024   | 10,091 |     79,971 |         0 |              0 |           79,077 |     2,223 |            894 |
| Fulgora  | 123456   | 512    |    915 |      7,808 |         0 |              0 |            7,733 |       264 |             75 |
| Fulgora  | 777001   | 1024   |  3,021 |     27,157 |         0 |              0 |           26,866 |       601 |            291 |
| Gleba    | 123456   | 512    |    536 |      5,407 |         0 |              0 |            5,340 |       121 |             67 |
| Gleba    | 777001   | 1024   |  2,644 |     26,419 |         0 |              0 |           26,000 |       410 |            419 |

The rule comes from the binary, not from either window. The first row of a planet
is the window PR #650 measured, and the second one nothing was looked at in before
the rule was written down. Between them they hold all 20 orientations on every side
of the origin.

The 8 chunks of the second fixture hold every orientation and side where the two
rules differ, 13 in all.
