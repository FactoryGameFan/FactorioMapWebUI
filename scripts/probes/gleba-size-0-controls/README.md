# Gleba with one control at size 0 (#400)

```bash
FMW_FACTORIO_2_1_28=/path/to/2.1.28/factorio \
  node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-size-0-controls/capture.ts
```

Run it from the repository root. It takes about 10 seconds and needs
`factorio-oracle`. `FMW_OUT` writes somewhere other than
`test/fixtures/oracle-gleba-size-0-controls.json`.

**The question:** when a map has the plants or the stone turned off, does the
game still roll the dice for them? Each chunk has one stream of random numbers,
and the pentapod nests read it last. So a roll that is or is not made for the
plants or the stone moves every nest after it.

Each arm is a fresh Gleba surface at map seed 123456 with one control at size 0
and the rest at their defaults. The fixture keeps every entity in x 384 to 447,
y -64 to -1:

| arm            | cliffs | nests | others |
| -------------- | -----: | ----: | -----: |
| `gleba_plants` |      3 |     6 |     26 |
| `gleba_stone`  |      3 |     7 |     74 |

**The answer:** the plants are not rolled for, and stone still is. The engine
does the same and places every one of these entities. With either rule turned
round, none of the nests here is right
(`gleba_size_0_controls_match_the_game`).

Whole windows are scored by hand, with captures from
`scripts/probes/gleba-entities` (`FMW_ARM=nests FMW_PLANTS_SIZE=0`). See
"Gleba (#454), slice 6" in `docs/rust-wasm-port.md`.
