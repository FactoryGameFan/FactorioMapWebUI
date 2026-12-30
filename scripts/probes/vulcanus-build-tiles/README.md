# vulcanus-build-tiles

Records which tiles of a real Vulcanus surface a player can build on, so the
engine's `buildTiles` view and the Map Tools build area finder can be graded
against the game (issue 666).

```bash
FMW_FULL=/tmp/tiles FMW_FACTORIO=/path/to/factorio node --experimental-strip-types scripts/probes/vulcanus-build-tiles/capture.ts
node --experimental-strip-types scripts/probes/vulcanus-build-tiles/check.ts /tmp/tiles
python3 scripts/probes/vulcanus-build-tiles/explosives.py /path/to/factorio
```

Run them from the repository root. Make the `FMW_FULL` folder first.

- `capture.ts` needs `factorio-oracle` and takes about 40 seconds. For three maps
  it removes everything but the cliffs, then asks `can_place_entity` for a stone
  wall and a transport belt on each tile from -1024 to 1023. It writes
  `test/fixtures/oracle-vulcanus-build-tiles.seeds3.json`, which keeps one 384 x
  384 window a map. `FMW_FULL` keeps the whole squares too. `FMW_OUT` writes the
  fixture somewhere else. `FMW_NO_DEMOLISHERS=1` makes the maps without
  demolishers, as a control.
- `check.ts` runs the finder on those maps and counts the blocked tiles in its
  lists. A map takes about 90 seconds. Name map seeds after the folder to run one
  map per process.
- `explosives.py` throws cliff explosives at a crater ring and at a cliff.

## What it showed at 2.1.28

- The finder's 60 areas hold 722,397 tiles with cliffs in the way, and the game
  blocks none of them. Before issue 666 it was 611 of 726,067: 604 crater ring
  tiles and 7 cliff edges.
- With cliffs removed they hold 3,450,000 tiles and none is lava. Before, it was 1
  of 3,450,032.
- Over the whole squares the engine misses 69 blocked tiles of 901,651. Without
  demolishers it misses none: a demolisher crushes a cliff, and the cliff beside
  it turns.
- Cliff explosives destroy a `crater-cliff` segment, as they do a cliff.
