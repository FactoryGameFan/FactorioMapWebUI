# nauvis-map-types

Captures a real Nauvis surface for the Lakes and Island map types: every tile,
every autoplaced entity, and eight terrain and cliff fields at 1,024 points
(#486). The engine's Nauvis views are graded against it.

```bash
export FMW_FACTORIO_2_1_28=/path/to/factorio   # the folder that holds bin/
FMW_ARM=lakes node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
FMW_ARM=island node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
FMW_ARM=lakes-preset node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
FMW_ARM=island-preset node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
FMW_ARM=ribbon node --experimental-strip-types scripts/probes/nauvis-map-types/capture.ts
```

Run it from the repository root. Each arm runs Factorio 2.1.28 once through
`factorio-oracle`, takes about 10 seconds, and writes one
`test/fixtures/oracle-nauvis-map-type-<arm>.seed123456.json`.

## What it found

- **The map type dropdown changes one property.** It sets `elevation` to
  `elevation_lakes` or `elevation_island`. On Nauvis only the two water tiles
  and the starting ores (`starting_resources_lake_mask`) read it. The grass,
  the cliffs, the climate and the enemies keep reading `elevation_nauvis` or
  no elevation at all.
- **The Lakes and Island presets change more.** They also set `moisture` and
  `aux` to their `_basic` forms, `cliffiness` to `cliffiness_basic`,
  `cliff_elevation` to `cliff_elevation_from_elevation`,
  `trees_forest_path_cutout` to 1, and the tree size to 0.5.
- **Ribbon world changes two**: `elevation_lakes` and the forest path cutout.
- **The presets' `cliff_smoothing` of 1 never reaches a game.** The Nauvis
  planet sets it to 0 (`base/prototypes/planet/planet-map-gen.lua`). A game
  made with `--preset lakes` or `--preset island` places the same cliffs as
  this probe's surface within 250 tiles of the origin: 1,110 of 1,110 on Lakes
  and 1,147 of 1,147 on Island. That comparison was a one-off and is not kept
  as a fixture.
