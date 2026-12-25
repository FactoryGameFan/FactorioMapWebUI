# What the game's own map shows where entities share a tile (#535)

A cliff's box, a tree's and a rock's can cover the same tile. This probe asks the
game which one its map shows.

```bash
export FACTORIO_PROBE_ROOT=<unpacked factorio folder>
node --experimental-strip-types scripts/probes/chart-draw-order/capture.ts [whole-window-dir]
```

It needs `factorio-oracle` and `gdb`, and takes about 20 seconds. It generates a
surface of each planet, lets the game chart it, and reads the chart back with
`LuaForce.get_chunk_chart`. It writes `test/fixtures/oracle-chart-draw-order.json`
(14 chunks), which `test/wasmChartDrawOrder.spec.ts` grades. Given a folder, it
also writes the whole 512 by 512 window of each planet there.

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

Tiles under an ore the map leaves out are not counted. In
every miss that is left the app shows a cliff and the map shows something else. On
Gleba the map plainly has no cliff on those tiles (a tree over bare ground), so the
likely cause is the size of a cliff's footprint, not the order.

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
