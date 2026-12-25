# The water level the game derives from the water size (#535)

`water_level` is `10 * log2(size)`. The game rounds to f32 after each step. The
app computed it in f64.

```bash
export FACTORIO_PROBE_ROOT=<unpacked factorio folder>
node --experimental-strip-types scripts/probes/water-level/capture.ts
```

It writes `test/fixtures/oracle-water-level.json`: 64 sizes, the slider's 12
notches first, with the game's `water_level` for each. The test is in
`test/elevationPreviewCtx.spec.ts`.

On 2.1.28, `f32(10 * f32(log2(f32(size))))` gives all 64. The app sent
`10 * log2(size)` in f64, which equals 5 of them, and the engine rounded it once on
arrival. That rounded value, the one the maps used, misses 17 by one f32 step, the
75%, 150% and 600% notches among them.

No pixel moved at those three notches, on two seeds, in the elevation, terrain and
all views of the Nauvis, lakes and island map types, 512 by 512 pixels at 1 and at
8 tiles per pixel.
