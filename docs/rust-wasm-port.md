# The Rust/WASM noise engine - the full working rules

This is the long form of `CLAUDE.md`'s Rust/WASM section, in the same relation
to it as `docs/factorio-reference-and-oracle.md` is to the reference section.
**Read this before touching `crates/`, `src/noise/wasm/`, or any tier-1/2/3
spec.** `CLAUDE.md` keeps the part that bites a session which is NOT working on
the port; everything a session needs while actually editing it is here.

It is a LIVE document - update it when the port moves. That is what separates it
from `docs/rust-wasm-port-history.md`, which is the archaeology: the count
tables, the rejected sweep candidates, the per-phase landing lists, and the
before-and-after of each fix. Read the history when a rule here is too terse to
act on, or when a frozen count moves and you need to know what moved it last
time.

It was split out on 2026-09-05, when `CLAUDE.md` had reached 158,884 characters
against Claude Code's 150k limit and this material was 69,234 of them. #319 had
already taken the archaeology out on 2026-08-25, leaving 38,150; phases 6, 7 and
8 put 31,084 back in eleven days. Every remaining block that is purely a record
totals 7,482 characters, so a second archaeology-only trim would have left
`CLAUDE.md` at 151,402 and still over. What moved this time is rules, and this
is where they live now.

## Where the port stands, and what still takes the TypeScript path

