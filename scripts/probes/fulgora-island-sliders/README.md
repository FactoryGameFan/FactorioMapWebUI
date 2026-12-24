# fulgora-island-sliders

Asks whether Fulgora's shared layer and elevation chain round to f32 at every
step when the islands sliders move (#535).

```bash
FACTORIO_PROBE_ROOT=/path/to/factorio \
  node --experimental-strip-types scripts/probes/fulgora-island-sliders/capture.ts
```

Run it from the repository root. It needs `factorio-oracle` in `~/.cargo/bin` and
an unpacked Factorio 2.1.28. It takes about 2 seconds. It writes
`test/fixtures/oracle-fulgora-island-sliders.seed123456.json`, or the path you
give as the first argument.

`FIS_SET=elevation` captures the second set instead, to
`test/fixtures/oracle-fulgora-elevation-sliders.seed123456.json`.

`FACTORIO_PROBE_VERSION` names another version. Then give an output
path that does not exist yet: only a 2.1.28 capture may replace a file, because the
committed fixtures and their `PROVENANCE.json` entries are 2.1.28.

## What it does

It makes one surface per frequency, all with seed 123456, and reads twelve
fields at the same 400 positions on each. `fulgora_grid` is constant over a
surface, so the fixture stores it once per frequency. The other eleven are stored
per position. The frequencies are the app's twelve
notches and 2.76.

- **Why the slider has to move.** The other Fulgora fixtures hold it at 1. There
  `fulgora_grid` is a whole 175, and arithmetic in f64 gives the game's numbers
  at almost every position.
- **Why 2.76.** No notch can tell `fulgora_grid * 0.07` in f64 from the game's f32
  form. This value can, and an imported exchange string can hold it.

The elevation set reads the same 400 positions at two slider pairs, with the size
slider moved too. It holds seven fields of the elevation chain and the
`fulgoran-dunes` tile's score.

- **Why the size has to move.** At size 1 `fulgora_natural` multiplies by 1, so
  its first step cannot show an error.
- **Why a tile score.** `fulgora_dunes` is one f32 step, so its own values match
  in f64 too. Only something that reads it shows the difference, and nothing in
  the elevation chain does.

## Result (2026-12-24, 2.1.28 build 88205)

Positions where the port missed the game, over the twelve notches (4,800 per
field), before and after rounding every step to f32:

| field                         | f64 steps | f32 steps |
| ----------------------------- | --------: | --------: |
| `fulgora_wobble_influence`    |       770 |         0 |
| `fulgora_wobble_mask`         |       124 |         0 |
| `fulgora_wx`                  |       591 |         0 |
| `fulgora_wy`                  |       607 |         0 |
| `fulgora_starting_cone`       |         1 |         0 |
| `fulgora_starting_vault_cone` |         1 |         0 |
| `fulgora_basis`               |     1,196 |         0 |

`fulgora_wobble_x`, `fulgora_wobble_y`, `fulgora_ox` and `fulgora_oy` already
matched at every notch. At 2.76 the two wobble fields need the f32 form too.

For the elevation set, a sweep of all twelve frequencies at seven sizes (33,600
positions per field) picked the two pairs. Misses with one f64 step put back:

| f64 step                  | field that shows it               | sweep | fixture |
| ------------------------- | --------------------------------- | ----: | ------: |
| `fulgora_rock`            | `fulgora_sprawl_pyramids`         |    63 |       3 |
| `fulgora_dunes`           | `tile:fulgoran-dunes:probability` | 1,680 |      40 |
| `fulgora_natural`         | itself                            | 6,160 |     187 |
| `fulgora_sprawl_pyramids` | `fulgora_mix_pyramids`            | 1,736 |      49 |

With all four rounded, every field matched at every position.
