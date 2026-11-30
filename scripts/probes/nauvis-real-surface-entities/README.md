# nauvis-real-surface-entities

Captures every autoplaced entity on a real Nauvis surface over the app's
default window, tiles -512..511 at map seed 123456 (the `oil` and `far`
arms: a window farther out). The engine's Nauvis `trees`, `rocks`,
`enemies`, `resources`, `cliffs` and `all` views are graded against it
(#16, #584).

```bash
node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=enemies node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=default node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=resources node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=oil node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=cliffs node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=far node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
```

Run it from the repository root. Each arm takes about 20 seconds and runs
Factorio 2.1.23 once through `factorio-oracle`, with `--factorio` and
`--version`. It stops unless the report's `buildLine` names 2.1.23.

## What it does

1. **Surface.** A fresh `game.create_surface()` with the `nauvis` surface's
   `map_gen_settings` and seed 123456. The game's own `nauvis` surface makes
   its spawn chunks before `on_init`, so a control set there would not reach
   them. No chunk may exist before the request.
2. **Generate.** One `request_to_generate_chunks` centred on the window's
   middle chunk with radius 18 (`{16, 16}` for the default window), then
   `force_generate_chunk_requests()`: the window and two chunks of margin.
3. **Read.** Every listed entity whose tile, `floor(position)`, is in the
   window or within 4 tiles of it, at its exact position; every entity
   autoplacer's facts from the prototypes at runtime; every tile's collision
   layers.

## The arms

- `trees` writes `test/fixtures/oracle-nauvis-real-surface-trees.seed123456.json`.
  `enemy-base`, `nauvis_cliff` and the six resource controls are at size 0
  and the cliff richness is 0, so only the fish, rocks and trees remain, and
  the script refuses to write if anything else is in the window. It also
  reads 29 fields with `calculate_tile_properties` at 1,873 positions, for
  tier 1: 512 anywhere within 600 tiles, up to 64 where each rock and tree
  probability is above 0, and 64 from a wider pool (4,000 tiles) where the
  moisture is below 0.2 and `dead-tree-desert` is above 0, the only places
  `tree_dead_desert`'s `desert` local can matter.
- `enemies` writes `test/fixtures/oracle-nauvis-real-surface-enemies.seed123456.json`
  (#16, slice 2): the trees arm with `enemy-base` back at its default, so
  only the cliffs and the six resources are off. It lists the spawners and
  worms too, and reads 8 fields at 1,088 positions for tier 1: `distance`,
  `enemy_base_probability` and the six enemy probabilities, at 512 positions
  anywhere within 600 tiles, 128 there where the field is above 0, 128 each
  from the wide pool past 600, 1,700 and 2,700 tiles (where each worm's
  distance term turns on), and 64 where the medium worm's probability is
  above 0.
- `default` writes `...-entities-default.seed123456.json`: every control at
  its default, every autoplaced entity listed, cliffs with their orientation.
- `resources` writes `...-resources.seed123456.json` (#16, slice 3, and
  #584): every control at its default but `nauvis_cliff`, which is at size 0
  with the cliff richness 0. It lists the six resources too, each with its
  `amount` as a fourth element, and lets the census hold the two
  `aquilo-tiles-*` explosions each crude-oil well makes.
- `oil` writes `...-oil.seed123456.json`: the `resources` arm over
  -2048..-1025, the one of six 1024 windows with the most crude-oil wells
  (26). It is past every worm's distance threshold and past the 1,024 tiles
  within which a resource removes trees.
- `cliffs` writes `...-cliffs.seed123456.json` (#16, slice 4): the trees arm
  with `nauvis_cliff` and the cliff settings back at their defaults, so the
  fish, rocks, trees and cliffs remain, each cliff with its orientation. It
  reads `cliff_elevation` and `cliffiness` with `calculate_tile_properties`
  at 1,536 positions for tier 1: 512 anywhere within 600 tiles, 512 corners
  `(4 i, 4 j + 0.5)` of the cliff lattice in the window, and 512 more
  corners where `cliffiness` is above 0.
- `far` writes `...-far.seed123456.json`: the `default` arm over the `oil`
  arm's window, -2048..-1025, where the wells, the far ores and the bigger
  spawners and worms meet the cliffs, and no resource removes a tree.

Two scratch switches answer #584's question about the wells' tile effect and
never write a fixture (they refuse to run without `FMW_OUT`):
`FMW_OIL_TILES=1` adds every tile within 6 of each well to the dump, and
`FMW_STRIP_OIL_EFFECT=1` removes crude oil's `created_effect` at the data
stage.

## Result (2026-11-28, 2.1.23 build 87750)

- **Trees arm, in the window:** 549 fish, 816 rocks (213 huge, 588 big, 15
  big-sand), 32,116 trees. The engine places all 33,481 at the game's
  positions (`crates/fmw-noise/src/fixtures/nauvis_entities.rs`).
- **Default arm, in the window:** 549 fish, 809 rocks, 31,277 trees, 9,217
  resource entities (13 crude oil), 19 biter and 29 spitter spawners, 47
  small worms, 1,067 cliffs. Every spawner stands at a tile centre. The
  census also counts 13 each of the crude-oil wells' `aquilo-tiles-*`
  explosions, which are not listed.
- **The stream order,** read from the prototypes: fish (`""`), huge-rock,
  big-rock and big-sand-rock (one group), the fifteen forest trees, the five
  dead and dry trees, the four ores (one group, `b`), the two spawners (one
  group), the four worms (one group), then crude oil and uranium (one group,
  `c`).
- **Enemies arm, in the window:** the trees arm's fish, rocks and trees but
  one (a spawner of an earlier chunk blocks a tree-09 at (98.375, 370.1875),
  and a dead-dry-hairy-tree stands there instead), 19 biter and 27 spitter
  spawners, 45 small worms, no other worm. The engine places all 33,572 at
  the game's positions (`crates/fmw-noise/src/fixtures/nauvis_enemies.rs`).
- **The spawners and worms do not move when the resources are turned off.**
  All 91 of the enemies arm's stand at the default arm's positions; the
  default arm has 4 more, on an iron patch whose ore removed the trees that
  block them here. The ores' autoplace names no `control`, so a size-0
  resource control does not drop their group: it still spends one roll per
  land tile.
- **Resources arm, in the window:** the trees arm's fish and rocks, 29,867
  trees (2,249 fewer: the ores removed them), 2,258 coal, 2,050 copper-ore,
  3,136 iron-ore, 1,442 stone, 318 uranium-ore, 13 crude-oil, and the
  default arm's 95 spawners and worms. The resources are the default arm's
  exactly: the cliffs move none of them. The engine places every resource
  (`crates/fmw-noise/src/fixtures/nauvis_resources.rs`).
- **Oil arm, in the window:** 26 crude-oil wells, 871 uranium-ore, 944
  spawners, 42 behemoth, 654 big and 93 medium worms among 48,749 entities.
  The engine places all of them at the game's positions.
- **The wells' tile effect changes no Nauvis tile.** With crude oil's
  `created_effect` stripped, the 2,197 tiles within 6 of the 13 wells of the
  resources arm are the same, water included. (The effect's `set-tile`
  collision mask is `ground_tile` and `resource`; every Nauvis land tile is
  `ground_tile` and both waters carry `resource`, which would explain it.)
  But the effect's random cluster still draws from the surface's
  shared generator: the two runs place 48 trees differently (27 only with
  the effect, 21 only without it), because the ores' tree removal reads that
  generator, and with them the spawners and worms around (-358, 323).
- **A resource whose richness truncates to 0 is not created.** Every listed
  amount is at least 1 and is `floor(richness)` for 98.4% of them (the rest
  are within the port's known field residual, #261). Iron at (107, -17) rolls
  a success at the game's own probability 0.3849 (read with
  `calculate_tile_properties`), and its richness is 0.3849: the game has no
  ore there.
- **Cliffs arm, in the window:** the trees arm's 549 fish, 809 rocks (7
  fewer), 29,585 trees (2,531 fewer: the cliffs block them) and 1,077
  cliffs. The default arm has 10 cliffs fewer and 2 trimmed, all on the coal
  patch by (-490, -430): the ores remove them. The engine places all of it
  (`crates/fmw-noise/src/fixtures/nauvis_cliffs.rs`).
- **Far arm, in the window:** 776 cliffs among 48,199 entities: 550 fewer
  than the oil arm (rocks, trees, 16 biter spawners, 10 big and 5 medium
  worms), where the cliffs block them. Twice a worm of an earlier chunk
  destroys a later chunk's cliffs. The engine places all of it.
- **Re-running any arm wrote a byte-identical file** (`cmp`).