A Cargo workspace at the repository root, landed empty on purpose (#219) so the
gate was proven green on `main` before any port code depended on it. Two crates:
`fmw-noise` is the engine library and `fmw-wasm` is a `cdylib` holding only the
boundary. The design record is
`docs/superpowers/specs/2026-08-16-rust-wasm-noise-engine-design.md`.

**`docs/rust-wasm-port-history.md` holds the long record** - the count tables,
the rejected sweep candidates, the per-phase landing lists, the planted-break
enumerations, and the archaeology behind each fix. This section keeps the
current state and the rules, each stated ONCE rather than at every site where it
bit. Read the history when a rule here is too terse to act on, or when a frozen
count moves and you need to know what moved it last time.

**Do not quote a byte count for `engine.wasm` from this file.** Every ported op
changes it and it has gone stale twice. `verify:rust` compares the committed
module against a fresh build, so the gate always knows the right number even
when this file does not. Get it with `shasum -a 256 src/noise/wasm/engine.wasm`.

### Where the port stands

| phase    | scope                                                                                                 | state |
| -------- | ----------------------------------------------------------------------------------------------------- | ----- |
| 1 (#220) | primitives: `taus88`, `fast_approx`, `basis_noise`, the four multioctave ops, `random_penalty`, the spot ops, `distance_from_nearest_point`, `starting_lakes`, `voronoi_noise` | done |
| 2 (#221) | the `eval` layer - `multisample`, `memo_xy`, `memo_region`, `math`, `ctx`, `primitives` - plus `expressions/vulcanus_seed` | done |
| 3 (#223) | Fulgora elevation and cells, `starting_spot_at_angle`, `tiles/`, the ABI boundary, and the render cutover | done |
| 4 (#224) | the rest of Fulgora: masks, roads, ruins, scrap, the tile catalog and `fulgora_stack`                  | done |
| 5 (#225) | Vulcanus end to end - terrain, cliffs, rocks, resources                                               | done |
| 6 (#226) | Nauvis - every expression, the terrain render, all five overlays, the `all` composite, and (as of #227) the three `elevation` views | done |
| 7 (#227, #371) | delete the ported TypeScript under `src/noise/` - Nauvis and the render fallbacks in #227, then Fulgora and the Vulcanus expressions in #371, which left `src/noise/` holding orchestration, catalogs and the ABI only | done |
| 8 (#363) | Fulgora's `resources` and `all` composites                                                            | done |
| 9 (#454) | Aquilo end to end - terrain, tiles, wells, icebergs; Rust-first, no TypeScript counterpart            | done |
| 10 (#492) | Aquilo's wells and icebergs through the game's own per-chunk entity generator (`placement/generate.rs`), replacing the salted roll there | done |
| 11 (#454) | Gleba slice 1 - the terrain fields and the 41-tile choice at tier 1 (`terrace` op, `gleba_*`); no ABI, render, cliffs or entities yet | tier 1 done |
| 12 (#454) | Gleba slice 2 - the terrain view through the engine, name-order tie-break, and tile correction (`tiles/correction.rs`), graded against a REAL surface; dev mode only in the app until #454's last slice (see below) | terrain done |
| 13 (#454) | Aquilo's terrain through tile correction at one tile per pixel, graded against a REAL surface; the preview PNGs become a reference | terrain done |
| 14 (#454) | Gleba slice 3 - stone and both stromatolites in `resources` and `all`, placed as a REAL surface places them (the per-chunk generator plus apply), 5,193 of 5,193 | stone and stromatolites done |
| 15 (#553) | Aquilo's wells and icebergs placed as a REAL surface places them (corrected tiles plus apply), 635 of 635 over the app's default window; the preview PNG becomes a reference | done |
| 16 (#454) | Gleba slices 4 to 6 - the plants, the cliffs and the pentapod nests, each placed as a REAL surface places them; Gleba open to every visitor (the `devOnly` flag removed 2026-11-28) | done |
| 17 (#16) | Nauvis slice 1 - fish, rocks and trees through the per-chunk generator and apply, at one tile per pixel, 33,481 of 33,481 with the later groups off; at that point the resources, enemies and cliffs still drew by their old rules | rocks and trees done |
| 18 (#16, #584) | Nauvis slices 2 and 3 - the spawners and worms, then the six resources with crude oil's chunk penalty and the ores' tree removal, placed as a REAL surface places them; only the cliffs still drew by their old rule | resources and enemies done |
| 19 (#16) | Nauvis slice 4 - the cliffs, placed as a REAL surface places them, with the cascade and the entities' blocking; #16 closed. The ores' tree-removal roll is the one thing a preview cannot reproduce (75 px in `all` at High) | done |
| 20 (#586) | Aquilo's well tile rewrite in `all`, `resources` and `rocks`, drawn as its expected outcome (each well's 3 x 3 to `snow-lumpy`, a ring to `ice-rough`), calibrated on four seeds; tile errors against the map a player gets fall from 2,756 to 1,493 at seed 123456 | done |
| 21 (#486) | Nauvis's Lakes and Island map types, the property overrides of the game's own Lakes, Island and Ribbon world presets, in every view | done |

**Every planet, every view the panel offers, renders through the engine.** Gleba
offers terrain, trees, cliffs, resources, enemies and all, and since 2026-11-28 it is open to every visitor. The
per-layer landing narrative is in the history doc; what follows is only what is
still a rule.

**Two cases are REFUSED rather than routed anywhere, both deliberately.** A
caller-supplied `startingLakePositions` throws
`STARTING_LAKE_POSITIONS_UNSUPPORTED` (#365), because the module derives the
lake list from the seed and the spawn - the game's own rule - so an explicit
list is a WRONG answer rather than a slow one, and because the request is a
fixed-size struct with nowhere to put a variable-length array. And a non-Nauvis
`planet` with an elevation view throws `unsupportedPair`, because `mapType`
spans the Nauvis family only. **There is no TypeScript path left for either to
take**: #227 deleted the Nauvis and Vulcanus arms and #371 the Fulgora one.
Neither case is reachable from the app.

**Nauvis reads the map's SPAWN list, and every pass must use it.** The Nauvis
block carries up to 8 starting points, and a longer list is refused. An empty
list means one spawn at the origin. The spawn reaches the elevation's distance
term, `moisture`'s starting-area blend, the starting ores and the cliffs. The
zoomed-out resource and cliff passes once put it back at the origin, which only
shows on a map whose spawn is somewhere else.

**`view: "elevation"` is three `view` codes** - `elevationLakes`,
`elevationNauvis`, `elevationIsland` - rather than one plus a `mapType` field,
because the common prefix has no such field and `view` has been a `u32` since
v1. Adding codes is free; adding a field is a layout change. `render_nauvis`
takes them before it builds a tile catalog, since the view is a sign test on one
tree with no argmax and no overlay.

`"elevation"` is the request DEFAULT. Until #486 it was also what an ordinary
user saw on every Lakes or Island map, because those had no terrain. Now it is
a dev-mode view only, and `mapType` picks nothing but which of the three trees
it draws. The other views read the map type from the Nauvis block's override
slots (see "Nauvis map types" below).

`test/wasmElevationRenderParity.spec.ts` grades those three codes, and **its
windows are MEASURED rather than chosen**: two obvious far-field windows turned
out to be a single flat colour on one or more trees, which a byte-identical
assertion passes without grading anything. It also reaches `renderThroughWasm`
directly on each code, because a gate that quietly declined the engine would
satisfy every `wasm === ts` assertion in the file while proving nothing.

**`waterLevel` is inert on `elevation_island`**, measured: water fraction holds
at 1.7% from -20 to +20 across a 128x128 window at 8 tiles/px, while the same
sweep moves `elevation_lakes` from 2.5% to 42.0%. The -1000 island bias swamps
the water term. That is a property of the tree, not of the port - both renderers
do it, which the byte-identical arms already say.

**The zoomed-out Nauvis paint order is cliffs, trees, resources, rocks,
enemies** (a real surface has no layers, see "The order the map draws in"), and it
was WRONG in the module for four slices with nothing able to tell. A
single-overlay request triggers exactly one pass, so `all` is the first request
that runs more than one and therefore the first thing that grades the order at
all. Reordering changes only the pixels where two passes land - 2 of 9,216 in
the window that grades it - which is invisible to any whole-image bound. The
frozen `{ore, covered, byRock, byEnemy, byCliff}` count is what catches it.

**Oil paints FIRST as a 3x3 mark and the solids paint over the top.** That reads
backwards until you read it as the game's arbitration: a solid ore saturates far
above oil, so it must win a shared pixel. The exception is kept by an `oil_mark`
buffer and a `compare_priority` set computed once per render; uranium alone is
outranked by oil today. Crude oil is also the ONLY rolled resource - the other
five threshold.

**The cliff overlay builds its own `NauvisCliffFields`** rather than sharing
the render's stack. It was once the only Nauvis pass reading the REAL water
level, because that stack pinned it to 0 for #320; both read the request now.
It is also the only
overlay with an even-sided mark (`px - 2 ..= px + 1`, anchored not centred) and
the only one needing a SECOND ABI box.

Three traps the overlay work paid for, all transferable:

- **A field named for the game's expression is not necessarily the one the
  renderer rolls against.** `NauvisRockFields` has both `rock_density` - the
  game's named expression, which `oracle-rock-density` holds - and `density`,
  the CLAMPED max of the three prototype probabilities. The placement rolls
  against the second. Rolling the first placed about 35x too many rocks, because
  it is unclamped and much larger. The frozen tier-3 counts caught it on the
  first run; a bound wide enough to be safe would not have.
- **Reproduce the reference's out-of-range reads, including the ones that are
  quirks.** `renderRocks.ts` swept the halo-widened box and indexed
  `base.data[(py * width + px) * 4]` with a `px` that can be negative - which
  for `py > 0` is a VALID index into the previous row, so its water skip
  consults the wrong pixel. It is not harmless: a rock at `px = -1` still owes
  pixel 0 part of its 3x3 mark. `water_at_wrapping_offset` reproduces it,
  including JavaScript's `undefined` for a genuinely out-of-buffer read, and
  says why.
- **The tile gate cannot read painted pixels.** A chunk straddles the render
  edge, so `tile_allowed` asks about tiles outside the window. That is what
  moved `nauvis_tile_at` and the water early-out out of `fmw-wasm`'s `render.rs`
  into `fmw_noise::tiles::nauvis_resolve` - the terrain sweep is no longer its
  only caller. The pixel-colour skip that remains is an optimisation and a paint
  guard, not the correctness gate.

**Anchor an edit on text only the target has.** Two edits in one slice landed in
the VULCANUS path instead of the Nauvis one, because the two writers end with
identical text: `NauvisParams` and `VulcanusParams` both end
`pub placement_sweep_box: [f64; 4],`, and `renderNauvisThroughWasm` and
`renderVulcanusThroughWasm` both end
`placementSweepBox: placementMarkSweepBox(req),`. The first was caught by the
compiler; the second was not - it type-checked and rendered zero enemies, which
looked exactly like a broken port.

**`cliffConnections.ts` was kept after the port, and is now deleted.** It had
zero consumers of any kind since #360 deleted the 23 investigation specs that
imported it, and was kept only as the human-readable reference
`crates/fmw-noise/src/cliffs/connections.rs` cites as its source. It was deleted
on 2026-11-26; read it at `dc6bccd`. The Rust port's module comment points
there.

### A window must CONTAIN the thing it grades

This is the single most expensive lesson in the port, and it recurred at six
sites, so it gets stated once here rather than at each. **Sweep the map for the
thing first, then choose the window** - and vary width, height, origin and
tiles-per-pixel independently across what is left.

- **Near-spawn windows are not a sample of any far-field lever.** #320's first
  measurement used an 80x80 grid at step 7 over +/-280 tiles and reported 0 of
  6400 tiles differing at every water level. Widening to +/-3000 reverses the
  answer entirely: 47.5% differ at `control:water:size = 2`. The starting-lake
  and starting-island terms dominate inside the starting area and mask the
  water-level term.
- **Enemy bases do not spawn in the starting area at all**, so two of the five
  shared windows carry zero enemy pixels, and on the near-spawn window
  `control:enemy-base:frequency` moves the render by exactly 0 bytes. Both the
  byte-identity block and the lever test would have reported success having
  graded nothing. The enemy block has its own five windows.
- **Crude oil appeared in exactly ONE of ten windows swept**, at 9 pixels - one
  placement. Because it is the only rolled resource, nine candidate windows
  would have graded the threshold path alone while looking complete.
- **Ore is sparse against a 22x22 tier-2 sweep**: four of the six resource
  `probability` fields folded 484 zeros in both original windows - bit-identical
  and comparing nothing. No single window fixes it (the best of six candidates
  reached five of six resources), so there are two wide ones, and
  `every_nauvis_resource_is_drawn_somewhere_in_the_sweep` freezes the
  per-resource hit counts.
- **The resource overlay needs its own five windows** because three of the four
  the rest of that file uses contain no ore at all, giving a per-window count of
  `[0, 0, 53, 0]`. Only the fifth carries geysers, and it is the one window that
  grades the ROLLED pass.
- **A lever can be masked so hard that only the slider's extreme grades it.**
  Cliff frequency reaches the tier-2 block through two nested `min`s. Over 1600
  positions the count of moved field values is 0 at 1.0, 0.8, 0.6, 0.5, 0.45,
  0.42, 0.4, 0.35, 0.3 and 0.25, and 21 of 9600 at 1/6. An analytic estimate of
  the crossing from the term's own bounds said "about 0.42" and was wrong by
  more than a factor of two, so SWEEP the lever rather than reasoning about it.

**Also check that a lever moves the picture in the direction you are testing.**
`control:scrap:frequency` above neutral does not move Fulgora at all - measured
on a 64x64 window at (-500, 3000), seed 123456: `(4, 1)` is byte-identical to
`(1, 1)` at 149 scrap pixels, while `(0.25, 1)` gives 104. A parity test that
moves that slider UPWARD grades nothing, and one written that way was measured
passing against a module that ignored the field outright.

### The three tiers, and what each one cannot see

- **Tier 1 grades the port against the GAME**, using the `oracle-*` fixtures.
  Score is an exact f32 match count, frozen, never an error bound (#162) -
  except where that count degenerates, which the Nauvis resource layer is the
  first place it does.
- **Tier 2 grades Rust against TypeScript**, folding many fields at several
  slider settings into one order-sensitive checksum.
- **Tier 3 is byte-identical RGBA** through the real ABI boundary, plus a count
  against the game's own preview PNGs. Since 2026-09-14 those PNGs are
  terrain-only: `test/oracle/previewCompare.ts` captures them with a data-stage
  mod (`TERRAIN_ONLY_DATA_FINAL_FIXES`) that removes what no control can switch
  off - Nauvis enemy bases, every Vulcanus cliff, rock, chimney and lichen tree,
  and Fulgora's ruins, fulgurite and big rocks - so nothing is masked and every
  one of the 1,048,576 pixels is compared. Each spec guards its reference by
  asserting the removed colour is absent, which names a capture made without the
  mod before the differing count reports it as a render regression.

  **The render's levers must match the capture's, and Vulcanus is the proof.**
  The captures force the disableable resource controls to size 0; a request
  that names no `vulcanusResourceControls` renders at size 1. The Vulcanus tile
  stack paints ore-halo tiles from the ore fields, so the mismatch put 10,603
  halo pixels into a "terrain" count of 10,610 - 88% sitting exactly on the
  render's own ore footprint - until 2026-09-16, when Eric read it off the diff
  image. With the levers matched the count was 7. The spec asserts both
  numbers, so the levers stay load-bearing: since the grid path (#451) they
  are 1 with the levers and 10,605 without.
  Nauvis does not have the effect (8 either way at the time, 1 since #451),
  because its tiles do not read
  the ore fields. What the matched pairing cannot grade is the halo tiles
  themselves: the only game image that has them has ore drawn on top.

Each tier is blind to something the others catch, and every gap below was
measured rather than assumed:

- **A fixture cannot grade a narrowing the game already snapped away.** The game
  snaps every sample to its 1/256 `MapPosition` grid before evaluating, and that
  grid is a subset of the f32-exact grid, so a narrowed and an un-narrowed form
  score the same. #309 lived through three shipped PRs this way.
- **Tier 3 cannot see one either**, because every one of its windows uses a
  binary origin and step. That is deliberate for byte-identity, and it means
  tier 3 proves nothing about off-grid behaviour.
- **A tile argmax absorbs almost anything.** In one off-grid sweep
  `resolvedTile` matched at all 676 points while 17 of the 19 probabilities
  behind it diverged. That is the standing answer to "tier 3 is byte-identical,
  so why build tier 2".
- **Only tier 2 sees the wasm libm**, and after #227 only its FROZEN table does.
  `cargo test` runs on the host libm, so a `log2`/`pow` difference inside
  `wasm32-unknown-unknown` is invisible to it (#270). Anything new that reaches
  a transcendental needs a tier-2 sweep, not just a fixture.
- **And `cargo test`'s OWN libm differs between your machine and the runner, so
  an exact count with a libm call inside it is not portable.** Measured landing
  the enemy layer (#327): a test froze the number of radii where `r.powf(3.0)`
  differs from `r * r * r` at 3,653 of 14,406. That is 3,651 on the Linux/x86_64
  runner. It passed `pnpm run verify` three times locally and turned the `rust`
  job red on every CI run, looking like a port regression rather than a platform
  difference. Before freezing a count, ask what it is a function of: if `pow`,
  `log2`, `exp`, `cbrt`, `sin` or `cos` sits anywhere inside the predicate being
  counted, freeze a FRACTION and say why. The parts that are ours stay exact -
  that test still asserts `total` at exactly 14,406, because the shape of the
  sweep does not depend on the host.

**Tiers 2 and 3 are FROZEN tables now, not comparisons** (#227). Both got their
TypeScript arm by running the reference beside the port, and #227 deleted the
TypeScript, so both arms would otherwise be the same code - a comparison that
passes while grading nothing. Tier 2's 1,168 folds live in
`test/fixtures/tier2-checksums.json`; tier 3's renders live in
`test/fixtures/tier3-render-checksums.json`, where `nauvis:render` holds 73
rows, `vulcanus:render` 26, `elevation:render` 18 and `fulgora:render` 23 - the
last recorded 2026-09-04 ahead of #371, which deleted the Fulgora TypeScript
arm the way #227 deleted the other two. **Each spec now asserts the WASM arm
against a value captured while both arms still agreed.** While both existed the
table could not be wrong, because each arm was checked against it; with the
reference gone, a row can no longer find a NEW disagreement, but it still
catches the port moving - including underneath it in the toolchain.

**Native against WASM.** `crates/fmw-wasm/src/native_parity.rs` is a
`cargo test` that recomputes Fulgora's 76 tier-2 folds natively, for both
cases of `test/wasmFulgoraParity.spec.ts`, and compares them field by field:
the native fold for field index `i` must equal the frozen row
`"<case> | <FIELD_NAMES[i]>"` in `test/fixtures/tier2-checksums.json`. The names
are scanned from the spec's own `FIELD_NAMES` block at compile time, so the
mapping cannot drift (a sorted-list comparison would pass if two fields
swapped values). The WASM
spec already checks the module against those same rows, so native equals
frozen and WASM equals frozen together mean native equals WASM. This is the
check that sees a libm call differing between the two hosts. It covers the
point path only (`checksum_fulgora`), not `At::Grid`. It is not in the poison
run, which uses `-p fmw-noise` only. The module sits below all the
reachable code in `lib.rs`, so none of it moves. Planting a one-ULP nudge in
`slider_rescale` (native builds only) made the "frequency 2, size 3" case
fail while "default sliders" still passed.

**What the sweeps contain (#367).** A fold cannot say how many positions held
an ore or a cliff, so a window that drifts off its subject and is then
re-recorded stays green while grading nothing. `crates/fmw-wasm/src/tier2_coverage.rs`
is a `cargo test` that counts them: enemies, cliffs, rocks, trees, tiles and ores
per Nauvis case, the starting area and the 19 tiles on Vulcanus, the three ocean
classes on Fulgora, and the shrunken cone in the hard-target selection case. It
also checks that the Nauvis spec's tile and tree names follow the catalogs. It
holds its own copy of the windows, and each sweep must fold to the frozen row
the WASM spec uses, so the two copies cannot drift apart. Nothing in it reaches
`engine.wasm`. **When a parity case moves, change it in both places and read the
counts that move.**

**The island finder has a freeze of the same shape** - `test/islandsFrozen.ts`
over `test/fixtures/island-finder-checksums.json`, four rows in two sections,
because the survey and the finder's ranked list were the last two things still
compared against the TypeScript Fulgora chain. A row there is a structure
folded through its JSON, not an image. Record with `FMW_FREEZE_ISLANDS=1`.

**That freeze exists for one specific reason: nothing else runs the port inside
`wasm32-unknown-unknown`.** `cargo test` links the host libm, so the #270 class
is invisible to tier 1, and tier 3 executes wasm only along paths that reach a
rendered pixel - many fields reach none at all. Without the tables, #227 would
have closed that hole permanently while every gate stayed green. Write each
layer's tier 2 as the layer lands - a layer with no fold has nothing to freeze.

**Read a moved number, do not adjust it.** Record with `FMW_FREEZE_TIER2=1`,
`FMW_FREEZE_TIER3=1` or `FMW_FREEZE_ISLANDS=1`, then run the specs normally - a
record run compares nothing and so proves nothing.

**The plumbing is shared and the tables are not.** `test/frozenTable.ts` holds
the machinery, and both `tier2Frozen.ts` and `tier3Frozen.ts` are thin wrappers
over `makeFrozenTable`. Tier 3 keeps its own FILE because a row means a
different thing - one rendered image, not a field folded over a grid - and
because `tier2Coverage.spec.ts` anchors tier 2's rows to the module's own
`checksum_*` exports, which render rows do not have.

**The tier-3 fold runs in JavaScript**, not Rust. Both arms already hand back
RGBA bytes, so folding there keeps them symmetric and adds no export - which
means freezing tier 3 rebuilds no `engine.wasm` and cannot go stale against the
committed binary. The fold takes the byte LENGTH first, so a truncated buffer
cannot collide with a shorter render that shares a prefix.

**Each tier-3 spec asserts its own COVERAGE.** `expectRecordedRows` guards only
a RECORD run, so without a second guard nothing checks that the rows are
consulted on a normal run, and a deleted `freeze` call site would leave its row
un-consulted while every gate stayed green - measured: 37 other tests stay
GREEN, and only the coverage guard fires. `frozenTable.ts` tracks the distinct
rows each run looks up, and the spec asserts BOTH that count and the table's.
The two fail on opposite mistakes: the table count catches a re-record that
wrote a different surface, the consulted count catches a call site that stopped
asking. A literal compared only against the file would move with neither. The
row-count guard has also fired for real - a first record run declared 73 and
recorded 60, and `flushRecording` DROPPED the section rather than committing a
short table.

**One test is deliberately NOT frozen**: `refuses the engine for a spawn list
longer than the ABI cap`. Both its arms are the TypeScript renderer, which is
its whole claim, so a frozen row would capture a picture the engine can never
reproduce.

**Parity sweeps must use NON-binary origins and steps**, or they agree by
construction. `test/wasmNauvisParity.spec.ts` freezes 2,365 of 2,420 positions
off the f32 grid, with two tier-3-shaped windows asserted at 0 as the control.
Planting a coordinate narrowing in `hills_offset_raw_x` leaves tier 1 green and
turns tier 2 red.

**An anti-vacuity assertion is not optional.** "Nothing diverges" is exactly what
a sweep evaluating nothing reports. Every parity spec also asserts that its two
windows differ from each other on every field, and that each places every tile.

**Every guard in this port was proven by PLANTING a break and watching it go
red, never by predicting it would.** The individual break tables are in the
history doc. Three of them are worth knowing because the outcome was surprising,
and each has its own rule below: a unit-norm check passing a bearing swap, a
halo one tile wider passing every value check, and a deleted `freeze` call site
leaving 37 tests green.

### Two noise paths: point and chunk grid (#451)

**The game evaluates noise two ways, and the port now has both.** Every
point fixture (`calculate_tile_properties`) reaches the game's POINT
`basis_noise` kernel. Map generation, and so the game's own preview, evaluates
32x32 chunks through a CHUNK-GRID kernel for every op whose `x` and `y` are
the raw coordinates. The two are different functions of the same algebra; see
`docs/noise/basis-noise-NOTES.md`, "The chunk-grid kernel".

- **`crate::at::At` says which.** `At::Point` is the point path, `At::Grid` the
  grid path: a chunk origin plus a column and row, built with `At::tile(x, y)`.
  The chunk is part of the position because a `multisample` reads one column
  past it from the SAME chunk's 33x33 program (`At::shifted`) - Vulcanus's
  basalt-lakes min filter. Each noise wrapper has an `eval_at` (`Prepared::eval_at`,
  `quick_multioctave_noise::sum_octaves_at`,
  `variable_persistence_multioctave_noise::eval_at`,
  `eval::primitives::basis_noise_expr_at`), and each existing `eval(x, y)` is
  `eval_at(At::point(x, y))`, so every point-path caller and fixture is unchanged.
- **Which kernel applies cannot be read off a coordinate's value**, so an
  expression that warps a coordinate builds an `At::Point` for that call
  whatever it was handed. `nauvis_hills_offset` is the one case in the Nauvis
  tree.
- **All three terrain sweeps pass `At::Grid`**, and only at exactly one tile
  per pixel on whole-tile coordinates (`terrain_at` in
  `crates/fmw-wasm/src/render.rs`). Traced previews showed that case is grid
  for every tile-stage op on the raw coordinates. Every other zoom is still the
  point path there; the grid at other zooms is unmeasured.
- **The cliff generator reads the grid too, at step 4 (#535).** Corner (i, j) of
  a chunk is `At::Grid` at column `4 * i`, row `4 * j`. The chunk matters: the
  last column of one chunk and the first of the next are the same place and can
  round differently, so `ChunkCorners` holds 9 by 9 corners per chunk and shares
  none. Read out of the running game, the grid gives every corner of Nauvis,
  Fulgora and Gleba and 99.8% or more of Vulcanus's elevations; the point path gave 4% to
  53% of the elevations. It moves 15 to 202 cells of 90,000 chunks.
  `scripts/probes/cliff-lattice` has the captures and the counts.
- **Warped coordinates stay points, on every planet.** Nauvis's
  `nauvis_hills_offset`; Fulgora's `fulgora_basis` (at `fulgora_wx`),
  `fulgora_basis_oil` and the road subnoise, which the traced Fulgora preview
  sends to the point kernel as 1,024-point lists. Vulcanus's warped
  coordinates feed only `spot_noise` and `voronoi_cell_id`, which are not
  basis ops.
- **The counts it moved:** Nauvis 8 -> 1, Vulcanus 7 -> 1 and Fulgora 22 -> 20
  differing pixels against the game's preview.
- **Tier 1 grades each op's grid path** against gdb captures of the game's own
  kernel calls: `oracle-basis-grid`, `oracle-multioctave-grid` and
  `oracle-quick-vp-grid`. Tier 2 is untouched, because it runs the point path.

### Reading a frozen count

**Score by exact f32 match count and freeze the number.** If one moves later:
read it, do not adjust it. Up is worth taking; down is a regression. Measure the
expected count on the TypeScript side first, so the number comes from the
reference rather than from the port being written.

Four things flatter or depress a count, and each is a reading rather than a
result:

- **A clamp flatters it**, because a saturated position is exact for free.
  Vulcanus's three clamped biomes score 403, 402 and 408 of 434 against
  unclamped sources at 128, 107 and 127. Read `*_biome_full` as the port's score
  and `*_biome` as what the consumer needs.
- **A discrete output scores high.** `mountain_volcano_spots` is 359 of 434
  because it is dominated by which candidate survives, and a sub-ULP error
  almost never changes that. `voronoi_cell_id` has the same property.
- **Depth looked like the cause and was not.** Nauvis `temperature` was
  bit-exact while `elevation_nauvis` sat at 8 of 26, and this bullet used to
  put that down to depth. #452 refuted it: the noise ops were exact all along,
  and the residual was the f64 arithmetic joining them. Rounded to f32 at every
  step (`eval::math::f32r`), with `offset_x = 10000 / 1.5` rounded before it
  meets a coordinate, `aux`, `moisture`, `elevation_lakes` and
  `elevation_nauvis` all reach 26 of 26. A deep tree scores low when its
  glue is f64, so look there before blaming depth.
- **A small residual is not a high count.** `detailNoise` once had the smallest
  residual of its three sibling fields and the fewest exact matches, 1 of 38.
  That one number is the whole argument for counting matches instead of bounding
  error.

### When the exact-match count degenerates - the resource layer

**A constant offset can hide everything else.** Until #261 the exact f32 count
graded almost nothing on `resources/`. The fields run to ~12,300 in magnitude,
and wherever no cone reached (about 98% of both fixtures) the port sat 0.61 from
the game, about 600 f32 steps. So the tests froze four numbers per case instead
of one: the exact count, the worst residual, the count of positions no cone
reached, and **an FNV-1a fold of the port's own values**.

**A frozen worst residual does not cover such a gap on its own.** Of nine breaks
planted in the TypeScript, two real ones moved it in 0 of 8 cases: the offset
swamped them. The fold is what caught those. (The full table is in the history
doc.)

**The offset was one mistake, and every position is exact now**: 4,105 of 4,105
in the four regular cases, 3,745 of 3,745 in the four combined ones, and 2,041 of
2,041 for each of the six resources with its sliders moved. See the next section.

### A constant `^` is folded with a different function

**The game has two powers, and which one runs depends on what the compiler can
see** (#261). When both operands of a `^` are constants, the compiler works the
result out once: it narrows both to f32, calls the exact f64
`Math::powPrecise`, and narrows the answer
(`BinaryExpression<..., Folding::pow>::computeConstant`, 2.1.28 at `0x1584770`).
A `^` left for run time goes through the fast approximation. The two cube roots
are about 5e-5 apart.

- **`control:` sliders are constants to the compiler.** So is anything built
  only from them, literals and noise-function arguments.
- **One Lua function can go both ways.** `regular_spot_height_typical_at` is
  folded when called with the constant maximum distance and is not when called
  with `distance`, and `regular_blob_amplitude_at` takes the `min` of the two.
- Folded in the ore patches: the basement, the starting blob height, the starting
  spot radius and its cull radius, and the height at the maximum distance.
- Not folded: the regular spot radius (its quantity is random per spot), the
  height at `distance`, and the hard target's shrink, which is native code.
- **The folded exponent is `f32(1/3)`, not 1/3.** Of the 399 constants the slider
  notches can reach, `q ^ f32(1/3)` matches the game at 399 and a true cube root
  at 0 (`scripts/probes/nauvis-patch-folding`).

`fast_approx::folded_cbrt` is the folded one. It is a chain of 25 square roots,
so it uses no libm and gives the same bits on every host and in WASM.
`folded_three_halves` is the same fold for the cliff cutoff's `^ 1.5`.

**Do not take a cone-versus-basement split off a subtraction.** `field -
blobTerm == basement` looks like the spot field and is not: `(a + b) - b` is not
`a`, and the proxy undercounts the at-basement group by up to 692 of 4,105
positions. Both ports agree on the proxy at 8 of 8 cases, so it is a faithful
measurement of the wrong thing. Take it from the spot field.

**`snapPosition` before scoring anything against a fixture**
(`test/captureGrid.ts`). Scoring at raw fixture coordinates returns a confident
wrong answer, because it grades at points the game never visited. Three tier-1
sweeps shipped doing this, and fixing it moved 13 frozen counts up (#295).

**Rule out the capture grid before blaming the game version.** A version
difference and a grid difference look identical from inside a count, and
re-capturing to test a version hypothesis will confirm that hypothesis whether
or not it is true. Two more consequences, both measured (#295):

- **Comparing two captures' COUNTS is never a version measurement** unless you
  first restrict to the positions they share. Two Vulcanus captures shared only
  52 of their 61 points; restricted to those, all five fields tied exactly.
  Compare values at shared positions instead - that needs no port at all.
- **A re-capture cannot land on the points that snapping an old fixture
  produces.** A capture PRODUCES a grid coordinate with `Math.floor`
  (`snapToMapPosition` in `test/oracle/capture.ts`); `test/captureGrid.ts`
  RECOVERS one with `Math.trunc`, because truncation toward zero is what the
  game does to an off-grid coordinate. They differ by one cell on a NEGATIVE
  coordinate, which is why this never showed up near the origin.

Where a snap is load-bearing, the test pins **both** arms - the snapped count
and the raw one. A test asserting only the good number would pass again if the
snap were removed and the counts re-frozen to match, which is exactly how this
shipped the first time. There are three such tests.

**2.1.14 through 2.1.17 are ONE oracle** for map-gen, because the data Lua is
byte-identical across them - 2.1.17's whole diff against 2.1.16 is four
`info.json` bumps, the changelog and `elevated-rail-pictures.lua`, none of it
map-gen. So `refs:sync --fixtures` overstates staleness by four versions, and a
fixture captured at any of them is comparable with one captured at any other.
`oracle-slider-to-linear.seed123456.json` is the first captured at 2.1.17.

### The machine's operators at their edges

Graded by `fixtures/noise_op_edges.rs` against 33 captured expressions (#532).
Use the shared helpers, not Rust's own operators:

| Lua                | port                | what differs from the obvious translation                     |
| ------------------ | ------------------- | ------------------------------------------------------------- |
| `x ^ 3`            | f32 multiplies      | not `powf`: an f64 enemy density missed 77% of values         |
| `x ^ (-3)`         | `noise_machine_pow` | 1 over the f32 multiplies                                     |
| `x ^ (1/3)`        | `fast_cbrt`         | 0 at 0, and NaN below it; the raw approximation gives 1.8e-13 |
| `a % b`            | `eval::math::modulo` | floored, so not Rust's `%` for a negative `a`                |
| `clamp(v, lo, hi)` | `eval::math::clamp` | swapped bounds give `hi`, a NaN gives `lo`                    |

**The last bits of a spot density can add or remove a base.** Its mean sets the
total quantity a region gets, so a tiny error now and then moves the cut by one
spot. Eight maps where that happens are in the fixture, with the game's answer.

### The findings this port produced, and how they were settled

The port found real defects in shipped TypeScript. **None was fixed inside the
port.** Each got an issue and landed as its own graded change, because a
unilateral fix on the Rust side reads as a port bug in tier 2, which is the
whole point of having tier 2. The precision findings are all landed: #269, #270,
#273, #279, #290, #293, #309.

**#320 and #324 are both LANDED, and nothing is left open.** The Rust reproduced
#320 on purpose while there was a TypeScript arm for it to agree with; #380
deleted that arm, which left the pinned zero agreeing with nothing. Each fix
went in as its own graded change:

- **#320 - `waterLevel` never reached the Nauvis tile argmax. FIXED.**
  `render_nauvis` handed `nauvis_ctx` a hard-coded 0, so the `terrain` view,
  the terrain base of `all`, and the trees, resources, rocks and enemies
  overlays all resolved at `water_level = 0` however the slider was set, while
  `elevation` and `cliffs` honoured it. It reads `p.water_level` now and the
  parameter is gone, so no Nauvis lever sits outside the shared wiring.
  **#326 is the CLOSED duplicate**, `NOT_PLANNED` on 2026-08-26 with its
  measurements moved onto #320.

  Two things about the grading are worth copying. **The fix moved exactly one
  frozen row of 73** - `waterLevel | lever` - because every other tier-3 row
  is captured at the default controls, where `waterLevel` IS 0, so reading 0
  and pinning 0 produce identical bytes. A table can be blind to a defect it
  covers in every other respect. And **the window is the whole difficulty**:
  at +/-280 tiles the lever moves nothing at all, so the two new rows sweep
  +/-3000, where 1,731 of 3,600 pixels move (48.1%, arriving independently at
  the 47.5% of tiles #320 measured). The near-spawn case is asserted rather
  than avoided, so a sweep cannot quietly drift back onto a dead window.
- **#324 - BOTH `slider_to_linear` forms were wrong, not one. FIXED.** The
  issue framed it as a duplicated function where one copy was right.
  `scripts/probes/cliff-slider-to-linear` asked the game over 3 ranges x 13
  sliders and refuted both:

  | candidate | (-1,1) | (-1.7,1.7) | (-50,50) | total |
  | --- | ---: | ---: | ---: | ---: |
  | per-op f32 **+ bounds narrowed** | 13/13 | **13/13** | 13/13 | **39/39** |
  | per-op f32, what `eval/math.ts` shipped | 13/13 | 5/13 | 13/13 | 31/39 |
  | f64 rounded once | 7/13 | 8/13 | 6/13 | 21/39 |
  | plain f64, what `cliffCatalog.ts` shipped | 2/13 | 1/13 | 2/13 | 5/39 |

  The f64 copy **fails a control**: at `s = 6` the ratio is exactly 1, so every
  implementation must return `hi` whatever `log2(6)` is, and it returns `1.7`
  where the game returns `f32(1.7)`. The per-operation form narrowed every
  operation but not the **bounds**. Both duplicate copies are deleted; the
  cliff lever calls `eval::math::slider_to_linear`.

  **Why a year of evidence could not see it.** `(-1.7, 1.7)` is the only range
  in all of `factorio-data` whose bounds are not exactly representable in f32.
  Every other use is `(-1, 1)`, `(-0.5, 0.5)` or `(-50, 50)`, where narrowing
  the bounds is a no-op - and `fulgora_grid`'s `(-50, 50)` is what the original
  5/5 validation used. The measurement was sound and its input class could not
  discriminate the hypothesis. This is #320's lesson in another costume:
  ask which INPUT the evidence holds constant, not just how much evidence there
  is.

  **It moved exactly one frozen row**, `slider linear [-1.7, 1.7] |
  checksum_slider`, which is the correct signature. No cliff fixture moved, and
  that is asserted rather than hoped:
  `the_lever_is_zero_at_the_default_controls_and_live_off_them` pins both the
  default 0 and the lever being live off the default, so the test cannot pass
  by the lever having been wired to a constant.

  Probe design worth copying: pass the slider as `x` so the capture POSITIONS
  are the slider positions, and select the range with `y` as a mask-sum
  (`0 * finite` is exactly 0 and `0 + w` is exactly `w`, so the selection adds
  no rounding). Keep the bounds LITERAL - computing `-1.7` as `-1 - 0.7` rounds
  the bound and contaminates the measurement.

  **Where it is graded now.** The 39-cell game comparison, with the two
  rejected forms as controls, is `reproduces_the_games_slider_to_linear_at_all_39_points`
  and its companion in `crates/fmw-noise/src/fixtures.rs`. The TypeScript copy
  of `slider_to_linear` and its spec (`test/sliderToLinearOracle.spec.ts`) were
  deleted once nothing shipped called them; a test-local copy in
  `test/dslMathOracle.ts` remains only as the TypeScript side of the 600-point
  fold in `test/wasmEvalParity.spec.ts`.

  It also corrected a comment that appeared in both `eval/math.rs` and
  `eval/math.ts`: `slider_to_linear` does NOT "resolve on the prototype side -
  Lua, not the noise VM". It is declared `type = "noise-function"`, so it is
  inlined into its callers and evaluated by the machine. The conclusion that
  comment supported - exact `log2`, not `fast_approx` - survives and is better
  supported now, because the probe passes a position variable that cannot be
  constant-folded.

Five rules came out of the sweep work, and they are the transferable part:

- **Accept a sweep candidate only when its OWN field reaches a full exact
  count**, and re-baseline after each accept, because the chain is a DAG.
  Against a frozen baseline `fulgora_natural` looks capped at 99/101 and
  actually reaches 101/101 once its input is fixed. Twelve candidates that
  merely improved were rejected and written up. "It got smaller" stays a
  hypothesis.
- **Mirror the reference's narrowing points, never earlier or later.** The game
  holds constants at f32, narrows per operation, and narrows the coordinate
  going into a primitive. Getting one of those right and not the others can make
  a count WORSE, and the same literal wants opposite fixes in different arities:
  typing three constants in a three-term sum regresses it, while narrowing every
  operation fixes it.
- **Fold the fixtures you already HAVE before capturing more.** #309 looked
  ungradeable, and the plan was a far-field capture at `|x| >= 65536`. It was
  unnecessary. Fulgora reads a multioctave at a DERIVED coordinate, which leaves
  the f32 grid right next to the origin, so `oracle-fulgora-elevation` had held
  the evidence for months: the narrowed form scores 101/101, the un-narrowed one
  81/101. **A "no fixture can grade this" claim is only about the fixtures you
  looked at.**
- **Capture the INTERMEDIATES, at the SAME positions.** #293 was settled by
  comparing the game's own composed field against the game's own leaves, with
  our code removed from the comparison entirely: `abs(gameLeafA - gameLeafB)`
  reproduced the game's `hairline_cracks` at only 7 of 61, so the expression was
  wrong and no line of ours was involved in showing it. The oracle harness
  samples any expression the game names, so this is available for any layer.
- **A green `pnpm run verify` cannot see a change of this class** (#256). When
  #269 landed, the whole TypeScript suite passed with zero failures even though
  the model under seven call sites had changed, because those specs assert
  tolerance bounds wide enough to swallow it. Re-score exact counts before and
  after.

**Read the game's Lua before inferring a formula from residuals.** It is on the
capture machine at `<install>/data/space-age/prototypes/planet/`. #293 was three
hours of numerical archaeology that one grep of `planet-vulcanus-map-gen.lua`
would have shortened - the answer, `vulcanus_cracks_scale` being a
noise-expression rather than a Lua number, is visible in the prototype's own
`type` field.

**Do not publish a headline number measured on an intermediate tree.** A
25-pixel improvement was published from a tree carrying three candidates that
were later dropped; the shipped number was one pixel worse.

### Two open threads

**#191's issue text is stale - read the code, not the issue.**
`quickMultioctaveNoise` already narrows both coordinates.
`variablePersistenceMultioctaveNoise` narrowed `x` and not `y` in **both**
ports, which is why tier 2 could not see it, and both now narrow it. The third
op, `basisNoise` itself, was deliberately NOT changed: its disciplined callers
all narrow before calling. No committed fixture discriminates it.

**#279's 12 candidates are still unapplied, and its prediction about them is NOT
confirmed.** It expected `moats`, `vaultSpots` and `spotsPrebanding` to reach
101/101 once the cones moved; measured, they reach 69, 69 and 98. They improved
and did not close, so each still has to be applied and re-scored one at a time.

- **#407 - the Vulcanus cliff collision test was the PREVIEW path's, not the
  placement path's. FIXED (2026-09-08).** `#90` disassembled `tryToAddCliff`,
  which discards `rotbb`'s `1/8` tag and scans the raw rectangle; the path
  that places cliffs, `EntityMapGenerationTask::applyCliffs`, hands
  `Surface::wouldCollide` the box WITH its orientation word, widens it with
  `getAABB`, and runs `BoundingBox::collide` - an oriented separating-axis
  test - per blocking tile. Found by reading the call out of the running game
  with lldb (#406): `test/fixtures/oracle-vulcanus-wouldcollide` holds all
  2157 calls, and `cliffs/collision.rs` reproduces the tile verdict on every
  one. The same calls showed the loader TRUNCATES `rotbb`'s doubles where the
  catalog rounded (15 of 16 corner boxes one unit off), and that the game
  tests the RAW queued orientation where the apply pass read the cascaded one.

  Three lessons. **A disassembly of the wrong path is exact and wrong**: #90's
  three steps were all correct about `tryToAddCliff`, and the model they
  produced scored WORSE than the 45-degree fit #88 had reached and #90
  rejected as "empirical" - the right shape lost to the wrong evidence. **Grade
  the predicate, not its survivors**: every earlier fixture recorded which
  cliffs stood after the test, and a two-sided error set against those read as
  two defects; one boolean per call read as one. And **the first lldb run
  wrote zero events and looked like a quiet map** - a bare-address breakpoint
  set before launch never resolves - so the probe now asserts every hit count.

  The shipping crossing-stage arm moved 1504/21/22/6 -> **1521/10/16/0** on
  the 1531 game cliffs, region `[0,0]` is exact on position AND orientation
  (283 of 283), and every remaining disagreement is a cell the game's own test
  passed and something later destroyed.

- **#414 - the ore -> cliff removal geometry is the CLIFF's oriented box
  against the resource's tile-widened box. LANDED (2026-09-13).** Read off
  `ResourceEntity::postSetup` in #415 and graded on the game's own entities
  (apply stage 85 -> 44 errors), then put into `VulcanusOreRejection`. Three
  things the port change measured that the reading could not, all in
  `docs/noise/vulcanus-cliffs-NOTES.md` (2026-09-13):

  - **The port's ore field is one ring fatter than the game's entities**, and
    it is a roll: `random_penalty_between(0.9, 1, 1)` per tile, taken as 1 by
    the port. At the overlay's threshold the field misses none of the game's
    1,190 calcite tiles and adds 83; at the roll's floor it adds none and
    misses 226. The removal reads the field at the roll's midpoint
    (`ORE_REMOVAL_REGION_THRESHOLD`), the overlay keeps painting at the top,
    and the two consumers of one field now differ on purpose - the catalog's
    comment says why. On the port's own path the geometry alone was worse by
    count (95 -> 97 errors on the two graded regions); with the midpoint it is
    95 -> 89. (Superseded 2026-09-26: the next entry reproduces the roll, and
    the midpoint is gone.)
  - **The live-orientation removal phase is refuted.** The engine runs the
    removal after `applyCliffs`, on the cliff's live box; a harness phase that
    does the same scores worse than reading the queued orientation
    (1633/18/27/5 against 1634/17/22/5), because the four cells it was meant
    to keep are trimmed later still, and it spares five the game removed. The
    game's answer depends on chunk generation order. The phase stays as a
    control.
  - **The port's own geyser roll is refuted as a removal source**:
    1591/35/38/30 at the crossing stage - half the surplus, more than twice
    the missing - because the roll's positions are not the game's.

  Eight fixture tests, two tier-3 render rows and two tier-3 counts moved,
  and each was re-frozen with the reading beside it; the shape of every claim
  held. It is not free: the cliff view renders 3-20% slower and the `all`
  composite 2-3%, and the crate's tests take 15% longer clean and 21% longer
  under poison, all timed against `main` in turn.

- **#84 - the solid-ore roll is REPRODUCED, and the ring is gone
  (2026-09-26).** `random_penalty_between(0.9, 1, 1)`'s batch is the tile's
  chunk, row-major, seeded from the chunk corner at integer coordinates.
  `VulcanusOreRoll` reads it, and both the ore overlay and the cliff removal
  read the one rolled footprint, so `ORE_REMOVAL_REGION_THRESHOLD` is deleted
  and the two consumers agree again. Graded in
  `the_vulcanus_ore_roll_is_the_chunk_batch` against every solid-ore entity in
  four regions (three default at 2.1.12, one at volcanism frequency 0.5 at
  2.1.17): 7,096 of 7,096 placed, 2 extra, both in the band where the
  probability is between 0 and 1. Two traps it measured:

  - **Only the batch's FIRST position matters.** The source is constant, so
    it seeds the stream and nothing else does; a planted x/y swap of the
    batch positions leaves every test green. Row-major lives in the index the
    roll is read at, and swapping that turns the test red with exactly its
    column-major control's numbers.
  - **A half-tile control cannot fail at `x, y >= 0`.** The seed truncates
    toward zero, so the tile-centre batch equals the integer one in both
    non-negative regions and loses only where a coordinate is negative.

  What it is worth: the overlay stops painting 810 tiles the game leaves
  bare. The cliff removal gains little - 89 -> 86 errors on the two graded
  regions at the crossing stage, 221 -> 206 over the sixteen out-of-sample
  ones - because the rest of its ore error is the sulfuric-acid geyser.
  Seeding the geyser's roll as the game seeds `generateEntities` (salt 0),
  with or without the solid ores competing for the tile, places 0 to 1 of
  the game's 44 geysers, so that stream is still unknown.

  **Probable cause, found 2026-10-31 on Aquilo (#492), not tested on
  Vulcanus.** The game runs one stream per chunk shared by every autoplace
  group in `order`, and the geyser (`c`) is the last group. Its draws start
  after every earlier group's - rocks, the three solid ores - and every tile
  an earlier group can stand on spends a draw even at probability 0. A stream
  that starts at the chunk's first draw cannot line up with it. See
  `docs/noise/entity-generation-NOTES.md`.

  **Confirmed 2026-12-24 (#22):** in the game's own order and stream every
  geyser of two real surfaces matches. See "Vulcanus: the entities a real
  surface has" below.

  It is close to free. Timed against `main` in turn, all 27 view and window
  pairs came in between 0.99x and 1.02x, each within a 3% spread.

### No open findings, and do not "fix" the next one inside the port

`variable_persistence_multioctave_noise` takes its `persistence` operand as
**f64**, matching the TypeScript. `oracle-variable-persistence-multioctave`
cannot grade the width - all 38 of its persistence values are already f32 - but
`oracle-multioctave-wrappers`'s amplitude-corrected cases can, because they pass
the program constant `0.7` straight in: **f64 scores 81/152, f32 scores
89/152**.

**The port shipped the worse-scoring f64 form at first.** 89 is an improvement
rather than a full exact count, so the greedy-accept rule rejected it. Neither
form is the game's.

**The rest was found on 2026-10-23, porting Aquilo.** The f32 persistence and
the `output_scale` transform folded in f32, in the Lua's order, together score
**152/152** (the f64 transform with the f32 persistence scores 122). That form
is `AmplitudeCorrectedGame`, graded by
`the_games_amplitude_corrected_form_reproduces_the_wrapper_fixture_exactly`,
and every caller now uses it: Aquilo's `random_island_peaks`, Nauvis's
persistence field (#526), and the `elevation_lakes` and `elevation_island`
persistence field (#254). The f64 form is deleted.

The 26-point lakes and island fixtures could not choose between the two forms
(26 of 26 with either). A 511-point capture at positions where they differ did:
the f64 form scored 250 and 255, the game's form 511 and 511
(`scripts/probes/elevation-lakes-persistence/`).

Two harness compensations went with that work, and both are worth copying.
`checksum_variable_persistence` crossed the ABI as an f32, so the spec narrowed
its own value with `Math.fround` first - making the two sides agree by
construction on exactly the term that differed. Both are f64 now. And
`p ** octaves` is **`powf`, not `powi`**: `powi` disagrees with V8 by one ULP at
0.7^4, 0.7^6 and 0.7^8, and one ULP there flips the f32 rounding of the octave
gain, which moves every point in the case.

### Gleba (#454), slice 1: terrain fields and tiles at tier 1

`expressions/gleba_terrain.rs`, `gleba_starting.rs`, `gleba_stack.rs` and
`tiles/gleba_catalog.rs` hold the four property fields (`gleba_elevation`,
`gleba_aux`, `gleba_moisture`, `gleba_temperature`) and the 41 tile
probabilities. `eval::math::terrace` is the new op, decoded from
`NoiseOperations::Terrace::run`. Graded against
`oracle-gleba-fields.seed123456.json` (surface seed FORCED to 123456):
every field and every tile column is 1,024 of 1,024, and the winner matches the
game's strict argmax at all 957 positions that have one.

What a reader needs that the code comments do not say:

- **The fixture cannot grade the tile tie-break.** 67 of its 1,024 positions have
  a tied top score, all between variants of one family (`lowland-olive-blubber`
  and its `-2` and `-3`, `wetland-green-slime` and `-light-`, and so on). The
  game keeps the first of its own candidate list at a tie
  (`generateBasicTiles` uses a strict `>` from `-inf`). Slice 2 settled the
  order from data: name byte order (`TIE_ORDER`), see below.
- **`y_distortion` is `gleba_wobble_x * 15` at every starting cone**, not
  `gleba_wobble_y`. It is the game's own typo and it is kept (see
  `expressions/gleba_starting.rs`).
- **Planted breaks the grade sees** (columns that fall below 1,024): `terrace` as
  the identity (elevation 834), `gleba_select`'s constant folded in f64 (aux
  1,014), no distortion on the cones (yumako soil 918), no fertile spot field
  (yumako soil 563), libm `sin` in the spiral bridges (elevation 1,023, four
  columns). The strict `<` in `terrace` at `frac == strength` is not reached by
  the fixture and is pinned by a unit test.
- **Only the point kernel is graded.** Every position is a
  `calculate_tile_properties` read. The raw-coordinate multioctaves follow the
  `At` they are given, so the chunk-grid path is available to a render but
  ungraded.
- **Only default levers are graded.** The water frequency and size and the plants
  frequency are wired through `GlebaControls` and untested away from 1.

### Gleba (#454), slice 2: the terrain view, graded against a real surface

The terrain view renders through the engine, and at one tile per pixel it
matches `get_tile` on a REAL Gleba surface at every one of 65,536 tiles. Eric
chose the real surface over the preview PNG as the target on 2026-11-26: the
preview skips a pass a real map runs, so matching it would mean matching a
picture no player sees.

**The ABI block.** `PLANET_GLEBA = 4`, a 24-byte block (`gleba_water`
frequency and size, `gleba_plants` frequency), so a request was 80 bytes.
Slice 3 appended the `gleba_stone` control's frequency, size and richness, so
the block is 48 bytes and a request 104; the first three did not move.
`writeGlebaParams` is the one place an absent lever becomes 1. **No trig
crosses the boundary**, which is a deliberate exception to "trig crosses as
values": Gleba's spiral bridges take a sine per POSITION, so the module
computes every sine with the game's own polynomial (`vm_sin`, #531). That
polynomial is plain f64 arithmetic with no libm, so it gives the same bits in
V8, in WASM and natively; the starting cones use it too.

**Three steps took the render from 2,470 wrong tiles to 0** (by name, 256 x 256
window around spawn, map seed 123456, derived surface seed 3215206427):

| step | tiles wrong (by name) | pixels wrong (map colour) |
| --- | ---: | ---: |
| raw argmax, listing-order ties (row-by-row capture) | 2,470 | 1,499 |
| ties to the name that sorts first | 1,680 | 698 |
| same, against the radius capture | 1,682 | 697 |
| tile correction ported | **0** | **0** |

- **Ties: name byte order** (`TIE_ORDER` in `tiles/gleba_catalog.rs`). Against
  the game's own terrain preview PNG, which shows the raw argmax, the listing
  order differed at 831 pixels of the 256 window and 20,535 of the full 1024,
  every one a tie; name order differs at 0 of 1,048,576. The comparator in
  `CompiledMapGenSettings::compile` was not decoded, so the rule is inferred.
  The tie-break agent's real-surface reading agrees (94.9% of 7,209 tied cells,
  the rest near correction).
- **Tile correction** (`tiles/correction.rs`, and
  `docs/noise/tile-correction-NOTES.md` for how it was read). The 697 pixels the
  raw argmax still had wrong were exactly the pixels where the preview PNG and
  the real surface disagree, so all of them were this pass.
- **The chunk order matters, and is part of the port.** Correction writes into
  neighbouring chunks, so the order chunks are corrected in changes the map:
  requesting the same chunks one by one in reverse moved 450 tiles. One radius
  request, the way a game start makes its spawn area, corrects in columns order
  (x outer, y inner), and the port does the same. It matches the radius capture
  and a chunk-by-chunk columns capture at every tile; a row-by-row capture is 16
  tiles off, because that request does not correct in plain row order and its
  real order was not decoded. A player who explores in another order can get a
  slightly different map, which no preview can know.
- **The margin.** Each render corrects the chunks its pixels touch plus one
  chunk on each side (`CORRECTION_MARGIN_CHUNKS`), reading raw tiles one chunk
  further. With no margin, 33 tiles of the window are wrong; one and two give
  the same 0. A tiled render (100-pixel tiles, not chunk aligned) stitches to
  the whole render byte for byte, because every tile corrects the same chunks
  in the same global order around itself.
- **Only at one tile per pixel on a whole-tile origin.** Correction is defined
  on tiles. At any other zoom a pixel is the raw argmax at a point, which is
  what the game's preview draws.

**What it costs.** A 256 x 256 Gleba render takes about 380 ms in WASM against
150 ms for the raw argmax (2 tiles per pixel) and 63 ms for an Aquilo terrain
render, measured once on hammond under load from other sessions. The extra is
the raw tiles of the margin and about 1.7 ms of correction per chunk.

**Tier 3** is `test/wasmGlebaRenderParity.spec.ts`: 0 pixels against both
real-surface captures, the preview PNG differing from the render exactly where
it differs from the real surface (697 in the window, 9,736 of the full 1024),
the seed trap, the plants lever (8,544), and the tiling check. Tier 1 grades the
same windows by tile name in `fixtures.rs` (`gleba_raw_tiles_against_the_real_surface`,
`gleba_corrected_tiles_against_the_real_surface`,
`gleba_corrected_tiles_against_a_columns_request`).

**Planted breaks, each turning a frozen count red:** listing-order ties (real
surface 698 to 1,499 before correction; preview 0 to 20,535); counting the
candidate's id in `countFixedNeighborsOfKind` (0 to 840 tiles); writing back
every second-pass change (0 to 2 on each capture); rows order (0 to 44);
skipping correction in the render (5 of 8 tier-3 tests red, 697 pixels).

**In the app** Gleba was `devOnly` in `PLANET_CAPABILITIES` at this slice: with
dev mode off the panel said "Client preview is not available for Gleba yet."
The flag was removed after slice 6 (2026-11-28), so Gleba is open to every
visitor and the field no longer exists. Slice 3 below adds stone and the
stromatolites to the `resources` and `all` views.

### Gleba (#454), slice 3: stone and the stromatolites, against a real surface

The `resources` and `all` views draw every `stone`, `iron-stromatolite` and
`copper-stromatolite` a REAL Gleba surface places, at one tile per pixel. Over
the 1024 x 1024 window -512..511 at map seed 123456 the engine places all
5,193 of them at the game's own position, to the 1/256 tile, and nothing
else, on its own corrected tiles. That is the real surface, not the game's
preview. The preview skips the apply step (measured on Aquilo, #492), and
without that step the generator's queues for this window hold 8,631.

**Why this slice first.** The research census (`gleba.local/`, 1024 window)
counts about 30,000 plants, 4,330 stromatolites, 863 stone, 2,484 cliffs and
67 nests. Plants are the most visible, but the game's own data put the
stromatolites first: they have the empty autoplace `order`, so they are the
FIRST group each chunk's random stream serves, and nothing another group
draws can move them. Stone is next in value and needs no stream at all (see
below). Plants come after the stromatolites in the stream and need
`tile_restriction`, which the generator does not have yet. So this slice is
exact without porting anything else, and the plants can build on it.

**The fixtures** are `oracle-gleba-real-surface-entities.seed123456.json`
(plants, nests and cliffs off, so nothing else can take a graded entity's
place) and `...-entities-default.seed123456.json` (every control at its
default), from `scripts/probes/gleba-entities`. The graded fixture also holds
every autoplacer's facts and every tile's collision layers as the prototypes
report them at runtime, and eleven fields at 2,560 positions.

**Credit.** FactMapGen (`M45-Science/FactMapGen`, Go, AGPL-3.0, which credits
this repo) draws Gleba's stone and stromatolites to match the game's preview.
Its `factorio_gleba_features.go` and `factorio_gleba_placement.go` were read
alongside the Lua for the two stromatolite expressions, the
`gleba_simple_spot` call with `skip_offset = 1`, and the stromatolites sharing
one group ahead of the plants. Each rule here was then graded against the
game. Its preview rule (no apply step) is what this slice does NOT copy.

**What a real surface does, and the port with it** (`placement/gleba.rs`,
`expressions/gleba_resources.rs`):

- **The fields.** `gleba_select(gleba_<metal>_stromatolite -
  clamp(gleba_decorative_knockout, 0, 1), 1.3, 2, 0.2, 0, 1)` for each
  stromatolite, and `4000 * max(starting, gleba_simple_spot(...) *
  max(gleba_highland, gleba_midland_aux_2)) * richness / size` for stone, f32
  per step. All eleven match `calculate_tile_properties` at 2,560 of 2,560
  positions (`gleba_resource_fields_match_the_game`).
- **`skip_offset = 1`.** `gleba_simple_spot` drops the first accepted spot of
  each region. `select_spots` kept nothing at an offset at or past the span
  (#489); it now keeps `j >= offset && (j - offset) % span == 0`, which is the
  same set below the span, so no other planet's output moves.
- **The groups.** Sorted by (`order`, name): copper and iron stromatolites
  share `""`, then the twelve plants, then `stone` (`b`), then the nests. The
  two stromatolites are ONE group, so each tile goes to the higher
  probability and draws once. `generate_chunk` refused a group of two; it now
  ports the richness tie-break (cpp:394). The facts test
  (`gleba_autoplacer_facts_match_the_game`) checks the sort, every box, flag
  and layer, and all 41 tiles' layers against the prototypes.
- **Stone needs no stream.** Its probability is exactly 0 or 1, and a roll
  places when `p > U` with `U` in `[0, 1)`. So it places on exactly the tiles
  where its probability is 1, wherever its draws land. The port runs it
  straight after the stromatolites and cannot be told apart from the game.
- **Masks.** Stromatolites stand only on wetland (their mask holds
  `ground_tile`, which every land tile has, and `player`, which the deep lake
  has); stone only on land (`resource`, which wetland and the lake carry).
  So the stream reads the corrected tiles, and the raw argmax is not good
  enough: on it the whole window matched 3,546 of 5,193.
- **Apply.** Each chunk's queue in order, chunks in columns order (x outer, y
  inner), dropping an entity whose box meets (touching included) one already
  placed on a shared layer. Stromatolites block stromatolites; stone blocks
  stone; the two never share a layer. Rows order gives the same 5,193, so this
  capture does not tell the two orders apart. The order is columns because
  #589 watched the game finish one big request that way (1,173 of 1,173 chunks
  on Nauvis, Gleba and Aquilo). Until then it was rows, chosen because Aquilo's
  #492 measured rows against a spiral and the reverse order. The rows order
  stays as a test control (`gleba_entity_replay_rows_order_control`), green on
  this capture, which is a gap in the grade and not a claim about the game.
- **The render** (`render_gleba_entities`) generates the window's chunks plus
  one ring, on the corrected tiles of all of them, and paints each entity
  over the tiles `floor(left)` to `ceil(right) - 1` in its map colour:
  (129, 105, 78) for both stromatolites, as in the Lua, so a map cannot tell
  iron from copper, and (175, 155, 108) for stone, as the preview PNG draws
  it. At any other zoom, or a fractional origin, no entity is drawn, because
  the entities depend on the corrected tiles.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `gleba_resource_fields_match_the_game` | 11 fields, 2,560 positions, f32 bits | 2,560 each |
| `gleba_entities_replay_the_real_surface` | two dense 128 windows, by position | 209 of 209, 158 of 158 |
| `gleba_entity_replay_controls` | strict overlap / preview / raw tiles | (207, 214) (209, 279) (168, 214); (156, 161) (158, 208) (116, 154) |
| `test/wasmGlebaEntityParity.spec.ts` | the 1024 window through the module, pixel by pixel | 0 of 1,048,576 |
| same | against the default map | 1 pixel |
| same | stone control at size 0 | 863 pixels, no stone left |

The debug-build Rust tests replay two 128-tile windows (one iron and stone,
one copper and stone) because the whole window takes about 9 seconds even in
release. The spec grades the whole window through the release module: it
paints the game's entities onto OUR terrain render by the same footprint rule
and compares every pixel, so a differing pixel is a misplaced, missing or
extra entity. The terrain stays 0 in `wasmGlebaRenderParity.spec.ts`.

**The remainder against the map a player gets: 1 of 5,193.** The default map
lacks one copper stromatolite at (134.5, -479.625). Its box reaches y =
-480.125, past the chunk edge at -480, where a water-cane at (134.375,
-480.125) stands; the water-cane is in the chunk above, which is applied
first. Plants are not ported, so the render shows that stromatolite. Its
footprint is two pixels and a neighbour covers one, so the spec freezes 1.

**Planted breaks, each run:**

| break | what went red |
| --- | --- |
| the old skip filter `j % span == offset` | stone richness 1,577 of 2,560, probability 2,046; the replay loses every stone (71 of 209, 52 of 158) |
| the two stromatolites as two groups | iron window 140 matched of 206 placed (copper sorts first, so its window holds) |
| probabilities read at the tile centre | 128 of 203, 105 of 164 |
| the preview's rule (no apply) in the render | 2,037 pixels |
| raw tiles in the entity pass | 3,552 pixels |
| no chunk ring in the render | 5 pixels, all at the window's edge |

Two swaps changed nothing in the two replay windows, so neither rule is
graded there: the two stromatolites' order inside their group (no tile there
has both at the same positive probability), and the point kernel at the
integer corner instead of the chunk grid (no roll there falls between the
two). The facts test pins the first from the prototypes. Neither was tried
on the whole window.

**What it costs** (the app's default view, 1024 x 1024 at one tile per pixel,
map seed 123456, WASM under Node, the 64 tiles of 128 summed on one thread,
median of 7 interleaved runs on hammond, other sessions running):

| module | `terrain` | `all` | ratio |
| --- | ---: | ---: | ---: |
| first wiring | 6,653 ms | 17,242 ms | 2.6x |
| shipped (kept fields) | 6,906 ms | 13,200 ms | 1.9x |

The shipped module keeps the five terrain values the resource fields read
(`KeptInputs`, about 40 KB a chunk, for up to 100 chunks, enough for a 256-pixel tile and its ring) as tile correction
evaluates them, so the entity pass does not evaluate the terrain a second
time. Its output equals the first wiring's byte for byte over 77 requests
(every view, the 64 app tiles, whole 1024 windows, chunk-aligned and not, 2
tiles per pixel, a fractional origin, moved stone levers). What is left is the
ring: a 128-pixel tile corrects 8 x 8 chunks instead of 6 x 6 and generates 6
x 6 chunks of entities, and every one of those is needed (see
`GLEBA_ENTITY_RING_CHUNKS`). The browser with its worker pool was not
measured.

**What is not drawn yet:** cliffs and pentapod nests. The views that would
show them (`cliffs`, `enemies`, `rocks`) fall back to the terrain. The plants
are slice 4, below.

### Gleba (#454), slice 4: the twelve plants, against a real surface

The `trees` view draws every plant a REAL Gleba surface places, `resources`
draws stone and the stromatolites, and `all` draws both, at one tile per
pixel. Every view generates every entity, because a plant can block a
stromatolite and stone can remove a plant. Over the 1024 x 1024 window
-512..511 at map seed 123456 the engine places 35,641 of the game's 35,643
plants, stromatolites and stone at the game's own position, to the 1/256
tile, and nothing else; the two it misses are plants the game kept against
stone's tree-removal roll (below). Stone stays 863 of 863.

**The fixture** is `oracle-gleba-real-surface-plants.seed123456.json`
(`FMW_ARM=plants scripts/probes/gleba-entities`): the same surface with the
plants and stone at their defaults and the nests and cliffs off. It holds
30,451 plants in the window (18,280 of them water-cane), every autoplacer's
facts with its collision-mask flags, and 19 fields at 2,048 positions.

**Credit.** FactMapGen (`factorio_gleba_plants.go`, AGPL-3.0) holds the same
twelve expressions and was read alongside the Lua. Its preview rule (no apply
step, so no stone removing plants either) is what this slice does not copy.

**What a real surface does, and the port with it**
(`expressions/gleba_plants.rs`, `placement/gleba.rs`):

- **The fields.** Each plant's `probability_expression` and its
  `local_expressions` from `plants.lua`, and `gleba_water_plant_ramp`,
  `gleba_decal_noise` and the three `gleba_*_region` expressions from
  `planet-gleba-map-gen.lua`, f32 per step in the Lua's operand order. All 19
  match `calculate_tile_properties` at 2,048 of 2,048 positions
  (`gleba_plant_fields_match_the_game`), on the first run.
- **Twelve groups, one plant each.** Every plant has its own autoplace
  `order`, so after the stromatolites' `""` group the stream serves
  yumako-tree, jellystem, sunnycomb, boompuff, stingfrond, lickmaw, teflilly,
  funneltrunk, slipstack, hairyclubnub, cuttlepop and water-cane, then stone.
  A group draws once for every tile with a winner, even where its probability
  is 0, and two jitter draws for each success, so a group's first draw depends
  on every earlier group's successes. Water-cane, last, needed all eleven
  before it exact.
- **Two tile restrictions, not three.** yumako-tree may stand only on the
  yumako soils and jellystem only on the jellynut soils, checked on the one
  tile under the position. **Stingfrond's Lua table has two `autoplace`
  keys.** The first carries `tile_restriction = {"midland-turquoise-bark"}`;
  the second, order `-e`, carries none. A Lua table constructor keeps the last
  value for a repeated key, and the prototypes report stingfrond with order
  `-e` and no restriction. A restriction check rejects a tile before it gets
  a winner, so a restricted tile draws nothing.
- **Masks.** Seven plants keep the default tree mask (`item, meltable,
  object, player, water_tile` and the two object layers), so they stand only
  on land. Cuttlepop, slipstack and hairyclubnub share the stromatolites'
  mask, so they stand on wetland and block stromatolites. Water-cane drops
  `player` ("not player", says the Lua), so it stands on wetland and on the
  deep lake. No entity sets a collision-mask flag (read at runtime), so
  "shares a layer" is the whole collision rule.
- **The water-cane takes the stromatolite.** The copper stromatolite at
  (134.5, -479.625) that slice 3's default map kept is blocked by the
  water-cane at (134.375, -480.125), in the chunk above and so applied first.
  The resources view now matches the default map exactly.
- **Stone removes the plants under it.** `ResourceEntity::postSetup`
  (decompiled from 2.1.23, file address `0x1fd0180`) has a branch ahead of
  the cliff removal that Vulcanus uses: within the resource prototype's
  `tree_removal_max_distance` of the nearest starting position, it searches
  the resource's tile-widened box for trees and destroys each with
  probability `tree_removal_probability * (1 - d^2 / max^2)`. Stone has 0.8
  and `32 * 32`. In a dense stone patch a plant is under several stones and
  rolls once for each. Without this the replay kept 27 plants the game had
  removed, all inside stone patches; the game's own plants almost never
  overlap a stone (1 of 30,451).
- **That roll cannot be reproduced, so the port takes its expected
  outcome.** The roll draws from a taus88 state at `+0x42c` of an object every
  entity points to (`this + 0x78`), shared by the whole surface, not reseeded
  per chunk: no map-gen function reads that offset. Its state depends on every
  earlier draw in the whole generation, which a worker tile cannot know. So
  each stone multiplies a covered plant's odds of surviving by `1 - p`, and
  the plant goes when they fall below one half. Over the window the 29
  plants whose box meets a stone's tile had survival odds summing to about
  2.2; the game kept 2, at odds 0.04 and 0.19, and removed three whose odds
  were near 0.43, so the outcome is a roll, not a threshold.
- **The search counts a box that only touches the stone's tile.** The plants
  arm alone favoured a real overlap: the 0.04 survivor, a sunnycomb at
  (-44.8125, -27.5), only touches its stones' tiles, and under a real
  overlap it is never searched. The cliffs arm (slice 5) refuted that: a
  different generation of the same plants, where the game REMOVED that
  sunnycomb, which no overlap rule can do, and kept two others (a
  stingfrond at odds 0.43 and a sunnycomb at 0.002) while removing the 0.19
  stingfrond. Touching explains both arms with luck alone. The first version
  of this slice shipped the overlap rule on the one-arm likelihood argument;
  slice 5 corrected it. So the plants arm's frozen misses are the two plants
  it kept, the sunnycomb and the stingfrond.
- **Paint.** Footprints are tiles, as in slice 3. The ten `tree`s have no
  `map_color`, so the chart draws them in its `default_color_by_type` for
  trees, `{0.19, 0.39, 0.19, 0.40}` (`utility-constants.lua`): each blends
  its footprint toward (48, 99, 48) at 102/256, rounded as the Nauvis tree
  overlay rounds. yumako-tree and jellystem are `plant`s with `map_color =
  {255, 255, 255}`, painted solid. Two footprints can share a tile; see "The
  order the map draws in".
- **`gleba_plants` at size 0** makes every plant probability 0, so the
  generator skips the plant groups: the stromatolites draw first and stone
  needs no stream, so nothing reads the draws they would have spent. Slice
  6 measured that the game really skips them, now that the nests read the
  stream after them (`gleba_groups`).
- **ABI.** The Gleba block grew 48 -> 56 bytes (request 112) for
  `control:gleba_plants:size` at +48, appended.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `gleba_plant_fields_match_the_game` | 19 fields, 2,048 positions, f32 bits | 2,048 each |
| `gleba_plants_replay_the_real_surface` | three 128 windows, all 15 entities between them | 740 of 741, 567 and 876 of the same |
| `gleba_plant_replay_controls` | no tree removal / real-overlap search / preview | (741, 761) (741, 741) (741, 815) in the spawn window |
| `gleba_plants_keep_stone_exact` | stone and stromatolites, with and without our plants | 465 stone; copper (74, 75) with plants off |
| `test/wasmGlebaEntityParity.spec.ts` | the 1024 window, `all` view, through the module, cliffs off | 4 of 1,048,576 pixels, pinned by tile |
| same | `trees` view | 6 pixels (the same two plants), pinned by tile |
| same | `resources` view against the default map | 0 pixels (was 1) |

The 4 pixels are the sunnycomb's two tiles, (-46, -28) and (-45, -28), and
two of the stingfrond's, (-326, 450) and (-326, 451); its other two tiles
hold stone, painted over it either way.

**Planted breaks, each run:**

| break | what went red |
| --- | --- |
| no tile restriction | the replay: (465, 2,521), (74, 1,687), (128, 1,276) matched and placed against 741, 567, 876 |
| stingfrond keeps its overwritten `midland-turquoise-bark` restriction | the facts test, the replay (666, 105, 221 matched), the stone check (copper 73 of 74) |
| water-cane served before the forest groups | the facts test, the replay (703, 77, 128 matched), the stone check |
| sunnycomb reads `gleba_plants_noise` instead of `_b` | its field 1,393 of 2,048; the spawn window 664 of 741 |
| stone's removal odds without the distance falloff | only `stone_tree_removal_falls_off_with_distance`: the replay stays green |

The last row is a gap in the GRADE, stated rather than hidden: the falloff
changes an outcome only past about 627 tiles from spawn, where one stone's
odds of removal drop below one half, and no covered plant in this capture is
that far out. The unit test pins the code to the formula read from the
binary and the Lua, not to the game.

**What it costs** (the app's own preview at its default geometry, Gleba at
seed 123456, `?dev=1`, the panel's elapsed-ms readout after a warm-up
render; the production build in headless Chrome 158 with NO DevTools client,
the app's worker pool on hammond; median of 7 runs interleaved with `main`
at 4d8fee8):

| view | `main` | this slice | change |
| --- | ---: | ---: | ---: |
| `terrain` | 528 ms | 524 ms | none |
| `all` | 808 ms | 906 ms | +12% |

The seven `all` runs spread 800 to 854 ms on `main` and 898 to 915 ms here,
so the ranges do not overlap. The plant groups reuse the terrain values tile
correction keeps (`KeptInputs`, now eight f32s a tile, which holds them
exactly), so the plants add their twelve expressions and the decal noise,
not a second terrain evaluation.

**What is not drawn yet:** the cliffs are slice 5, below; the pentapod
nests are not drawn.

### Gleba (#454), slice 5: the cliffs, against a real surface

The `cliffs` view draws every `cliff-gleba` a REAL Gleba surface places, and
`all` draws them with the plants, stone and stromatolites; every entity view
places them, because they block plants and stromatolites. Over the 1024 x
1024 window -512..511 at map seed 123456 the engine places all 2,484 of the
game's cliffs at the game's position and orientation and nothing else, and
35,228 of the game's 35,230 plants, stromatolites and stone with no extras.
The two misses are plants stone's tree-removal roll spared. Stone stays 863
of 863.

**The fixture** is `oracle-gleba-real-surface-cliffs.seed123456.json`
(`FMW_ARM=cliffs scripts/probes/gleba-entities`): every control at its
default but the nests, cliff settings read back (cliff-gleba, elevation 40,
interval 60, richness f32(0.8), smoothing 0). It holds the cliffs with their
`cliff_orientation`, the other entities, and six fields at 768 positions.
On this surface the plants differ from the default map's by 1 water-cane and
2 hairyclubnubs, which the nests take.

**What a real surface does, and the port with it**
(`cliffs::gleba_fields`, `placement::gleba_cliffs`):

- **The fields.** `cliffiness` is `gleba_cliffiness = max(0.95 *
  cliffiness_basic, 0.99 * (gleba_rockpools > 0))`, and `cliff_elevation`
  is Gleba's `elevation` (no `multisample`, so the lattice reads the tiles'
  field). All six match `calculate_tile_properties` at 768 of 768.
- **`cliffiness_basic` runs `log2(cliff_richness)` in the module**, the first
  planet to move it off 1. `cliff_richness` is f32(0.8 times the
  `gleba_cliff` size slider): at sizes 1/6, 0.5, 2 and 6 it matched the game
  at 768 of 768 positions, where richness = size alone scored 470 to 686 and
  a fixed 0.8 scored 210 to 469 (scratch captures, `FMW_CLIFF_SIZE`). The
  `log2` is the f64 one narrowed to f32 that `slider_to_linear` already runs
  in the module.
- **Placement tests nothing.** Real map generation runs no collision in
  `tryToAddCliff` (`cliffs::connections::ApplyCollision`), so every placing
  cell is queued: that alone puts a cliff at every one of the game's 2,484
  positions, 2,426 with the right orientation, 2,581 in all.
- **`applyCliffs`, chunk by chunk** (`cliffs::standing::LiveCliffs`, shared
  with Nauvis since #606). A chunk creates its queued cliffs. Each whose
  QUEUED box meets a blocking tile (wetland and the deep lake carry
  `water_tile`, which the cliff mask holds), or a plant, stromatolite or nest
  an earlier chunk placed, is destroyed, cascading into its neighbours' ends.
  Then the chunk's outer ring runs `updateConnections`, which tests a side
  only against a chunk that is already finished. "The cliffs at moved
  sliders (#606)" below has that rule and its grades.
- **Stone removes cliffs** (`ResourceEntity::postSetup`,
  `cliff_removal_probability` 1 for every base resource): a standing cliff
  whose LIVE oriented box reaches a stone's tile goes, when its chunk places
  the stone. Until #606 the port folded this into the `applyCliffs` test with
  the QUEUED box. In that model the live box left 1 cliff wrong, which was
  the model's fault: applied in chunk order it is exact.
- **Cliffs block entities.** Each chunk applies its cliffs before its
  entities, so a plant or stromatolite whose box meets a standing cliff's
  oriented box, on a shared layer, is not placed. The port blocks with the
  cliffs of the entity's own chunk and earlier ones in columns order (#589); all
  cliffs, or touching boxes too, scored the same, so this capture does not
  tell those apart.
- **Paint.** Solid `map_color` {144, 119, 87} over the tiles of its box's AABB where it
  stands (`StandingCliff::footprint`). Until #84's fix of 2026-12-25 it came
  from one fixed table, because the AABB moves with the cliff's position and
  that disagreed with the spec's picture of the same cliffs at 1,066 tiles.
  The spec's picture was the wrong one: see "The tiles a cliff covers".
- **The render's rings.** Entities and cliffs are placed over the window's
  chunks plus one ring, on the same corrected tiles: no extra ring of tiles
  or cells. A chunk past the ring counts as not generated, so a cliff on the
  ring's outer edge keeps its outward ends, 28 tiles or more from the window;
  a cliff paints and blocks at most 3.5 tiles from its cell. Sixteen
  256-pixel tiles stitch to the whole render byte for byte, at the defaults
  and at frequency 2 and size 2 on map seed 2026. (Until #606 cliff cells
  were placed one chunk further, for the old connection pass.)
- **ABI.** The Gleba block grew 56 -> 72 bytes (request 128) for the
  `gleba_cliff` frequency (+56) and size (+64), appended.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `gleba_cliff_fields_match_the_game` | 6 fields, 768 positions, f32 bits | 768 each |
| `gleba_cliffs_replay_the_real_surface` | three 128 windows: cliffs exact, then entities | (96, 717 of 718), (52, 562), (117, 503) |
| `gleba_cliff_replay_controls` | no tile half / no stone removal / cliffs do not block | see the test |
| `gleba_cliffs_whole_window` (ignored, about 40 s release) | the whole window | 2,484 of 2,484; 35,228 of 35,230 |
| `test/wasmGlebaEntityParity.spec.ts` | `cliffs` view, the 1024 window | 0 pixels |
| same | `all` view against the cliffs arm | 5 pixels, pinned by tile (one stingfrond) |
| same | cliffs control at size 0 | the terrain |
| same | a tiled `all` render with cliffs on | stitches to the whole, byte for byte |

**The controls over the whole window** (release):

| control | cliffs exact / ours / game | entities matched / ours / game |
| --- | --- | --- |
| the game's rules | 2,484 / 2,484 / 2,484 | 35,228 / 35,228 / 35,230 |
| no tile half | 2,430 / 2,573 / 2,484 | 35,207 / 35,208 / 35,230 |
| no stone removal | 2,480 / 2,492 / 2,484 | unchanged |
| cliffs do not block entities | 2,441 / 2,458 / 2,484 | 35,216 / 35,641 / 35,230 |
| no `updateConnections` | 2,479 / 2,484 / 2,484 | unchanged |
| `updateConnections` after every chunk (the old model) | **unchanged** | unchanged |
| no entity half | **unchanged** | unchanged |

The last two rows are why #606 shipped: at the default controls and this
seed, the old model and the game's agree on every cliff.

#### The cliffs at moved sliders (#606)

At `gleba_cliff` frequency 2 and size 2 the port placed 5,126 of the game's
5,140 window cliffs, with 11 of its own. **The sliders were not the cause.**
At map seed 2026 with every control at its default it already missed 7 of
2,862. Two rules of the per-chunk apply step were wrong, and a denser map
only meets them more often.

1. **`updateConnections` skips a side whose neighbour chunk is not finished.**
   Read from the 2.1.23 Linux binary: `Cliff::updateConnections` compares the
   neighbour chunk's status with 0x31 and goes to the next side when it is not
   above it (0x25a6c14), and `EntityMapGenerationTask::apply` writes 0x32 as
   its last step (0x198bffe). So a cliff keeps an end that points into a later
   chunk, and only the later chunk's cliffs are tested, against this one. Each
   chunk repairs its own copy of a shared edge, so two chunks can disagree
   about it, and then the order decides which cliff loses its end. The port
   ran the pass once after every chunk and trimmed both.
2. **`applyCliffs`' entity half.** A queued cliff whose box meets a plant,
   stromatolite or nest an earlier chunk placed is created and destroyed.
   Nauvis had this rule already. Gleba did not.

Cliffs exact / ours / game in the 1024 window, by position and orientation.
The last four captures were taken after the model was written, and it matched
each on the first run:

| capture | old model | now |
| --- | --- | --- |
| 123456, defaults | 2,484 / 2,484 / 2,484 | the same |
| 2026, defaults | 2,855 / 2,862 / 2,862 | 2,862 / 2,862 / 2,862 |
| 123456, frequency 2, size 2 | 5,126 / 5,137 / 5,140 | 5,140 / 5,140 / 5,140 |
| 123456, frequency 2 | 3,883 / 3,888 / 3,895 | 3,895 / 3,895 / 3,895 |
| 123456, size 2 | 3,289 / 3,289 / 3,289 | the same |
| 2026, frequency 2, size 2 | 5,758 / 5,785 / 5,783 | 5,783 / 5,783 / 5,783 |
| 777, frequency 0.5, size 1.5 | 2,420 / 2,420 / 2,420 | the same |

Each rule undone alone:

| control | 2026, defaults | 123456, frequency 2, size 2 |
| --- | --- | --- |
| `updateConnections` after every chunk | 2,860 / 2,860 / 2,862 | 5,126 / 5,135 / 5,140 |
| no `updateConnections` | 2,854 / 2,864 / 2,862 | 5,127 / 5,141 / 5,140 |
| no entity half | 2,857 / 2,864 / 2,862 | 5,140 / 5,142 / 5,140 |
| no self-destroy | **unchanged** | **unchanged** |
| rows order | **unchanged** | **unchanged** |

The last two rows are gaps in the grade. `Cliff::destroyEnd`'s self-destroy is
graded on Nauvis, and columns order on the entities and the tiles (#589).

`gleba_cliffs_match_with_the_sliders_moved` is the gate's test: four small
windows of `oracle-gleba-cliff-controls.json`
(`scripts/probes/gleba-cliff-controls`), with both rules undone as controls.
`gleba_cliff_arms_whole_window` (ignored) scores whole windows by hand. With
no capture named it scores the three natural arms of the tower fixture, which
are the first three rows of the table above. Until 2026-12-26 it stopped on
that file with "not an array" and scored nothing, because the two fixtures
write their `window` differently; `the_tower_fixture_reads_as_cliff_arms` now
checks the reading in the gate. The four whole windows of
`scripts/probes/gleba-cliff-controls`, captured again on 2.1.28, match too:
3,895, 3,289, 5,783 and 2,420.

Because entities can now remove cliffs, the `cliffs` view and the tower
finder place every entity. So does Vulcanus's at one tile per pixel (#22).

What it costs, one 256-pixel tile through the module in Node on hammond, High,
best of 5 runs interleaved with the old module:

| view | old | now |
| --- | ---: | ---: |
| `cliffs` | 694 ms | 824 ms |
| `towerScores` | 527 ms | 613 ms |
| `all` | 650 ms | 609 ms |
| `trees` | 580 ms | 548 ms |

`all` and `trees` got faster because no cliff cells are placed past the ring.

**What it costs** (the app's own preview, Gleba at seed 123456, `?dev=1`,
production build in headless Chrome 158 with no DevTools client, the
worker pool on hammond, median of 7 runs interleaved with `main` at
877f314):

| view | `main` | this slice | change |
| --- | ---: | ---: | ---: |
| `terrain` | 526 ms | 532 ms | none |
| `all` | 903 ms | 1,009 ms | +12% |

The ranges do not overlap (890 to 922 against 985 to 1,024).

**The module grew past its 512 KiB size alarm**: 548,788 bytes against
`main`'s 496,704. A stub-and-rebuild (the cliff pass replaced by an empty
list) gives 504,514, so the cliff pass, linked into the module for the first
time (`apply_cliff_connections` was test-only before), costs about 44 KB,
and stone, obstacles, paint and the ABI about 8 KB.

**What is not drawn yet:** the pentapod nests, which slice 6 adds.

### Gleba (#454), slice 6: the pentapod nests, against a real surface

The `enemies` view draws every `gleba-spawner` and `gleba-spawner-small` a
REAL Gleba surface places, and `all` draws them with everything else. Every
entity view places them, because a nest of one chunk blocks plants of the
next. Over the 1024 x 1024 window -512..511 at map seed 123456, with every
control at its default (the map a player gets), the engine places all 67 of
the game's nests (30 large, 37 small) at the game's position to the 1/256
tile and nothing else, all 2,484 cliffs as before, and 35,225 of the game's
35,227 other entities with no extras. The two misses are the plants stone's
tree-removal roll spared, as on the cliffs arm.

**The fixture** is `oracle-gleba-real-surface-nests.seed123456.json`
(`FMW_ARM=nests scripts/probes/gleba-entities`): every control at its
default, all 18 Gleba autoplaced entities listed with a 3-tile ring, and 15
fields at 1,280 positions (512 anywhere, then 256 each where
`enemy_base_probability` and the two nest probabilities are above 0).

**What a real surface does, and the port with it**
(`expressions::gleba_nests`, `placement::gleba`):

- **The fields.** `gleba_spawner` and `gleba_spawner_small` from
  `planet-gleba-map-gen.lua`, over `enemy_autoplace_base(0, 8)`. Gleba
  replaces `enemy_base_frequency` with a formula exactly twice Nauvis's
  (doubling is exact), so `enemy_base_probability` is the Nauvis
  `EnemyBaseField`, unchanged, with its frequency control doubled; the Nauvis
  code is not touched. It matched the game at 1,280 of 1,280 positions on the
  first run, as did `distance`, the three enemy-base scalars, both starting
  enemy cones, `gleba_fertile_spots_coastal` and the two masks.
- **The penalty is a batch, and the batch is the chunk.** At
  `distance_factor` 0 the source is `min(enemy_base_probability, 0.25)`, and
  `random_penalty` seeds once from the batch's first position and spends a
  draw only on a positive source. In the per-chunk generator the batch is the
  chunk's 1,024 tiles, row-major, at `(x + 8, y)`: the same layout Vulcanus's
  solid ore proved (#437), with the `x + seed` the Lua passes. The
  generator evaluates it once per chunk the first time a nest asks, for every
  tile, since a tile's draw depends on every later tile's source. At tier 1,
  where `calculate_tile_properties` batches some other way, the two nest
  probabilities are graded where the penalty cannot matter (source `<= 0`,
  or `>= 0.13`, where `min(0.02, ...)` saturates): 1,131 of 1,131, with 551
  and 649 of them above 0. The other 149 are left to the replay.
- **Two groups, last in the stream.** Orders `b[enemy]-c[spawner]-a[large]`
  and `-b[small]`, after stone. Stone draws one roll for every land tile even
  though its outcome needs no stream, so the nests start where those draws
  end. Both nests are off grid, with the same +-601/256 map-gen box, and
  stand only on wetland (`ground_tile, is_lower_object, is_object, object,
  player`).
- **The small nest occupies its COLLISION box.** The apply step tests a new
  entity's `map_generator_bounding_box` against the collision boxes of the
  entities already on the surface (`Surface::mapGeneratorWouldCollide`, then
  `Surface::collide`). The small nest declares a map-gen box (+-2.35) larger
  than its collision box (+-1.35), and once placed it holds only the smaller
  one. Measured: with the map-gen box, the small nest at (-289.1875, 19.5)
  takes the two copper stromatolites of the next chunk the game keeps beside
  it, and the cascade costs 5 nests and 2 entities over the window (62 of 67
  nests, 2 extras). The render paints that collision box too.
- **A control at size 0 drops its autoplacers; stone has none.**
  `prepareAutoplacers` drops an autoplacer whose own autoplace `control` is
  at size 0 (`docs/noise/entity-generation-NOTES.md`, section 1). Every
  plant carries `gleba_plants` and both nests `gleba_enemy_base`; stone and
  the stromatolites carry none (read at runtime, now pinned in
  `gleba_autoplacer_facts_match_the_game`). Measured on the whole window
  against scratch captures (`gleba_nests_at_a_size_0_control`, by hand, and
  the same on 2.1.28):

  | control at size 0 | its groups skipped | its groups run |
  | --- | --- | --- |
  | `gleba_plants` (`FMW_PLANTS_SIZE=0`) | **77 of 77 nests**, 5,193 of 5,193 others | 0 of 77 (99 placed) |
  | `gleba_stone` (`FMW_STONE_SIZE=0`) | 11 of 67 (60 placed) | **67 of 67**, 34,388 of 34,388 others |
  | `gleba_enemy_base` (the cliffs arm) | **no nest**, as in the game | 27 nests the game does not have |

  So `gleba_groups` skips the plant groups and the nest groups at size 0,
  and always runs stone's.
- **Paint.** A nest has no `map_color`; the game's own Gleba preview PNG
  draws every one (255, 25, 25), its `default_enemy_color` `{1, 0.1, 0.1}`
  with 25.5 truncated (the Nauvis overlay's 26 rounds it). Solid, last of
  all the passes, over the tiles of its collision box.
- **ABI.** The Gleba block grew 72 -> 88 bytes (request 144) for the
  `gleba_enemy_base` frequency (+72) and size (+80), appended. Gleba's views
  are now terrain, trees, cliffs, resources, enemies and all.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `gleba_nest_fields_match_the_game` | 11 fields at 1,280 positions; both nest probabilities where the penalty cannot matter | 1,280 each; 1,131 of 1,131 (149 not graded) |
| `gleba_nests_replay_the_real_surface` | three 128 windows: cliffs, nests, other entities | (0, 1, 183), (0, 6, 372), (58, 2, 1,017), all exact |
| `gleba_nest_replay_controls` | the small nest holding its map-gen box | others 181 of 183 in the first window |
| `gleba_nests_whole_window` (ignored, about 20 s release) | the whole window | cliffs 2,484 of 2,484; nests 67 of 67; others 35,225 of 35,227 |
| `gleba_size_0_controls_match_the_game` | one 64 window at `gleba_plants` size 0, then `gleba_stone` size 0 (2.1.28) | (3, 6, 26), (3, 7, 74), all exact; the other way round, 0 nests right in each |
| `gleba_nests_at_a_size_0_control` (ignored, by hand) | the size-0 table above; the enemy row with no capture named | |
| `test/wasmGlebaEntityParity.spec.ts` | `enemies` view, the 1024 window | 0 tiles; 1,456 nest pixels |
| same | `all` view against the nests arm | 5 tiles, the stingfrond (as the cliffs arm) |
| same | `trees` and `resources` views | trees 10 tiles (the stingfrond and the sunnycomb), resources 0 |
| same | enemy control at size 0 | the terrain |
| same | the two tiled-render tests, now with nests on | stitch byte for byte |

**Planted breaks, each run** (`cargo test -p fmw-noise --lib gleba_`):

| break | what went red |
| --- | --- |
| the penalty batch at `x + 0`, not `x + 8` | the replay: 1 of 6 nests in the second window (4 placed) |
| `random_penalty`'s own seed 0, not 1 | the replay: 1 of 6 in the second window |
| no penalty at all | the replay, and the penalty's unit test |
| the batch column-major | the replay: 2 of 6 in the second window (3 placed) |
| Gleba's frequency not doubled | the field test (`enemy_base_probability` 751 of 1,280), the replay and the control |
| the large nest without `distance > 350` | the probabilities (915 of 1,131), the replay, the control and a unit test |
| the starting-enemies term dropped | the probabilities (601 of 1,131), the replay |
| the small nest's group served first | the facts test (the sort), the replay and the control |
| the nests served before stone | the facts test, the replay and the control |
| the placed small nest holding its map-gen box | the replay: 5 of 6 and 1 of 2 nests, 181 of 183 others |
| placed nests blocking nothing | the replay (9 and 4 nests placed, a water-cane extra) and the control |
| the nest groups run at enemy size 0 | the slice 3, 4 and 5 replays (nests where those arms have none) |
| the plant groups run at plants size 0 | `gleba_size_0_controls_match_the_game`, alone |
| stone's group skipped at stone size 0 | `gleba_size_0_controls_match_the_game`, alone |
| the amplitude the f64 0.1, not f32(0.1) | **nothing** |
| the green mask `aux >= 0.375`, not `>` | **nothing** |

The last two rows are gaps in the GRADE, stated rather than hidden. (Both
size-0 rows were gaps too until 2026-12-26: only a hand-run test against a
scratch capture graded them. `scripts/probes/gleba-size-0-controls` has the
capture the gate reads now.) The amplitude differs by 1.5e-9 times a uniform draw, too little to move a roll
or the 0.02 cap in the gated windows; the f32 is kept because it is what the
op reads (`crate::random_penalty`). `aux` exactly 0.375 is an f32 no graded
tile holds.

**What it costs** (the app's own preview, Gleba at seed 123456, `?dev=1`,
production build in headless Chrome 158 with no DevTools client, the
worker pool on hammond, median of 7 runs interleaved with the branch point
d69e8bc):

| view | d69e8bc | this slice | change |
| --- | ---: | ---: | ---: |
| `terrain` | 524 ms | 527 ms | none |
| `all` | 1,011 ms | 1,082 ms | +7% |

The `all` runs spread 1,004 to 1,014 ms on the base, with one at 1,099, and
1,054 to 1,093 ms here. The cost is the penalty's batch: a chunk the nests
ask about evaluates `enemy_base_probability` at all 1,024 of its tiles,
because a tile's draw depends on every later tile's source.

**The module** is 554,919 bytes against 548,809 at the branch point
(+6,110): the nest fields, the chunk penalty and the ABI. `EnemyBaseField`
was already linked for Nauvis.

### Gleba agricultural towers (#581): where to build for the most fruit

The Map Tools tab has a tower finder for Gleba. It scores every tile of a
square around spawn as a spot for an agricultural tower, once for yumako and
once for jellynut, and lists the best spots. The scoring runs in the module
(`crates/fmw-noise/src/placement/gleba_towers.rs`); the search, the list and
the overlay are TypeScript (`src/noise/towers/findTowerSpots.ts`,
`src/components/TowerFinderPanel.vue`).

**The rules**, measured in the game for the issue (2.1.23, about 170 test
arenas, then 144 of 144 cells on the real default surface) and graded again
below:

- A tower works a 7 x 7 grid of 3 x 3-tile cells centred on its own cell, and
  never plants its own cell, so it has 48 cells. The grid anchors on the
  tower's centre tile `(tx, ty)`: cell `(i, j)` covers tiles
  `tx + 3i - 1 ..= tx + 3i + 1` and the same on y, for i and j in -3..=3.
  Every tile is a candidate spot.
- A cell plants a fruit only if all 9 of its tiles are that fruit's soil.
- A cell is blocked when something that collides with plants overlaps the
  square of half-width 0.95 tile (`growth_area_radius`, held as 243/256)
  around the cell's centre. Straight cliffs block by their box, and the 16
  corner orientations by the rotated rectangle (`cliffs::collision`). An
  entity blocks if it shares a collision layer with the plant
  (`blocks_cells`). Stone carries only `resource`, so it does not block, and
  wild plants do not either: the tower harvests them. Stromatolites and both
  nests would block, but they collide with `ground_tile`, which every land
  tile carries, so on an unedited surface they stand only on wetland or lake
  and cannot meet a cell of 9 soil tiles. That leaves the cliffs.
- A tower stands where its box (+-1.2, held as 307/256) covers 9 land tiles
  (its mask holds `water_tile`) and meets no cliff. Plants under it do not
  count; a player clears them.
- A tower keeps up with all 48 cells, so its fruit is its score times 50 per
  5 minutes.

**The view.** `VIEW_TOWER_SCORES` (13) is Gleba only. It is a data view, not
a picture: R is the yumako score (0 to 48), G the jellynut score, and B holds
bit 0 "a tower can stand here", bits 1 and 2 "a cell centred here plants
yumako / jellynut", and bits 3 and 4 "all 9 tiles of a cell centred here are
yumako / jellynut soil". A is 255. The score is 0 where a tower cannot stand.
The module refuses it off one tile per pixel or off a whole-tile origin
(status 4). It always reads the High reach (the window's chunks and one
ring, plus the correction margin), whatever the accuracy word says, because a
cliff from a neighbouring chunk can block a cell. It places the corrected
tiles, the cliffs and every entity, because entities remove cliffs (#606),
and scores only the tiles and the cliffs.

**The ABI change is that one view code.** No layout moved and
`ABI_VERSION` stays 3. `VIEW.towerScores` and `TOWER_BITS` in
`src/noise/wasm/request.ts` mirror the Rust, and
`test/fixtures/verify-wasm-request.py` knows the code.

**Which spots are listed.** Greedy, best score first, and no two listed
towers' 21 x 21 reaches overlap (their centres differ by 21 tiles or more on
some axis). Without a rule the list is one good patch many times over: every
tile beside the best spot scores almost as well. Overlapping towers also
compete for the same ground whether or not their cells line up, since a
plant in one tower's cell blocks the overlapping cell of the other. With no
overlap, the listed fruit adds up, and the panel can say "if you build them
all". Ties go to the spot nearer spawn, then lower y, then lower x. Only
towers whose whole reach was searched are listed, so the panel can draw each
listed tower's cells from the bits. The panel lists 20 per fruit.

**The search window.** A square around spawn, chunk aligned, radius 512 by
default (64 to 2,048 allowed). The default covers the preview's own
1024 x 1024 window, so every listed spot can be drawn on a preview centred on
spawn. The square is cut into chunk-aligned requests of at most 512 tiles a
side, at least one per worker. 

What a search costs (the app's own panel, Gleba, `?dev=1`, production
build in headless Chrome 158 with no DevTools client, 16 workers on hammond,
5 runs each after one warm-up search):

| radius | tiles searched | median | range |
| ---: | ---: | ---: | ---: |
| 256 | 512 x 512 | 519 ms | 515 to 537 ms |
| 512 (default) | 1,024 x 1,024 | 1,287 ms | 1,277 to 1,338 ms |
| 1,024 | 2,048 x 2,048 | 3,604 ms | 3,533 to 3,720 ms |
| 2,048 | 4,096 x 4,096 | 10,496 ms | 10,302 to 10,591 ms |

Each doubling of the radius is 4x the tiles and 2.5 to 2.9x the time. A
likely reason, not timed on its own: a small search splits into small
requests, and each request also reads a ring of chunks around itself, so a
small search pays more ring per tile. The default stays at 512: it covers
the preview, and 1.3 s is close to the 1.1 s a Gleba `all` preview took in
slice 6 above. 2,048 is the ceiling, because 10 s is already a long wait for
a list. Node alone, one thread, took about 5.2 s at 512.

**The module** is 662,473 bytes against 648,605 at the branch point
(+13,868): the tower rules and the view.

#### Graded against real towers

`scripts/probes/gleba-towers` builds real towers on real surfaces
(`test/fixtures/oracle-gleba-towers.json`, 2.1.23), runs them for 30,000
ticks fed with their own fruit's seed, and records which cells each planted.
The tool picked the towers before the game ran: its five best listed spots
per fruit, two low ones, three standing spots that score 0 although whole
soil squares sit in reach off the cell grid, and three spots it says cannot
stand. The four arms:

| arm | map seed | controls | towers | cells planted |
| --- | ---: | --- | ---: | ---: |
| `default` | 123456 | defaults | 26 | 322 |
| `seed2` | 2026 | defaults | 26 | 269 |
| `cliffs` | 123456 | `gleba_cliff` frequency 2, size 2 | 26 | 322 |
| `placed` | 123456 | defaults, plus 78 cliffs placed by the probe | 13 | 180 |

**No natural cliff blocks a soil cell on these maps**, not even with the cliff
control doubled (the whole-window measurement below), so the natural arms
cannot grade blocking at all. The `placed` arm puts six cliffs at random
orientations up to 3.5 tiles from random planting cells of 13 strong spots;
78 of their cells are left unplanted.

Results, every count exact:

- **The rules on the game's own ground** (`fixtures::gleba_towers`, the
  gate): soil and cliffs read from the game, every cell of every tower. 1,248
  of 1,248 cells agree in each natural arm and 624 of 624 in `placed`,
  including all 78 blocked ones.
- **The module's surface** (`test/wasmGlebaTowerParity.spec.ts`, the gate,
  through `engine.wasm`): 1,248 of 1,248 cells per natural arm; every
  standing tower's score equals the cells it planted (20 per arm); all 26
  towers stand or not as `can_place_entity` says; the all-soil flag matches
  the game's soil at all 2,088,968 cell centres of each window (both
  fruits); and 2,048 of 2,048 sampled tiles stand as the game says in each.
- **The whole window** (`gleba_towers_whole_window`, by hand, about 20 s in
  release): the module's cell flags equal the rules on the game's ground at
  every cell centre in all three natural arms (yumako 2,661, 2,176 and 2,661
  all-soil cells; jellynut 1,733, 1,282 and 1,733), and no cliff blocks any
  of them.

**One tile used to miss.** At (-35, 64) in the `cliffs` arm the game has a
south-to-north cliff at (-34, 62.5) whose box reaches a tower there, and the
module placed a none-to-north. #606 fixed that in the cliffs.

**Planted breaks.** Each break went into `gleba_towers.rs`, the module was
rebuilt, and every gate run:

| break | rust unit | rust fixture | wasm tests | TS spec |
| --- | --- | --- | --- | --- |
| soil checked at the centre tile only | red | red | red | red |
| circle of radius 0.95 instead of the square | red | red | green | green |
| corner cliff tested by its axis-aligned box | red | red | green | red |
| own cell counted | red | green | red | red |
| cell grid anchored one tile off | red | green | red | red |
| stone blocks cells | green | green | green | green |
| wild plants block cells | green | green | red | red |

"rust unit" is `placement::gleba_towers`, "rust fixture" is
`fixtures::gleba_towers`, "wasm tests" are the two tower tests in
`fmw-wasm`, and "TS spec" is `test/wasmGlebaTowerParity.spec.ts`. The circle
and box breaks only show where a cliff meets a cell, so only the `placed`
arm and the unit tests see them; the natural arms have no such cliff. The
fixture grades each cell against the game, not the score, so it cannot see
the own-cell or anchor breaks, and the score gates do.

**Stone needed its own capture (#607).** That row was green everywhere
because stone never sits within reach of a 3 x 3 soil cell on these maps, and
because `tower_grid` took no stone, so no test could hand it any. Now
`tower_grid` takes every entity the surface placed and `blocks_cells` decides
which ones count, and `scripts/probes/gleba-tower-stone` puts stone by script
in the planting cells of 12 real towers (2.1.28, and the same on 2.1.23). The
game planted 100 of 100 cells with stone in or beside them, 25 of 25 left
alone, and 0 of 75 holding a chest, a stromatolite or a small nest.
`fixtures::gleba_towers::stone_in_a_planting_cell_does_not_block_it` grades
the finder's cells against that, and making stone block turns it red.
The other gates still cannot see that break.

### Vulcanus build areas (#304, #666): the largest clear rectangles

The Map Tools tab has a build area finder for Vulcanus. The search is in
`src/noise/buildAreas/`, the panel in `src/components/BuildAreaFinderPanel.vue`.
It reads one data view of the module.

- **Safe ground** is a chunk whose top-left corner has the game's
  `demolisher_starting_area` above zero, worked out in `demolisherStart.ts` and
  graded on five real maps. No chunk it calls safe has a demolisher.
- **Areas are cut at the safe border**, so an area is wholly in one list. The
  cost is that a rectangle lying across the border is listed as two parts.

**The view.** `VIEW_BUILD_TILES` (14) is Vulcanus only and not a picture. R holds
bit 0 "lava", bit 1 "a cliff's box reaches into this tile" and bit 2 "a crater
ring segment's box does". A tile can have more than one. A is 255. Like
`towerScores`, the module refuses it off one tile per pixel or off a whole-tile
origin (status 4), and it always reads the High reach, whatever the accuracy word
says. The cliffs and rings are the ones left after every chunk is applied, so the
ones an ore patch removes are gone. It is one more view code: no layout moved and
`ABI_VERSION` stays 3. `BUILD_BITS` in `src/noise/wasm/request.ts` mirrors it. The
module is 719,636 bytes against 714,549 before (+5,087).

**Which tiles a box blocks**: every tile whose inside the turned box reaches
(`collision::tiles_reached`). A building's box never leaves its own tiles, so a
building on unmarked tiles always fits, whatever its size. The rule is a little
strict: a belt's box stops 0.1 short of its tile's edge, so the game still takes
one where a cliff reaches in by less than that. Up to #666 the finder read the
`cliffs` picture by colour. That missed crater rings, which no view paints. It
also took each cliff's painted block, the bounds of its turned box, for the
cliff: lava under the block read as cliff, and a cliff could still block a tile
at the block's edge.

**Graded against the game** at 2.1.28 with `scripts/probes/vulcanus-build-tiles`,
which asks `can_place_entity` for a wall and a belt on every tile of three real
maps (seeds 123456, 777001, 1000003, tiles -1024 to 1023) after removing
everything but the cliffs. The listed areas, 60 of each kind:

| | tiles listed | blocked, before | tiles listed | blocked, now |
| --- | ---: | ---: | ---: | ---: |
| cliffs in the way | 726,067 | 611 (604 crater ring, 7 cliff edge) | 722,397 | 0 |
| cliffs removed | 3,450,032 | 1 (lava) | 3,450,000 | 0 |

Over the whole squares, 12.6 million tiles:

- Lava is right on every tile.
- Of the 901,651 tiles a cliff or ring stops a belt on, the view misses 69. All
  69 are demolishers: one crushes a cliff as its chunk is generated, and the cliff
  next to it turns. On the same maps with no demolishers it misses 0. So a listed
  area could still hold a tile or two of this kind. None of the 60 did.
- It marks 6,104 tiles where a belt fits, 4,945 of them with no demolishers. Those
  4,945 are the strict rule above, and the rest are crushed cliffs.

`test/wasmVulcanusBuildTiles.spec.ts` keeps a 384 x 384 window of each map, the
one with the most crater ring tiles.

**Cliff explosives remove crater rings**, so "Cliffs removed" clears both. In the
game data `crater-cliff` is a `cliff` prototype with `cliff_explosive =
"cliff-explosives"`, the same as `cliff-vulcanus` (`scaled_cliff` in
`base/prototypes/entity/entity-util.lua`). In the game, one projectile thrown at a
segment destroyed it, and a segment left alone stood
(`scripts/probes/vulcanus-build-tiles/explosives.py`).

### Nauvis: the terrain graded against a real surface (2026-11-26)

Nauvis follows Gleba: at one tile per pixel on a whole-tile origin the render
is the raw argmax plus tile correction, and it matches `get_tile` on a real
surface. At any other zoom it is still the raw argmax at a point, as the game's
preview draws it. The wiring is `tiles/nauvis_correction.rs` and a short branch in
`render_nauvis`; the layers come from the game (`NauvisTile::layer`).

**The fixtures** come from `scripts/probes/gleba-real-surface`, which now takes
`FMW_PLANET`, `FMW_X0`, `FMW_Y0` and `FMW_SIDE`. Nauvis needs a FRESH surface
with the `nauvis` surface's settings and seed 123456: the game's own `nauvis`
surface generates its spawn chunks before `on_init`, so the disabled controls
never reach them. Two 256 x 256 windows, each from one radius request:

| window | raw argmax vs real (by name = by colour) | corrected | corrected, every pair allowed |
| --- | ---: | ---: | ---: |
| spawn, -128..127 | 89 | **0** | 0 |
| coast, x 384..639, y -320..-65 | 326 | **0** | 73 |
| whole preview, -512..511 (scratch capture, not committed) | 2,810 | **0** | 59 |

- **`allowed_neighbors` is part of the port now.** `deepwater` allows only
  `water`, and the game makes the table symmetric, so no land tile may touch it.
  Correction fails a tile beside a forbidden neighbour at once and replaces it
  with the first step of a path between the two, which is `water`
  (`tiles::correction::Neighbours`; the reading is in
  `docs/noise/tile-correction-NOTES.md`). The spawn window never puts deepwater
  beside land in its raw tiles, so the coast window was chosen to have it, 90
  times.
- **No ties.** Gleba's argmax ties go to the name that sorts first. No position
  of the spawn window and its margin has two Nauvis tiles sharing the top score,
  nor any of five wider windows checked by hand (a 1024 and four 512 windows,
  out to 8,000 tiles), so registration order and name order pick the same tile
  and Nauvis cannot say which rule the game uses. `TILE_ORDER` stays.
- **The margin.** One chunk, as Gleba. The spawn window is exact even with none;
  the 1024 window is 8 tiles off with none, 0 with one or two. 128-pixel worker
  tiles stitch to the whole render byte for byte.
- **Not covered by these windows:** the second pass's shared queue (skipping
  the second pass changes no Nauvis tile here; Gleba's tests catch it), and
  overlays: resources, rocks and enemies still test the RAW tile for their
  water gate (`tile_allowed`), and the tree overlay reads the painted pixel,
  which is now the corrected one at one tile per pixel. The rock pass's
  pre-roll water test reads the corrected tile too, at the rock's own
  position (#566, below).

**Tier 1** is `crates/fmw-noise/src/fixtures/nauvis_real_surface.rs` (by tile
name; the raw, spawn and coast tests are in `POISONED_TESTS`). **Tier 3** is the
real-surface block in `test/wasmNauvisRenderParity.spec.ts`. The preview PNG is
now a reference: the 1024 count moved 0 -> 2,810, exactly the tiles where the
scratch real surface differs from the PNG, and in the spawn window the PNG
differs from the render at the same 89 pixels where it differs from the real
surface. No tier-2 fold moved (they grade fields per position, not the render),
and no frozen `nauvis:render` row moved, because none of them is at one tile
per pixel on a whole-tile origin.

**Planted breaks:** correcting chunks in rows order (spawn 0 -> 2); sand-1's
layer 152 -> 176 (spawn 0 -> 21, and the layer test red); replacing with the
offending tile instead of the replacement (coast 0 -> 8,907); dropping the
forbidden-neighbour check (coast 0 -> 73); poison (all three red).

**Through `correct_window`.** The Nauvis render uses Aquilo's lazy
`correct_window` (raw tiles read only when the pass first needs them, and no
walk from a seed inside a 3 x 3 block of one id) with the deepwater rule passed
in. That changes no tile: the eager pass over a fully filled world gives the
same tiles on both committed windows (asserted) and on the 1024 scratch
surface (measured), and `lazy_and_eager_reads_agree` and
`skipping_uniform_seeds_changes_nothing` now also run with a neighbour rule
(id 1 may touch only id 2) active.

**What it costs.** WASM under Node on hammond with other sessions running,
median of 5 interleaved rounds (each round runs every case on all three
modules in turn):

| render | raw argmax (915d3af) | first wiring, eager (7a38504) | now, lazy |
| --- | ---: | ---: | ---: |
| `all` 1024 x 1024, the app's default view, as 64 worker tiles of 128 summed on one thread | 5,974 ms | 14,237 ms (2.38x) | 9,290 ms (1.56x) |
| terrain, the same 64 worker tiles | 2,445 ms | 10,727 ms (4.39x) | 5,825 ms (2.38x) |
| terrain 256 x 256 at 1 tile per pixel | 154 ms | 394 ms | 254 ms |

Other zooms are not corrected, so they cost what they did. What is left is the
raw tiles of the margin chunks, which correction must read in full: a
128-pixel worker tile corrects 6 x 6 chunks to paint 4 x 4, and the worker
tiles redo each other's margins. Nauvis has less to gain from the uniform skip
than Aquilo's open ocean (the land is a patchwork of 19 tiles), and Aquilo's
third change, keeping the fields for the entity pass, does not transfer: the
Nauvis overlays' water gates evaluate tiles on the point kernel
(`nauvis_tile_at`), not the chunk grid, so they cannot reuse the corrected
pass's raw tiles without changing their output. Sharing raw chunks between
worker tiles would be the next lever.

### Nauvis rocks at worker-tile seams (#566)

The rock pass tests a rock's tile for water before it rolls. It sweeps one
pixel past the worker tile, because a rock there still owes the tile part of
its 3 x 3 mark. The test used to read the painted buffer at
`(py * width + px)`, the way `renderRocks.ts` did, and for `px = -1` that is
the last pixel of the previous row: the far edge of the same tile. So a seam
rock depended on the tile width. On the 1024 `rocks` view, 128-pixel tiles
matched the whole render on 12 of 12 seeds and 256-pixel tiles missed a 3-pixel
rock column on 4 (seeds 123456, 7, 8 and 11).

**The fix reads the terrain at the rock's own world position.** The render
keeps its Nauvis tiles in a grid that covers the sweep halo as well as the
window (`NauvisTerrainGrid` in `crates/fmw-wasm/src/render.rs`), and the
pre-roll test reads that grid. At one tile per pixel the halo tiles come out of
the margin chunks the window's own correction has already corrected
(`nauvis_corrected_tiles_reading_out`), so they cost nothing.

Four ways were built and compared on the 1024 app window, 12 seeds, at 128 and
256 pixel tiles:

| fix | tiled = whole | whole render vs before | cost, `all` at 256 px |
| --- | --- | --- | ---: |
| correct a window widened by the halo | 12 of 12 | same | +16% (`rocks` +27%) |
| read the halo from the margin (shipped) | 12 of 12 | same | about 0 |
| a point outside the tile is not water | 12 of 12 | same | 0 |
| drop the pre-roll test (`tile_allowed` alone) | 12 of 12 | 3 px off at water level 20 | 0 |

- **Why not the widened window.** It is the same answer, and it pulls in a
  whole extra ring of chunks, which spends most of what 256-pixel tiles save.
- **Why not "outside is not water".** It is right only while the whole render's
  answer for that tile is "not water" or `tile_allowed` refuses the rock
  anyway. Nothing makes that so; it happened to hold on 12 seeds.
- **Why not drop the test.** The test is live. At water level 20, seed 123456,
  it refuses a rock at (797..799, 51) on a tile that correction made water,
  which `tile_allowed` (the raw point kernel) cannot see. A real surface places
  entities after correction, so the refusal is the faithful one.
- **How exact the margin read is.** Not by proof, any more than the window's
  own tiles are: both rest on the margin being wide enough. Over the 1024 app
  window at 12 seeds and at water levels 0, 20 and -15, every halo tile matched
  the whole window's tile, at both tile sizes. Without a margin the same reads
  were 14 to 44 tiles off per render.
  `halo_tiles_read_from_the_margin_match_a_window_that_holds_them` keeps a
  coast-window case, with a raw-argmax control that misses 5 halo tiles.

`test/tiledEqualityAppGeometry.spec.ts` renders the app's own geometry (1024
square, one tile per pixel, the spawn at the centre, the `rocks` view) at 128
and 256 pixel tiles on seeds 123456 and 7. Before the fix it failed at 256 on
both, at (255, 417..419) and (512, 1015..1017); after, both pass.

The `all` view also changed in one way the gate cannot see at these seeds: the
pre-roll test used to read the painted buffer AFTER crude oil, whose mark may
spill onto water, so an oil pixel over water read as land. It now reads the
terrain. On seeds 123456, 7, 8 and 11 the `all` whole render did not move.

Since #16 (next section) the rocks at one tile per pixel come from the
real-surface stream instead, so this pass and its halo grid now serve only
the other zooms. `tiledEqualityAppGeometry.spec.ts` still renders the `rocks`
view at the app's geometry, so it now grades the new path's seams.

### Nauvis rocks and trees against a real surface (#16, slice 1)

At one tile per pixel on a whole-tile origin, the `trees`, `rocks` and `all`
views draw every rock and tree a REAL Nauvis surface places, through
the game's per-chunk generator and the apply step
(`placement/nauvis.rs`). Over the 1024 x 1024 window -512..511 at map seed
123456, with the resources, enemies and cliffs off, the engine places all
33,481 of the game's fish, rocks and trees (549 fish, 816 rocks, 32,116 trees)
at the game's position, to the 1/256 tile, and nothing else. Before, the
`trees` view blended a tree DENSITY over every pixel and the `rocks` view
rolled a salted placement per overlay, neither at any entity's position. At
other zooms both still do.

**The stream, read from the game** (`oracle-nauvis-real-surface-trees`, the
autoplacers as the prototypes report them at runtime), sorted by (autoplace
`order`, name):

| order | prototypes | what the chunk's stream spends |
| --- | --- | --- |
| `""` | fish | one draw per water tile (probability 0.01, on grid, no jitter) |
| `a[doodad]-a[rock]-a[huge]` | huge-rock | one draw per land tile, two per success |
| `a[doodad]-a[rock]-b[big]` | big-rock, big-sand-rock (ONE group) | the same |
| `a[tree]-b[forest]-...` | 15 forest trees, one group each | the same, each |
| `a[tree]-d[dead]-...` | 5 dead and dry trees, one group each | the same, each |
| `b` | coal, copper-ore, iron-ore, stone (one group) | one draw per land tile, no jitter |
| `b[enemy]-a[spawner]` | biter-spawner, spitter-spawner (one group) | slice 2, below |
| `b[enemy]-b[worm]` | the four worms (one group) | slice 2, below |
| `c` | crude-oil, uranium-ore (one group) | slice 3, below |

Everything this slice places comes before the resources, so nothing a later
group draws can move it. That is why it is the first slice: the spawners need
every tree's successes counted exactly, because each success spends two
jitter draws.

**What a real surface does, and the port with it:**

- **The fields.** The fifteen forest species were already per-step f32 at
  tier 1. The five dead and dry trees are new (`trees/entities.rs`):
  `tree_dead_desert` and the three that read it or the species through a
  `max`, times `clamp(1 - tree_small_noise, 0, 2)`. `tree_dead_desert` has
  two locals whose distance and size terms are PARENTHESISED in the Lua,
  unlike the species', so they sum first. Everything takes an `At`, so the
  generator reads the chunk grid. All 29 fields (temperature, moisture, aux,
  `tree_small_noise`, the cutout, `rock_density`, three rocks, twenty trees)
  match `calculate_tile_properties` at 1,873 of 1,873 positions on the first
  run.
- **Fish spend draws and nothing else.** `ground_tile` with
  `colliding_with_tiles_only`, so a candidate only on water, colliding with no
  entity. They are not on grid: a fish stands at the tile's own corner
  (`Positioning::Grid`, new in `placement/generate.rs`), measured at 549 of
  549, and the corner one tile on is 21 wrong in one window. Fish are
  `not-on-map`, so nothing paints them.
- **Masks.** Rocks and trees share the default tree mask, so every Nauvis
  land tile (`ground_tile` alone) is a candidate, both waters block, and every
  rock and tree collides with every other. No mask flag is set.
- **Apply.** Each chunk's queue in queue order, a new entity's map-gen box
  against the placed ones' collision boxes, touching included. A forest
  tree's map-gen box (+-0.8) is twice its collision box. **Chunks apply in
  COLUMNS order**, x outer and y inner: rows order misplaces 6 of the 33,481,
  every one beside a chunk corner (`docs/noise/entity-generation-NOTES.md`).
  Aquilo and Gleba apply in columns order too since #590.
- **The generator skips noise that cannot place.** A tree at or below 0 never
  places and is alone in its group, so `placement_at` reads 0 for a species
  whose `cap`, cutout or `cheap + max_noise` is already at or below 0, and
  skips everything where the cutout is. Placement is the same as the exact
  path's on the densest window, and every positive value is bit-identical
  (`nauvis_tree_placement_agrees_with_the_exact_path`).
- **A size-0 control drops its own groups**: `trees` drops the twenty,
  `rocks` the two rock groups. Fish has no control and always runs.
- **The render** (`NauvisRealSurface` in `crates/fmw-wasm/src/render.rs`)
  corrects the window's chunks plus one ring (`NAUVIS_ENTITY_RING_CHUNKS`)
  with the usual margin, reads the window's terrain out of that, generates
  and applies every chunk of the area, and paints each entity over the tiles
  `floor(left)` to `ceil(right) - 1` of its collision box: a tree blends
  toward the chart's default tree colour (48, 99, 48) at 102/256, once per
  tree, as Gleba's ten trees do; a rock paints its `map_color` (129, 105, 78)
  solid. `all` keeps its order: cliffs, trees, resources, rocks, enemies.
- **ABI.** Unchanged. The views and levers were already there.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `nauvis_tree_and_rock_fields_match_the_game` | 29 fields, 1,873 positions, f32 bits | 1,873 each; positives per probability frozen |
| `nauvis_autoplacer_facts_match_the_game` | the whole stream's sort, boxes, layers, flags, controls, tile layers | |
| `nauvis_trees_replay_the_real_surface` | three 128 windows, by position | 1,134, 182 and 1,096 of the same |
| `nauvis_tree_replay_controls` | one rule changed each, in a window where it shows | see below |
| `nauvis_tree_placement_agrees_with_the_exact_path` | the early-out against the exact path | the same set; 16,208 positive values bit-identical |
| `nauvis_trees_whole_window` (ignored, about 5 s release) | the whole window | 33,481 of 33,481 |
| `test/wasmNauvisEntityParity.spec.ts` | `trees`, `rocks`, `all` against the trees arm, through the module | 0 of 1,048,576 each |
| same | against the default map | trees 3,040 pixels (3,034 since slice 2), rocks 78 |
| same | trees or rocks control at size 0 | the terrain |
| same | `trees` at 128-pixel and `rocks` at 256-pixel tiles | stitch byte for byte |

The controls, (matched, ours, game): rows order (1,131, 1,134, 1,134);
strict overlap (1,134, 1,135, 1,134); a placed entity holding its map-gen box
(155, 160, 182); the preview's rule (182, 252, 182); raw tiles (1,059, 1,098,
1,096); no fish group (751, 1,078, 1,096); no chunk ring (176, 176, 182).

**Planted breaks, each run:**

| break | what went red |
| --- | --- |
| fish at the corner one tile on | the replay (1,076 of 1,097 in the third window) |
| big-rock and big-sand-rock as two groups | the facts test; the replay (15 of 1,141, 25 of 174, 44 of 1,115) |
| the dead trees served before the forest | the facts test; the replay (14 of 1,104, 25 of 182, 44 of 988) |
| a new entity tested with its collision box | the replay (1,081 of 1,461, 182 of 198, 1,040 of 1,377) |
| `tree_dead_grey_trunk` without its outer `max` | the field (1,346 of 1,873); the replay (1,099 of 1,108, 164 of 167, 1,064 of 1,074) |
| `desert_noise` at input scale 1/30, not 1/50 | dead-tree-desert and dead-grey-trunk 1,845 of 1,873 |
| rows order in the module | `trees` 14 px, `rocks` 18, `all` 32, default trees 3,054 |
| no chunk ring in the module | `trees` 299 px, `rocks` 27, `all` 321, and neither tiling stitches |
| the preview's rule (no apply) in the module | `trees` 54,129 px, `rocks` 1,523, `all` 54,422 |
| poison | the field test (temperature 1,685 of 1,809 and down, before the dry pool was added) and the replay (0 of 1,134) |
| the dead trees' tail NOT parenthesised | **only the field test**: dead-tree-desert 1,862 and dead-grey-trunk 1,863 of 1,873; the replay and the whole window stay exact |
| the point kernel at the integer corner instead of the chunk grid | **nothing**: the replay and the whole window stay exact |

The last two rows are gaps in the GRADE, stated rather than hidden. The tail's
order moves values by an ULP that no roll in the window falls between; tier 1
holds it. The two kernels place the same entities here, as on Gleba; the grid
stays because it is what map generation reads (#451). The `desert` local's
noise was graded by nothing at first: no position of the first 131,072-point
pool has a moisture low enough for it to win, so the fixture adds 64 from a
second pool within 4,000 tiles, which is what grades it now. A size-0 control
is pinned only by the facts test; no capture has trees or rocks at size 0.

**Against the map a player gets** (the default arm, every control on), the
same output matches 32,555 of the game's 32,635 fish, rocks and trees, with
926 the game lacks and 80 it has that we lack. By position, of the 926: 621
within 3.5 tiles of a cliff, 289 on an ore tile, 2 both, and 14 a few tiles
from a cliff, ore, oil well or spawner, where a blocked or removed entity
changed what came after it. So the rest is three later steps: the cliffs,
which a real surface applies before each chunk's entities; the ores'
`ResourceEntity::postSetup`, which removes trees under an ore within 1,024
tiles of spawn (as Gleba's stone does); and spawners and worms of an earlier
chunk blocking a later chunk's trees. Rocks: 807 of 809, 9 extra. The rock
count over the window moves 841 -> 816 (real 809, preview 1,281).

**What it costs** (the app's own preview, Nauvis at seed 123456, `?dev=1`,
the panel's elapsed-ms readout after a warm-up render; the same production
build with `main`'s engine at 5786070 swapped in for the main arm (no other
file under `src/` differs), served statically, in headless Chrome 158 with
NO DevTools client and the app's worker pool on hammond; median of 7 runs
interleaved):

| view | `main` | this slice | change |
| --- | ---: | ---: | ---: |
| `terrain` | 456 ms | 460 ms | none |
| `trees` | 602 ms | 981 ms | +63% |
| `rocks` | 553 ms | 1,007 ms | +82% |
| `all` | 914 ms | 1,220 ms | +33% |

The ranges do not overlap (`all`: 899 to 941 against 1,183 to 1,267). Every
entity view generates every rock and tree, because a tree of one chunk can
block a rock of the next. Two costs: the 20 tree and 3 rock fields at every
land tile of the window and its ring, and the ring's tile correction (the
corrected area is the window plus a ring, plus the margin).

**Measured and not taken: reading the ring's tiles out of the window's own
correction** (`nauvis_corrected_tiles_reading_out`, as the #566 halo does),
which corrects one ring of chunks fewer. In a second run of 5 (a busier
machine: `main` 960, this slice 1,340) it took `all` to 1,154 ms and `trees`
from 1,088 to 850, but it put one tree pixel wrong on the trees arm's whole
1024 window, where the ring sits outside the window with only one raw ring
past it. The tiles still stitched.

**The module** is 579,116 bytes against `main`'s 560,416 (+18,700): the
dead-tree expressions, the generator inputs and the paint.

**The fields reuse the tile pass's climate (2026-11-28).** Tile correction
resolves every land tile through `moisture_nauvis` and `aux_nauvis`, and the
rock fields read both at the same tiles, the tree fields the moisture. So the
render keeps them (`KeptClimate` in `tiles::nauvis_correction`, capped at 324
chunks like Gleba's `KeptInputs` and Aquilo's `KeptFields`), and the generator
reads them instead of evaluating them again. Water has none (the early-out
reads neither), and the fields evaluate their own there and above the cap.
Every frozen count, digest and pixel is unchanged in both modes;
`the_kept_climate_is_the_one_the_entity_fields_read` holds it bit for bit over
the coast window (54,488 land tiles), and goes red with the two values
swapped. What it saved, same bench as above, median of 7, interleaved:

| view | High before | High after | Fast before | Fast after |
| --- | ---: | ---: | ---: | ---: |
| `trees` | 985 ms | 878 ms | 531 ms | 462 ms |
| `rocks` | 986 ms | 868 ms | 524 ms | 460 ms |
| `all` | 1,213 ms | 1,082 ms | 747 ms | 665 ms |

About 11 to 13% at either setting. Temperature is the trees' other climate
input; the tile pass does not read it, so it is not kept.

### Nauvis spawners and worms against a real surface (#16, slice 2)

At one tile per pixel on a whole-tile origin, the `enemies` and `all` views
draw every spawner and worm a REAL Nauvis surface places, and every entity
view places them, because a spawner of one chunk can block a tree of the
next. Over the 1024 x 1024 window -512..511 at map seed 123456, with the
cliffs and resources off, the engine places all 91 of the game's spawners
and worms (19 biter, 27 spitter, 45 small worms) at the game's position to
the 1/256 tile, and all 33,481 fish, rocks and trees, and nothing else:
33,572 of 33,572. Before, the `enemies` view rolled a salted placement per
pixel against `enemy_base_probability` and painted 3-pixel marks, at no
entity's position. At other zooms it still does.

**The fixture** is `oracle-nauvis-real-surface-enemies.seed123456.json`
(`FMW_ARM=enemies scripts/probes/nauvis-real-surface-entities`): the trees
arm with `enemy-base` back at its default, so cliffs and the six resources
off. It also holds 8 fields at 1,088 positions for tier 1 (`distance`,
`enemy_base_probability` and the six probabilities), with quotas past 600,
1,700 and 2,700 tiles where each worm's distance term turns on.

**What a real surface does, and the port with it**
(`enemies::autoplace`, `placement::nauvis`):

- **Six penalty batches.** Each prototype reads its own
  `enemy_autoplace_base(distance_factor, seed)`: the spawners (0, 6) and
  (0, 7), the small, medium, big and behemoth worms (0, 2), (2, 3), (5, 4)
  and (8, 5). Each `random_penalty` batch is the chunk's 1,024 tiles,
  row-major, at `(x + seed, y)`, op seed 1, amplitude f32(0.1): Gleba's nest
  layout with each prototype's own `seed`, so six streams. The source is
  `min(enemy_base_probability * max(0, 1 + 0.002 * df * (-312 * df -
  starting_area_radius + distance)), 0.25 + df * 0.05)`, every step f32.
  The Nauvis `EnemyBaseField` is unchanged. It matched at 1,088 of 1,088
  positions on the first run, as did `distance`.
- **Only a positive value can place, and only a positive source draws.** So
  `ChunkEnemies` evaluates the field only where the spot field alone does not
  already hold it below 0 (spot field under -10; the blob term stays far
  inside 10), and reports -1 elsewhere. Dropping the shortcut changes no
  test.
- **The resource group spends its rolls even with every resource at size
  0.** Read at runtime, the four ores' autoplace names no `control`, so a
  size-0 resource control does not drop the group; it only makes each ore's
  probability `(size > 0) * ...` zero. Every land tile still wins with a
  finite value and draws one roll, and a resource draws nothing on success.
  So the spawners and worms read the stream after one roll per land tile,
  on every map. Measured: the enemies arm's 91 spawners and worms stand at
  the default map's own positions; with the resource group dropped, 1 of 14
  in the first window lands right. The port spent those rolls with a
  stand-in group, `ORE_DRAWS`, probability 0 on land, until slice 3 put the
  real ores there.
- **Two groups, after the ores.** `b[enemy]-a[spawner]` (biter, spitter) and
  `b[enemy]-b[worm]` (behemoth, big, medium, small: sorted by name). Every
  richness is 1, so a full tie goes to the first listed.
- **A spawner stands at its tile's centre.** Not `placeable-off-grid`, and its
  collision box (+-2.2) is 5 tiles wide, an odd number, so `buildPosition`
  snaps it to the centre (`Positioning::GridCentre`, no draws). The fish's
  box is 2 tiles wide and snaps to the corner. The facts test pins the rule
  for every grid prototype. The worms are off grid and jitter like trees.
- **Apply.** A new entity's map-gen box against the placed entities'
  collision boxes, touching included, as before. Spawners and worms share
  the rocks' and trees' layers, so a tree of the same chunk blocks a
  spawner, a spawner blocks the worms after it, and a spawner of a chunk
  applied earlier blocks a later chunk's tree. That last one happens once in
  the window: a spitter at (95.5, 372.5) blocks a tree-09 at (98.375,
  370.1875) of the next chunk, and a dead-dry-hairy-tree stands there
  instead, in the game as in the port. Each placed spawner and worm occupies
  its collision box, a tile smaller than its map-gen box on every side.
- **A size-0 enemy control drops both groups.** Their autoplace names
  `enemy-base`.
- **Paint.** Solid over the tiles of the collision box, last of all the
  passes, in the old overlay's (255, 26, 26), so Nauvis keeps one enemy
  colour at every zoom. Gleba's nests paint (255, 25, 25), measured from the
  game's own preview: the same `{1, 0.1, 0.1}`, truncated there and rounded
  here.
- **ABI.** Unchanged.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `nauvis_enemy_fields_match_the_game` | `distance` and `enemy_base_probability` at 1,088 positions; each probability exact where its source is `<= 0`, within the penalty's range where it is above 0 | 1,088 each; exact 852, 852, 1,009, 989, 920, 852 (penalised 236, 236, 79, 99, 168, 236) |
| `nauvis_autoplacer_facts_match_the_game` | the whole stream's sort with the ores as one stand-in, boxes, layers, controls, the grid snap rule | |
| `nauvis_enemies_replay_the_real_surface` | three 128 windows around bases, by position | enemies 14, 11, 16; everything 481, 487, 176, all exact |
| `nauvis_enemy_replay_controls` | first window: no resource rolls; a placed entity holding its map-gen box; the preview's rule | enemies (1, 16, 14), (6, 9, 14), (14, 140, 14) |
| `nauvis_enemies_whole_window` (ignored, about 5 s release) | the whole window | 33,572 of 33,572; 91 of 91 enemies |
| `test/wasmNauvisEntityParity.spec.ts` | `enemies`, `all` and `trees` against the enemies arm | 0 px each (1,466 enemy pixels) |
| same | `enemies` against the default map | 65 px |
| same | enemy control at size 0 | the terrain |
| same | `enemies` at 256-pixel tiles | stitches byte for byte |

**Planted breaks, each run** (`cargo test -p fmw-noise --release --lib
nauvis_`; the replay as the enemies matched in each window, of 14, 11 and
16):

| break | what went red |
| --- | --- |
| a spawner at the tile corner | the facts test; the replay (2, 4, 5) |
| the penalty batch at `x + 0`, not `x + seed` | the replay (1, 3, 7) |
| the batch column-major | the replay (7, 5, 6) |
| `random_penalty`'s own seed 0, not 1 | the replay (3, 4, 5) |
| the worms served before the spawners | the facts test; the replay (0, 0, 0) |
| the two spawners as two groups | the facts test; the replay and the controls |
| spawners and worms not blocked by rocks and trees | the replay (8, 3, 16, with 15, 12 and 18 placed) |
| placed spawners and worms blocking nothing | the replay (all there, among 91, 84 and 105 placed) |
| the distance term dropped (factor 1) | the field test (the behemoth exact at 0 of its pass-through positions); the replay (8, 6, 8) |
| `0.002 * (df * t)`, not `(0.002 * df) * t` | the field test (the behemoth exact at 892 of 1,009) |
| the cap 0.25 for every worm | the field test (the behemoth inside the penalty range at 4 of 79) |
| no resource rolls, in the module | `enemies` 1,568 px against the enemies arm, `all` 1,573 |
| the amplitude the f64 0.1, not f32(0.1) | **nothing** |

The last row is a gap in the GRADE, as on Gleba: the amplitude differs by
1.5e-9 times a uniform draw, too little to move a roll in the window. Two
more are stated rather than hidden. **No medium, big or behemoth worm stands
in the window** (their terms turn on past 524, 1,610 and 2,584 tiles), so
their placement is graded only by the field test, where the source is `<= 0`,
and the bound where it is above 0. And the shortcut is not a break: dropping
it changes nothing, as it should.

**Against the map a player gets** (the default arm), the same engine output
matches 91 of its 95 spawners and worms with no extras. The 4 missing (two
spitters and two small worms around (-355, 323)) stand on an iron patch whose
ore removed, with `ResourceEntity::postSetup`'s surface-wide roll, the trees
that block them in the enemies arm. That waits for the ores and an expected
outcome for the roll, as on Gleba. The default map's trees view moves 3,040
-> 3,034 pixels at High (3,341 -> 3,335 at Fast): the spawners now block a
few of its trees as the game's do. The rocks' 78 does not move.

**What it costs** (the app's own preview, Nauvis at seed 123456, `?dev=1`,
the same production build with `main`'s engine at acfac2e swapped in for the
main arm, served statically, headless Chrome with NO DevTools client and the
app's worker pool on hammond; median of 7 runs interleaved):

| view | High `main` | High this slice | Fast `main` | Fast this slice |
| --- | ---: | ---: | ---: | ---: |
| `terrain` | 456 ms | 455 ms | 456 ms | 460 ms |
| `trees` | 869 ms | 942 ms (+8%) | 456 ms | 490 ms (+7%) |
| `enemies` | 509 ms | 938 ms (+84%) | 511 ms | 488 ms |
| `all` | 1,095 ms | 1,099 ms | 665 ms | 656 ms |

The ranges do not overlap for `trees` (853 to 896 against 927 to 951 at
High) or `enemies`. `all` does not move: it now evaluates the enemy field
only on the tiles of each chunk near a spot, where the old overlay rolled it
at every pixel, and the two cost about the same. The `trees` view pays for
the enemy field it did not read before. The `enemies` view at High costs
what `trees` does, because it now places every rock and tree too (they block
spawners); before, it read the enemy field alone. At Fast it is a little
cheaper than the old overlay.

**The module** is 593,211 bytes against `main`'s 584,475 (+8,736): the six
sources and batches, the generator's new groups and the paint.

### Nauvis resources against a real surface (#16, slice 3, and #584)

At one tile per pixel on a whole-tile origin, the `resources` and `all` views
draw every coal, copper, iron, stone and uranium ore and every crude-oil well
a REAL Nauvis surface places, and every entity view places them, because an
ore removes the trees on its tile and a removed tree leaves room for a later
spawner, worm or rock. Over the 1024 x 1024 window -512..511 at map seed
123456, with the cliffs off, the engine places all 9,217 of the game's
resources (2,258 coal, 2,050 copper, 3,136 iron, 1,442 stone, 318 uranium,
13 crude oil) at the game's positions and no other. Over -2048..-1025, the
window of #584's six with the most oil, it places all 48,749 entities, 12,534
resources and 26 wells among them, exactly. Before, the `resources` view
painted every tile whose probability reached 0.5 and rolled a salted roll
for oil that placed 1 of 87 wells. At other zooms it still does, except that
it leaves out an ore with no amount and gives a shared tile to the game's ore
(the two sections on ores zoomed out, below).

**The fixtures** are `oracle-nauvis-real-surface-resources.seed123456.json`
(`FMW_ARM=resources`: every control at its default but the cliffs) and
`oracle-nauvis-real-surface-oil.seed123456.json` (`FMW_ARM=oil`: the same
over -2048..-1025, past every worm's distance and the 1,024 tiles within
which a resource removes trees). Each resource carries its `amount`.

**What a real surface does, and the port with it**
(`resources::nauvis_entities`, `placement::nauvis`):

- **Two groups, the real probabilities.** The `ORE_DRAWS` stand-in of slice
  2 is gone: the ores' group (`b`: coal, copper-ore, iron-ore, stone) now
  reads `(size > 0) * clamp(all_patches, 0, 1)` from the old view's own
  fields (`ResourcePatches`, the app's partitioning), and the last group
  (`c`: crude-oil, uranium-ore) follows the worms. Both always run: none of
  the six names a `control`. A resource draws no jitter, so the ores'
  successes move nothing later in the stream, as slice 2 found.
- **Crude oil's penalty is the chunk batch** (#584): `random_penalty{source
  = 1, amplitude = 48}` over the chunk's 1,024 tiles, row-major at integer
  corners, op seed 1, so the probability is `clamp(field, 0, 1) * (1 - 48
  U)` in f32. What #584 left open, which of the positive tiles get no
  well, is the generator's roll (`p > U`, and `p` is mostly far below 1)
  and then the apply step: a well's 2.8-tile box blocks other wells and
  ores, and theirs block it. In both windows that leaves the game's 39
  wells exactly.
- **An ore whose richness truncates to 0 is not created.** The generator
  queues a resource wherever its richness is above 0, but no game resource
  has an amount below 1, and amounts are `floor(richness)`: all 9,344 in the
  resources arm and 12,822 of the 12,823 in the oil arm (9,287 and 12,822
  before #261). The odd one out is iron at (-1283, -1487), with 665 on the
  ground where the game's own richness is 666.00037, as ours is. One tile
  shows it: iron at (107, -17) rolls a success at the game's own probability
  0.3849, with richness 0.3849, and the game has no ore there. So the port
  places a resource only where its richness is at least 1.
- **A tie inside a resource group goes to the higher richness**, read only
  for a tie above 0 (a tie at or below 0 never places), and the incumbent's
  only then. No two ores reach 1 on one tile in either window. The captures of
  "Overlapping ores, zoomed out" below have thousands of such tiles, and this
  view draws the game's ore on every one.
- **Apply.** A resource's mask is the `resource` layer alone, so it never
  meets a rock, tree, spawner or worm; resources meet resources, touching
  included, held at their collision box (an ore's +-0.1, a well's +-1.4).
- **Tree removal**, `ResourceEntity::postSetup`, as Gleba's stone: each tree
  whose box meets the resource's collision box widened to whole tiles (an
  ore's own tile, a well's 3 by 3) rolls `U <= probability * (1 - d^2 /
  1024^2)`, with 0.8 for the ores and 0.7 for oil and uranium and `d` the
  distance to the nearest starting position. The roll comes from a random
  generator the whole surface shares, so the port takes the expected
  outcome: a tree goes once its odds of surviving every resource that
  reached it fall below one half. A removed tree blocks nothing applied
  after it. The odds are honest: of the 329 trees some resource reaches in
  the window, the game removed 208 of the 219 at odds under 0.1, 34 of 42 at
  0.1 to 0.2, 24 of 36 at 0.2 to 0.3, 12 of 16 at 0.3 to 0.4, 1 of 4 at 0.4
  to 0.5 and 6 of the 12 at 0.5 to 0.6; the port removes the first 317 and
  keeps the 12. That leaves 44 trees the other way, and the four spawners
  and worms they moved around (-358, 323): the whole difference from the
  game in the window (42,469 of the game's 42,509 entities, 9 of ours
  extra).
- **The roll is not even fixed by the map.** Stripping crude oil's
  `created_effect` (the two `aquilo-tiles-*` explosions, which change no
  Nauvis tile: 0 of the 2,197 tiles around the 13 wells) moves 48 of those
  trees and the same spawners. The explosions' random cluster draws from the
  same generator. That answers #584's open question about the tile effect.
- **Cost.** The ore fields are read per chunk (`ResourcePatches::near`):
  each chunk gathers the spots that can reach it once, and a tile skips the
  three basis noises wherever its spot field is too low for the blob term to
  lift it above 0. `basis_noise` is at most 1.771875 in magnitude with every
  gradient turned the worst way (`BASIS_NOISE_BOUND`, 1.8), so the regular
  blob sum is at most 5.967, under the basement's 6: a tile no cone reaches
  never pays. `the_chunk_path_is_the_point_path` checks the chunk path
  against the point path bit for bit over eight chunks.
- **Paint.** Each resource solid in its `map_color` over the tiles of its
  collision box.
- **ABI.** Unchanged. `ACCURACY_VIEWS` gains Nauvis `resources`.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `nauvis_resources_replay_the_real_surface` | seven 128 windows, four in the resources arm (iron's edge at (107, -17); two wells at (-494, -121) with trees; the iron patch at (-355, 323); eight wells by (480, 480)), three in the oil arm (14 wells among big and behemoth worms; 9 wells; uranium) | resources 713, 2, 1,524, 8, 62, 9, 865, all exact; everything exact but 2 game trees and (2,160, 2,163, 2,172) on the iron patch |
| `nauvis_resource_replay_controls` | no tree removal; the preview's rule; every resource at 0 | (2,168, 2,268, 2,172); wells 66 placed of 62; 0 ores, (425, 426, 1,138) |
| `the_chunk_path_is_the_point_path` | the per-chunk fields against the point path | bit for bit over 8 chunks, 6 resources |
| `the_basis_noise_bound_holds` | the skip's bound | 0.421875 x 4.2 < 1.8 |
| `nauvis_resources_whole_window` (ignored, about 7 s release) | either whole window | 9,217 of 9,217 resources; 48,749 of 48,749 |
| `test/wasmNauvisEntityParity.spec.ts` | `resources` against both arms, through the module | 0 px each (9,321 and 12,742 resource pixels) |
| same | `all` against both arms | 67 px (the roll), 0 px |
| same | `resources` at 256-pixel tiles | stitches byte for byte |
| same | every resource at size 0 | the terrain |

**Planted breaks, each run** (`cargo test -p fmw-noise --release`):

`nauvis_resources_replay_the_real_surface` reads as the resources matched
(or, where only the trees move, all entities matched, ours, game):

| break | what went red |
| --- | --- |
| a resource wherever its richness is above 0, not at least 1 | the replay: iron's edge places 714 of 713 |
| oil's penalty read column-major | the chunk path test; the replay (resources 0 of 2, 1 of 8, 48 of 62, 0 of 9 in the four windows with wells) |
| oil's penalty batch at tile centres | the chunk path test; the replay (resources 0 of 2, 48 of 62, 0 of 9) |
| resources not colliding with resources | the replay (1, 4 and 2 extra wells: 9, 66 and 11 resources placed for 8, 62 and 9) |
| the tree search on the resource's own tile, not its widened box | the replay (the two wells' window, 538, 539, 538) |
| trees removed below odds 0.4, not 0.5 | the replay (the same window, 538, 539, 538) |
| no distance falloff in the removal | the replay (the coal window, 1,609, 1,609, 1,632) |
| uranium in the ore group | the facts test |
| the blob skip's bound 0.5, not 5.967 | the chunk path test; the replay (iron 1,413 of 1,524, uranium 789 of 865) |
| 0.8 for oil and uranium too, not 0.7 | **nothing**, in the windows or the whole window |
| the skip's bound 3.0 | **nothing** |
| no richness tie-break | **nothing**, in either whole window |
| the tree search counting only real overlap (`TreeRemovalOverlap`) | **nothing**, in either whole window |

The last four are gaps in the GRADE. No tree near a well or uranium sits
where 0.7 and 0.8 give different expected outcomes (548 to 627 tiles out).
A skip bound of 3.0 would be wrong in principle (the blob sum can reach
5.967), but no tile of the graded chunks has a blob sum above 3 where it
matters; the bound is proven by `the_basis_noise_bound_holds` instead. No
two ores reach probability 1 on one tile, so no tie is broken. And no tree's
box only touches a searched tile, so Gleba's touching rule is not graded
here. Two of the planted breaks (the 0.4 threshold, the own-tile search)
make the two wells' window match the game better: both keep two
dead-grey-trunks at odds 0.47 that the game kept. That is the roll, not a
better rule; the whole-window odds above are what the 0.5 threshold and the
widened box rest on.

**Moved, against the map a player gets** (the default arm, cliffs on): the
`trees` view 3,034 -> 2,130 px at High and 3,335 -> 2,431 at Fast, the
`enemies` view 65 -> 40, the `rocks` view unmoved at 78. What is left is the
cliffs (slice 4) and the roll. The trees and enemies arms, with every
resource at size 0, do not move.

**What it costs** (the app's own preview, Nauvis at seed 123456, `?dev=1`, this
branch's production build with `main`'s engine at 1c7f1fe swapped in for
the main arm, served statically, headless Chrome with NO DevTools client and
the app's worker pool on hammond, machine idle; median of 7 runs
interleaved):

| view | High `main` | High this slice | Fast `main` | Fast this slice |
| --- | ---: | ---: | ---: | ---: |
| `all` | 1,111 ms | 968 ms (-13%) | 657 ms | 539 ms (-18%) |
| `resources` | 624 ms | 985 ms (+58%) | 625 ms | 517 ms (-17%) |
| `trees` | 935 ms | 966 ms (+3%) | 507 ms | 520 ms (+3%) |
| `enemies` | 953 ms | 968 ms (+2%) | 503 ms | 516 ms (+3%) |
| `rocks` | 940 ms | 971 ms (+3%) | 498 ms | 519 ms (+4%) |

`all` got faster: the old resource overlay evaluated up to five resource
fields at every pixel, and the generator reads them per chunk, skipping the
basis noises wherever a field cannot reach 0. The ranges do not overlap
(1,082 to 1,227 against 926 to 996 at High). The `resources` view at High
costs what every other entity view does, since it now places every rock,
tree and spawner too (an ore's tree removal decides which spawners stand);
before, it read the resource fields alone. The other entity views pay about
3% for the resource fields they did not read before. In native code the
whole-window replay moved 4.6 s -> 4.7 s with the resources on; without the
two shortcuts (the chunk's spot list and richness read only for a tie above
0) it was 7.0 s.

**Against the map a player gets, by cause.** On the default arm (cliffs
on), the engine's entities match 41,837 of the game's 41,947 with 641
extra. Of the 751 differences, 688 lie within 4 tiles of a cliff (the
cliffs block trees and rocks on a real surface; slice 4, next, ports them), 33 are
trees the tree-removal roll decided the other way, and 30 are nearby
cascades (5 of them the spawners and worms by (-358, 323)). In pixels, the
`trees` view is 2,130 px off at High (3,034 on `main`) and 2,431 at Fast
(3,335); the `all` view, leaving out the pixels the old cliff overlay paints
(17,031, cliffs drawn but not graded), is 2,174 px off at High (2,430 on
`main`) and 2,497 at Fast (2,753). So about nine tenths of what is left on
the normal map is the cliffs, and the roll is a few dozen trees: with the
cliffs off, the `all` view is 67 px off.

**The module** is 607,818 bytes against `main`'s 593,211 (+14,607): the
resource fields in the generator, the chunk batch and the tree removal.

### Ores with no amount, zoomed out (#632)

The amount of an ore is `floor(richness)`, and the game creates nothing for an
amount of 0. The view at one tile per pixel had this rule from the start. The
zoomed-out pass (`ResourceResolver`) painted wherever the probability reached
0.5, so it drew ore the game leaves out. Now it also asks for a richness of at
least 1 (`ResourceResolver::resolve`), and crude oil's roll does the same.

Graded on real surfaces at 2.1.28 (`scripts/probes/nauvis-ore-richness`), every
tile of -512..511, each drawn as a zoomed-out pixel. The counts are the same at
2, 4 and 8 tiles per pixel:

| sliders (frequency, size, richness)              | ore tiles in the game | drawn but not there, before | after |
| ------------------------------------------------ | --------------------: | --------------------------: | ----: |
| default                                          |                 9,204 |                           1 |     0 |
| richness 1/6                                     |                 9,185 |                          20 |     0 |
| 6, 6, 1/6                                        |               120,491 |                         113 |    23 |
| 6, 6, 6, but iron and coal at richness 1/6       |               120,532 |                          72 |    23 |
| richness 0 (an imported string; no slider has it) |                    0 |                       9,205 |     0 |

No ore of the game is missing on any row, before or after. The 23 left are
shore tiles that tile correction turns to water, which no zoomed-out view runs.

**Other planets.** Gleba's stone has the rule inside its probability. By the
Lua's formulas, Aquilo's wells and Fulgora's scrap can only fall below a richness
of 1 where their probability is about 1% or less, while the richness slider is
above 0; neither was captured for this. Vulcanus's three ores have the same gap in principle, at every
zoom, and the engine is not sent their richness. Worked out from the port's
fields and the Lua's formula, not from a capture: 0 of 11,548 ore tiles over
-512..511 at the defaults, 1 at richness 1/6, and 41 of 75,744 at frequency 6,
size 6 and richness 1/6, all in the starting area.

`test/wasmNauvisEntityParity.spec.ts` ("the Nauvis ores against a real surface,
tile by tile") grades the 256 window -128..127 at 4 tiles per pixel and at 1.

### Overlapping ores, zoomed out (#635)

Where two ores share a tile, the zoomed-out pass used to keep the first in
order. It now follows the generator (`placement::generate`), with a probability
of 0.5 standing in for the roll:

1. The ores come in two groups by autoplace `order`: coal, copper, iron and
   stone (`b`), then uranium (`c`).
2. Inside a group the tile goes to the highest probability, and a tie to the
   higher richness. The winner is drawn if its amount is at least 1.
3. Uranium gets the tile only if no ore of the first group is there, however
   rich it is.

Tiles of -512..511 where the pass held another ore than the game. The counts
are the same at 2, 4 and 8 tiles per pixel:

| sliders (frequency, size, richness)        | ore tiles in the game | before | after | 1 tile per pixel |
| ------------------------------------------ | --------------------: | -----: | ----: | ---------------: |
| default                                    |                 9,204 |      0 |     0 |                0 |
| richness 1/6                               |                 9,185 |      0 |     0 |                0 |
| 6, 6, 1/6                                  |               120,491 |  2,231 |     0 |                0 |
| 6, 6, 6, but iron and coal at richness 1/6 |               120,532 |  2,870 |     0 |                0 |
| richness 0                                 |                     0 |      0 |     0 |                0 |

At one tile per pixel no ore is missing or extra on any row either.

**Those five surfaces cannot see parts 1 and 3 of the rule**, nor that the
probability comes before the richness. No tile there has uranium over another
ore, or two ores that could both be drawn at different probabilities. A plain
"richest ore wins" scores the same. So `oracle-nauvis-ore-overlap` holds two
more kinds of tile:

- 637 tiles with uranium over another ore (in 768..1023 by -512..-257, with
  uranium's richness at 6 and the rest at 1/6). Uranium is the richer on 634,
  and the game keeps the other ore on all 637.
- 24 tiles at the thin edge of one ore's patch, where its probability is between
  0 and 1, inside another's, which is at 1. The edge ore's slider is set so high
  that it is the richer. The game keeps the ore at 1 on 20 of them. The other 4
  hold no ore, and we draw none there.

An exact tie in both numbers has not been seen. There the pass takes the first
by name, as the generator does.

**Crude oil still differs.** In three windows of 1024 by 1024 tiles at frequency
and size 6 (richness 1), none of the game's 529 wells stands on or next to an
ore: an ore placed first blocks a well. The zoomed-out pass rolls its wells
without looking at the ores, and 69 of its 661 stand on or next to one. The ores
paint over the marks, which hides most of it, but 2% to 4% of the oil pixels
that still show belong to such a well. No well of either kind came near uranium,
so the pass's rule for that pair, that oil's mark stays on top, is not graded.

### Nauvis cliffs against a real surface (#16, slice 4)

At one tile per pixel on a whole-tile origin, the `cliffs` and `all` views
draw every cliff a REAL Nauvis surface places, and every entity view places
them, because they block rocks, trees, spawners and worms. The entities
destroy cliffs in turn, so the `cliffs` view places every entity too. Over
the 1024 x 1024 window -512..511 at map seed 123456, with the enemies and
the resources off, the engine places all 1,077 of the game's cliffs at the
game's position and orientation, and all 32,909 fish, rocks and trees, and
nothing else. On the map a player gets it places all 1,067 cliffs, and far
out (-2048..-1025) all 776 cliffs and all 48,199 entities. Before, the
`cliffs` view painted a 4 by 4 block at every cell the placement grid gave,
with no apply step, and blocked nothing. At other zooms it still does.

**The fixtures** are `oracle-nauvis-real-surface-cliffs.seed123456.json`
(`FMW_ARM=cliffs scripts/probes/nauvis-real-surface-entities`: the trees
arm with `nauvis_cliff` and the cliff settings at their defaults, with
`cliff_elevation` and `cliffiness` at 1,536 positions for tier 1) and
`oracle-nauvis-real-surface-far.seed123456.json` (`FMW_ARM=far`: the
default arm over the oil arm's window). The default arm already listed its
cliffs with their orientation. Every cliff is `cliff`, scale 1, so it has
Gleba's boxes (`create_cliff_data_specification`).

**What a real surface does, and the port with it**
(`placement::nauvis_cliffs`, `cliffs::standing`, `placement::nauvis`):

- **The fields.** `cliff_elevation_nauvis` and `cliffiness_nauvis` matched
  `calculate_tile_properties` at 1,536 of 1,536 positions each on the first
  run, half of them corners of the cliff lattice. The f32 offset chain
  (#538) and the per-step f32 rollout (#521) had already made them exact.
- **Placement tests nothing.** `applyCliffs`' tile half is answered with the
  placement, because it reads no other cliff. `updateConnections` runs in
  each chunk's apply, against finished chunks only (#606; until then it ran
  once over every chunk). On Nauvis neither changes a cliff
  in any of the three windows: `cliffiness_nauvis` closes below an
  elevation of about 4, so no cliff reaches water at these settings, and
  the destroy cascades already trim every end `updateConnections` would.
  Both are stated gaps below.
- **Then chunk by chunk, with the entities** (`LiveCliffs`, new). At the
  start of each chunk's queue its cliffs are created:
  - **`applyCliffs`' entity half.** A cliff whose QUEUED box meets a rock,
    tree, spawner or worm an earlier chunk placed is created and destroyed,
    with the cascade. Twice in the far window a big or medium worm of the
    chunk to the west takes a run of queued cliffs, and another worm then
    stands where they would have been.
  - **Blocking.** A rock, tree, spawner or worm whose map-gen box meets a
    standing cliff's oriented box, touching included, is not placed. A
    cliff stands for its own chunk and later ones in columns order.
  - **Resources remove cliffs** (`ResourceEntity::postSetup`,
    `cliff_removal_probability` 1): every standing cliff whose LIVE box the
    resource's collision box, widened to whole tiles, reaches goes. The
    resources come after the trees in the stream, so a removed cliff has
    already blocked its chunk's trees. That is why Gleba's way, folding the
    removal into `applyCliffs` with the queued box, is wrong here: it frees
    those trees and keeps one cliff the game removes.
  - **`Cliff::destroyEnd`'s self-destroy.** A neighbour trimmed by any of
    these destroys searches its smaller box again and destroys itself when
    an entity meets it. Once in the 1024 window: on the coal patch by
    (-490, -430), (-494, -445.5) is trimmed to `none-to-north` when the coal
    removes its neighbour, meets a tree-07, and goes, trimming (-494,
    -449.5) to `none-to-west`, as in the game.

  A cascade reaches only cliffs that exist, so it never trims a later
  chunk's cliff (until #606 the port did). `docs/noise/entity-generation-NOTES.md` has each
  rule with its evidence.
- **Paint.** Solid `map_color` {144, 119, 87}, as Gleba's, over
  `StandingCliff::footprint` in `cliffs::standing`, shared with Gleba
  (`test/cliffFootprint.ts` holds the specs' copy).
- **The rings.** Entities and cliffs over the window's chunks plus one ring,
  and no extra ring of tiles or cells: a chunk past the ring counts as not
  generated, 32 tiles from the window. Measured: the whole-window replays are the
  same with zero and one extra tile ring on all three captures, and the
  `cliffs` view at 128-pixel and `all` at 256-pixel tiles stitch to the
  whole render byte for byte.
- **ABI.** Unchanged. `ACCURACY_VIEWS` gains Nauvis `cliffs`.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `nauvis_cliff_fields_match_the_game` | 2 fields, 1,536 positions, f32 bits | 1,536 each |
| `nauvis_cliffs_replay_the_real_surface` | four 128 windows: cliffs exact, then entities | (66, 1,075), (12, 1,597 of 1,608, 3 extra: the roll), (21, 374), (27, 1,990) |
| `nauvis_cliff_replay_controls` | no blocking; no removal; no self-destroy; the fold; no entity half (twice) | see the test |
| `nauvis_cliffs_whole_window` (ignored, about 5 s release) | a whole window | the table below |
| `test/wasmNauvisEntityParity.spec.ts` | `cliffs` against the cliffs, far and default arms | 0 px each (12,477, 8,318 and 12,365 cliff pixels; 12,581, 8,575 and 12,475 before the fix in "The tiles a cliff covers") |
| same | `all` against the same | 0, 0 and 75 px (the roll) |
| same | `trees` against the cliffs arm | 0 px |
| same | cliff control at size 0 | the terrain |
| same | `cliffs` at 128-pixel and `all` at 256-pixel tiles | stitch byte for byte |

**The whole windows** (release), as (cliffs exact, ours, game; entities
matched, ours, game):

| rule changed | cliffs arm | default arm | far arm |
| --- | --- | --- | --- |
| none (the game's) | 1,077 / 1,077 / 1,077; 32,909 / 32,909 / 32,909 | 1,067 / 1,067 / 1,067; 41,915 / 41,921 / 41,947 | 776 / 776 / 776; 48,199 / 48,199 / 48,199 |
| cliffs block nothing | 1,077; 32,827 / 33,481 | 999 / 1,018; 41,837 / 42,478 | 700 / 719; 48,090 / 48,749 |
| no entity half | unchanged | unchanged | 774 / 781; 48,197 / 48,197 |
| no removal | unchanged | 1,065 / 1,077; unchanged | 775 / 791; 48,194 / 48,195 |
| no self-destroy | unchanged | 1,066 / 1,068; unchanged | unchanged |
| the fold (Gleba's way) | unchanged | 1,066 / 1,068; 41,911 / 41,922 | unchanged |
| no tile half | **unchanged** | **unchanged** | **unchanged** |
| no `updateConnections` | **unchanged** | **unchanged** | **unchanged** |

The default arm's 32 missing and 6 extra entities are the resources'
tree-removal roll: each of the 30 missing trees is one the engine placed and
removed at odds below one half, and the other 8 (5 spawners and worms by
(-358, 323), 3 trees by the coal patch) are what those moved. With the
cliffs blocking nothing, the default arm scores 41,837 of 41,947 with 641
extra: `main`'s numbers.

**Planted breaks, each run** (`cargo test -p fmw-noise --release`; the
replay as in the table above):

| break | what went red |
| --- | --- |
| an entity tested with its collision box against the cliffs, not its map-gen box | the replay; the whole windows (32,851 / 33,017; 41,857 / 42,025; 767 / 772 cliffs) |
| a cliff blocking every chunk's entities, not only later ones | the replay; the far window (774 / 781 cliffs) |
| the entity half reading the live orientation, not the queued one | **nothing** |
| the self-destroy test without its chunk gate | **nothing** |
| the resource's search box not widened to whole tiles | **nothing** |
| poison | the fields (474 and 0 of 1,536) and the replay |
| the cliffs painted before the trees' blend, in the module | `all` on the cliffs, far and default arms (492, 405 and 552 px); Fast `all` |
| a cliff's footprint from its own rounded AABB, not the fixed table, in the module | `cliffs` on all three arms (374, 541 and 368 px), `all`, the Fast seams (249). This was the right rule and the spec's picture the wrong one: see "The tiles a cliff covers" |
| the cliffs blocking nothing, in the module | `cliffs`, `all` and `trees` on every arm (the cliffs arm's `trees` 2,077 px) |
| no entity half, in the module | the far arm's `cliffs` (63 px) and `all` (60 px), Fast far `all` |

The **nothing** rows are gaps in the GRADE, stated rather than hidden. The
queued and live orientations of a cliff the entity half kills are the same
in both far cases. A cliff of a later chunk is never trimmed and then
self-destroyed before its chunk is created in these windows. And the coal
patch covers its tiles so densely that an ore's own box reaches every cliff
the widened box does. So are the tile half and `updateConnections` (the
table above), which stay on as the game's rules.

**Moved, against the map a player gets** (the default arm): measured by the
same paint rules, the game's cliffs drawn into the expected picture.

| view | High `main` | High this slice | Fast `main` | Fast this slice |
| --- | ---: | ---: | ---: | ---: |
| `trees` | 2,130 px | 104 | 2,431 | 416 |
| `cliffs` | 7,565 | 0 | 7,565 | 150 |
| `all` | 9,390 | 75 | 9,713 | 544 |
| `rocks` | 78 | 0 | | |
| `enemies` | 40 | 40 | | |

Leaving the cliffs out of the expected picture, as slice 3 measured it,
`main`'s `all` is 17,425 px off. The Fast seam counts on the default
window moved too: `trees` 1,273 -> 1,278, `rocks` 155 unmoved, `cliffs`
246 (new). The trees, enemies, resources and oil arms, with the cliffs
off, do not move, in pixels or in entities.

**What it costs** (the app's own preview, Nauvis at seed 123456, `?dev=1`,
this branch's production build with `main`'s engine at 99e1625 swapped in
for the main arm, served statically, headless Chrome with NO DevTools
client and the app's worker pool on hammond, machine idle; median of 7
runs interleaved):

| view | High `main` | High this slice | Fast `main` | Fast this slice |
| --- | ---: | ---: | ---: | ---: |
| `all` | 958 ms | 961 ms (none) | 513 ms | 521 ms (+2%) |
| `cliffs` | 461 ms | 964 ms (+109%) | 468 ms | 523 ms (+12%) |
| `trees` | 953 ms | 962 ms (+1%) | 499 ms | 518 ms (+4%) |
| `terrain` | 456 ms | 454 ms | 458 ms | 459 ms |

`all` does not move: the old cliff overlay evaluated the cliff fields over
every cell of the window, and the real-surface pass costs about the same.
The `cliffs` view at High costs what every other entity view does, because
it now places every rock, tree, resource, spawner and worm (they remove
cliffs); before, it read the cliff fields alone. The ranges overlap for
`all` (952 to 1,038 against 952 to 977) and do not for `cliffs`.

**The module** is 648,605 bytes against `main`'s 607,818: the live
cliffs, the cascade with the self-destroy and the paint.

**What is left on the map a player gets** is the resources' tree-removal
roll, which draws from a random generator the whole surface shares and so
cannot be reproduced by a preview, and what it moves: 75 px in `all` at
High.

### Nauvis map types against a real surface (#486)

Lakes and Island are not separate planets. Each is Nauvis with some named
properties pointed at another expression, so the engine takes them as switches
(`NauvisOverrides` in `expressions/nauvis_map_type.rs`) and every other rule in
the Nauvis sections above holds unchanged. With no switch set the render is the
old Nauvis render, byte for byte.

| override                        | read by                                    | dropdown Lakes / Island | Lakes / Island preset | Ribbon world |
| ------------------------------- | ------------------------------------------ | ----------------------- | --------------------- | ------------ |
| `elevation`                     | the two water tiles, the starting ores     | yes                     | yes                   | lakes        |
| `moisture_basic`                | the land tiles, trees and rocks            | no                      | yes                   | no           |
| `aux_basic`                     | the land tiles, trees and rocks            | no                      | yes                   | no           |
| `cliffiness_basic`              | the cliffs                                 | no                      | yes                   | no           |
| `cliff_elevation_from_elevation` | the cliffs                                | no                      | yes                   | no           |
| `trees_forest_path_cutout` = 1  | the trees                                  | no                      | yes                   | yes          |

The presets also ask for a cliff smoothing of 1, which the Nauvis planet sets
back to 0, so a real game has none. `src/model/nauvisOverrides.ts` reads the
switches off the preset. Any other expression name is ignored, as before.

Graded over 512 x 512 windows at map seed 123456 on Factorio 2.1.28
(`scripts/probes/nauvis-map-types/`):

| arm           | tiles              | cliffs         | all entities (matched / ours / game) | `all` view, pixels off |
| ------------- | ------------------ | -------------- | ------------------------------------ | ---------------------: |
| lakes         | 262,144 of 262,144 | 114 of 114     | 8,193 / 8,193 / 8,195                |                      6 |
| island        | 262,144 of 262,144 | 228 of 228     | 11,202 / 11,205 / 11,210             |                     60 |
| lakes-preset  | 262,144 of 262,144 | 1,186 of 1,186 | 12,630 / 12,630 / 12,634             |                     11 |
| island-preset | 262,144 of 262,144 | 828 of 828     | 14,515 / 14,517 / 14,529             |                     83 |
| ribbon        | 262,144 of 262,144 | 114 of 114     | 15,748 / 15,748 / 15,749             |                      1 |

**Every miss is the ores' tree-removal roll**, the one thing a preview cannot
reproduce ("Nauvis resources" above). Hand the replay the trees the game kept
(`FMW_KEEP=1`) and all five arms place every entity exactly. On the two Island
arms one kept tree also moves a spawner and its worms near (-358, 325), which
is most of their pixels.

`fixtures/nauvis_map_types.rs` replays the captures on the Rust side: 128
windows in the gate, the whole window in the ignored
`nauvis_map_types_whole_window`. `test/wasmNauvisMapTypeParity.spec.ts` freezes
the pixel counts from a preset to the picture. At other zooms no capture grades
the overlays; the spec only shows that the cliff, resource, tree and rock
passes read the overrides.

The cost is no higher than plain Nauvis. Node on hammond, one 512 x 512 tile at
the origin, Fast, median of five: `all` 1,106 ms for the default map, 986 for
Lakes, 1,068 for Island, 933 and 980 for the two presets; `terrain` 859, 768,
788, 643 and 687.

### Fulgora: the terrain view, graded against a real surface

Fulgora's terrain now matches `get_tile` on a REAL surface at every one of
65,536 tiles at one tile per pixel, the way Gleba's does. It used to match the
game's preview PNG exactly, which is the raw argmax: 1,003 pixels from the real
map in the 256 x 256 window around spawn (map seed 123456, derived surface seed
2967702466).

| step | tiles wrong (by name) | pixels wrong (map colour) |
| --- | ---: | ---: |
| raw argmax, the `-2` ocean tiles told apart | 1,703 | 1,003 |
| tile correction, columns order, window plus one chunk | **0** | **0** |

By name the raw count is larger than by colour because correction also moves
tiles between each oil-ocean tile and its `-2` twin.

- **The `-2` twins are real tiles to correction.** `oil-ocean-shallow-2` and
  `oil-ocean-deep-2` share a map colour with their base tile but not a layer
  (147 against 148, 67 against 66), so a boundary between them is a boundary.
  `FulgoraTile` gained `Shallow2` and `Deep2`; `folded()` maps them back for a
  picture, the land mask and the tier-2 checksum, whose folds did not move.
- **Ties.** The twelve scores are visited in tile-name order (`NAME_ORDER`),
  Gleba's measured rule. There is no exact tie at the maximum anywhere the
  render reads around the window, or on a 16,384-point sweep far from spawn
  (`fulgora_ties_at_the_maximum`), so the order changes no tile here; putting
  the old order back turns nothing red.
- **The order near a request's edge.** The probe's default radius-6 request
  puts its edge two chunks from the window, and that surface differs from
  radius 7, 10 and 18 at 5 tiles, all near that edge. The game queues
  correction tasks through `MapGenerationManager::request`'s 3 x 3
  prerequisite walk (`tiles::correction::requested_correction_order`); that
  order reproduces radius 6, radius 10 and a rows-order request at every tile,
  and it reproduces Gleba's rows capture too. Inside a generated area it gives
  the same tiles as columns order, so the renderer uses columns order and is
  graded against the radius-10 capture. The walk order is a test model only,
  because it depends on an edge no preview can know, and it would make a tiled
  render differ from a whole one (36 tiles at 1024 in 128-pixel tiles).
- **The margin.** No margin leaves 61 tiles wrong; one and two chunks give the
  same 0. A 1024 render cut into the app's 128-pixel tiles stitches to the
  whole render at every tile, and its centre matches the real surface.
- **Not reached.** Scrap placement still tests the raw tile for oil ocean. A
  real surface places scrap after correction, so a corrected tile could move a
  scrap entity; the scrap views are not graded against a real surface.

**What it costs.** The render goes through `correct_window`, which reads raw
tiles lazily and skips walks that cannot change anything (Aquilo's cost fix).
Measured on hammond in Node, serial, median of 7 interleaved runs:

| render | raw argmax | eager correction (559b658) | lazy correction |
| --- | ---: | ---: | ---: |
| 256 x 256 terrain | 170 ms | 418 ms (2.5x) | 301 ms (1.8x) |
| app default: 1024 x 1024 `all`, 128-pixel worker tiles | 4.95 s | 13.76 s (2.8x) | 9.29 s (1.9x) |

The app figure is total worker time; the pool splits it. The lazy render is
byte-identical to the eager one on 24 requests and the whole app default.
What is left is raw tiles: the app reads 2.33 raw tiles per pixel shown, and
2.25 of that is the corrected chunks themselves, which every walk reads. A
128-pixel tile corrects 6 x 6 chunks to show 4 x 4, so only a larger worker
tile would cut it further (256 pixels would make it 1.56). The app renders at
one tile per pixel only, so every user sees the corrected map.

**Tier 3** is `test/wasmFulgoraRenderParity.spec.ts`: 0 pixels against the
radius-10 surface, the preview PNG differing from the render exactly where it
differs from the real surface (1,003 in the window, 22,288 of the full 1024),
and the tiling check. Eleven tier-3 rows were re-recorded: every 1-tile-per-pixel
window (origin land mask, terrain, resources, all; both scrap windows'
resources and all; the three scrap-slider cases). Checked against the old
engine, every moved pixel is terrain (no scrap pixel moved), and the origin
window went from 189 pixels off the real surface to 0. The rows at other zooms
did not move. Tier 1 grades by name in `fixtures/fulgora_real_surface.rs`.

**Planted breaks:** swapping the shallow twins' layers (0 to 679 tiles by name
and 83 pixels; 11 of 33 tier-3 tests red); folding `-shallow-2` back into
`-shallow` before correction (raw kinds 12 to 11, corrected 0 to 18,564 by
name and 56 by colour); no correction margin (0 to 61); columns order against
the radius-6 and rows captures (5 and 10, where the walk gives 0). Two plants did NOT go red, and that is a finding:
the old tie order (there are no ties), and visiting the walk's neighbours
y outer instead of x outer (these captures cannot tell the two apart).

**With the islands frequency slider moved (#535).** Until 2026-12-24 every
Fulgora fixture held that slider at 1. There `fulgora_grid` is a whole 175, and
the shared layer's f64 arithmetic gave the game's numbers at almost every
position. The game rounds to f32 at each step, and away from 1 it showed. Misses
against 2.1.28 over the app's 12 notches (4,800 positions a field, size at 1):

| field | f64 steps | f32 steps |
| --- | ---: | ---: |
| `fulgora_wobble_influence` | 770 | 0 |
| `fulgora_wobble_mask` | 124 | 0 |
| `fulgora_wx` | 591 | 0 |
| `fulgora_wy` | 607 | 0 |
| `fulgora_basis` | 1,196 | 0 |

The two starting cones missed once each and now miss nowhere.
`reproduces_the_fulgora_shared_layer_at_every_island_frequency` holds all eleven
fields at 400 of 400 per frequency. At the default slider no pixel moved. In
a 1024 x 1024 `all` render at another notch, 0 to 24 pixels did. The game's
real map agreed with the new render at all 133 moved pixels: 132 by `get_tile`,
and one where the new render draws the scrap entity the game placed there.
52 of the 152 Fulgora tier-2 folds were re-recorded, 24 at the default sliders:
they fold raw f64 bits, and the old values held bits below f32. No tier-1 count
and no tier-3 row moved.

**With the size slider moved too (#535, second part).** Four fields of the
elevation chain still handed on f64 values: `rock`, `dunes`, `natural` and
`sprawl_pyramids`. Three of them are one f32 operation each, so scoring the field
itself cannot show it: narrowing the f64 answer gives the same number. Their
consumers show it. Misses against 2.1.28 over 12 frequencies at 7 sizes (33,600
positions a field), all of them 0 now:

| field | f64 steps |
| --- | ---: |
| `fulgora_rock`, `fulgora_dunes` | 0 |
| `fulgora_natural` | 6,160 |
| `fulgora_sprawl_pyramids` | 63 |
| `fulgora_mix_pyramids` | 1,736 |
| `fulgora_mix_natural` | 5,042 |
| `fulgora_elevation` | 1,280 |
| `tile:fulgoran-dunes:probability` | 1,680 |
| `tile:fulgoran-sand:probability` | 2,436 |
| `tile:fulgoran-rock:probability` | 1,528 |

`reproduces_the_fulgora_elevation_chain_with_both_island_sliders_moved` holds a
small cut of that, two slider pairs, and putting back any one of the four old
forms turns it red. The older fixtures had shown it as well: twelve tier-1 counts
sat at 75 to 100 of 101, and all twelve are 101 now, so every Fulgora field
those fixtures hold is exact.

It moves almost no pixels. At one tile per pixel, none in 37 pictures of
1024 x 1024. At eight tiles per pixel, 3 in 84 pictures, and the game places
the newly drawn tile at all three. One of them, (9616, 2424) at frequency 4 and
size 1/3, is an exact tie at the maximum between `fulgoran-rock` and
`fulgoran-walls`. The game places rock, the first by name. 32 tier-2 folds were
re-recorded and no tier-3 row moved.

### Fulgora: the entities a real surface has (#400, 2026-12-24)

At one tile per pixel `all` and `resources` place Fulgora's entities with the
game's own generator and apply step (`placement/fulgora.rs`): `resources` draws
scrap, `all` draws scrap, ruins, attractors, fulgurites, rocks and cliffs. The
rules and the replay by position are in `docs/noise/entity-generation-NOTES.md`,
"Fulgora". Other zooms, `terrain`, `landmask` and the scrap footprint are
unchanged, so a zoomed-out `all` still draws scrap alone, from the salted roll.

**Pixels wrong** over 1024 x 1024 tiles, against our terrain with the game's
entities painted on it, on the app's 15 worker tiles. "Before" is `main` with
the sliders the app sent, which left scrap's out:

| capture | view | before | High | Fast |
| --- | --- | ---: | ---: | ---: |
| default | `resources` | 3,993 | 0 | 372 |
| default | `all` | 67,388 | 82 | 2,447 |
| moved | `resources` | 7,044 | 0 | 319 |
| moved | `all` | 71,869 | 60 | 1,184 |
| seed 314159265, default | `resources` | 5,428 | 0 | 418 |
| seed 314159265, default | `all` | 70,445 | 115 | 2,107 |
| seed 314159265, `sliders` | `resources` | 7,460 | 0 | 377 |
| seed 314159265, `sliders` | `all` | 70,914 | 103 | 1,580 |

Since 2026-12-25 the last row's High count is 78, not 103: five cliffs came right
with the 2 by 2 cell rule (`cliffs::collision::entity_boxes_meet`, #84).

**What is left at High is a known limit** (2026-12-26). The game rolls small
fulgurites from a random stream that depends on everything the map did before, and
they block fulgurites and rocks and now and then destroy a cliff. With that one
effect removed from the game, all eight 1024 x 1024 captures match by position with
none missing and none extra. `docs/noise/entity-generation-NOTES.md`, "Fulgora",
has the counts and how often each cliff stands.

**Paint rules**, read off the game's preview PNG of this map: `map_color` is
blended by its alpha (64 for a fulgurite, 128 for the ruins and vault, 255 for
the rest) and rounded down. The PNG draws scrap as a 2 x 2 checkerboard (`map_grid`); we draw it
solid, as we do every ore.

**The scrap sliders reach the preview now.** The panel never sent them, so the
picture did not follow them. It sends them, and the `fulgora_cliff` pair.

**Cost**, total worker time for the app's 15 tiles at 1024 x 1024, in turn
with `main`'s engine in Node: High 6.92 to 7.19 s for `all` and 6.92 to 7.19 s
for `resources` (4% more); Fast 6.95 to 3.42 s and 7.01 to 3.48 s, since Fast
drops the ring and the correction margin. `terrain` and `landmask` do not move.

**Graded by** `test/wasmFulgoraEntityParity.spec.ts` (0 pixels at High in two
256-tile windows; the tiled render stitches) and
`crates/fmw-noise/src/fixtures/fulgora_entities.rs`.

**The richness slider is not sent.** Scrap needs a richness of at least 1, and
the engine takes the slider as 1. A low setting could remove scrap at the thin
edge of a patch that we still draw. Not measured.

### Aquilo (#454)

Aquilo is the fourth planet to render through the engine. It was ported
Rust-first: there is no TypeScript version to agree with, so tier 2 only freezes
the module's own folds, and tier 1 and tier 3 are what grade it against the
game. `docs/noise/aquilo-NOTES.md` holds the findings behind the
numbers here.

**The ABI block.** `PLANET_AQUILO = 3`. The block is 128 bytes (six resource
levers, three bearing pairs of sine and cosine, and one placement sweep box), so
a request is 184 bytes. Since #492 the sweep box is decoded and not read: each
pixel read only its own chunk's entities, and since #553 the module places a
ring of chunks around each request itself, so the pool sends no halo. The slot stays
so the layout does not move. That is smaller than Vulcanus's 368, so
`REQUEST_BYTES` stays Nauvis's 576. The offered views are terrain, resources,
rocks and all. `VIEW_ENTITY_FOOTPRINT = 12` exists for the test that grades
placement, and the panel never offers it. Elevation, enemies, cliffs, trees and
the land mask are not served by the module. The app falls back to terrain for
the last four, and an elevation request throws `unsupportedPair`.

**Tier 1: every field is a full house.** The fixtures capture 30 fields at 3
lever settings (default, all three resource sliders at size 0, and a moved
setting) from two game versions that agree bit for bit. All counts are exact
f32 bit matches, and every one is full:

| group                                                  | default | size 0 | moved |
| ------------------------------------------------------ | ------: | -----: | ----: |
| resource fields (11: 4 cones, mask, 3 spots, 3 odds)   |     632 |    452 |   626 |
| terrain fields (8)                                     |     632 |    452 |   626 |
| tile scores (9) and tile winner                        |     632 |    452 |   626 |
| iceberg odds (2)                                       |     632 |    452 |   626 |

`aquilo_elevation` and `aquilo_aux` are also 1024/1024 on the Stage 0 fixture
(`oracle-aquilo-fields`, default levers only), and the nine tile scores are
1024 of 1024 there. The counts live in `fixtures.rs`; this table is the shape,
not the authority.

- **Size 0 is the basement, never NaN.** At size 0 the spot radius is 0, so the
  cone formula `3q / (pi r^2)` is 0/0. The game reads exactly -1 (the basement
  value) over the whole capture pool, and the port does too
  (`a_zero_size_spot_field_is_the_basement_everywhere`). The size gate in the
  probability is a constant fold: at size 0 it is `+0`, where a literal multiply
  by zero gives `-0`.
- **Every constant is an f32 slot.** The wobble fields scored 144 and 99 of 632
  with `output_scale` as a double, and 632 with it narrowed. Four tile-score
  constants (`0.01`, `0.05`, `0.4`, `0.6`) did the same. `0.75` is exact in
  binary, so narrowing it is a no-op.
- **The grid path is graded only by tier 3.** Every tier-1 position is a point
  capture, so the chunk-grid path of the plain fields, the billows and
  `AmplitudeCorrectedGame` is first graded by the terrain comparison below.

**Two findings that change shipped code, each filed rather than fixed there**
(see "Do not fix the next one inside the port" above):

- The game's spot cone (#491), read from the 2.1.23 binary: `PI` is the double
  `3.1416` (at `.rodata` `0xffc028`), the peak narrows once, the distance is an
  f32 square root of an f32 sum of f32 squares. The TypeScript port's cone used
  the true pi and an f64 distance, and left Aquilo's spot fields at 568, 568 and
  561 of 632. **Landed for every spot field** (2026-12-24):
  Vulcanus's five region fields went from 1059, 1063, 1028, 1053 and 1054 to
  1085 of 1085, and Nauvis's regular ore patches became exact wherever a cone
  reaches. The Nauvis starting patches followed with #261, whose cube root sat in
  their radius and blob amplitude too.
- The spot trim's arithmetic (#261), read from the 2.1.28 binary: the region's
  density sum, its target and the running total are f32, and with a hard target
  EVERY kept spot goes through the shrink's fastapprox cube root, which is not
  quite 1 for an uncut spot.
- `AmplitudeCorrectedGame` (#254). The f64 amplitude-corrected form was wrong
  in two ways: the persistence is f32, and the `output_scale` transform is folded
  in f32 in the Lua's order. On the wrapper fixture the game's form scores
  152/152 and the f64 form 81. Aquilo's `random_island_peaks` scored 608, 434
  and 602 of 632, 452 and 626 with the f64 form. Nauvis and the lakes and island
  trees moved over later, and the f64 form is deleted.

**Tier 2: four windows, two lever settings, 224 rows.** `checksum_aquilo` folds
all 28 fields (11 resource, 8 terrain, 9 tile scores) over a 26 by 26 window.
The frozen table `tier2-checksums.json` has an `aquilo` section of 224 rows: 4
windows by 2 lever settings by 28 fields. The first window is the original one,
and three more were added because it held a constant on 8 of 28 fields at
default levers (the window is mostly ocean away from any well). The added
windows hold the spawn cones, a ring across the starting mask ramp (distance
300 to 340), and the guaranteed vent. This is the "a window must contain the
thing it grades" rule again: the plan's window was kept for its original rows,
and the extra windows were added beside it rather than accepting the constants.

- All 28 fields take more than one value in some case (graded in
  `native_parity.rs`), and moving each of the six levers alone changes at least
  one fold (`wasmAquiloParity.spec.ts`). Each lever is compared over every
  window against the default, except the size levers, which are compared against
  the same lever with only its frequency moved. The default layout puts no
  random fluorine spot in any window, so a fluorine size change has nothing to
  resize there; moving the frequency first relocates the spots into the windows.
  The test failed first, which showed it can discriminate.
- A field index past the last real field (28 or more) folds 0 rather than a
  plausible checksum of zeros, and the specs assert index 27 folds non-zero.
  `checksum_vulcanus` has the same shape and was not changed, because it is
  shipped code.
- Tier 2 here compares the module run native with the module run in WASM, so it
  sees the wasm libm, but it cannot see a mistake that both share. The frozen
  rows were written from the WASM run and the native test matched them with no
  copying.

**Tier 3: the terrain matches a real surface at every pixel; the preview PNGs
are now a reference (2026-11-26, see "Aquilo against a real surface" below).**
Before that the terrain gap to the preview was 0 of 1,048,576, and since #492
the composite's was too, inside a 4-pixel border. The spec is
`test/wasmAquiloRenderParity.spec.ts` (46 tests since #586, 42 since #589 (this line said 37, a stale count), 32 since #553, 27 since the real-surface change, 24 since #492, 26 before: the
per-colour fingerprint and the halo-radius check went. About 17 to 20 seconds on
tealc, about 1.5 times Fulgora's). All of it uses the derived surface seed 3111923328
for map seed 123456, and the window is -512 to 511 at one tile per pixel.

| what                                                           | frozen                |
| -------------------------------------------------------------- | --------------------- |
| terrain view against the REAL surface, -128..127 (levers at size 0) | 0 of 65,536      |
| preview PNG against our render in that window, and against the real surface | 531, at the same pixels |
| terrain view against the terrain PNG (levers at size 0), a reference | 718 of 1,048,576 (0 before the correction) |
| same, levers left at neutral (control)                         | 13,707 (13,194 before) |
| raw map seed instead of the derived one, 256 by 256 at spawn   | 7,376 of 8,843 land pixels differ (83%; measured, asserted > 50%) |
| `all`, `resources`, `rocks` against the REAL surface's entities (#553) | 0 of 1,048,576 each |
| same views, tile pixels against the map a player gets, wells' rewrite included (#586) | 1,427, 1,427, 1,493 (2,120, 2,120, 2,756 with no rewrite drawn) |
| full PNG, a reference since #553: entity pixels, ours against the preview's | 4,716 against 5,692 |
| same, pixels where both show a tile and differ                 | 2,756 (1,036 before #586, 1,064 before #553) |
| footprint pixels outside, grown by 1 pixel                     | 7                     |
| footprint pixels outside, grown by 2 pixels                    | 0                     |
| footprint share of the window                                  | 3.59% (asserted 1% to 10%) |
| tiled render against whole render, 100-pixel tiles cutting through chunks, one chunk ring inside the module (#553) | 0 bytes differ |
| the app's 128-pixel tiles of the 1024 `all` render against the whole (#553) | 0 bytes differ |
| entity pixels straddling those seams (control)                 | asserted > 0          |
| `aquilo:render` rows in `tier3-render-checksums.json`          | 14                    |

- **The terrain PNG was captured with all three resource controls at size 0,
  and those controls reshape the islands.** A render that names no levers
  renders at size 1 and differs from the PNG in 13,707 pixels (13,194 before the correction). The matched
  pairing gives 718, the correction's footprint (0 before). The spec freezes both numbers so the levers stay load-bearing.
  This is the Vulcanus lesson again (see tier 3 above).
- **Until #553 the full-PNG test graded the composite, every pixel, nothing
  masked (#492).** It is a reference now; the next two paragraphs are the
  record of the preview's drawing rule. Wells and icebergs come from the game's own per-chunk entity
  generator (`crates/fmw-noise/src/placement/generate.rs`; the
  reverse-engineering is `docs/noise/entity-generation-NOTES.md`): one
  unsalted taus88 stream per chunk, shared by the five autoplace groups in
  `order`, jitter draws included. They are drawn by the preview's rule, which
  was measured against the PNG rather than read: no entity-against-entity
  collision, each entity covering `floor(left)` to `ceil(right) - 1`, clipped
  to its own chunk, the first queued winning an overlap. The 3 differing pixels
  belong to one huge iceberg at (211.375, 511.6875) whose box reaches tile row
  512, past the capture; the game did not draw it. The preview
  reads a chunk past its own image as out of map, which blocks an iceberg
  (#535). A real surface has ground there, so the engine does not copy it. The
  per-colour counts are asserted beside the
  total so a failure names the layer that moved.
- **The same generator reproduces a real surface: 209 of 209 entities** at the
  game's positions, to the 1/16 tile
  (`aquilo_real_surface_replay_places_every_entity_the_game_did` in
  `fixtures.rs`). That replay needs the game's own land, because a real
  surface runs tile correction and moves the shore, and the preview does not.
  It also applies entity collision, which the preview skips. Two of its apply
  rules (touching boxes collide; chunks apply in columns order) were measured,
  and the touching rule has a control that fails without it. The touching rule
  came from #492; the order from #589 (see the Apply bullet below).
- **The footprint is 7 outside when grown by 1 pixel, not 0.** All 7 are
  iceberg edge pixels. A huge iceberg is 3.7 by 2.5 tiles and the game draws it
  that wide, so an edge can sit two pixels from the tile it was rolled on.
  Both radii are frozen.
- **Overlaps show whichever entity was queued first.** Groups queue in
  `order`: fluorine vent and lithium brine before the icebergs, crude oil after.
  So the composite shows brine or vent over an iceberg, and an iceberg over
  crude oil. The overlap test finds both kinds in the two windows and asserts
  each occurs, so neither half is vacuous.
- **Before #492, for the record.** The salted roll (salts `0x00682f53` and
  `0x0027d9c1`, now deleted) painted 3x3 marks: crude 295, lithium 444, vent
  189 and iceberg 4,716 pixels against the game's 475, 451, 157 and 4,609, and
  the full-PNG test graded the terrain view with entity pixels masked (0 of
  1,023,862). `docs/noise/aquilo-NOTES.md` keeps that table.
- **The `aquilo:render` digests are a self-snapshot, not a correctness grade.**
  They are the bytes our own module produced when they were frozen, in 14 rows
  (4 views by 2 windows, and 6 slider cases). #492 changed 11 of the 14 (by
  `git diff` of `tier3-render-checksums.json`). The two terrain rows did not
  move, and neither did "slider fluorine vent frequency | all"; why that one
  window shows no entity change was not looked into. They catch a render that
  changed. They cannot say the render was right. The full-PNG test and the
  control counts are what grade it against the game.
- **Each slider crosses the ABI.** Six cases move one lever each to 2 (crude
  frequency and size, lithium frequency and size, fluorine frequency and size),
  each in a window where it matters, and each asserts the picture changed. Most
  windows are dead to most levers. Near spawn, sizes of 0.25 to 4 moved no well,
  and only size 0 did. That is the game's own rule: out to 260 tiles
  `aquilo_starting_mask` is -1, so each spot term is the constant `-k`, and the
  starting cones' radii (`aquilo_spot_size * 0.8` or `* 0.6`) ignore the size
  slider. Only the `size > 0` gate reads size there.
- **A planted swap of two bearings turned 12 of 26 tests red** (terrain gap 0 to
  1,189, full-PNG tiles 0 to 554). It was reverted and the rebuilt module
  matched the committed one again. This was before #492 and was not re-run.

**Two rulings that shaped those numbers.**

- *The footprint is frozen at two radii.* The plan expected 0 at the mark
  radius. Measuring found 7 edge pixels, each checked by flooding its iceberg
  in the game PNG, so both 7 and 0 are frozen, with the reason.
- *The tile grade uses the terrain view.* Superseded by #492: the full-PNG test
  now grades the composite, every pixel.

**Placement rules, now read from the game (#492).** Before #492 these were
choices made by comparing counts. Now each follows from the prototypes and the
generator, and the 209/209 real-surface replay confirms them.

- Wells are candidates on every tile: their `collision_mask` is `{resource}`,
  and no Aquilo tile carries that layer. So each well group spends 1,024 draws
  per chunk. Icebergs are candidates on the six land tiles only: both iceberg
  prototypes carry `water_tile`, which both oceans and brash ice also carry.
- Each iceberg uses its own box (huge 3.7 by 2.5, big 2.0 by 1.5). The old rule,
  huge's box everywhere because huge never wins an argmax, is gone: huge and big
  are separate `order` groups and are never arbitrated against each other.
  That is how the game gets about 12% huge (22 of 190 on the real surface).
- No well tile rewrite in the preview. The wells' `created_effect` rewrites
  nearby ocean during map generation, but the game's preview PNG shows none of
  it (0 pixels). The preview also runs no tile correction. Since #586 the
  real-surface views draw the rewrite's expected outcome (see "Aquilo's well
  tile rewrite" below).
- Not ported, each unreachable on Aquilo today: `placement_density`, grid
  snapping, the richness tie-break inside a multi-prototype group
  (`generate_chunk` refuses one; Vulcanus's solid ores share `order` `"b"` and
  will need it), and `tile_restriction`. The richness slider is not passed to
  the engine; the app's minimum is 1/6, so richness is always above 0, but an
  imported string with an Aquilo richness of 0 would draw wells the game does
  not place.

### Aquilo against a real surface (#454, 2026-11-26)

At one tile per pixel on a whole-tile origin, the Aquilo render now runs tile
correction after the argmax, the way Gleba's does (`render_aquilo`,
`AquiloStack::corrected_tiles`), so the terrain is what a real surface holds.
At any other zoom a pixel is still the raw argmax at a point. The wells and
icebergs were still drawn by the preview's rule until #553 (next section).
`docs/noise/aquilo-NOTES.md` has the findings.

- **Correction alone closes the gap.** Aquilo's nine layers through the
  unchanged `tiles/correction.rs` give 0 wrong tiles by name against the
  committed real surface (551 raw), and against two uncommitted 1024 x 1024
  real surfaces (levers off, and neutral with every entity autoplace removed).
  No Aquilo tile has `allowed_neighbors`, and the argmax has no ties in
  1,327,104 tiles, so neither the neighbour table nor the tie order is
  reached. `correction.rs` did not change, so Gleba stays at 0.
- **The fixture** is `oracle-aquilo-real-surface.seed123456.json`, from the
  Gleba probe with `FMW_PLANET=aquilo` (`scripts/probes/gleba-real-surface`).
  A columns-order request gave the same window at every tile and is not
  committed.
- **The preview tests moved only to the correction's footprint.** The terrain
  PNG went from 0 to 718, and in the 256 window the PNG differs from the render
  exactly where it differs from the real surface (531 pixels, asserted). On
  the full PNG, 1,064 tile pixels moved, and on the 1,042,881 pixels where both
  images show a tile they are exactly where the neutral 1024 real surface
  differs from the PNG (measured). The `aquilo:render` digests: 13 of 14 rows
  moved, and in each one every moved pixel is a tile colour on both sides and
  equals the corrected terrain view (old and new module compared, render by
  render). "slider fluorine vent frequency | all" did not move because the
  correction changes no tile in that window.
- **The margin is load-bearing for the worker pool.** Cut into the app's
  128-pixel tiles with no margin, 45 tiles of the committed window are wrong;
  with one chunk, 0 (`aquilo_corrected_tiles_against_the_real_surface`).
- **Planted breaks:** no correction in the render (real surface 0 to 531,
  terrain PNG 718 to 0, full PNG 1,064 to 0, 15 of 27 tests red); brash ice at
  the oceans' layer 67 (corrected tiles 0 to 160 wrong, and the layer check
  red); `AQUILO_CORRECTION_MARGIN_CHUNKS` at 0 (tiled 0 to 45 wrong).
- **What it costs: about 1.3x, after three changes that alter no output
  byte.** The first wiring cost about 3x, because a 128-pixel tile evaluated
  8 x 8 chunks of raw tiles to draw its 4 x 4, and the entity pass then
  evaluated the window again. Now:
  - `correct_window` (`tiles/correction.rs`) reads raw tiles lazily, so the
    outer ring of chunks, which is read but never corrected, costs only the
    band the walks reach. Gleba uses it too.
  - The scan skips a walk whose seed sits in a 3 x 3 block of one id. Such a
    walk changes and queues nothing (the module docs give the argument), and
    open ocean is mostly such seeds.
  - The Aquilo render keeps the fields correction evaluated for the window's
    chunks (`KeptFields`, up to 64 chunks) and the entity generator reads them
    instead of evaluating each tile a second time.

  Measured on hammond with other sessions running, the app's default view
  (1024 x 1024 `all`, map seed 123456):

  | module | WASM under Node, 64 tiles of 128 summed on one thread | browser, headless Chrome, 15 workers, wall |
  | --- | ---: | ---: |
  | raw argmax, before correction | 2,236 ms | 590 ms |
  | first correction wiring | 6,645 ms | 1,691 ms |
  | now | 2,920 ms | 750 ms |

  Node is the median of 7 interleaved runs; the browser is the median of 9
  `Generate` clicks after one warm-up, read off the dev-mode elapsed readout
  (`pnpm vp dev`, `?dev=1`, seed fixed at 123456). A 256 x 256 terrain render
  went 63 ms, 187 ms, 118 ms. What is left is mostly the raw tiles of the
  margin chunks, which correction must read in full. 256-pixel worker tiles
  instead of 128 measured 727 ms against 738 ms in the browser, inside the
  noise, so the pool's tile size was left alone.

  The output is the same, byte for byte, as the first wiring's: 52 Aquilo and
  Gleba requests (every view, levers off and neutral, chunk-aligned and not,
  1, 2 and 0.5 tiles per pixel) and the whole 1024 `all` view, tiled and
  whole, compared with the previous module. The unit tests
  `lazy_and_eager_reads_agree` and `skipping_uniform_seeds_changes_nothing`
  pin the two correction changes on random grids.
- **The entity overlays were the next step (#553).** The corrected land matches
  the land mask of `oracle-aquilo-surface` at all 409,600 tiles, where the raw
  argmax misses 172 (`aquilo_corrected_land_matches_the_entity_stream_surface`),
  so the entity replay could read our tiles instead of the game's. The next
  section does that.

### Aquilo's wells and icebergs against a real surface (#553, 2026-11-27)

The `all`, `resources` and `rocks` views draw every well and iceberg a REAL
Aquilo surface places, at one tile per pixel on a whole-tile origin. Over the
app's default window, -512..511 at map seed 123456 and neutral levers, the
engine places all 635 of the game's at the game's position, to the 1/256
tile, and nothing else, and each view matches that surface at every pixel.
Before, the views drew the game's map preview, which skips the apply step and
reads the raw tiles: it queues 1,501 there (2.4 times), almost all of the
extra being big icebergs (1,310 against 460).

**Measured first.** The game's own counts, preview by `--report-quantities`,
real by a force-generated surface (`scripts/probes/real-surface-counts`'s
functions, 2026-11-27): 551 against 198 over -256..255, 1,501 against 635
over -512..511. `docs/noise/aquilo-NOTES.md` has the table by prototype.

**The fixture** is `oracle-aquilo-real-surface-entities.seed123456.json`
(`scripts/probes/aquilo-real-surface-entities`): the map a player gets, no
data-stage mod, one radius-18 request, every resource and simple-entity in
the window and a 3-tile ring at its exact position. A second run with the
wells' `created_effect` removed placed the same entities.

**What a real surface does, and the port with it** (`placement/aquilo.rs`,
Gleba's recipe):

- **The stream reads the corrected tiles.** Every land tile is an iceberg
  candidate and spends a draw, so the shore decides where every later draw
  lands. On the 640 surface (`oracle-aquilo-surface`) the replay on our
  corrected tiles places the game's 209 of 209; on the raw argmax it places
  222, 86 of them the game's.
- **Apply.** Each chunk's queue in queue order, chunks in columns order (x
  outer, y inner), dropping an entity whose map-gen box meets an already
  placed one on a shared layer, touching included (the touching rule measured
  in #492, the order in #589). Wells carry `{resource}`
  and icebergs `{item, object, player, water_tile}`, so wells block wells,
  icebergs block icebergs, and the two never meet.
- **The render** (`render_aquilo_entities` through
  `placement::aquilo::real_surface_window`) corrects the tiles of the
  window's chunks plus one ring (`AQUILO_ENTITY_RING_CHUNKS`), with the usual
  correction margin read past that, generates every chunk of that area on
  them and applies it in columns order. A tile outside the area blocks an iceberg.
  The fields correction evaluates are kept for the generator, as before, now
  up to 324 chunks (a 512-pixel tile and its ring).
- **Paint.** Each entity over the tiles `floor(left)` to `ceil(right) - 1`,
  with no clip to its own chunk (that clip is the preview's). Where a well
  and an iceberg share a tile, see "The order the map draws in".
- **Other zooms** draw no entity, as Gleba's do: the entities depend on the
  corrected tiles, which exist only at one tile per pixel. The app's preview
  is always at one tile per pixel. Before #553 the preview's entities were
  drawn at any zoom.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `aquilo_real_surface_replay_places_every_entity_the_game_did` | the 640 surface on the game's land, through the shipped `apply` | 209 of 209 |
| `aquilo_real_surface_replay_on_our_corrected_tiles` | the same on our corrected tiles | 209 of 209 |
| `aquilo_real_surface_replay_controls` | strict overlap / raw tiles / the preview's rule | (201, 214) (86, 222) (88, 580) matched and placed |
| `aquilo_entities_replay_the_real_surface` | spawn and lithium windows of the 1024 fixture, by position | 69 of 69, 43 of 43 |
| `aquilo_entity_replay_controls` | strict overlap / preview / raw tiles / no ring, both windows | see the test |
| `aquilo_entities_whole_window_real_surface` (ignored, about 4 s release) | the whole window | 635 of 635; 632 with no ring |
| `test/wasmAquiloRenderParity.spec.ts` | `all`, `resources`, `rocks` against the fixture's entities painted on our terrain | 0 of 1,048,576 each |
| same | the app's 128-pixel tiles stitched against the whole `all` render | byte for byte |
| same | the full preview PNG, a reference: entity pixels, and tiles where both show one | 5,692 against our 4,716; 1,036 (2,756 since #586) |
| same | the paced capture (#589), a reference: pixels differing in `all`, `resources`, `rocks`; and the forced grade still 0 (entity pixels only since #586) | 140, 45, 95; 0 |
| `aquilo_entities_against_the_unforced_reference` | the paced capture, a reference: spawn, lithium and a 160 x 160 window west of spawn (matched, ours, game); the same window against the forced capture | (69, 69, 69), (43, 43, 43), (28, 41, 40); (41, 41, 41) |
| `aquilo_entities_whole_window_unforced_reference` (ignored, about 8 s release) | the whole window against the paced capture, a reference | 616 of 634, 635 drawn |

The `aquilo:render` digests: 11 of the 14 rows moved; the two terrain rows
and "slider fluorine vent frequency | all" did not.

**Planted breaks, each run through the rebuilt module and the Rust tests:**

| break | what went red |
| --- | --- |
| the preview's rule (no apply) in `place_chunks` | `all` 1,107 pixels, `resources` 30, `rocks` 1,088; the windows (69, 180), (43, 78) matched and placed; the whole window 635 matched of 1,493 placed |
| strict overlap | `all` 168, `rocks` 169 (`resources` stayed 0: no two wells touch here); windows (65, 72), (40, 44); whole window 607 of 651 |
| raw tiles in the stream | `all` 1,960, `resources` 338, `rocks` 1,685; windows (11, 71), (19, 45); whole window 345 of 650 |
| `AQUILO_ENTITY_RING_CHUNKS` at 0 | `all` 10, `resources` 3, `rocks` 7, and the 128-pixel tiles no longer stitch (the Rust tests pass their ring explicitly, so only the spec sees this one) |
| paint order reversed | `all` 72 pixels, and the overlap test (an iceberg over crude oil) |
| chunks applied in rows order instead of columns | **nothing**: every test stays green |

The last row is a gap, stated rather than hidden: neither this capture nor
the 640 one tells row-major from column-major, as on Gleba. Columns order is
what the shipped path uses because #589 measured the game finishing one big
request that way (1,173 of 1,173 chunks on Nauvis, Gleba and Aquilo). Before
#589 the path used rows, chosen because #492 measured it against a spiral and
the reverse order. Nothing here grades the order: `rows` stays as a test
control (`aquilo_entity_replay_rows_order_control`, and a rows line in the
ignored whole-window test), green on every capture, so the grade could not
catch the order being wrong.

**The wells' tile rewrite was not drawn here; since #586 its expected
outcome is.** Each well's `created_effect` spawns two explosions whose
`set-tile` effects turn nearby water into snow and ice. On the default window
that rewrites 2,756 tiles, 2,120 of them outside every well's 3 x 3
footprint, up to 5 tiles from a well. The outer explosion is a `cluster` of
seven at a random distance, from the surface's own random generator, so a
tile of the preview cannot reproduce it exactly. It moves no entity in the
forced capture. The next section has the rule and its grades.

**A paced game differs near the wells (#589, 2026-11-28).** The fixture above
is one big forced request. A real game queues the request and the engine
finishes it over ticks, chunk by chunk in columns order, so a later chunk's
queue sees the tiles an earlier well's explosions rewrote and the iceberg and
crude-oil draws shift. Captured that way (`FMW_UNFORCED=1` in
`scripts/probes/aquilo-real-surface-entities`, fixture
`oracle-aquilo-real-surface-entities-unforced.seed123456.json`), the map is
deterministic and equals the forced one exactly once the wells' rewrite is
removed. A real player's Aquilo therefore differs from the preview near wells:
against the paced capture 616 of 634 window entities match with 635 drawn (18
missing, 19 extra, about 3%), 2,797 tiles are rewritten, and the views differ
by 140 (`all`), 45 (`resources`) and 95 (`rocks`) pixels of 1,048,576. A player
who explores on foot differs more: #589 measured 95 (one chunk at a time) to
122 (a walker) of 637. **This is a REFERENCE, not a target**: the engine draws
the forced map, the forced grade stays exact, and the paced numbers are frozen
only to show the distance (`test/wasmAquiloRenderParity.spec.ts`, "a PACED
game"; `aquilo_entities_against_the_unforced_reference`, and the ignored
`aquilo_entities_whole_window_unforced_reference`, in
`crates/fmw-noise/src/fixtures/aquilo_real_surface.rs`). A moved count means
the engine changed, not that the reference is wrong; do not bend the engine to
raise it. `docs/noise/aquilo-NOTES.md` has the table.

**What it costs** (the app's own preview, Aquilo at seed 123456, `?dev=1`,
the panel's elapsed-ms readout after a warm-up render; the same production
build with `main`'s engine at d69e8bc swapped in for the main arm (no other
file under `src/` differs), served statically, in headless Chrome 158 with NO
DevTools client and the app's 15-worker pool on hammond; median of 7 runs
interleaved):

| view | `main` | this change | change |
| --- | ---: | ---: | ---: |
| `terrain` | 230 ms | 232 ms | none |
| `all` | 257 ms | 347 ms | +35% |

The seven `all` runs spread 250 to 264 ms on `main` and 333 to 353 ms here,
so the ranges do not overlap. The cost is the ring: a tile of 4 x 4 chunks
now corrects 6 x 6 (reading 8 x 8) and generates 6 x 6, where it corrected
4 x 4 (reading 6 x 6) and generated 4 x 4, and the ring is load-bearing (the
planted break above).
In absolute terms it is 90 ms on the app's default view.

The module grew from 548,809 to 554,359 bytes.

### Aquilo's well tile rewrite, drawn as its expected outcome (#586, 2026-12-04)

When a well is created, its `created_effect` turns the water near it into
snow and ice. All three wells (crude oil, lithium brine, fluorine vent) share
one effect (`space-age/prototypes/entity/resources.lua`, `create_tiles`, at
2.1.23): an inner explosion that sets `snow-lumpy` within radius 1.5, with no
randomness, and an outer `cluster` of seven points at distance 2 plus up to
4 at random, each setting `snow-patchy` within radius 1 and `ice-rough`
within radius 2. Every `set-tile` skips tiles with `ground_tile` or
`resource` in their mask, so only `ammoniacal-ocean`, `ammoniacal-ocean-2`
and `brash-ice` change. The cluster's points come from the surface's own
random generator, the one tree removal draws from, so a preview tile cannot
know them. Since #586 the `all`, `resources` and `rocks` views draw the
expected outcome, as tree removal does (`placement/aquilo_well_tiles.rs`,
applied by `real_surface_window` into `AquiloSurfaceWindow::shown`).

**Measured first, at four seeds.** `scripts/probes/aquilo-well-tile-rewrite`
captures the forced request of the #553 fixture twice per seed, once as
shipped and once with `created_effect` removed from the three wells, and
keeps each well's 13 x 13 neighbourhood in both runs plus every window tile
that differs (`oracle-aquilo-well-tile-rewrite.seed{123456,2024,31337,987654}.json`).
Both runs placed the same wells at every seed. A second run of seed 123456
wrote a byte-identical file.

| map seed | wells within 8 tiles | tiles rewritten in -512..511 |
| ---: | ---: | ---: |
| 123456 | 130 | 2,756 |
| 2024 | 132 | 3,030 |
| 31337 | 115 | 2,588 |
| 987654 | 84 | 1,741 |

**The distance.** A tile counts toward one well only when no other well's
tile is within 6 on both axes, so each share belongs to one well. The odds
of a change, laid out by offset (`calibrate.ts` prints the table), are
highest on the well's own tile and fall off in every direction. The fixed
`snow-lumpy` block is exactly the well's 3 x 3, which a radius of 1.5 around
the well's tile CENTRE gives; around the explosion's nominal offset of (0.5,
0.5), a tile corner, it would cover a 2 x 2 by tile centres. The rest is not
perfectly symmetric (77.9% at (0, -3) against 59.3% at (0, 3), and 80.1% at
(-3, 0) against 72.6% at (3, 0)); why was not looked into. The cluster's
tiles are circles around points scattered in every direction, so the odds
fall off with straight-line distance. The ring is therefore the squared distance
between tile centres, `dx^2 + dy^2`. A square (Chebyshev) ring lumps (2, 2)
and (3, 2) in with (2, 0) and (3, 0), and scores worse on every seed (below).

Per squared distance, water tiles one well reaches, pooled over the four
seeds (unchanged / `ice-rough` / `snow-patchy` / `snow-lumpy`):

| `dx^2 + dy^2` | water tiles | unchanged | ice-rough | snow-patchy | snow-lumpy | changed |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 to 2 (the 3 x 3) | 1,297 | 0 | 0 | 0 | 1,297 | 100% |
| 4 | 586 | 57 | 389 | 140 | 0 | 90.3% |
| 5 | 1,179 | 153 | 768 | 258 | 0 | 87.0% |
| 8 | 600 | 149 | 333 | 118 | 0 | 75.2% |
| 9 | 591 | 162 | 296 | 133 | 0 | 72.6% |
| 10 | 1,198 | 404 | 549 | 245 | 0 | 66.3% |
| 13 | 1,197 | 615 | 411 | 171 | 0 | 48.6% |
| 16 | 600 | 393 | 162 | 45 | 0 | 34.5% |
| 17 | 1,212 | 843 | 287 | 82 | 0 | 30.4% |
| 18 | 603 | 435 | 131 | 37 | 0 | 27.9% |
| 20 | 1,237 | 961 | 231 | 45 | 0 | 22.3% |
| 25 | 1,838 | 1,671 | 167 | 0 | 0 | 9.1% |

The change share by seed, for the rings near the line:

| `dx^2 + dy^2` | 123456 | 2024 | 31337 | 987654 |
| ---: | ---: | ---: | ---: | ---: |
| 4 | 92.8% | 89.9% | 89.3% | 89.1% |
| 5 | 88.6% | 86.4% | 87.4% | 85.5% |
| 8 | 79.7% | 73.6% | 73.7% | 73.7% |
| 9 | 72.2% | 75.1% | 72.6% | 68.9% |
| 10 | 64.0% | 68.9% | 66.7% | 64.4% |
| 13 | 47.1% | 50.7% | 49.0% | 46.8% |

By Chebyshev ring, pooled: 100% at 0 and 1, then 84.8% at 2 (2,365 water
tiles: 359 unchanged, 1,490 `ice-rough`, 516 `snow-patchy`), 55.0% at 3
(3,589: 1,616, 1,387, 586), 19.7% at 4, 2.6% at 5 and 3 of 7,782 tiles at 6.
`calibrate.ts` prints every table per seed.

**The rule** (`WELL_TILE_REWRITE`): every water tile in the well's 3 x 3
becomes `snow-lumpy`; outside it, every water tile at `dx^2 + dy^2 <= 10`
becomes `ice-rough`. Those are the rings whose pooled odds of a change are
above one half, and `ice-rough` is the most common result in each, at every
seed. The rule reads the tiles before any rewrite, so a tile one well's ring
painted is still water to the next well's block, and the block wins.
Leaving any one seed out of the pooling picks the same rings and tile, so
each seed is also scored by a rule it did not shape.

**Three arms against the map a player gets**, by tile name over the 1024
window (`the_rule_against_four_real_surfaces`, run on the game's own
unrewritten tiles and wells):

| seed | (a) no rewrite | (b) the 3 x 3 only | (c) 3 x 3 and ring, shipped | (c) with a Chebyshev ring of 2 and 3 |
| ---: | ---: | ---: | ---: | ---: |
| 123456 | 2,756 | 2,186 | **1,493** | 1,669 |
| 2024 | 3,030 | 2,395 | **1,708** | 1,882 |
| 31337 | 2,588 | 2,054 | **1,450** | 1,624 |
| 987654 | 1,741 | 1,380 | **1,004** | 1,122 |

(c) beats (b) on every seed, with 27% to 32% fewer wrong tiles, which is the
condition it shipped on. In (b) the 3 x 3 painted 636 tiles at seed 123456
and 570 were right; the 66 others are where a neighbouring well's outer
cluster got there first. What (c) still gets wrong is the random part: the
`snow-patchy` share of every ring, the ring tiles the cluster missed, and
the tiles past the ring it reached.

**Which views draw it.** `all`, `resources` and `rocks`, at one tile per
pixel, the views that place the wells; a real surface has the rewrite
wherever it has the wells, whichever entities a view shows. In `all` and
`resources` each well paints its own 3 x 3, so only the ring shows there;
`rocks` shows both. The `terrain` view is unchanged: it runs no entity
generator, so it does not know where the wells are, and it is graded at
levers that place no wells. Other zooms draw no entity and so no rewrite.
At Fast, a tile places no well outside its own chunks, so it also misses
the rewrite of a well just past its edge.

**Grades.**

| test | what | frozen |
| --- | --- | --- |
| `the_rule_against_four_real_surfaces` | the three arms above, by tile name | the table above |
| `every_part_of_the_rule_is_load_bearing` | six changed rules, each worse by name on every seed | e.g. seed 123456: no block 2,037, block `snow-patchy` 2,046, ring `snow-patchy` 2,162, ring `ice-smooth` 2,554, ring to 9 1,542, ring to 13 1,556 |
| `test/wasmAquiloRenderParity.spec.ts` | `all`, `resources`, `rocks` at seed 123456 against the game's entities and the GAME's rewritten tiles: entity pixels, then tile pixels | 0 each; 1,427, 1,427, 1,493 (2,120, 2,120, 2,756 with no rewrite drawn) |
| same | the terrain view is the run with no rewrite: every tile around every well, and the window's colour counts, at seeds 123456 and 987654 | 0 wrong |
| same | seed 987654, `rocks`, tile pixels against the shipped run | 1,004 (1,741 with none) |
| same | the app's 128-pixel tiles stitched against the whole `all` render | byte for byte |
| `the_all_view_is_terrain_plus_both_overlays` (`fmw-wasm`) | `all` is the shared base plus both overlays; the base is now the rewritten tiles, so where `resources` and `rocks` agree but differ from `terrain`, `all` must show that rewrite tile | every pixel; a planted `all` without wells, and one without icebergs, each go red |

Against the full stripped windows (measured once, not committed), our
terrain matched at all 1,048,576 tiles at each of the four seeds, and the
`rocks` view's tile pixels differed from the shipped run at exactly the
Rust counts: 1,493, 1,708, 1,450 and 1,004. No iceberg covers a rewritten
tile at any seed: icebergs stand on land and the rewrite changes only water.

Other frozen numbers that moved: the Fast counts against the real surface
are now 1,437, 1,430 and 1,500 (High's residual plus the same 10, 3 and 7);
the Fast seam count went from 432 to 520; the full preview PNG's
tile-against-tile count went from 1,036 to 2,756 (our `all` view moved 1,821
pixels; 1,745 of them matched the PNG before and 25 match it now; equalling
the rewrite count is a coincidence); 11 of the 14 `aquilo:render` digests
(the two terrain rows and "slider fluorine vent frequency | all" did not
move, the same three as in #553; not looked into). The paced reference now
counts entity pixels only, still 140, 45 and 95.

**Planted breaks, each through the rebuilt module, the Rust rule tests and
the spec:**

| break | Rust (`aquilo_well_tiles`) | spec |
| --- | --- | --- |
| no 3 x 3 block | red (4 tests) | red in `rocks` only: 2,037 tiles against 1,493; seed 987654 1,345; Fast `rocks`; one digest. `all` and `resources` stay green, because the well covers its own 3 x 3 |
| no ring | red (3) | 18 red: 2,120, 2,120, 2,186; seed 987654 1,380; Fast; seams 432; full PNG 1,036; digests |
| block `snow-patchy` | red (4) | red in `rocks` only, as the first row (2,046) |
| ring `snow-patchy` | red (3) | 17 red: 2,096, 2,096, 2,162; seed 987654 1,406 |
| ring `ice-smooth` | red (3) | **nothing**: every spec test stays green |
| ring to `dx^2 + dy^2 <= 9` | red (3) | 18 red: 1,476, 1,476, 1,542; seed 987654 1,040 |
| ring to `<= 13` | red (3) | 18 red: 1,490, 1,490, 1,556; seed 987654 1,050 |
| entities placed on the rewritten tiles | green (they place nothing) | 22 red: entity pixels 2,488, 928, 1,854 |

Two gaps, stated rather than hidden. The `ice-smooth` row: `ice-rough` and
`ice-smooth` share a map colour, so no picture can tell them apart, and only
the Rust test, which grades by name, sees it. And the block is graded by
`rocks` alone in the spec, because `all` and `resources` paint the well over
it.

**What it costs: nothing measurable.** WASM under Node, the 1024 window as 64
tiles of 128 summed on one thread, High, median of 7 interleaved runs, `main`'s
engine at 63d9410 against this one, on hammond:

| view | `main` | this change |
| --- | ---: | ---: |
| `terrain` (code unchanged) | 2,676 ms | 2,882 ms |
| `all` | 5,409 ms | 5,478 ms |
| `resources` | 5,474 ms | 5,475 ms |
| `rocks` | 5,482 ms | 5,411 ms |

The ranges overlap in every row (`all` 4,732 to 5,523 against 4,751 to
5,532), and the `terrain` row, whose code did not change, moved more than
any other, so the differences are noise. The rewrite reads at most 98 tiles per
well (a 7 x 7 for the ring, then again for the block). The module grew from 648,605 to 650,689 bytes.

**What a player's map can still show differently.** A paced game (#589)
rewrites its own random tiles, 2,797 at seed 123456 against the forced 2,756,
and the rule is calibrated on forced requests only. Tiles two wells reach
were left out of the calibration and get the same rule.

### Vulcanus: the terrain graded against a real surface (2026-11-26)

At one tile per pixel on a whole-tile origin, the Vulcanus render now runs tile
correction, as a real surface does and the game's preview does not, so the
terrain under every view is what a player's map shows. The module is
`crates/fmw-noise/src/tiles/vulcanus_correction.rs`; `render_vulcanus` calls
it. The target is `get_tile` on a real surface, the same rule Eric set for
Gleba.

**Against the real surface**, 256 x 256 tiles around spawn, map seed 123456,
derived surface seed 1249936247, the ore controls at size 0 as the preview
capture had them (`oracle-vulcanus-real-surface.seed123456.json`):

| step | tiles wrong (by name) | pixels wrong (map colour) |
| --- | ---: | ---: |
| raw argmax (what the preview PNG shows) | 2,053 | 1,814 |
| tile correction, layers only | 217 | 217 |
| plus the may-touch rule (`allowed_neighbors`) | **1** | **1** |

- **Layers.** `VulcanusTile::layer` is the game's effective layer, read back at
  runtime. Lava (`water-overlay`, 86) and lava-hot (`water`, 69) sit far below
  the ground tiles (`ground-natural`, 184 to 202).
- **Tiles that may not touch.** Lava and lava-hot allow only each other, so
  lava against ground fails the consistency check before any layer test
  (`Neighbours` in `tiles/correction.rs`, the design the Nauvis port read from
  the binary). The game's replacement search finds no path out of that pair,
  in its own tile list or in ours, so lava and ground never replace each other;
  without the rule the layer checks turn ground into lava along one-wide
  strips, the 217 above.
- **The last tile is order, not the pass.** At (-127, 95) we draw lava-hot and
  the capture lava. Corrected in the order the game queues the tasks for that
  request (`MapGenerationManager::request`, decoded by the Fulgora port:
  each requested chunk first asks for its 3 x 3 one stage lower, so one
  request corrects the 5 x 5 around it), both committed captures match at
  every tile, the radius one and the one-at-a-time `-each` one
  (`the_games_request_order_reproduces_both_captures`). An uncommitted capture
  of the whole 1024 x 1024 window (one radius-18 request,
  `realsurface.local/real-vulcanus-1024-radius18.json`) has lava-hot at
  (-127, 95), like the render; the render differs from it at 3 of 1,048,576
  tiles, all at its left edge, and the request order takes that to 0. The
  render keeps columns order: it cannot know what a game requested, and
  columns order agrees with the request order away from a request's edge.
- **No ties.** No two tiles share the winning score anywhere in the 1024 x 1024
  window (closest 2.4e-7), so the listing-order argmax needs no tie order.
- **Margin.** One chunk, as Gleba: none leaves 79 tiles wrong, two changes
  nothing. Tiled renders (128- and 100-pixel tiles) stitch to the whole one byte
  for byte.

**What moved.** The preview PNG is now a reference: the render differs from it
at 39,950 of 1,048,576 pixels, where correction changed a colour, and inside
the fixture window exactly where the real surface differs from it, plus the one
order tile. Eleven tier-3 rows moved, all at one tile per pixel on a whole-tile
origin (the 64 x 64 window at the origin in every view, and two ore windows in
the resource view); in each, every moved pixel is a terrain pixel correction
changed, and no overlay pixel moved. The overlay counts (rocks, cliffs, ore,
composite) did not move. No tier-2 fold moved: correction is a render step.

**What it costs.** The render goes through `correct_window` (lazy raw reads,
no-op walks skipped, from the Aquilo port). Node, one thread, median of three
interleaved runs on hammond with other sessions running; "eager" is the first
version of this port, which read every raw tile of the margin and ring:

| render | raw argmax | eager correction | `correct_window` |
| --- | ---: | ---: | ---: |
| 1024 x 1024 `all`, 64 tiles of 128 px, the four ore controls at size 0 | 25.7 s | 84.3 s (3.3x) | 51.9 s (2.0x) |
| the same, `terrain` | 18.8 s | 76.8 s (4.1x) | 45.0 s (2.4x) |
| one 256 x 256 terrain render | 1.16 s | 2.65 s (2.3x) | 1.88 s (1.6x) |

**The first row is not the app's default view.** It was measured with the
ore controls at size 0, as the real-surface capture had them, so it has no ore
overlay. Re-measured on 2026-11-26 (same method): that setting gives 53.1 s,
and the app's own default, ores on, gives 92.0 s at 128-pixel tiles and 68.6 s
at 256. The ore overlay was the other half of the render (39.0 s at 128 px,
31.1 s at 256), and it now goes through two projections; see "The ore overlay
reads projections" below.

The eager and lazy renders are byte-identical over the whole app view, in both
views. What is left is mostly the raw tiles of each tile's margin: a 128-pixel
tile (4 x 4 chunks) corrects 6 x 6 chunks, so it reads about 2.25 times its own
tiles, at about 18 microseconds per raw Vulcanus tile. Measured with a counter
on the raw reads (2026-11-26): a 128-pixel tile reads 38,200 raw tiles for its
own 16,384, a 256-pixel tile 104,800 for 65,536, and the whole 1024 window as one
piece would read 1,191,000.

**The worker pool does not divide these times by its worker count.** Measured
in Chrome with no DevTools attached, on hammond (6 performance cores with two
threads each, plus 4 efficiency cores): a 256-pixel Vulcanus tile that takes
4.4 s alone takes about 7 s while 14 others run beside it, so 15 or 16 workers
run about 9 times faster than one thread at best, not 15 times. The 256-pixel
grid also gave 16 tiles to 15 workers, so the 16th tile ran alone at the end:
10.3 s against 7.6 s with 16 workers. The app now picks its tiles from the pool
size; see "The tile plan follows the pool" below.

**Do not time a render through a browser that has DevTools attached.** Under
chrome-devtools-mcp the same tile took 8.5 s instead of 4.2 s, because V8 runs
WebAssembly in its debug tier while a debugger is attached.

**The zoomed-out overlays** still read the raw argmax; their cliff and lava
tests only ask lava or not, which correction never changes. At one tile per
pixel the entities read the corrected tiles (see "Vulcanus: the entities a real
surface has" below).

**Tier 3** is the real-surface block of `test/wasmVulcanusRenderParity.spec.ts`
(1 pixel, at (-127, 95); the PNG window differs from the render at 1,815 pixels,
exactly its 1,814 against the real surface plus that tile; tiled renders stitch).
Tier 1 grades the same window by name in `vulcanus_correction.rs`.

**Planted breaks, each turning a frozen count red.** Planted in the shipped
render and run through tier 3: no may-touch rule (1 to 217 pixels; the PNG
check 1,815 to 1,808), and no margin (1 to 72 pixels, and the 128-pixel tiled
render no longer stitches). In tier 1: poison on the argmax (1 to 64,368 by
name), and the `-each` capture corrected in columns order instead of its own
row order (0 to non-zero).

### Vulcanus: the entities a real surface has (#22, 2026-12-24)

At one tile per pixel on a whole-tile origin, the `rocks`, `resources`, `cliffs`
and `all` views now draw what the game's own per-chunk generator places
(`VulcanusRealSurface` in `render.rs`, `placement/vulcanus.rs`), as Nauvis,
Gleba and Aquilo do. Before, rocks and geysers came from a salted roll with the
right density and the wrong places: 477 of the game's 4,721 rocks and 4 of its
78 geysers were on the right tile. Now every one is. The rules and the replay
counts are in `docs/noise/entity-generation-NOTES.md`, "Vulcanus (2026-12-24)".

Crater rings, chimneys and trees are placed, since they share the stream and
block the rocks, but no view draws them. A zoomed-out render keeps the old
overlays.

**The terrain moved with it.** `vulcanus_metal_tile` is tungsten's probability,
so on the chunk grid it now holds the ore's own `random_penalty` draw. Terrain
wrong in the default window: 535 to 3 of 1,048,576.

Wrong pixels against two 2.1.28 real surfaces (1024 x 1024, seed 123456), and the
time for the app's 15 worker tiles run one after another on one thread in Node
on hammond, one run each. `moved` has five sliders changed. The old engine gave
the same pixels at either accuracy.

| view | default: before | Fast | High | moved: before | Fast | High | time: before | Fast | High |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| terrain | 535 | 3 | 3 | 1,496 | 45 | 45 | 31.7 s | 13.3 s | 13.2 s |
| rocks | 49,072 | 1,636 | 34 | 56,731 | 2,018 | 103 | 35.4 s | 8.7 s | 18.9 s |
| resources | 1,608 | 971 | 3 | 6,023 | 980 | 2 | 41.1 s | 8.7 s | 18.9 s |
| cliffs | 46,708 | 4,283 | 14 | 74,951 | 5,505 | 2 | 34.6 s | 8.7 s | 19.0 s |
| all | 92,816 | 4,870 | 44 | 127,771 | 6,375 | 103 | 47.1 s | 8.7 s | 19.0 s |

- **Most of the old cliff count is paint, not position.** The old overlay drew
  each cliff as a 4 x 4 block; the new one fills its collision box, as the
  game's map does.
- **It is faster because the biomes are shared.** The tile program evaluated
  the biome chain eight extra times a tile, once per ore favorability. It now
  runs once (`VulcanusResources::eval_with`), bit for bit the same.
- **What High still gets wrong** is mostly the rocks and cliffs demolishers
  crush, which are not modelled, plus a few tiles at the window's edge. The
  table also counts one pair of cliffs near (174, 340), which the port gets
  right since 2026-12-25. An entity search reads a grid of 2 by 2 tile cells,
  and a tilted cliff's bounds can stop 1/256 tile short of a cell line that its
  box touches. `cliffs::collision::entity_boxes_meet` is the test for any check
  between entities where one may be a cliff, on every planet that has them. Against
  our own terrain, the default window's High counts went from 11 to 0 for
  `cliffs` and from 42 to 31 for `all`.
- **Another seed grades the same.** Map seed 987654321, never used while
  building this, at default settings and with five other slider values, graded
  with no change to the code. Wrong pixels, before / Fast / High: terrain
  676 / 0 / 0 and 1,746 / 1 / 1; rocks 55,551 / 1,459 / 25 and
  56,216 / 1,500 / 23; resources 1,433 / 720 / 0 and 3,207 / 752 / 1; cliffs
  54,776 / 4,798 / 98 and 48,238 / 3,757 / 21; all 105,853 / 5,438 / 123 and
  99,768 / 4,376 / 43.
- **A one-chunk correction margin is not always enough.** 43 of the moved
  terrain's 45 are one worker-tile seam near (-1210, -1330): the whole window
  in one piece has 2 wrong. The old engine had the same 43.

`test/wasmVulcanusEntityParity.spec.ts` freezes a 512 window of each capture at
both accuracies.

### Vulcanus's three tile gates against the game's data (#369)

Cliffs, rocks and geysers each refuse `lava` and `lava-hot`, and each for its own
reason. **Keep them as three gates.** `placement/vulcanus_tile_gates.rs` holds one
test per gate against `oracle-vulcanus-tile-gates.json`, the prototypes' collision
layers and tile lists read at runtime. A planted change in one gate turns only
that gate's test red. The fixture is one version's data, so when the game version
moves, run `scripts/probes/vulcanus-tile-gates/capture.ts` again and then the
tests. Its README has the commands and the table of reasons.

### The ore overlay reads projections (2026-11-26)

`paint_vulcanus_resources` used to call the whole resource layer
(`VulcanusStack::resources`) twice over: once per pixel for the three solid
ores, and once per tile of every chunk the geyser roll resolves. The geyser
roll resolves whole chunks, so a 1-pixel halo pulls in a full ring of them: 100
chunks for an interior 256-pixel tile against its own 64, and 36 for a
128-pixel tile against 16. The whole layer also evaluates four favorabilities,
the sulfur cones, the sulfur spots and the patch noise, none of which a solid
ore reads, and the three solid ores' cones and spots, none of which the geyser
reads.

Both passes now read a projection: the solid ores `ore_regions` (the existing
fast path the ore -> cliff rejection uses), the geyser
`sulfuric_acid_region_patchy`. Each projection calls the same helpers the full
layer does, and each has a raw-bits twin test against it in
`expressions/vulcanus_resources.rs`
(`the_ore_region_projection_agrees_with_the_full_eval_bit_for_bit`,
`the_geyser_patchy_projection_agrees_with_the_full_eval_bit_for_bit`).

- **Output: unchanged.** The 1024 x 1024 app view stitches to the same bytes
  as before at 128- and 256-pixel tiles, in the `all` and `resources` views.
  No frozen count moved.
- **Cost:** Node, one thread, sum over the tiles of the app view, medians of
  two interleaved runs: `all` 68.4 s to 46.9 s at 256-pixel tiles (31% less)
  and 92.1 s to 63.9 s at 128 (31%); the `resources` view 62.6 s to 40.7 s
  at 256.
  In Chrome with 15 workers the 256-pixel render went from 10.3 s to 7.0 s,
  and with 4 workers from 19.3 s to 13.2 s.
- **Poison still reaches the geyser.** Under `--features poison` the geyser
  probability over a 64 x 64 window changes at every position, and the
  placements over a 512 x 512 window go from 56 to 29,567: the projection
  reaches the same `basis_noise`, spot and `f64_result` hooks the full layer
  does.

### The tile plan follows the pool (2026-11-26)

The app used to cut the 1024 x 1024 preview into a fixed grid of 256-pixel
tiles, 16 of them, and before that 128-pixel tiles, 64. Every tile of the
preview costs about the same (Vulcanus's 16 took 4.10 to 4.50 s each on one
thread, its 64 took 1.29 to 1.61 s), so a grid only fits a pool whose size
divides the tile count. On a 16-thread machine the pool was 15 workers and the
16th tile ran alone while 14 workers idled; on 8 threads it was 7 workers and
three waves of 7, 7 and 2.

`planForPool` (`src/noise/preview/tiling.ts`) now makes one tile per worker, at
least four, of about the same area: rows as tall as their share of the tiles,
the row count chosen so the largest tile plus its correction margin is
smallest, and every cut moved to the nearest chunk boundary. The order of
dispatch does not matter once the count fits (longest-first on the 128-pixel
grid was within 1% of row order). The pool itself is unchanged: one worker
per core less one (`defaultPoolSize`).

**Candidates**, Vulcanus `all` with the projected ore overlay, headless Chrome
with no DevTools attached, hammond, medians of 3 interleaved runs:

| workers | 256-pixel grid (16 tiles) | one tile per worker | two tiles per worker |
| ---: | ---: | ---: | ---: |
| 16 | 5.12 s (the same plan) | 5.12 s | |
| 15 | 7.11 s | 5.57 s | 6.28 s |
| 7 | 9.60 s | 7.42 s | 8.40 s |
| 4 | 13.25 s | 11.12 s | 12.27 s |

Nauvis gave the same order: 1.07 to 0.89 s at 15 workers, 1.55 to 1.31 s at 7,
2.20 to 1.94 s at 4. A pool of one worker per core (16 here) was about 7%
faster again on both planets, with the main thread's worst timer delay during
a render at 1 to 3 ms either way, but the pool size was left alone: it also
sizes the Island Finder's pool, and the main thread keeps its core.

**Two caches had to grow with the tiles.** Aquilo and Gleba keep the terrain
fields correction evaluated for their entity passes, capped so a large window
does not hold hundreds of megabytes. The caps were sized to 256-pixel tiles
(Aquilo 64 chunks, Gleba 100 with its ring), so the larger tiles of a smaller
pool fell back to evaluating the terrain twice: at 15 workers Aquilo drew in
0.36 s against 0.29 s on the old grid, and Gleba in 1.16 s against 1.01 s. The
caps now cover the largest tile any pool gets, a 512-pixel quarter (Aquilo 256
chunks, about 41 MB; Gleba 324, about 13 MB). The output does not change.

**Before and after**, all five planets, `all`, the same method, on Rust
1.100.0 builds. "main" is main's engine on the 256-pixel grid, "ore" adds the
projected ore overlay (the commit before), "now" is this engine on one tile per
worker. 15 workers is the app's pool on a 16-thread machine:

| planet | workers | main | ore | now | hash, all three |
| --- | ---: | ---: | ---: | ---: | --- |
| Nauvis | 15 | 1.20 s | 1.21 s | 0.97 s | `76dd8071` |
| Nauvis | 4 | 2.21 s | 2.21 s | 1.93 s | `76dd8071` |
| Vulcanus | 15 | 10.62 s | 7.14 s | 5.62 s | `5cddf4cd` |
| Vulcanus | 4 | 19.36 s | 13.31 s | 11.09 s | `5cddf4cd` |
| Gleba | 15 | 1.02 s | 0.98 s | 0.81 s | `ff754c4a` |
| Gleba | 4 | 1.95 s | 1.94 s | 1.36 s | `ff754c4a` |
| Fulgora | 15 | 1.01 s | 0.94 s | 0.80 s | `31c75a4d` |
| Fulgora | 4 | 1.93 s | 1.92 s | 1.69 s | `31c75a4d` |
| Aquilo | 15 | 0.30 s | 0.29 s | 0.26 s | `ae420297` |
| Aquilo | 4 | 0.57 s | 0.57 s | 0.48 s | `ae420297` |

The hash is FNV-1a over the stitched 1024 x 1024 RGBA image, from the bench
page, so equal hashes mean the same bytes in every arm.

**Graded by** `test/tiledEqualityAppGeometry.spec.ts` (Nauvis, Gleba, Fulgora,
Aquilo) and `test/tiledEqualityAppGeometryVulcanus.spec.ts`: the plans of 15
and 7 workers, the two irregular layouts, in a window of the preview that holds
most of their cuts (`test/appPlanSeams.ts` says why a window grades them
exactly). Two planted breaks each turned it red: the overlay sweep halo left
off (Nauvis, 15 pixels at the x = 192 seam), and Vulcanus's correction margin
set to 0 (266 pixels).

### Current tier-1 counts

**`crates/fmw-noise/src/fixtures.rs` is the authority, and the tables live in
`docs/rust-wasm-port-history.md`.** Do not copy a count back into this file. It
has gone stale twice, and a number written in two places is a number that can
disagree with itself. What stays here is the part that is a RULE rather than a
record.

- **Freeze the three BUCKETS, not the headline, wherever a basement or a clamp
  dominates.** The enemy-base field is the worked case: it bottoms out at -1000,
  so a position no cone reaches sits near -1007, where one f32 ULP is about
  6e-5 - larger than the whole residual, and therefore exact for free. Nearly
  the entire headline count is that. Where the field is actually doing something
  the port matches 2 of 406. A single frozen headline goes green on badly wrong
  cone arithmetic, and moves when a recapture shifts the basement/live split.
  This is the "a clamp flatters it" rule with a basement instead of a clamp.
- **A gate result needs an anti-vacuity control frozen beside it.**
  `cliffiness_nauvis` is `(main_cliffiness >= cliff_cutoff) * 10` and scores
  0 gate mismatches of 1024 at both seeds - the strongest tier-1 result any
  Nauvis field has apart from `temperature`. That means nothing on its own,
  because a constant-0 port also produces no mismatches on the zero side. The
  non-zero count is frozen next to it for that reason.
- **When a fixture is FULLY ON-GRID the snap is the identity, so assert that
  rather than applying a snap that buys nothing.** Pin BOTH arms anyway: "the
  snap is the identity" is a claim about ANSWERS, and an off-grid count of 0
  only counts positions.
- **A hand-maintained count table DRIFTS, and nothing was asserting it.**
  `test/captureGrid.ts` had drifted in four rows at once - two tree rows and two
  `oracle-rock-density` rows - each off by one or two in BOTH arms of its
  fixture and in the same direction, which is the signature of the port having
  moved since the table was taken. All four are frozen on the Rust side now,
  snapped and raw. That is the general remedy: freeze it in a test, or do not
  write it down.
- **The resource layer has no exact count at all** - see "When the exact-match
  count degenerates" above.
- **Assert an EXACT count rather than a bound wherever byte-identity makes one
  possible.** Vulcanus's whole-image comparison against the game's own 1024x1024
  PNG is frozen exactly for that reason, not bounded.
- **A bound reported #279's Vulcanus work as a REGRESSION, which is #162 with
  the sign flipped.** Four resource fields went from about 600 to about 1000
  exact of 1085 while one worst residual tripled and tripped a 3e-5 bound - a
  bound that was two ULPs at the outlier's own magnitude. Those four assertions
  are frozen exact counts now with the residual kept underneath, and the
  replacement was proven strictly stronger by planting: un-narrowing the calcite
  radius drops the count 969 -> 669 while the residual bound passes unchanged.

### The ABI

**The request layout is at v3 and is per-planet.** A 64-byte common prefix
declares `params_bytes`, then a per-planet block follows:

| planet   | block | request |
| -------- | ----- | ------- |
| Aquilo   | 128   | 192     |
| Gleba    | 88    | 152     |
| Fulgora  | 80    | 144     |
| Nauvis   | 536   | 600     |
| Vulcanus | 312   | 376     |

**v3 added one word to the prefix: `u32 accuracy` at offset 56** (0 = High,
1 = Fast, see "Fast and High" below), then four bytes of padding so the blocks
still start on an 8-byte boundary. The prefix went 56 -> 64 and every block
moved by 8, which is why this one bumped `ABI_VERSION` from 2 to 3 where a
block growing at its end does not. Any other value is `BadAccuracy` (status
7). The TypeScript writer defaults an omitted accuracy to High, so every spec
that builds its own request grades the High render; the app always sends its
setting.

**Nauvis is the largest, so `REQUEST_BYTES` is 600.** Do not quote that table
from here - it has gone stale once already, because a block grows whenever an
overlay lands. The constants are declared in three places that must agree, and
reading all three at once is both the current answer and the check that they
have not drifted:

```bash
grep -n '_BYTES' crates/fmw-wasm/src/abi.rs src/noise/wasm/request.ts \
  test/fixtures/verify-wasm-request.py
```

**A planet block can grow with NO version bump, and that is the split working.**
Vulcanus's has grown twice (248 -> 280 for the cliff view, 280 -> 312 for the
overlays), Fulgora's twice (#363, 48 -> 64, for `control:scrap:frequency` and
`:size`; #400, 64 -> 80, for the two `fulgora_cliff` sliders), and Nauvis's eight times (64 -> 96 -> 144 -> 160 -> 232 -> 376 -> 512
-> 520 -> 536, #339 appending the spawn list and then the starting-area radius,
the enemy field's `20 / radius` term, and #486 the elevation and the override
bits).
`BadParamsLength` refuses a writer whose declared length disagrees. **A version
bump is for a change to the COMMON prefix**, which every planet reads.

**A new view code is not a layout change either.** #581 added
`VIEW_TOWER_SCORES = 13` (Gleba only, a data view: see "Gleba agricultural
towers") with `ABI_VERSION` still 3. A module that does not know a code
refuses it with `UnsupportedPlanetOrView`, so an old module and a new writer
fail loudly rather than drawing the wrong thing.

**Blocks are append-only.** Fulgora's two scrap sliders sit AFTER the trig
rather than beside the two island sliders, because grouping them with the other
controls would have moved the trig block, whose offsets every existing reader
already knows.

**`REQUEST_BYTES` is a `max`, not `COMMON_BYTES + VULCANUS_PARAMS_BYTES`.** Both
sides had it written the second way, which was correct while Vulcanus's block
was the largest, and went silently wrong the moment Nauvis's overtook it in
#335 - the failure being a scratch buffer too small, which surfaces as a
truncated request rather than as a size error. The Rust test asserts the PROPERTY (the
capacity equals the largest request) rather than repeating a literal. A Nauvis
request sat BETWEEN the other two through its first five sizes, which is what
makes "the encoder returns a LENGTH, not the capacity" a real statement rather
than a two-case coincidence.

**Nauvis carries ONE world box; Vulcanus carries TWO; trees need none.** Which
overlays need one is not guessable. The terrain view paints one pixel per pixel.
Trees read a one-cell border of their own FIELD rather than of the image, so a
tiled render matches an untiled one with nothing widened - the only one of the
five like that. Rocks do read the image and their mark is a symmetric 3x3, so
one box covers it exactly. **Two overlays with different-SHAPED marks need TWO
boxes**: Vulcanus sends both `cell_query_box` and `placement_sweep_box`, because
the cliff block spans `px - 2 ..= px + 1` so its halo is asymmetric and its two
directions cross. Both are SENT rather than derived, because each needs the FULL
image's geometry, which the prefix does not carry and only the tiled renderer
knows. Nauvis's cliff overlay needs its own second box for the same reason.

**The module does NOT default the scrap sliders**, and `FulgoraParams`'s
`Default` gives 0 rather than the neutral 1 on purpose, so a writer that forgot
them renders visibly wrong rather than plausibly right. The single place an
absent slider becomes 1 is `writeFulgoraParams` in `src/noise/wasm/request.ts`.
Do not add a second.

**`VIEW_SCRAP_FOOTPRINT` is not the scrap overlay**, and #363's issue body was
written believing it was. The footprint view paints every tile where the
probability is positive; the `all` composite paints the subset a placement ROLL
accepts. Measured over a 128x128 window at seed 123456: 708 footprint tiles
against 177 placed, so substituting one for the other moves 531 pixels. The
footprint is deliberately not a roll, because diffing rolled pixels against the
game's drawn pixels measures the salt rather than the model.

**Errors return a status code and never trap.** A trap would poison the instance
for every later request in that worker; a spec sends a bad magic and then
renders successfully through the same instance.

**Trig crosses as VALUES computed in V8**, never computed in the module (#270).
Nauvis carries none, because it is the one planet free of transcendentals.
Since #531 those values are the GAME's own sin/cos polynomial
(`src/noise/gameTrig.ts`, and `vm_sin`/`vm_cos` in `eval/math.rs` for tier 1),
not `Math.sin`: the game's `sin` is not libm, and a correctly rounded f32 sine
is one ULP away from it on about 5% of inputs. The bearings feeding it are
graded against the game on 606 seeds (`test/bearingChain.spec.ts`).

`test/fixtures/wasm-request.v3.json` pins the encoding for all five planets
(Aquilo and Gleba were added in #454; the Nauvis and Gleba arms are Fast and
the other three High, so it holds both accuracy codes). It is declared under
`notFixtures` because it is our own ABI rather than Factorio
ground truth, and its bytes are checked by
`test/fixtures/verify-wasm-request.py` - **a third implementation, not the
writer under test** - so a future version is re-verified the same way rather
than regenerated from the encoder.

Two lessons from that checker, and both generalise past it:

- **A property check is not a structural check.** The checker cannot reproduce
  the Fulgora and Vulcanus trig values, since those are the game's own sin/cos
  polynomial (`src/noise/gameTrig.ts`, #531) computed in V8, so it checked each
  pair for `sin^2 + cos^2 = 1` instead. That
  property **passed a planted swap of two bearings** - rendering a plausible
  planet with its biomes rotated - because a property is invariant under
  permutation. It now also recovers each angle with `atan2` and checks it
  against the offset the game's Lua gives it. **Ask what your property is
  invariant under, and plant that.** Aquilo is the exception: its arm's trig
  bytes ARE the script's own copy of the game's sin/cos polynomial (`game_poly`;
  they were Python's libm sine and cosine until #531, which sit one ULP from the
  game on about 5% of inputs), and they equal V8's, so the checker also compares
  them to 2e-7.
- **Check that a structural claim's DATA instantiates it.** Nauvis's check is
  "distinct scalars at distinct offsets", which was sound - and the committed
  request carried only two distinct values across its eight fields, five `1.0`
  and three `0.0`, so a swap of `moistureFrequency` and `auxFrequency` read back
  correct and passed every assertion. The fixture uses twelve distinct values
  now, and both checkers ENFORCE distinctness rather than assuming it.

Of eleven breaks planted against Vulcanus's two boxes, ten are caught by the
per-edge value check. The eleventh is not: **a halo one tile wider on the low x
side, with the request edited to agree, passes every value check**, and is
caught only by asserting the placement halo is symmetric about the pixel box.
The structural checks (four distinct edges, not inverted, no edge shared between
the boxes) caught none of the eleven and constrain the FIXTURE.

### The order the map draws in (#535)

Entities of two kinds can share a tile, so a render has to say which one shows.
At one tile per pixel the app draws a real surface, so it follows the game's own
map (`Chart::chartChunkInternal`), not the preview. `crates/fmw-wasm/src/chart.rs`
has the rule, and every planet's real-surface render goes through it. In short:

- The map has **no layers**. It walks a chunk's 2-tile cells column by column
  and draws each entity at the first cell its box touches, so the entity that
  starts further right, then further down, is on top. Inside one cell the oldest
  is on top.
- An entity that reaches into the next chunk is drawn again there, by that
  chunk's own cells.
- Enemies are drawn last.
- A solid ore is left out of every other cell. The app fills those gaps, and in
  them the ore goes under everything else.

Until 2026-12-25 each planet painted in a fixed order of kinds. Against charts of
the four cliff planets (512 by 512 tiles round spawn, seed 123456), the change
brought 611 pixels to the game's colour and took 7 away from it. In those 7 the
app showed a cliff and the map a rock, because the cliff's own tiles were wrong;
the next section has that rule.
On Aquilo (1024 by 1024), 21 of 21 pixels that changed now match.

**The `all` counts against captured entities went up, and nothing moved.** The
entities the ores' or stone's removal roll gets wrong used to lie hidden under
ore, stone or rock, and some now show. On Nauvis, every pixel the `all` view gets
wrong is wrong in a single-kind view too (checked on the default map, the
resources arm and the five map types). High, old -> new: Nauvis default 75 -> 124,
resources arm 67 -> 147, lakes 3 -> 6, island 51 -> 60, lakes-preset 5 -> 11,
island-preset 65 -> 83, ribbon 0 -> 1; Gleba 4 -> 6 on the plants arm and 5 -> 7
on the map a player gets. Sections above quote the counts of their own date.

**The map blends in RGB565 and the app in 8 bits**, so a blended pixel can be one
or two steps off; `wasmChartDrawOrder.spec.ts` allows that much. The specs that
compare a render with a captured entity list paint the list through
`test/chartOrder.ts`, a second writing of the rule.

Zoomed out, nothing changed: those passes draw marks, not a surface, and keep the
preview's order (cliffs first).

### The tiles a cliff covers (#84)

The map paints a cliff over the bounds of its turned box: `floor` of the low edge
to `ceil(high) - 1` (`ChartingInterface::drawRectangle`, 2.1.28, 0x211ecf0). The
bounds come from `BoundingBox::getAABB` on the box where the cliff stands
(`Chart::chartChunkInternal`, 0x23932d9), the same call the collision test makes.
It truncates the box's centre **toward zero**. So for the 16 corner orientations
the bounds sit up to 2/256 of a tile apart on the two sides of the origin, and
many of them lie within 1/256 of a tile line. Seven orientations cover different tiles
for it. Where x is negative, `east-to-south`, `south-to-east`, `none-to-east` and
`east-to-none` cover one column less on the left. Where y is negative,
`east-to-north` and `north-to-none` cover one row more at the bottom. Where x is
negative and y positive, `none-to-west` covers one row more at the top.

Until 2026-12-25 the app used one table for every position, printed at the cell
(2, 2.5), so all of it was right only where x and y are both positive. The specs painted
the game's cliffs from a copy of the same table, so they agreed with it. Only the
game's own map could show the error. Tiles in a cliff's colour, over whole
windows and away from other entities (`cliff-tiles.ts` in
`scripts/probes/chart-draw-order/`):

| planet   | map seed | window | cliffs | now: right | only ours | only the map's | one table: right | only ours | only the map's |
| -------- | -------- | ------ | -----: | ---------: | --------: | -------------: | ---------------: | --------: | -------------: |
| Nauvis   | 123456   | 512    |     23 |         57 |         0 |              0 |               57 |         0 |              0 |
| Nauvis   | 777001   | 1024   |    822 |      7,327 |         0 |              0 |            7,309 |       112 |             18 |
| Vulcanus | 123456   | 512    |  1,689 |     14,247 |         0 |              0 |           14,069 |        86 |            178 |
| Vulcanus | 777001   | 1024   | 10,091 |     79,971 |         0 |              0 |           79,077 |     2,223 |            894 |
| Fulgora  | 123456   | 512    |    915 |      7,808 |         0 |              0 |            7,733 |       264 |             75 |
| Fulgora  | 777001   | 1024   |  3,021 |     27,157 |         0 |              0 |           26,866 |       601 |            291 |
| Gleba    | 123456   | 512    |    536 |      5,407 |         0 |              0 |            5,340 |       121 |             67 |
| Gleba    | 777001   | 1024   |  2,644 |     26,419 |         0 |              0 |           26,000 |       410 |            419 |

The rule was read from the binary and fitted to neither window. The collision and
removal tests always used the real position, so no cliff moved: only the drawing
changed.

**Frozen counts that moved with it.** No High count did. The Fast counts moved by
one or two, up or down, because Fast gets the same cliffs wrong as before and they
now cover the map's tiles: Nauvis `cliffs` 128 -> 126, `all` 449 -> 447, far
1,119 -> 1,121, default `cliffs` 128 -> 126 and `all` 567 -> 565; Gleba 1,719 ->
1,721; Vulcanus `cliffs` 440 -> 438 and `all` 488 -> 486, moved 748 -> 750 and
932 -> 930; Fulgora `all` 109 -> 110. The Fast seams went from 227 to 224 on Nauvis
and from 2,095 to 2,085 on Gleba. Ten tier-3 rows moved, all at one tile per pixel
in windows that reach a negative x or y: six of Fulgora's `all`, and Vulcanus's
`cliffs` and `all` at the origin, two rows each. With both engines side by side,
every pixel that differs is one where a cliff came or went. The Vulcanus origin
window's cliff pixels went from 419 to 431 and its `all` pixels from 839 to 847.

### Fast and High (#589)

The app's preview has one global setting beside it, **Accuracy**, kept in
`src/store/ui.ts` under `fmw.accuracy` and saved at once like the Debug flag.
It has three choices: **Fast, then High** (the default since 2026-12-26), **Fast
only** and **High only**. The first is the panel's own doing (see "Fast, then
High" below). The engine knows two accuracies, `fast` and `high`, and every
request carries one of them in the prefix's `accuracy` word. The panel shows the dropdown, and
re-renders when it changes, only for the planet and view pairs that read it
(`ACCURACY_VIEWS` in `src/model/planetCapabilities.ts`, the one list the
dropdown, the note and the watcher share). The stored preference is kept when
the control is hidden.

**Only the real-surface entity paths read it**: Gleba's `trees`, `resources`,
`cliffs`, `enemies` and `all`, Aquilo's `resources`, `rocks` and `all`,
Vulcanus's `resources`, `cliffs`, `rocks` and `all` (#22), Fulgora's
`resources` and `all` (#400), and
Nauvis's `trees`, `cliffs`, `resources`, `rocks`, `enemies` and `all` (#16 slices 1 to 4), at one tile per pixel (`RealSurfaceReach` in `crates/fmw-wasm/src/render.rs`).
Terrain and every other view draw the same pixels at either setting; the
parity specs check terrain is byte-identical.

- **High** is the graded render, unchanged: the window's chunks plus the
  planet's ring of chunks, corrected with its margin, so a worker tile stitches
  to the whole render byte for byte. Every parity spec grades High.
- **Fast** places the window's own chunks only, with no ring and no correction
  margin. Evaluating the tiles that correction reads is most of an entity
  tile's time (the correction rules themselves are 2 to 12%), and the ring and
  margin make a tile correct 2.2 times its own area at 15 workers and 1.6 times
  at 4, so dropping them roughly halves a render.

What Fast gives up, frozen in the parity specs against the same real-surface
fixtures (1024 window, seed 123456), with High beside it. Since #586
Aquilo's are graded against the map a player gets, wells' tile rewrite
included, so High carries the rewrite's residual and Fast's own cost is
still 10, 3 and 7 pixels:

| planet, view                   | Fast px | High px |
| ------------------------------ | ------: | ------: |
| Gleba `all`, map a player gets |   1,721 |       7 |
| Aquilo `all`                   |   1,437 |   1,427 |
| Aquilo `resources`             |   1,430 |   1,427 |
| Aquilo `rocks`                 |   1,500 |   1,493 |
| Nauvis `trees`, trees arm      |     307 |       0 |
| Nauvis `rocks`, trees arm      |      35 |       0 |
| Nauvis `all`, trees arm        |     329 |       0 |
| Nauvis `trees`, default map    |     405 |     104 |
| Nauvis `cliffs`, default map   |     126 |       0 |
| Nauvis `all`, default map      |     565 |     124 |
| Nauvis `enemies`, enemies arm  |       8 |       0 |
| Nauvis `all`, enemies arm      |     329 |       0 |
| Nauvis `resources`, resources arm |    8 |       0 |
| Nauvis `all`, resources arm    |     470 |     147 |
| Nauvis `resources`, oil arm    |       7 |       0 |
| Nauvis `all`, oil arm          |   1,075 |       0 |

Vulcanus's and Fulgora's are counted on the app's own 15 worker tiles, seams
included, so they are in "Vulcanus: the entities a real surface has" and
"Fulgora: the entities a real surface has" above and not in this table.

And the seams: cut into the app's tiles, a Fast render no longer stitches to
the whole Fast render. Gleba's sixteen 256-pixel tiles differ from it at
2,085 pixels (0.20%), Aquilo's sixty-four 128-pixel tiles at 528 (0.05%; 520 before #535, 432 before #586),
and Nauvis's sixteen 256-pixel tiles at 1,278 (`trees`), 155 (`rocks`) and 224 (`cliffs`).
#606 lowered every Fast count that draws cliffs: Fast used to place a ring of
cliff cells with no tiles under them, which trimmed the cliffs at its edge.
High stitches to 0 on all three. The frozen Fast counts in the table above
are for one whole 1024 window against the reference. The app also renders in
worker tiles, and those tiled renders differ from the whole Fast render at the
seam counts just given. The two measure different comparisons, so the seam
counts are not a lower bound or an upper bound on what a visitor's tiled Fast
render differs by.

Two planted breaks check the setting is load-bearing in both directions:
Fast running High's reach turns all six Fast counts red (each falls to High's
number), and High running Fast's turns the High parity specs red.

The note under the preview says why a real map can still differ: entities
match the map as the game first generates it, and exploring in a different
order can change some of them (#589's measurements). It shows on the same
pairs as the dropdown, not on terrain or elevation.

#### Fast, then High (2026-12-26)

The default setting draws the same request twice: Fast, then High. The panel
(`generate` in `src/components/ElevationPreviewPanel.vue`) builds the request
once and changes only `accuracy` for the second pass. A view that does not read
the setting is drawn once.

- **The Fast picture stays whole until High is complete**, then every High tile
  is painted in one go. There is one tile per worker on most machines, so the
  tiles finish together anyway, and a pass that is cancelled or fails leaves a
  picture of one accuracy.
- **Anything that changes the map or the view cancels the High pass**
  (`requestKey`). Generate, Re-roll and a jump start a new Fast picture. A
  slider, view, seed or preset change starts nothing, so the Fast picture stays
  until the next Generate. The key holds every planet's controls, so another
  planet's slider cancels it too.
- **A cancel replaces the busy workers** (`cancelBusy` in
  `useElevationPreview.ts`), because a worker cannot be interrupted. It helps
  less than it could: with the module mid-tile, the next Fast picture still
  shares the CPU with the old tiles for a while. The likely cause is Chrome
  letting a terminated worker run for up to two seconds before it kills it.

Vulcanus `all`, headless Chrome with no DevTools attached, hammond. A click on
Generate 0.3 s into the High pass, and how long until the new Fast picture is
done. Medians of 5 interleaved runs on 15 workers and 3 runs on 3 workers (4
cores). A Fast picture normally takes 1.01 s and 4.03 s.

| workers | High tiles | finished picture | click, workers kept | click, workers replaced |
| ---: | ---: | ---: | ---: | ---: |
| 15 | 15 (shipped) | 3.17 s | 2.89 s | 2.13 s |
| 15 | 30 | 3.69 s | 2.05 s | 1.91 s |
| 15 | 45 | 4.29 s | 1.81 s | 1.76 s |
| 15 | 60 | 4.64 s | 1.62 s | 1.61 s |
| 3 | 3 | 13.88 s | 13.13 s | 4.77 s |
| 3 | 6 (shipped) | 10.93 s | 6.97 s | 4.96 s |

Smaller High tiles shorten the wait too, but they make every finished picture
later (0.5 s for twice as many), so the shipped plan is unchanged.

Time to each picture on 15 workers, same method, with the engine of "Reading
each tile once" below. The finished picture equals "High only" at all 1,048,576
pixels on every planet:

| planet | Fast | finished | High only |
| --- | ---: | ---: | ---: |
| Nauvis | 0.36 s | 0.96 s | 0.61 s |
| Vulcanus | 0.51 s | 1.55 s | 1.05 s |
| Gleba | 0.48 s | 1.41 s | 0.93 s |
| Fulgora | 0.38 s | 1.14 s | 0.76 s |
| Aquilo | 0.17 s | 0.50 s | 0.34 s |

The click table above was measured before that engine, so its times are longer
than today's.

The Map Tools finders have their own workers, so the High pass cannot break
them, but the two share the CPU. A tower search started the moment a Gleba High
pass began took 1.9 s against 1.3 s alone.

### The cutover, and why an early render is not a bug

`runRenderRequest(req, engine?)` takes an OPTIONAL engine - a parameter rather
than module state, so nothing has to be registered or reset between tests.
`createRenderWorker` loads and compiles the module once per page and posts it to
each worker; the worker instantiates synchronously with
`new WebAssembly.Instance(module)`, which is allowed for an already-compiled
module on any thread.

**A render dispatched before the engine message arrives is QUEUED, and the
handshake must SETTLE.** This paragraph used to say an early request was "not a
bug" because it took the byte-identical TypeScript path, and that a failed fetch
or compile was therefore safe to swallow. Both halves expired with #227: with no
TypeScript to fall back to, the worker holds a request until the engine message
arrives - and a swallowed load failure then meant the message never arrived and
every tile hung on "Rendering..." (found and fixed in #371's engine-mandatory
change). `createRenderWorker` now posts `{ kind: "engine", error }` on failure,
the worker fails each queued and later request with
`render engine failed to load: ...`, and the host rejects them by id.
`IslandFinderPanel`'s `surveyEngine()` stopped swallowing for the same reason;
its failure lands in the panel as the module's own message.
`test/renderWorkerEngine.spec.ts` grades the queue, the bad-module case and the
no-module case.

**The engine load sits in `createRenderWorker`, not in `createWorkerHost`, and
that is not stylistic.** Every test that exercises the host constructs it with a
fake worker factory, and fetching from the host made those tests print a page of
`ECONNREFUSED` while still passing - under vitest the module URL points at a dev
server that is not running. Loading beside the real `new Worker` means only the
real browser path ever reaches the network.

### Reading each tile once (2026-12-26)

Nearly all of an entity render is evaluating raw tiles, in Fast and High alike.
Four changes evaluate less for the same bytes:

- **Vulcanus keeps its biomes, cracks, wobbles and basalt lakes per tile**
  (`GridMemo`). A tile's program read them two to seven times, and
  `multisample` read three neighbours' lakes that those tiles read again. The key
  is the whole `At::Grid`, chunk included, because column 32 of one chunk and
  column 0 of the next can round differently.
- **Nauvis's elevation, `aux` and `moisture` share one `NauvisShared`**, which
  keeps the hills and bridge billows the same way.
- **Nauvis skips a land tile that cannot win.** A land score is a climate box
  plus a noise layer, and no layer can pass `Prepared::bound`. If the box plus
  the bound is below a score already read, the layer is not evaluated
  (`contending_scores`). `probabilities` still returns all 21.
- **The grid kernel keeps the last lattice cell's four gradients** for each
  octave (`GridCell`), and Voronoi keeps the points around the last cell. A
  pyramid also takes its nearest point from the search `cell_id` just did.

What is left is about one evaluation per tile per worker, plus what the
neighbouring workers do too. High used to repeat what Fast did as well; see "High
takes over what Fast did" below.

Before and after, `all`, seed 123456, 15 workers, headless Chrome with no DevTools
attached, hammond while other jobs ran (load 9 to 14, this run included). Five
alternating pairs of builds: medians of 15 pictures for Fast and finished, and
of 5 for High only.

These times come from the first commit of #658. A later commit in the same PR
removed a hidden gradient cache and costs 1 to 3% of a tile's CPU time, so the
merged engine is that much slower than this table and than the Fast, then High
table above.

| planet | Fast | finished | High only |
| --- | ---: | ---: | ---: |
| Nauvis | 0.51 to 0.36 s | 1.44 to 0.96 s | 0.95 to 0.61 s |
| Vulcanus | 1.02 to 0.51 s | 3.17 to 1.55 s | 2.17 to 1.05 s |
| Gleba | 0.51 to 0.48 s | 1.48 to 1.41 s | 0.98 to 0.93 s |
| Fulgora | 0.43 to 0.38 s | 1.29 to 1.14 s | 0.87 to 0.76 s |
| Aquilo | 0.17 to 0.17 s | 0.50 to 0.50 s | 0.34 to 0.34 s |

The old and new modules drew the same bytes for 12,900 worker tiles: every view
that reads the accuracy plus terrain, three seeds, default and moved sliders, both
accuracies, and the app's own plans for 3, 4, 7, 11 and 15 workers.

### High takes over what Fast did (2026-12-26)

The default setting renders each worker tile twice, Fast then High, and High needs
most of what Fast worked out. The module keeps it between the two requests
(`crates/fmw-wasm/src/carry.rs`); the ABI did not change. Two things are kept:

- **The raw tiles Fast resolved**, with the values its entity generator read
  there (`tiles::kept::KeptTiles`, one type for all five planets now). They
  depend on the surface and the tile alone. The corrected tiles are not
  reused, because High corrects a wider area.
- **Each chunk's entity queue.** A queue reads the corrected tiles too, so Fast
  notes the box of tiles each chunk's queue read. High takes a queue only if
  every tile in that box is inside Fast's area and unchanged in its own.

**The key is the whole request, with only the accuracy word blanked.** Do not
replace it with a list of fields: a new field would then be missed silently.
A request with no match evaluates everything, as before.

**A worker holds the tiles of one picture, up to 96 MiB** (`HELD_BYTES_MAX`). A
pool of 1 to 3 workers draws four or six tiles, so a worker does two to four Fast
tiles before the first High one. Every Fast entity render adds its tile, and High
takes its own out and frees it. A render of any other picture drops everything
held, and so does a refused request. Two requests are of one picture when they
differ only in the fields that say which tile (`abi::tile_fields`: the size, the
origin and the world boxes). That list decides only what is worth holding. If a
new per-tile field is missing from it, small pools lose the speed and nothing
else, and `test/wasmFastThenHigh.spec.ts` fails. Over the cap, the oldest tile
goes first. A cancelled pass needs no special case: a replaced worker starts with
nothing, and on a kept one the key decides.

**A High tile must run on the worker that did the Fast one.** From 4 workers up
there is one tile per worker, so `createRenderPool` hands tile `i` to slot `i` in
both passes. With fewer workers it remembers which slot drew each Fast tile and
gives a High render the same split. A slot with none of its own left takes a
waiting tile of another slot, which then evaluates everything. This only affects
speed, never the picture.

Time to the finished picture before and after, `all`, seed 123456, headless Chrome
with no DevTools attached, on hammond while other jobs ran. Alternating builds,
medians of 15 pictures:

| planet | 15 workers | 7 workers | 4 workers |
| --- | ---: | ---: | ---: |
| Nauvis | 0.99 to 0.71 s | 1.35 to 0.90 s | 1.86 to 1.21 s |
| Vulcanus | 1.56 to 1.15 s | 2.14 to 1.47 s | 2.91 to 1.94 s |
| Gleba | 1.43 to 1.08 s | 1.94 to 1.38 s | 2.74 to 1.86 s |
| Fulgora | 1.15 to 0.88 s | 1.59 to 1.15 s | 2.19 to 1.51 s |
| Aquilo | 0.49 to 0.39 s | 0.66 to 0.47 s | 0.88 to 0.61 s |

The Fast picture takes as long as before, and so does a High picture drawn alone.

A worker's WASM memory never shrinks, so its highest point is the cost. After one
Fast and one High tile of one planet it is 0 to 10 MiB higher than before. After
all five planets on one worker it is 48 MiB at 15 workers (28 before) and 109 MiB
at 4 (76 before). It does not grow after the first round of tiles.

`carry.rs` checks that a change to any byte of the request takes nothing, and that
a queue is dropped when a tile it read changed. `test/wasmFastThenHigh.spec.ts`
compares the pictures with those of a new instance, and checks that pools of 1 to
4 workers take over every tile.

#### Pools of 1 to 3 workers (2026-12-27)

These machines gained nothing from the first version, which held one tile per
worker: the first High tile emptied the slot before the tile it matched came up.
Time to the finished picture, `all`, seed 123456, headless Chrome with no DevTools
attached, held to one CPU per worker plus one with `taskset`. That is a simulation
of a small computer on hammond's fast cores, not a small computer. Alternating
builds, medians of 9 pictures at 3 workers and 6 at 2 and 1:

| planet | 3 workers | 2 workers | 1 worker |
| --- | ---: | ---: | ---: |
| Nauvis | 2.38 to 1.62 s | 3.44 to 2.15 s | 6.57 to 4.18 s |
| Vulcanus | 3.83 to 2.60 s | 5.27 to 3.52 s | 10.31 to 6.85 s |
| Gleba | 3.56 to 2.51 s | 4.95 to 3.38 s | 9.71 to 6.68 s |
| Fulgora | 2.86 to 2.03 s | 3.95 to 2.74 s | 7.82 to 5.35 s |
| Aquilo | 1.12 to 0.79 s | 1.56 to 1.06 s | 3.04 to 2.58 s |

The Fast picture and the first piece of it come as soon as before, and pools of 4,
7 and 15 workers are unchanged (within 2%). Two other ways were measured:

- **One slot, with each worker's last Fast tile first in the High pass.** At most
  one tile per worker can match: 13 to 16% faster at 3 workers, 15 to 18% at 2 and
  8 to 9% at 1.
- **One tile per worker at every pool size.** The finished picture is 5 to 9% faster
  again at 3 workers and 14 to 17% at 1 (Aquilo is slower there, because its one
  tile passes the 96 MiB). But the first piece appears only when the whole Fast
  picture is done: 0.89 s instead of 0.44 s on Nauvis at 3 workers, and 4.15 s
  instead of 1.03 s on Vulcanus at 1.

WASM memory of one worker after a Fast and a High pass, before and after, in MiB:

| planet | 3 workers | 2 workers | 1 worker |
| --- | ---: | ---: | ---: |
| Nauvis | 15 to 24 | 18 to 32 | 20 to 46 |
| Vulcanus | 27 to 35 | 36 to 49 | 23 to 75 |
| Gleba | 16 to 31 | 22 to 45 | 22 to 66 |
| Fulgora | 31 to 41 | 41 to 57 | 42 to 88 |
| Aquilo | 70 to 98 | 97 to 137 | 97 to 178 |
| all five in turn | 54 to 121 | 76 to 169 | 76 to 195 |

It does not grow after the first round. Only Aquilo on 1 worker reaches the cap: it
holds two of its four tiles.

### Performance

**The engine is ~2.46x faster than the TypeScript IN THE BROWSER**, and the
"22.71x" #275 published is wrong:

| harness             | TypeScript |        WASM |     ratio |
| ------------------- | ---------: | ----------: | --------: |
| Chrome, dev server  | **246 ms** | **99.7 ms** | **2.46x** |
| Node, inside vitest |    1134 ms |     50.7 ms |     22.4x |

The same TypeScript is 246 ms in the browser and ~1130 ms under vitest, and its
warm-up trace is flat from the first pass, so that is not a cold JIT - at the
time it was read as issue **#267**, vitest's per-module transform, and only one
of the two arms paid that tax. **#267 was refuted and closed on 2026-09-05**
(its own A/B now returns 0.99x, because #227 and #371 took `src/noise/` from 99
modules to 25), so the mechanism behind this particular gap is no longer
established - the measurement stands, its explanation does not. The WASM arm differs the other way (50.7 ms in Node against 99.7 ms in
Chrome), so neither engine is uniformly faster.

**The lesson generalises past this number.** Any A/B where the two arms go
through different amounts of the test harness is measuring the harness.
Benchmark in the environment that ships, or at least confirm the harness treats
both arms alike.

**`multioctave_noise(x, y, &params)` REBUILDS its seed tables on every call, and
that cost 20x before it was measured.** `tables_from_seed` runs a PRNG over
three 256-byte permutation tables, and Fulgora's chain makes eight such calls
per pixel. Hoisting them into a `Prepared` built once per render - which is what
the TypeScript's closure has always done - moved a 256x256 landmask render from
975.8ms to 50.7ms. Nothing in tiers 1-3 could see it, because the results are
identical either way; only a benchmark can.

### Rules that keep the port deterministic

- **`f64::max` is NOT `Math.max`.** They differ on NaN, and on **signed zero**,
  where `Math.max(-0, +0)` is `+0` while `f64::max` follows IEEE 754-2019
  `maximumNumber`, whose result for two operands that compare equal is
  explicitly either input. Fulgora's `tile_ruin_paving` really did fold to a
  different checksum for this reason, and phase 3 had shipped 27 such sites.
  Every `min`/`max` in a ported expression goes through
  `eval::math::{min2, max2}`, and **the argument order is kept as the TypeScript
  writes it**. Only an order-sensitive raw-bits fold can see this - it is
  invisible to every tolerance and to tier 1.
- **`fold_f64` folds RAW BITS and must stay order-sensitive.** An XOR fold is
  blind to order and cancels pairs, so swapping two points or breaking two
  identically would leave it unchanged. `the_fold_is_order_sensitive` makes that
  load-bearing, and it was watched failing against a planted XOR fold.
- **Trig crosses the boundary as VALUES computed in V8**, never computed in the
  module (#270). `starting_spot_at_angle` is plain f64 with no narrowing, so a
  one-ULP `sin` difference lands straight in the result. At all 13 call sites
  the angle and distance are per-render constants, so the sine and cosine are
  computed once outside the per-pixel path and handed in. If a new field ever
  reaches a transcendental, its value gets passed in the same way.
- **No `mul_add` and no fast-math.** `clippy::suboptimal_flops` is explicitly
  allowed so turning `nursery` on later cannot push the port toward FMA. No
  `target-cpu=native`. `simd128` is off (measured at 1.27x on a gather-bound
  kernel, so it would change the binary for no gain), and `relaxed_simd` never,
  since its fused multiply-add is non-deterministic across engines by design.
- **A WASM `u64` arrives in JavaScript as a SIGNED BigInt.** `fnv1a64("")` is
  `0xcbf29ce484222325` and JavaScript reads `-0x340d631b7bdddcdb`, its two's
  complement. No error is raised - the number is simply wrong in a way that
  looks like a broken checksum. Every u64 crossing needs
  `BigInt.asUintN(64, x)`; `test/wasmEngine.spec.ts` shows the shape.
- **A frozen raw-bits fold must not contain a NaN.** WASM permits any NaN
  payload, so the fold becomes host-specific. A wholly different value across
  hosts is a NaN; a near miss is libm.

### The poison feature is the gate's anti-vacuity control

`verify:rust` builds with the `poison` feature, which perturbs an op's returned
value, and asserts a **named list** of tier-1 tests goes red. The list is why:
while every ported op composed `basis_noise`, its single hook reddened
everything, so a suite-level "did anything fail" check looked sufficient. It is
not. That list has already earned itself twice - it caught `voronoi_noise`'s
`cell_random` shipping with no hook, and found that `fast_approx` had shipped a
whole phase earlier with no tier-1 test and no hook at all.

**Adding an op means adding its hook and its FULL test path to
`POISONED_TESTS`, then watching it actually go red.**

- **A numeric hook does not reach a DISCRETE output.** With only the elevation
  hook live, the Fulgora tile test stayed green at 7 and 11 misses of 5,057,
  because a one-ULP nudge changes which side of a comparison a value falls on
  essentially never. Discrete outputs need their own hook: `poison::bool_result`,
  `index_result` for an argmax, `crossing_result` for a tri-state classification
  (which ROTATES rather than negating, since negating `0` is `0`, the answer
  most edges give), and `sweep_order` for `fixImpossibleCells`, which has no
  value to bend at all, only a choice of which edge to clear.
- **A hook whose op moves everything needs its consumer tested separately.**
  Under poison the Fulgora ocean hook flips every position's answer, so the
  argmax test would be red whether or not the argmax had a control of its own.
  Same for the cliff sweep under `crossing_result`.
- **Some tests stay GREEN under poison and should.** One reads a fixture and no
  port code; another asserts that WRONG models of `^` disagree, which poisoning
  only strengthens; and a relational assertion cancels, because a perturbation
  applies to both sides. `poison.rs` records each.
- **Do not add a hook no test could give an independent control.** No phase-6
  expression layer carries one, and that was measured: deleting `nauvis_shared`'s
  leaves its tier-1 test red anyway at 5 of 30, because everything in these
  chains composes `basis_noise`.

### `engine.wasm` is a COMMITTED artifact

`scripts/build-wasm.sh` produces it; `verify:rust` rebuilds and compares bytes
rather than regenerating. That is what keeps `vp build` free of any non-JS step
and lets `deploy:app` run on a machine with no Rust at all. **Any change to a
Rust source means rerunning that script and committing the result**, or the gate
fails as "stale".

Byte identity across machines is measured, not hoped for (#218): the same
source, profile and pinned toolchain give the same sha256 on macOS/aarch64 and
on an ubuntu x86_64 runner. That is why the gate can use `cmp` instead of
rebuild-and-retest. **A red `verify-rust.sh` on a fresh machine is usually
neither your diff nor the host** - `rust-src` bakes local absolute paths into
the module, and one RUSTFLAGS remap fixes it (#299).

**Three fingerprints for a diff that is NOT a behaviour change**, all seen for
real:

- **Pure line numbers.** A tiny `cmp -l` count, every changed offset inside the
  `data` section, all section sizes identical, and a `u32` delta equal to the
  number of lines you inserted. Those are `core::panic::Location` records.
- **A comment-only edit counts.** A 19-line `///` block on its own moved 9
  bytes, shifting six Locations by exactly 19. So a comment-only edit in a
  reachable file makes the gate report "stale", and that is the gate working
  rather than a false positive.
- **A new UNREACHABLE module counts too**, measured at 54 bytes in #318. No
  section kept its size and the delta was not a line count; the sufficient
  explanation is inlining, since a new caller of an existing helper changes the
  cost heuristics for code that DOES ship.

**The trap when reading a Location record is alignment.** It is
`{file_ptr, file_len, line, col}` and it is NOT 4-byte aligned in the data
image. Reading a `u32` at `offset - (offset % 4)` gave "delta 4864" and looked
like a moved string table; realigned, the same field is 716 -> 735, and 4864 is
just `19 << 8`. Locate the record from its file pointer and length, not from
alignment.

The build is deterministic - a no-change rebuild reproduces the bytes exactly -
so a diff after an edit is always the edit. **Prove no behaviour changed by
running the wasm parity specs**, especially tier 3's byte-identical renders.

### Structure conventions to copy for the next layer

- **`aux.rs` cannot exist.** `aux` is a reserved device name on Windows and a
  file by that name cannot be checked out there at all, so the three Nauvis
  climate expressions share `nauvis_climate.rs`. It is the one place the port
  does not mirror `src/noise/expressions/` 1:1. Watch for the same trap with any
  new module name.
- **The tier-2 field SELECTOR lives in `fmw-noise`, beside its stack**, not in
  the wasm crate. The selector needs fields no render path reads, and reaching
  them from another crate meant two `pub` methods existing solely for a test -
  and a `pub` method cannot be `#[cfg(test)]`-gated, because the wasm crate calls
  it at build time. Keeping the selector in the same module makes both private
  again, and moves the field count with it, so the count and the `match` it
  bounds cannot drift apart. That move was pure code motion and still shifted
  `engine.wasm` by 142 bytes, which is a reminder that a wasm diff is not by
  itself evidence of a behaviour change.
- **Export a `<planet>_field_count()`** and assert the spec's name list against
  it, so a field added to the chain cannot silently go untested. Nauvis is at
  84; the breakdown is in the history doc and `fixtures.rs` is the authority.

  **Index a block from its own BASE, never from the end of the list.** This has
  now bitten twice in the same file. Two tree assertions were written as
  `FIELD_NAMES.length - 1` and broke when the cliff block landed behind them;
  the cliff block's own name test was then written as an open-ended
  `slice(base)`, which asserted "these six are the last six" and broke when the
  enemy block landed. Use a bounded slice and assert the NEXT block's first name.

  **Do not fold an operand just because a `max` sits above it.** The tile argmax
  and the rock max both hide their operands, so those blocks fold each one. The
  enemy `max` does not: its spot field runs from -1000 to about +1 while the
  terms added to it are roughly +/-0.15, so the composed field is dominated by
  the spot field rather than masking it. Check the magnitudes before deciding -
  and folding it would have cost a reimplementation of the region scan in the
  parity spec, which the TypeScript does not expose.

- **Let the two sides reach the same numbers by DIFFERENT routes where you can.**
  Nauvis's resource block is the worked case: the Rust selector reads its five
  thresholded resources off the shipped `ResourceResolver`, while the TypeScript
  spec builds all six from the documented skip constants. Agreement is then
  evidence that the resolver really does partition its two candidate streams the
  way its own docs say. Building the same private copy on both sides would have
  proved nothing.
- **Build an expensive tier-2 layer LAZILY.** `checksum_nauvis` is one call per
  FIELD, and constructing the resource block builds four `ElevationNauvis`
  trees, so an eager build would make all 38 expression and tile fields pay for
  a layer none of them reads. A `OnceCell` on the selector fixes it, and
  `the_resource_layer_is_built_only_when_a_resource_field_is_asked_for` keeps it
  fixed. **The tree block needs a different shape for the same goal**, because
  `TreeFields` borrows a `TreeBase` and a selector owning both would be
  self-referential: it is an `Option<&TreeFields>` on the selector, built at the
  CALL SITE inside an `if field >= TREE_BASE`, with the two locals declared
  before the `if` so they outlive the borrow. Its fallback returns 0 and
  `the_tree_block_is_zero_without_a_tree_layer` pins that, so a missing layer
  cannot be mistaken for a value.
- **Cross the parameters as a REQUEST once a render path exists.**
  `checksum_vulcanus(request_len, field)` reads the request already in the
  scratch buffer, written by the shipped `encodeRenderRequest`, and builds its
  stack through the same `render::vulcanus_*` helpers the RENDERER uses - so a
  bearing wired to the wrong layer is INSIDE the comparison. A private copy of
  that wiring would be reproduced identically on both sides and stay invisible.
  The sweep is the request's own pixel grid, swept in the renderer's own order,
  so there is one geometry convention rather than two.

  `checksum_nauvis` does the same since #337. It took twenty-nine ARGUMENTS
  while there was no render path for a request to enclose; once there was one,
  that form meant the module built a second `NauvisCtx` beside the renderer's,
  and a lever wired to the wrong layer in both would have folded to the same
  checksum on both sides. `render::nauvis_ctx` is the one definition now, and a
  planted swap of `moisture_frequency` and `aux_frequency` in the RENDERER turns
  tier 2 red - which the argument form could not have done, by construction.

  Two things that conversion needed, both worth copying.
  `NauvisCtx.resource_controls` became SIX triples rather than one applied to
  all six: the renderer was already building its own six-entry map from the
  ABI's eighteen levers, so those levers sat outside tier 2 entirely. And
  `water_level` was a PARAMETER of `nauvis_ctx` rather than a field of it,
  because the renderer pinned it to 0 for #320 while tier 2 had to sweep the
  real value - one field outside the shared wiring, for a reason that was
  itself a tracked defect. #320 is fixed and the parameter is gone. **A
  request carries an off-grid sweep perfectly well**, so nothing about this
  form makes the parity coordinates binary.

- **Evaluate top to bottom into locals, and memoize only what is really read
  twice.** The TypeScript wraps every field in `memoXY` because it builds a DAG
  of lazy closures; the Rust evaluates in one pass and keeps intermediates in
  locals, which needs no cache. That holds only while one function does all the
  reading. Vulcanus's layers grew to ask each other for the same field at the
  same tile, and `multisample` reads neighbours, so those fields sit behind a
  `GridMemo` (`eval/memo_grid.rs`; see "Reading each tile once" above). Count
  the calls before assuming a chain is evaluated once: this note used to say
  there was no memo because nothing needed one, and Vulcanus was making 3.8
  noise calls for each different one.
- **`vulcanus_biomes` keeps its selected spots per region**, because
  `raw_spots` reads selected spots from up to four neighbouring regions. It is a
  `RefCell<BTreeMap>` so `eval` can stay `&self` while the closures handed to
  `select_spots` borrow it, and `BTreeMap` rather than `HashMap` because a
  determinism-critical port should not carry a container whose iteration order
  is unspecified. Nothing on the render path reaches that layer yet, so it is
  correct-first on purpose; if it ever joins a per-pixel render, measure it
  first.
- **The mountains pre-volcano split is load-bearing.** `mountain_volcano_spots`
  depends on the mountains biome and the mountains biome folds the volcano field
  back in; the Lua breaks that with a PRE-volcano stage that `volcano_area`
  reads. Collapsing the two is an infinite recursion, which announces itself -
  reading `volcano_area` off the POST-volcano raw does not.
- **`vulcanus_stack` is TWO structs, and that is ownership rather than taste.**
  Three layers borrow the layers beneath them, so one struct owning the whole
  graph would be self-referential. Nauvis needs only one.
- **`cliff_elevation` is a separate entry point, not a convenience.**
  `multisample`'s offsets are in the CONSUMING program's grid units, so the
  cliff generator's 4-tile lattice moves the field 16 tiles for a `dx` of 4
  (#83). Both channels go through one code path with the grid as a parameter.
  **Check which channel a fixture was captured in before grading against it** -
  the corner fixture holds the TILE channel, grading `cliff_elevation` against
  it is a category error worth 60.6 tiles, and the test now asserts the two
  grids DISAGREE at 2,519 of 12,675 corners. The gap is sparse and large rather
  than a uniform offset, which is why the wrong channel cost seven points of
  recall instead of being obvious.

### Grading things that are not noise expressions

**The placement roll is the first ported thing that is not a noise expression**,
and it is graded differently because of it. There is no per-position fixture:
the game's ground truth is a count per 512x512 region, and scoring one region
costs ~33s in a debug build. So the roll is graded against the game on the
TypeScript side (`test/entityDensity.spec.ts`, three rock regions and three
geyser regions) and the two ports are tied together by tier 3's byte-identity.
Its cargo tests are structural instead: the reverse-engineered chunk seed word,
the **DECREASING** tile order (the first draw belongs to tile 1023, and a
reversal is invisible to any density or uniformity check), salt decorrelation,
and the order-dependent collision pass.

**A comparison against a game PNG must be a SUPERSET on the FOOTPRINT**, never
equality and never against a rolled overlay. `map_grid` defaults to true, so the
game draws solid ore as a 2x2 checkerboard at about 0.5 pixels per entity, and a
roll paints only where a draw succeeds - about 40% of the nonzero positions.
Diffing rolled pixels measures the salt rather than the model.

**Aquilo is the exception since #492.** It runs the game's own unsalted
stream (`placement/generate.rs`), so its rolled pixels ARE the model, and its
composite is diffed against the game's PNG pixel for pixel. The rule above
still holds for every planet that ships a salted roll.

**The seed trap has its own test.** The preview PNGs come from
`--generate-map-preview --map-gen-seed`, a MAP seed, while every `oracle-*.json`
comes from `sampleExpression`, which forces the SURFACE seed. Rendering with the
map seed makes the Fulgora terrain comparison collapse from 22 differing pixels
(0.002%; it was 3% before the terrain-only re-capture, when the count was mostly
entities) to over 40%, and that is asserted rather than described.

**The zoomed-out composite's paint ORDER is asserted, not described.** Cliffs paint FIRST
and everything else over them, which is the game's own preview order
(`MapPreviewGenerator::Worker::computeEntities` draws the cliff list, then every
other autoplaced entity on top; Factorio 2.1.23). On Vulcanus that is cliffs,
resources, rocks. It was resources, rocks, cliffs until 2026-11-25, the old
TypeScript composite's order, which put a cliff over an ore patch where the game
puts the ore over the cliff. Reordering the passes changes only the pixels where
two of them land, which is invisible to a whole-image bound, and the counts are
frozen exactly.

### Broken rustdoc links are gated, and the PRIVATE view is the one that sees them

`verify:rust` runs `cargo doc` with
`RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links"` and
`--document-private-items`. It was added in #388, after #387 shipped two broken
links past a fully green gate.

**The reason nothing caught them is that no other tool can.**
`rustdoc::broken_intra_doc_links` is a **rustdoc** lint - not rustc, not clippy
- so `cargo clippy -D warnings` never fires on it, and before #388 the script
ran no rustdoc at all. In #387 a deleted item left the module doc above it
saying the function "now lives here too" and linking to it twice. `verify` was
green locally and all eleven CI checks passed. CodeRabbit surfaced it, and only
indirectly: it asked for a deprecated forwarding wrapper, which is wrong for an
unpublished internal crate whose old behaviour is refuted at 5/39. A wrong
conclusion can still point at the right line.

**`--document-private-items` is load-bearing rather than thorough, and that is
a planted result.** The default view only checks links on PUBLIC items. Of the
11 broken links standing on `main`, 2 were invisible to it - both in
`cliffs/catalog.rs`, on private items. Re-break the link at
`cliffs/catalog.rs:379` and the public view exits **0**, having missed it, while
the gate exits **101**. The crate is `publish = false` with mostly private
internals, so the private view is also the one that matches how it is read.

**It is scoped to that one lint, not `-D warnings`.** Four
`private_intra_doc_links` and four `redundant_explicit_links` warnings stand
deliberately. The first four are public docs in `voronoi_noise.rs` pointing at
private items, which resolve under the flag above; a blanket deny would also let
a future rustdoc release redden untouched code by adding a lint.

**Cost is not a reason to skip it:** 0.67/0.67/0.70s over three cold runs in a
fresh target dir, 0.03s warm. `fmw-noise` has zero dependencies, so `--no-deps`
rustdoc compiles nothing.

Two shapes to know when a link will not resolve. A link to a `#[cfg(test)]` test
function can never resolve in a normal build - 9 of the 11 were this, and the
fix is to drop the brackets and keep the backticks, which leaves the prose
identical. And `Self` means the type of the impl block the doc sits in, not the
type you meant: `trees/field.rs` linked `[Self::eval_at]` from a doc on
`SpeciesField::cheap_from`, while `eval_at` belongs to `TreeFields`.

### `verify:rust`'s cost is a RANGE

Treat it as roughly **6.5 to 8.5 minutes** on CI, not a number - `main`'s four
runs from 2026-09-11 to 2026-09-13 came in at 6m33s, 8m13s, 8m28s and 8m25s,
the same spread the test shards show. A single run measures the runner at least
as much as the job. Do not "correct" this to whichever number you last saw; if a
change really does move it, show it with more than one run.

**This paragraph said 1m45s to 2m50s until 2026-09-13**, which was true when
#219 landed on a nearly empty crate and stayed written down while the frozen
cliff tables and the poison phase grew the job fourfold. It cost a wrong "+8
minutes" verdict on #415's test, whose real CI cost was about two minutes.
`CLAUDE.md`'s Rust section carries the `gh` commands that read the real range
off `main`'s recent runs; use those before judging any PR's cost.

The expensive half is the cliff fixture tests, and each is expensive for the
same reason: under `poison`, `crossing_result` turns every lattice edge into a
crossing, so far more cells place and the `onDestroy` cascade recurses over a
dense set. The connection test measured 33s in the normal arm and 93s poisoned
when this was first written; the removal-geometry test (#415) is 40s and 89s.
They are kept because they are the ONLY grading of `cliffs::connections`, a
module on no render path; without them that port would have unit tests and no
measurement against anything. Anyone adding a fixture test of that shape should
re-measure this job first, and trim it to the regions that carry its errors -
#415 dropped two of four regions that held none, for a third of the cost.

**It runs `bash scripts/verify-rust.sh` directly**, the one place the CI YAML
names a command instead of a package.json script. That does not reopen the drift
rule, because `verify:rust` _is_ that one line. Going through pnpm would add
setup-node and a full install (~28s) to a job that needs no JavaScript. If
`verify:rust` ever grows a second command, the job must become
`pnpm run verify:rust` with the setup steps restored.
