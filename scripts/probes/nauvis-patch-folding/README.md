# nauvis-patch-folding

Asks which cube roots in the ore patches the game works out at compile time, and
with which function (#261).

```bash
FACTORIO_PROBE_ROOT=/path/to/factorio \
  node --experimental-strip-types scripts/probes/nauvis-patch-folding/capture.ts
```

Run it from the repository root. It needs `factorio-oracle` in `~/.cargo/bin` and
an unpacked Factorio 2.1.28 (`FACTORIO_PROBE_VERSION` names another version). It
takes about 2 seconds. It writes
`test/fixtures/oracle-resource-controls.seed123456.json`, or the path you give as
the first argument.

## What it does

- **Two forms of one cube root.** For every constant quantity the slider notches
  can put under a `^ (1/3)` in the Nauvis ore patches, it reads `q ^ (1/3)`, which
  the compiler can fold, and `(x + q) ^ (1/3)` at `x = 0`, which it cannot. If the
  game used one function for both, the two columns would agree.
- **The real fields with the sliders moved.** It reads the game's own
  `default-<resource>-patches` for all six resources at 2,041 positions. Their
  multipliers are `control:` variables, so an exact match shows that the compiler
  folds those too. Frequencies 3 and 6 also give the starting area whole spots,
  which the default sliders never do near spawn.

## Result (2026-12-24, 2.1.28 build 88205)

| form                            | exact, of 399 folded values |
| ------------------------------- | --------------------------: |
| `q ^ f32(1/3)` in f64, narrowed |                     **399** |
| `q ^ (1/3)` with the f64 third  |                           0 |
| a true cube root                |                           0 |
| the game's own run-time form    |                           0 |

The port matches all 399 values of each form, and all 12,246 field values.
