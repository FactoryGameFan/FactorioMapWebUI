# aquilo-well-tile-rewrite

Captures the tiles each Aquilo well's `created_effect` rewrites on a real
surface (#586), at several map seeds, so the engine's expected-outcome rule
can be calibrated on more than one map and graded against each.

```bash
FMW_SEED=123456 node --experimental-strip-types scripts/probes/aquilo-well-tile-rewrite/capture.ts
node --experimental-strip-types scripts/probes/aquilo-well-tile-rewrite/calibrate.ts
```

Run them from the repository root. `capture.ts` takes about 10 seconds a seed
and runs Factorio 2.1.23 twice through `factorio-oracle`, with `--factorio`
and `--version`. It stops unless each report's `buildLine` names 2.1.23. It
writes `test/fixtures/oracle-aquilo-well-tile-rewrite.seed<FMW_SEED>.json`.
`FMW_SCRATCH=<dir>` also writes both arms' whole windows there (not
committed). `calibrate.ts` reads every such fixture and prints the tables
below; it asserts nothing.

## What it does

1. **Surface.** `game.planets["aquilo"].create_surface()` at the map seed. The
   surface seed must read back as the map seed plus `crc32("aquilo")`, and the
   three controls as 1/1/1. No chunk may exist before the request.
2. **Generate.** One `request_to_generate_chunks({16, 16}, 18)`, then
   `force_generate_chunk_requests()`, as `aquilo-real-surface-entities` does.
3. **Read.** Every resource whose tile is within 8 tiles of the window
   -512..511, with its 13 x 13 neighbourhood of tile names, and `get_tile` at
   every tile of the window.
4. **Two arms.** `shipped` has no data-stage mod: the map a player gets.
   `stripped` removes `created_effect` from the three wells. Both must place
   the same wells. The fixture keeps each well's neighbourhood in both arms
   and every window tile whose name differs between them.

## Result (2026-12-04, 2.1.23 build 87750)

| map seed | wells within 8 tiles | tiles rewritten in the window |
| -------: | -------------------: | ----------------------------: |
|   123456 |                  130 |                         2,756 |
|     2024 |                  132 |                         3,030 |
|    31337 |                  115 |                         2,588 |
|   987654 |                   84 |                         1,741 |

- **Only water changes**: every rewritten tile was `ammoniacal-ocean`,
  `ammoniacal-ocean-2` or `brash-ice`, and it becomes `snow-lumpy`,
  `snow-patchy` or `ice-rough`.
- **The 3 x 3 is fixed.** Among water tiles only one well reaches, every one
  in the well's 3 x 3 became `snow-lumpy` (1,297 of 1,297 over four seeds),
  and none farther out did.
- **The rest falls off with straight-line distance from the well's tile
  centre.** The odds of a change, pooled over four seeds, by squared distance
  between tile centres: 90% at 4, 87% at 5, 75% at 8, 73% at 9, 66% at 10,
  49% at 13, 34% at 16, and 9% at 25. `ice-rough` is the most common result
  in every ring. A square ring mixes those, so it scores worse.
- **Leaving any one seed out picks the same rule**: `ice-rough` where the
  squared distance is 4 to 10.
- **Re-running seed 123456 wrote a byte-identical file** (`cmp`).

`docs/rust-wasm-port.md`, "Aquilo's well tile rewrite", has the full tables,
the three arms and the engine's grades.
