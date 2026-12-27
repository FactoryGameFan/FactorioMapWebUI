# fulgora-real-surface-entities

Captures every autoplaced entity and every cliff on a real Fulgora surface over
a 1024 by 1024 window. The engine's Fulgora `resources` and `all` views are
graded against it (#400).

```bash
export FMW_FACTORIO_2_1_28=<the headless install's factorio folder>
FMW_ARM=default FMW_OUT=<folder>/default.json node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/capture.ts
FMW_ARM=moved FMW_OUT=<folder>/moved.json node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/capture.ts
FMW_ARM=no-scrap FMW_OUT=<folder>/no-scrap.json node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/capture.ts
FMW_ARM=default FMW_NO_SMALL=1 FMW_MAP_SEED=314159265 FMW_OUT=<folder>/default-no-small.json node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/capture.ts
node --experimental-strip-types scripts/probes/fulgora-real-surface-entities/cut.ts <folder>
```

Run it from the repository root. `capture.ts` runs Factorio 2.1.28 once an arm
through `factorio-oracle` and always needs `FMW_OUT`. `cut.ts` then writes the
four committed fixtures, one small window an arm. The headless build downloads
with no login from `https://factorio.com/get-download/2.1.28/headless/linux64`.

## The arms

- `default`: every control as the planet ships it, tiles -512..511. The map a
  player gets.
- `moved`: all three controls moved, over -2048..-1025 by -1536..-513, far from
  spawn. Its cut window has vault tiles with a scrap richness below 1.
- `no-scrap`: scrap at size 0, tiles -512..511.
- `sliders`: all three controls at other values, tiles -512..511. No fixture.

`FMW_NO_SMALL=1` works with any arm. It removes the fulgurite's `created_effect`,
which makes small fulgurites from the map's shared random stream. Nothing left on
the map is random then.

`FMW_MAP_SEED=<n>` uses another map seed. Two more switches never go into a
fixture: `FMW_TILES=1` also writes every tile's name, and `FMW_HISTORY=<n>`
creates `n` fulgurites on Nauvis first, which gives the same map another set of
small fulgurites. Use hundreds, since a few can leave the map unchanged.

To grade whole captures by position, ignoring the committed windows:

```bash
FMW_ARMS=<a.json>,<b.json> cargo test --release --package fmw-noise --lib \
  fulgora_arms -- --ignored --nocapture
```

## What it found (2026-12-24)

- The engine places every scrap of all five captures, and nothing extra.
- Every miss comes from the small fulgurites: with `FMW_NO_SMALL=1` none is left
  (2026-12-26). `docs/noise/entity-generation-NOTES.md`, "Fulgora", has the table.
- Seed 314159265 was picked before any result and graded with no change to the
  code.
