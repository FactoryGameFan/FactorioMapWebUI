# Which entities a cliff's tilted box meets (#84)

One Vulcanus cliff at a time on an empty surface, in all 20 orientations and on
each side of the origin. The probe asks the running game two things about it:
which tiles a new calcite must land on to destroy it, and where a big rock is
blocked by it.

```bash
export FMW_FACTORIO_2_1_28=<headless 2.1.28 install>/factorio
node --experimental-strip-types scripts/probes/cliff-entity-search/capture.ts
```

It takes a few seconds and writes
`test/fixtures/oracle-cliff-entity-search.json`, whose `about` field describes
the layout. `FMW_OUT` sends the file somewhere else.

## Why

Near (174, 340) at map seed 123456 the game keeps two cliffs that the port
changed. A calcite's search box starts at x = 176. The tilted cliff's corner is
at x = 176.0013, so the exact box test says they touch, and the port destroyed
the cliff.

## What the game does

Read from the 2.1.28 binary:

- `Surface::addEntityWithoutSetup` lists an entity in every 2 by 2 tile cell
  that its upright bounds cover (`edge >> 9`, in 1/256 tiles).
- `HeuristicEntitySearch` works out the cells of the search box's bounds and
  looks only there. The exact test then runs on what it finds.
- `BoundingBox::getAABB` cuts a tilted box's corners down to whole 1/256 tiles.
  That cliff's bounds end at 175.996, in the cell before the calcite's, so the
  search never sees it.

Two upright boxes that touch always share a cell. Only a tilted box can touch
without sharing one, and only at an even tile line.

## What it found (2026-12-25)

| test                 | calcite tiles wrong (1,142 hits) | rock rows wrong (138,420 hits) |
| -------------------- | -------------------------------: | -----------------------------: |
| exact box test alone |                               10 |                             66 |
| with the shared cell |                                0 |                              0 |

`crates/fmw-noise/src/fixtures/cliff_entity_search.rs` holds both rows.
