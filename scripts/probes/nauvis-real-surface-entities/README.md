# nauvis-real-surface-entities

Captures every autoplaced entity on a real Nauvis surface over the app's
default window, tiles -512..511 at map seed 123456. The engine's Nauvis
`trees`, `rocks` and `all` views are graded against it (#16).

```bash
node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=enemies node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
FMW_ARM=default node --experimental-strip-types scripts/probes/nauvis-real-surface-entities/capture.ts
```

Run it from the repository root. Each arm takes about 20 seconds and runs
Factorio 2.1.23 once through `factorio-oracle`, with `--factorio` and
`--version`. It stops unless the report's `buildLine` names 2.1.23.

## What it does

1. **Surface.** A fresh `game.create_surface()` with the `nauvis` surface's
   `map_gen_settings` and seed 123456. The game's own `nauvis` surface makes
   its spawn chunks before `on_init`, so a control set there would not reach
   them. No chunk may exist before the request.
2. **Generate.** One `request_to_generate_chunks({16, 16}, 18)`, then
   `force_generate_chunk_requests()`: the window and two chunks of margin.
3. **Read.** Every listed entity whose tile, `floor(position)`, is in the
   window or within 4 tiles of it, at its exact position; every entity
   autoplacer's facts from the prototypes at runtime; every tile's collision
   layers.

## The three arms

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
- **Re-running any arm wrote a byte-identical file** (`cmp`).
