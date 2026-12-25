# Ore patches whose spacing ties (#535)

`spot_noise` accepts a candidate when it is at least a set distance from every
accepted one. For ores that distance starts at `32 * sqrt(2)`. Its square is just
under 2048 in f32 (2047.9998779296875) and just over in f64 (2048.0000000000005),
and two candidates can be exactly `sqrt(2048)` tiles apart. So the number type
decides.

```bash
export FACTORIO_PROBE_ROOT=<unpacked factorio folder>
node --experimental-strip-types scripts/probes/ore-patch-spacing/capture.ts
```

It writes `test/fixtures/oracle-ore-patch-spacing.json`: eight maps, chosen
because the two types disagree on whether an ore patch exists, with the ore's
field on 13 by 13 tiles at that patch. The test is
`the_ore_patches_agree_with_the_game_where_the_spacing_ties`.

## What it showed, on 2.1.28

**The game uses f32.** With f32 the port gives 169 of 169 values on all eight maps
and the right answer on every patch. With f64 it gave 0, 0, 0, 13, 0, 0, 6 and 32
exact values, and the wrong answer on all eight.

How often it changes a map, over 2,000 seeds and the 3,072 tiles round the start:

| iron, copper, coal and the rest at | maps with a changed patch |
| ---------------------------------- | ------------------------- |
| the default                        | 28                        |
| frequency 2, size 2                | 64                        |
| frequency 1/6                      | 0                         |
| frequency 6, size 1/3              | 74                        |

At the default, 126 patches of 270,638 differ. The accepted spots differ in 56 of
20,000 regions. No other user of `spot_noise` at its shipped spacing (starting
ores, enemy bases, and the Vulcanus, Gleba and Aquilo fields) changed in 20,000
regions each.
