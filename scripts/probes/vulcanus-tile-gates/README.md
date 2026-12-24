# vulcanus-tile-gates

Reads, from the game's own prototypes, which Vulcanus tiles refuse a cliff, a
rock and a geyser (#369).

```bash
export FMW_FACTORIO=/path/to/factorio   # the folder that holds bin/
export FMW_VERSION=2.1.28
node --experimental-strip-types scripts/probes/vulcanus-tile-gates/capture.ts
```

Run it from the repository root. It takes about two seconds and writes
`test/fixtures/oracle-vulcanus-tile-gates.json`. The three tests in
`crates/fmw-noise/src/placement/vulcanus_tile_gates.rs` read that file, one per
gate.

**Run it again when the game version moves**, then run
`cargo test -p fmw-noise vulcanus_tile_gates`. The tests cannot see new game
data until the file is captured again.

## What it found at 2.1.28

All three gates match the game: each refuses `lava` and `lava-hot` only.

| gate    | what refuses the two lava tiles                                                  |
| ------- | -------------------------------------------------------------------------------- |
| cliffs  | the cliff's collision mask shares `water_tile`, `item` and `player` with them    |
| rocks   | none of the four rocks lists them as a tile it may stand on                      |
| geysers | the geyser's mask is the `resource` layer, which theirs hold too; it has no list |

- **The rocks are refused twice.** Their collision mask shares `water_tile`,
  `item` and `player` with lava too. So a rock list that gained `lava` would turn
  the rock test red, though the mask would still refuse a rock there.
- **`water_tile` is not the only layer that stops a cliff.** A lava mask that
  lost it would still stop cliffs through `item` and `player`.
