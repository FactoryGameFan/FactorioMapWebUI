# fulgora-island-sliders

Asks whether Fulgora's shared layer rounds to f32 at every step when the islands
frequency slider moves (#535).

```bash
FACTORIO_PROBE_ROOT=/path/to/factorio \
  node --experimental-strip-types scripts/probes/fulgora-island-sliders/capture.ts
```

Run it from the repository root. It needs `factorio-oracle` in `~/.cargo/bin` and
an unpacked Factorio 2.1.28. It takes about 2 seconds. It writes
`test/fixtures/oracle-fulgora-island-sliders.seed123456.json`, or the path you
give as the first argument.

`FACTORIO_PROBE_VERSION` names another version. Then give an output
path that does not exist yet: only a 2.1.28 capture may replace a file, because the
committed fixture and its `PROVENANCE.json` entry are 2.1.28.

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
