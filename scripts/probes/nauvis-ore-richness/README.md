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
  "first in autoplace order", which the zoomed-out overlay used until #635, gives
  another ore on 2,231 tiles of `poor-overlap` and 2,870 of `mixed-overlap`.

## The overlap set (#635)

`FMW_SET=overlap` before the same command writes
`test/fixtures/oracle-nauvis-ore-overlap.seed123456.json` instead. It holds the
two kinds of shared tile that the five arms above have none of.

- **Uranium never takes a tile from another ore.** Its autoplace `order` is `c`
  and theirs is `b`, so they are placed first and block it. On the 637 shared
  tiles of `uranium-rich` the game keeps the other ore, and uranium is the
  richer on 634 of them.
- **The probability comes before the richness.** The `edge-*` arms list 24 tiles
  where one ore's probability is between 0 and 1 and another's is 1, with
  richness sliders of 10,000 and 0.01 so that the first is the richer. The game
  keeps the ore at 1 on 20, and the other 4 hold no ore.
