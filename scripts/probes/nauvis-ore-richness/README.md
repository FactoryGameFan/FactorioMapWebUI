# nauvis-ore-richness

Captures which resource a real Nauvis surface puts on every tile at five sets of
resource sliders, chosen so that an ore can win a tile with a richness below 1
(#632). The zoomed-out ore overlay is graded against it.

```bash
export FMW_FACTORIO_2_1_28=/path/to/factorio   # the folder that holds bin/
node --experimental-strip-types scripts/probes/nauvis-ore-richness/capture.ts
```

Run it from the repository root. It runs Factorio 2.1.28 once per arm through
`factorio-oracle` and writes
`test/fixtures/oracle-nauvis-ore-richness.seed123456.json`.

## What it found

The counts are over a wider scouting window, -512..511, which is not kept
(`FMW_X0=-512 FMW_Y0=-512 FMW_SIDE=1024 FMW_OUT=...`). "Poor" means the ore's
probability is at least 0.5 and its richness is below 1.

- **An ore with a richness below 1 is never on the map.** The smallest amount on
  every arm is 1. With every richness at 0 there is no ore and no well at all.
- **The tile goes to the other ore, if one has an amount.** Where two ores both
  reach probability 1, the game keeps the one with the higher richness. So a
  poor ore loses to any that is not poor (5 such tiles across the two overlap
  arms, and the game holds the other ore on all 5). If every ore there is poor,
  the tile is empty.
- **The richer ore wins even when neither is poor.** With frequency and size at
  6, 3,906 tiles have two ores at probability 1. The rule "highest probability,
  then highest richness" gives the game's ore on every one of them. The rule
  "first in autoplace order", which the zoomed-out overlay uses, gives another
  ore on 2,231 tiles of `poor-overlap` and 2,870 of `mixed-overlap`.
