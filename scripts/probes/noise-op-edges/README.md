# noise-op-edges

Asks what the game's `^`, `%` and `clamp` return at their edges, and which power
it uses for the cliff cutoff and for the enemy spot density (#532).

```bash
FACTORIO_PROBE_ROOT=/path/to/factorio \
  node --experimental-strip-types scripts/probes/noise-op-edges/capture.ts
```

Run it from the repository root. It needs `factorio-oracle` in `~/.cargo/bin` and
an unpacked Factorio 2.1.28 (`FACTORIO_PROBE_VERSION` names another version). It
takes a few seconds. It writes `test/fixtures/oracle-noise-op-edges.json`, or
the path you give as the first argument.

## What it does

- **The operators.** 33 expressions over 297 pairs of operands: whole and
  fractional exponents of both signs, zero, negative and NaN bases, `%` with
  operands of both signs, and `clamp` with its bounds swapped, a NaN and a -0.
- **The cliff cutoff.** The cutoff of `cliffiness_nauvis` for 387 literal cliff
  richnesses, and on 14 real maps with the richness and continuity sliders moved.
- **The enemy spot density.** The density expression on 12 maps with the enemy
  sliders moved, at 200 positions each.
- **Maps where the last bits decide.** Eight maps where the old and new density
  keep a different number of bases, and three where the old and new cutoff
  disagree about one corner of the cliff grid. The game's own field is captured
  around each.

## Result (2026-12-24, 2.1.28 build 88205)

The port matches every captured value. The table shows what it scored before:

| what                             |                         old form |   now |
| -------------------------------- | -------------------------------: | ----: |
| cliff cutoff, literal richnesses | 1 of 387 (365 if narrowed after) |   387 |
| enemy spot density               |                     545 of 2,400 | 2,400 |
| `x % y`, if `%` truncated        |                       151 of 297 |   297 |
| maps where the last bits decide  |                          0 of 11 |    11 |

- `x ^ -3` is `1 / (x * x * x)`, exactly. A base of 0 gives 0 for a positive
  exponent, infinity for a negative one, and 1 for an exponent of 0. A negative
  base with a fractional exponent gives NaN.
- `%` is a floored modulo: `-0.75 % 1` is 0.25.
- `clamp` is `min(max(v, lo), hi)`. With the bounds swapped it gives `hi`, and a
  NaN gives `lo`.

## How the deciding maps were found

By running the port both ways and keeping the maps where the two differ:

- **Enemy bases:** 80 of 96.8 million regions held one base more or less. That is
  8 of 400,000 seeds at the default sliders, and 64 of 200,000 at frequency 600%
  and size 33%, over the 121 regions around the start.
- **Cliffs:** 3 of 1.2 billion grid corners, all at cliff continuity 50%. The
  other three settings tried, 100%, 75% and 17%, had none.

## Two traps

- A unary sign right after `^` crashes the game. Write `x ^ (-2)`.
- A named expression that folds to NaN crashes it too, so the literal richnesses
  stop at 6. Past that the cutoff is NaN, which a real map reads without a crash.
