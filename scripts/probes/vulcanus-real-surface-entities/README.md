# vulcanus-real-surface-entities

Captures every autoplaced entity and every cliff on a real Vulcanus surface
over a 1024 by 1024 window at map seed 123456. The engine's Vulcanus `rocks`,
`resources`, `cliffs` and `all` views are graded against it (#22 entry 1, #84).

```bash
export FMW_FACTORIO_2_1_28=<the headless install's factorio folder>
node --experimental-strip-types scripts/probes/vulcanus-real-surface-entities/capture.ts
FMW_ARM=moved node --experimental-strip-types scripts/probes/vulcanus-real-surface-entities/capture.ts
```

Run it from the repository root. Each arm takes about 20 seconds and runs
Factorio 2.1.28 once through `factorio-oracle`. The headless build downloads
with no login from `https://factorio.com/get-download/2.1.28/headless/linux64`.

## What it does

1. **Surface.** `game.planets.vulcanus.create_surface()` with the arm's
   controls, so the surface seed is the planet's own, 1249936247.
2. **Generate.** One `request_to_generate_chunks` round the window's middle
   chunk, which covers the window and two chunks of margin.
3. **Read.** Every entity of the planet's autoplace list and every cliff whose
   tile is in the window or within 4 tiles of it, at its exact position; every
   entity autoplacer's order, boxes and tile list from the prototypes at
   runtime; and six probabilities at about 400 positions for tier 1.

## The arms

- `default`: every control as the planet ships it, tiles -512..511. The map a
  player gets.
- `moved`: volcanism, geysers, calcite and tungsten moved and coal at size 0,
  over -2048..-1025 by -1536..-513, far from spawn.
- `sliders`: all five controls at other values, tiles -512..511. No fixture.

These never write a fixture, so they need `FMW_OUT`, as `sliders` does:

- `FMW_MAP_SEED=<n>` uses another map seed.
- `FMW_TILES=1` also writes every tile's name.
- `FMW_NO_DEMOLISHERS=1` clears `territory_settings`, so no demolisher exists.

## What it found (2026-12-24)

- With no demolishers, the engine places every entity of both arms: 38,634 in
  the moved one and 27,199 in the default one. Until 2026-12-25 two of the
  default arm's cliffs, at (174, 338.5) and (174, 342.5), came out differently.
  `scripts/probes/cliff-entity-search` has the reason.
- With demolishers, as on a player's map, the game has 8 fewer rocks and trees
  in the default window and 42 fewer in the moved one. Demolishers crush them.
- **Another seed agrees.** At `FMW_MAP_SEED=987654321` with no demolishers, the
  engine places all 29,663 entities of the default arm, and all 36,728 of the
  `sliders` arm plus 2 trees beside coal that the game does not have. With
  demolishers it is 29,646 matched, 5 missing and 17 extra, and 36,714, 1 and 16. Demolishers crush cliffs too, which changes the shape of the cliffs left
  beside them.
- **A demolisher's place is fixed by the seed; what it crushes is not**
  (2026-12-25, map seeds 123456 and 987654321, chunks -18 to 18). Four request
  orders gave the same 21 and 20 demolishers with every body node equal: one
  block request, one chunk at a time forward, one at a time backward, and
  growing squares. At seed 987654321 the block and forward orders crush the same
  17 entities. The backward order crushes 16, of which 2 are the same, and the
  growing squares crush 16, of which 11 are the same. (Each is counted against
  the same order with no demolishers.) Running the map for 3,000 ticks with no
  player crushed 4 more.
