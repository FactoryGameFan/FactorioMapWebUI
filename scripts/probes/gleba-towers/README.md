# gleba-towers

Places real agricultural towers on real Gleba surfaces and records which cells
each one plants, so the Map Tools tower finder (#581) can be graded against the
game.

```bash
node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-towers/capture.ts
FMW_ARMS=default,placed FMW_OUT=/tmp/gleba-towers-subset.json node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-towers/capture.ts
```

Run it from the repository root. It takes about 6 minutes: each arm starts
Factorio 2.1.23 twice, once through `factorio-oracle` to make the surface and
once with `--benchmark` to run the towers for 30,000 ticks. Set
`FMW_FACTORIO_2_1_23` to the install's root folder if it is not at
`/home/eric/factorio-headless/2.1.23/factorio`. `FMW_OUT` writes somewhere
other than `test/fixtures/oracle-gleba-towers.json`. `FMW_ARMS` runs only the
arms it names; a run that leaves an arm out must set `FMW_OUT` to another
file, so it cannot replace the four-arm fixture, and an unknown arm name stops
the run before Factorio starts.

`ts-resolve.mjs` lets Node load the app's own TypeScript (its imports name no
extension), so the probe picks its towers with the code the app runs, through
the committed `engine.wasm`. Rebuild the module first if the Rust changed.

## The four arms

All four use Gleba's own `create_surface()`, no data-stage mod, and one
`request_to_generate_chunks` at (16, 16) with radius 18: the window -512..511
and two chunks of margin.

| arm       | map seed | controls                                         | towers                                                              |
| --------- | -------: | ------------------------------------------------ | ------------------------------------------------------------------- |
| `default` |   123456 | all at default                                   | the tool's picks (below)                                            |
| `seed2`   |     2026 | all at default                                   | the tool's picks                                                    |
| `cliffs`  |   123456 | `gleba_cliff` frequency 2, size 2                | the tool's picks                                                    |
| `placed`  |   123456 | all at default, plus cliffs placed by the script | strong listed spots, with six cliffs placed beside each one's cells |

The tool picks, per fruit and before the game runs: its five best listed
spots, listed spots with a cliff-blocked cell (none exist on these maps, see
below), two low ones (4 cells or fewer), three standing spots that score 0
although whole 3 x 3 squares of soil sit in reach off the cell grid, and three
spots it says a tower cannot stand on, with the most planting cells. No two
towers' reaches come within a tile of each other.

**Why the `placed` arm exists:** on these maps no tower's soil cell is blocked
by a natural cliff, even with the cliff control doubled, so the three natural
arms cannot grade how a cliff blocks a cell. The `placed` arm puts six cliffs
at random orientations up to 3.5 tiles from random planting cells (on a
1/8-tile grid, read back after placement), and the Rust fixture test grades
the rules on the game's ground and cliffs against what the towers planted. The
engine does not place these cliffs, so the TypeScript spec grades only the
three natural arms' cells.

## What it records

- Every natural soil tile within 16 tiles of the window, as runs `[y, x0, x1]`,
  and every cliff there, `[x, y, orientation]`.
- `can_place_entity` (build check `manual`) for an agricultural tower at a fixed
  sample of 2,048 tiles, after clearing the plants under the tower's box, which
  a player would do.
- Each tower: `canPlace` the same way, then built with `create_entity` (which
  does not test tiles, so the cannot-stand spots get a tower too) and fed only
  its own fruit's seed and full power. Every `on_tower_planted_seed` is logged;
  the fixture keeps the 7 x 7 grid of cells it planted, the number of plantings
  and the last planting tick.

The rules and the measurements are in `docs/rust-wasm-port.md`, "Gleba
agricultural towers (#581)".
