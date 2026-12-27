# How the game places autoplaced entities - `generateEntities` (2.1.23)

Reverse-engineered 2026-10-31 for #492 from the Factorio **2.1.23 Linux
headless** build (build 87750), which ships DWARF debug info. DWARF is the
debug data that maps machine code back to source files and lines. Every
`file.cpp:line` below comes from those line records, so it names the game's
own source.

This file replaces the open parts of `placement-roll-NOTES.md`. That file is
the history: a 2.1.11 macOS read from 2026-07-20, with no source lines, and
the salted-roll design the other planets still ship. Read it for why things
were built as they were. Read this one for what the game does.

**Marks.** "READ" means seen in the code. "INFERRED" means a conclusion drawn
from code that was read, but not traced instruction by instruction.
"MEASURED" means checked against game output, with the test named.

Where it is used: `crates/fmw-noise/src/placement/generate.rs` (the model, in
its module docs), `crates/fmw-noise/src/placement/aquilo.rs` (Aquilo's five
autoplacers) and `crates/fmw-noise/src/placement/gleba.rs` (Gleba's stone and
two stromatolites, #454). Aquilo runs it because every one of its entity
autoplacers is ported. Gleba runs it for the first group of its stream and
for stone, which needs no stream (see "Gleba" below).

## How it was read

Binary:
`/home/eric/Projects/factorio-oracle/installs/factorio-headless-2.1.23/factorio/bin/x64/factorio`.

The method is disassembly plus DWARF line and inlining records:
`objdump -d -C -M intel` for the code, and `llvm-symbolizer --inlining` for
the inlined call chain and source line of each instruction. The helper script
that joins the two is in the appendix at the end of this file. The annotated
dumps it made were scratch files and are not kept; the script remakes them
from the addresses in the next table.

## Functions and addresses

| function | address | size |
| --- | --- | --- |
| `EntityMapGenerationTask::generateEntities(NoiseCache&)` | `0x1989690` | 3358 |
| `EntityMapGenerationTask::computeInternal()` | `0x1986d40` | 9199 |
| `EntityMapGenerationTask::apply(Surface&)` (inlines `applyEntities`) | `0x198ada0` | 5136 |
| `EntityMapGenerationTask::buildArea(Surface&)` | `0x19860a0` | 1995 |
| `CompiledMapGenSettings::prepareAutoplacers<EntityPrototype>` | `0x20b22d0` | 3105 |
| `NoiseProgram::getChunkNoiseCache(ChunkPosition const&)` | `0x1989130` | 1307 |
| `EntityPrototype::buildPosition(MapPosition const&, Direction)` | `0x16bd810` | - |
| `AutoplaceSpecification::AutoplaceSpecification(PropertyTree const&, string const&, string const&)` | `0x3090ce0` | 2868 |

`generateEntityOnTile`, `tryToAddEntity`, `wouldCollide` and `isInArea` have
no symbols of their own in this build. They are fully inlined into
`generateEntities`. DWARF still names them (`EntityMapGenerationTask.cpp:512-610`).

Below, `cpp:N` is short for `EntityMapGenerationTask.cpp:N`.

## 1. Collecting and grouping autoplacers

**Resources are NOT a separate path (READ).** `generateEntities` has exactly
3 call sites, all in `computeInternal` (`0x1987b7a`, `0x1987b99`,
`0x1987bb8`, cpp:144/152/147). A task-mode byte at `this+0x10` picks one.
Normal map generation is mode 0: cpp:147 calls `generateEntities`, then
`generateDecoratives` (cpp:289) with its own fresh random generator. No
`generateResources` or similar symbol exists. The only other resource placer
is the map editor's `ResourceEditor::tryPlaceResource`. Resources, rocks,
trees and enemies all share one list, one loop and one random stream.

**The list (READ).** `generateEntities` reads the vector at
`CompiledMapGenSettings+0x1f8` (`[this+0x70]+0x1f8`, cpp:369), unless the
pointer at `this+0x80` is non-null (an override list, used by mode 1, the
regenerate path). `CompiledMapGenSettings::compile` fills `+0x1f8` by calling
`prepareAutoplacers<EntityPrototype>` (at `0x20ae71f`). Each entry is 16
bytes: `{EntityPrototype*, probability register u32 (+8), richness register
u32 (+0xc)}` (cpp:376-377).

`prepareAutoplacers<EntityPrototype>` (`CompiledMapGenSettings.cpp:176-222`)
walks every `EntityPrototype`. It skips any whose `autoplace` (`proto+0x470`)
is null (:179), and any whose frequency, size or richness from the map-gen
settings is "none" (:182-188, `getAutoplaceFrequencySizeRichness`). Then it
**sorts** them (:194) with `AutoplaceSpecification::operator<`
(`AutoplaceSpecification.hpp:31-35`). That is a three-key compare by raw bytes
(`memcmp`, a shorter prefix sorts first):

1. `spec+0x1a0`: the constructor's 3rd argument. It is the literal `"entity"`
   for every entity (`EntityPrototype.cpp:388`, built inline as
   `0x69746e65`/`0x7974`), so it is constant here.
2. `spec+0x10`: **`order`** (`AutoplaceSpecification.cpp:66` reads the key
   `"order"`).
3. `spec+0x180`: the constructor's 2nd argument, the **prototype name**
   (`proto+0x8`).

The sort is `std::sort` (introsort, not stable), but names are unique, so the
order is total.

**Groups (READ).** In `generateEntities`, after one autoplacer is done
(cpp:420-424, `0x1989bc7..0x1989c95`), the next entry's `order`
(`spec+0x10`/`+0x18`) is `memcmp`'d against the current one. If they are
equal, the next autoplacer joins the same group: its arbitration continues
into the same per-tile buffers. If they differ, or the list ends, the group so
far is rolled. **The group key is exactly the autoplace `order` string.** It
is not the type, and not whether the entity is a resource.

Aquilo at 2.1.23, in ascending byte order (5 groups, one autoplacer each):

| # | order | entity | type | placeable-off-grid |
| --- | --- | --- | --- | --- |
| 1 | `a[resources]-a[fluorine]` | fluorine-vent | resource | no |
| 2 | `a[resources]-b[lithium]` | lithium-brine | resource | no |
| 3 | `a[rock]-a[huge]` | lithium-iceberg-huge | simple-entity | yes |
| 4 | `a[rock]-b[big]` | lithium-iceberg-big | simple-entity | yes |
| 5 | `c` | crude-oil (the base prototype; Aquilo overrides only its expressions) | resource | no |

`a[resources]` sorts before `a[rock]` because `e` (0x65) is below `o` (0x6f).
The planet's `autoplace_settings.entity` lists exactly these 5
(`planet-map-gen.lua:479-488`).

## 2. Within a group: arbitration (READ, cpp:378-416)

Per chunk there are three buffers of N = 1024 entries (the `NoiseCache` size,
`[cache+0x10]`): `best[i]` (float) starts at -inf (cpp:366-367,
`0xff800000`), `winner[i]` (prototype pointer) starts null (:364), and
`bestRich[i]` (float) starts at 0 (:365).

For each autoplacer in the group, for `i = N-1` down to 0 (cpp:378,
`dec r12`):

1. Find the tile `(tx, ty) = (floor(x[i]), floor(y[i]))` (:380). Look it up
   in the 96 by 96 working area: the chunk plus 32 tiles on each side, copied
   from the surface by `buildArea` (cpp:101-103). If that tile's collision
   mask collides with the prototype's `collision_mask` (`proto+0x2f0`), skip
   (:381-393). Only the one tile under the position is tested here, not the
   box.
2. Win if `prob[i] > best[i]`, or if `prob[i] == best[i]` and
   `rich[i] > bestRich[i]` (:394, `ucomiss`; a NaN never wins). Otherwise
   skip.
3. If the spec has `tile_restriction` entries (`spec+0x140..0x148`), the tile
   (and its neighbours, for transition pairs) must satisfy one (:395,
   `AutoplaceSpecification.cpp:127-191`). With no restriction, this passes.
4. Store `best[i] = prob[i]`, `winner[i] = proto`, `bestRich[i] = rich[i]`
   (:414-416).

Because `best` starts at -inf, **any finite probability wins an empty tile**,
including 0 and negative values. So `winner[i]` is set on every tile that
passes the tile-mask and tile-restriction checks, whatever its probability.

Ties: when probability and richness are both equal, the first autoplacer in
sorted order (by name) keeps the tile, since the compare is a strict `>`.

## 3. The roll loop (READ, cpp:426-470)

After a group's arbitration, for `i = N-1` down to 0 (the same decreasing
index):

- `winner[i]` is null: **no draw**. Reset and continue (cpp:433).
- `placement_density == 0` (`spec+0x30`, `AutoplaceSpecification.cpp:65`, key
  `"placement_density"`, default 1): no draw (cpp:441).
- Otherwise, for `attempt in 0..placement_density` (cpp:441): draw `U`
  (cpp:442, `RandomGenerator::uniformDouble`, `RandomGenerator.cpp:78`). If
  `(double)best[i] > U`, call `generateEntityOnTile` (cpp:450). The loop does
  not stop after a success.
- Then reset `best[i] = -inf` and `winner[i] = null` (cpp:469-470).
  `bestRich` is NOT reset. That matters only for a -inf tie (see "What is not
  settled").

So per group, draws = (tiles with a winner) times `placement_density`, plus
jitter draws. **A tile whose probability is 0 (or negative) still uses a
draw**, as long as it passed the mask and restriction checks.

`U = taus88() * 2^-32` as a double (the constant at `0xffb878` is
2.3283064365386963e-10). Place if and only if `prob > U`, strictly.

## 4. Seeding the random stream (READ)

`newRandomGenerator()` (`EntityMapGenerationTask.hpp:88`) runs at cpp:358,
once per `generateEntities` call:

```
w = 0x3FBE2C + 7919 * chunkX + 7907 * chunkY      (u32: imul 0x1eef, imul 0x1ee3)
w = (w < 342) ? 341 : w                             (RandomGenerator.cpp:16)
s1 = s2 = s3 = w
```

There is no map seed, no salt, and no re-seeding between groups. **One stream
per chunk, shared by every group in sorted order.** The `ChunkPosition` is
`this+0x60`/`+0x64`. The map seed reaches placement only through the
probability fields.

The taus88 step (`RandomGenerator.cpp:83-89`) is the standard one:

```
b = ((s1 << 13) ^ s1) >> 19;  s1 = ((s1 & 0xFFFFFFFE) << 12) ^ b
b = ((s2 <<  2) ^ s2) >> 25;  s2 = ((s2 & 0xFFFFFFF8) <<  4) ^ b
b = ((s3 <<  3) ^ s3) >> 11;  s3 = ((s3 & 0xFFFFFFF0) << 17) ^ b
return s1 ^ s2 ^ s3
```

Decoratives (cpp:289) and the variation picker in `applyEntities` (cpp:238)
each build their own generator from the same formula. Neither touches the
entity stream.

## 5. Tile order (READ)

`getChunkNoiseCache` (`NoiseProgram.cpp:33-34`, `NoiseCache.cpp:38-60`):
N = 0x400. Register 0 is x = `chunkX * 32 + col`, register 1 is
y = `chunkY * 32 + row`, and the index is `i = row * 32 + col` (x fastest),
at integer tile corners. Walking `i` from 1023 down means (col 31, row 31)
first, then x decreasing, then y decreasing.

So the probabilities are read at each tile's integer corner, on the chunk
grid. `aquilo.rs` reads `aquilo_high_frequency_peaks` there with the grid
kernel. Read at the tile centre on the point kernel instead, 7 of the
census's 199 entities fall outside their own probability (MEASURED, noted in
`placement/aquilo.rs`).

## 6. `generateEntityOnTile` (READ, cpp:512-542)

Positions are fixed point, 1/256 tile. Start at `pos = (tx * 256, ty * 256)`.

1. `proto->asResourceEntity()` (vtable slot `+0x510`; non-null only for a
   `ResourceEntityPrototype`), cpp:520:
   - `pos += (128, 128)`: the tile centre (`0xff88d0` = {0x80, 0x80}), cpp:522.
   - If `bestRich[i] <= 0` (or NaN): return with nothing queued (cpp:525). No
     draws.
   - No jitter, whatever the flags say.
2. Otherwise, if the flag `placeable-off-grid` is set (`proto+0x328` bit 0x10,
   `EntityPrototype.hpp:521`), cpp:530-534: **two draws**, x first (cpp:532),
   then y (cpp:533): `pos.x += trunc(U1 * 256)`, `pos.y += trunc(U2 * 256)`
   (`0xff5f10` = 256.0). Then each component is masked with `& 0xFFFFFFF0`
   (`cutBits`, `FixedPointNumber.hpp:78`). The net offset on each axis is
   `floor(16 U) / 16` tile.
3. Otherwise: `pos = proto->buildPosition(pos, direction 0)` (vtable `+0x128`,
   `EntityPrototype::buildPosition` at `0x16bd810`). This is ordinary grid
   snapping by tile size. No draws.

Then `wouldCollide` (cpp:589-610), the tile half only:

- The box is `map_generator_bounding_box` (`proto+0x28c` left-top, `+0x294`
  right-bottom) plus `pos`, axis aligned. That field defaults to a copy of
  `collision_box` (`EntityPrototype.cpp` about :293 copies it; :294 overwrites
  it only when `map_generator_bounding_box` is present).
- Every tile from `floor(lt)` to `floor(rb)` inclusive, on both axes, must lie
  inside the 96 by 96 working area (`isInArea`, 0..95), and its tile mask must
  not collide with the prototype's `collision_mask`. Otherwise nothing is
  queued.
- On a pass, push a record `{force, richness, protoID, direction = 0,
  position}` (24 bytes) onto `this+0x18..0x28` (`tryToAddEntity`,
  cpp:565-567).

**The jitter draws come before this check, so an entity that fails the tile
check still used them (READ).** Entity-against-entity collision is NOT tested
here.

## 7. Entity-against-entity collision happens later, in apply (READ)

`apply(Surface&)` (cpp:160-170) runs `applyCliffs`, `applyDecoratives`, then
`applyEntities` (cpp:237-267). `applyEntities` walks the queued records **in
queue order**: group order, then decreasing tile index, then attempt order.

- Cliffs with crater placement go to `CliffCraterPlacer` (cpp:254-255).
- Otherwise `Surface::mapGeneratorWouldCollide` (`Surface.cpp:493-495`): the
  box is `BoundingBox(proto.map_generator_bounding_box, record.direction)`
  plus the position, then `Surface::collide(box, proto.collision_mask,
  nullptr, 0)`. If anything collides, the record is dropped (cpp:258).
- Otherwise the entity is created with `amount = richness` (cpp:260-264).

So the rule "a later order won't be placed if something is already there" is
real, and it is enforced here: earlier groups' entities are already on the
surface when later records are tested. **This step draws nothing from the
placement stream.** So a chunk's stream depends only on the fields, the tile
masks, the tile restrictions and the chunk position, never on entity
collisions.

### Inside `Surface::collide` (READ as decompiled C, 2026-11-12)

Read from Ghidra's decompiler, not from objdump: the 2.1.23 binary imported
with only the DWARF and GNU demangler analyzers (about 5 minutes), and
signatures rebuilt from the mangled names. The `decompiling-with-ghidra` skill
in `wormeyman/wormeyman-skills` has the script and the steps. As a control,
`generateEntities` decompiled to the same arbitration compare that section 2
read by hand. Struct offsets below are as the C shows them; field names are
not in the debug info.

`Surface::collide(box, mask, entity, forPlayer)`, `0x18eea40`, 487 bytes:

- A box whose `left_top` equals its `right_bottom` (zero area) never collides.
- **Tiles are tested first** (`constCollideWithTile`). A tile hit returns at
  once, as result kind 4, before any entity is looked at.
- Only then `collideWithEntity(box, mask, entity, filter, <empty filter>)`. A
  hit returns kind 3 with that entity.

`Surface::collideWithEntity`, `0x18eec80`, 909 bytes:

- If bit `0x4` of the mask's flag byte (`mask + 0x20`) is set, no entity is
  tested at all. Which named flag that is was not read (INFERRED:
  `colliding_with_tiles_only`).
- Candidates come from the box's `getAABB`, with both corners shifted right
  by 9 (positions are in 1/256 tile, so the buckets are 2 by 2 tiles), both
  ends inclusive. Each chunk (bucket index shifted right by 4) holds a
  linked list per bucket.
- `entity` is skipped by identity. `mapGeneratorWouldCollide` passes
  `nullptr`, so this does not matter for map generation.
- **No shared layer means no collision**: the other entity's mask comes from
  `CollisionMaskIndex::indexToCollisionMask` (index at entity `+0x6c`), and
  all four 64-bit ANDs zero skips it. With a shared layer, three flag-bit
  rules can still skip it; one is "both masks identical and bit `0x1` clear in
  both". The meaning of bits `0x1`, `0x4` and `0x8` here was not decoded.
- **The overlap test belongs to the entity already on the surface**: its
  vtable slot `+0x248` is called with the new box. Which method that is was
  not resolved, so how a rotated box is tested is still open.

## 8. Resource against simple-entity, and Aquilo's specifics

| | resource (fluorine-vent, lithium-brine, crude-oil) | simple-entity iceberg (huge, big) |
| --- | --- | --- |
| position | tile centre | tile corner + `floor(16 U) / 16` per axis |
| draws per success | 0 | 2 |
| needs richness > 0 | yes | no |
| `collision_mask` | `{resource}` (`collision-mask-defaults.lua:187`) | `{item, object, player, water_tile}` |
| map-gen box | `collision_box`, all three 2.8 x 2.8 (+-1.4) | huge +-1.85 x +-1.25, big +-1.0 x +-0.75 |

No Aquilo entity declares `map_generator_bounding_box`, `tile_restriction` or
`placement_density` (grep of the 2.1.23 data).

Aquilo tile masks: snow and ice are `ground()` = `{ground_tile}`.
`ammoniacal-ocean`, `ammoniacal-ocean-2` and `brash-ice` use
`ammoniacal_ocean()` = `{water_tile, item, player, doodad, floor}`, with
`resource` **commented out** (`tile-collision-masks.lua`). What follows from
those masks and the code paths above (INFERRED, then MEASURED by the replay
below):

- The three wells pass the candidate check on **every** tile, ocean included.
  So each well group spends exactly 1,024 draws per chunk, whatever its
  probability field.
- Icebergs are rejected on ocean and brash ice (`water_tile`). Each iceberg
  group spends one draw per land tile, plus 2 per success.
- Crude oil (group 5) starts after 1,024 + 1,024 + (huge draws) + (big draws).
  Its place in the stream depends on how many icebergs rolled a success in
  that chunk.
- At apply, wells and icebergs never block each other (no shared layer).
  Wells block wells (`resource` layer): fluorine vents first, then brine,
  then oil. Huge icebergs block big ones.

**Huge and big icebergs are never arbitrated against each other.** They are
separate `order` groups. Big's probability is the higher of the two wherever
either is above 0 (`aquilo-NOTES.md`), so a single arbitration would place no
huge icebergs. Separate groups place huge first, and big fills the gaps. That
is how the game gets about 12% huge (22 of 190 on the real surface below).

## 9. What this explains on the other planets (inferred 2026-10-31, all since confirmed)

Both Vulcanus points below, and the ore group, are measured in "Vulcanus
(2026-12-24)".

- **Issue #22 item 1, huge rocks.** On Vulcanus and Nauvis, huge rocks never
  win a max-probability argmax, yet the game places 20-30% huge. Huge and big
  rocks have different `order` strings (`a[landscape]-c[rock]-a[huge]` and
  `-b[big]` on Vulcanus), so they are separate groups, as on Aquilo. That
  explains the mixed population.
- **The Vulcanus geyser.** The geyser's `order` is `c`, the last group on
  Vulcanus, so its draws start after every earlier group's. A roll seeded with
  salt 0 that starts at the chunk's first draw cannot match it unless every
  earlier group used nothing. That is probably why such a roll placed only 0 to
  1 of the game's 44 geysers (`rust-wasm-port.md`, "Vulcanus"). The geyser goes
  through this same function; it is not a separate path.
- **Vulcanus solid ores share `order` `"b"`**, so they form one group with
  more than one prototype, which needs the richness tie-break.

## 10. Corrections to the 2.1.11 macOS notes

`placement-roll-NOTES.md` holds up, with these corrections:

- "2 jitter draws per PLACED entity" is wrong both ways. They are drawn per
  successful roll **only for placeable-off-grid non-resources**, and they are
  drawn even when the entity then fails the tile check.
- "Rolls over tiles in decreasing index" is right, but it is per group, and
  only over tiles with a winner. Tiles with probability 0 still draw.
- The `+848..+964` grouping loop is the `order` compare in section 1.
- Arbitration is max probability with a richness tie-break, scoped to one
  `order` group. Groups share space through apply-time collision, not through
  arbitration. That confirms the "groups processed sequentially with shared
  space" hypothesis there, for the stream; the shared-space half is the apply
  step in section 7.

## Simulator pseudocode

```
const N = 1024
fn chunk_rng(cx, cy):
    w = u32(0x3FBE2C + 7919*cx + 7907*cy)        # wrapping i32 maths, then as u32
    if w < 342: w = 341
    return taus88(s1=w, s2=w, s3=w)

fn uniform(rng): return rng.next_u32() as f64 * 2^-32

# autoplacers: active entity prototypes, sorted by (order, name) bytewise
groups = split autoplacers into runs of equal `order`

fn generate_chunk(cx, cy) -> list of records:
    rng = chunk_rng(cx, cy)
    queue = []
    best = [-inf; N]; winner = [null; N]; bestRich = [0.0; N]
    for group in groups:
        for ap in group:                              # sorted order within the group
            for i in N-1 down to 0:
                (tx, ty) = (cx*32 + i%32, cy*32 + i/32)
                if tile_mask(tx, ty) & ap.collision_mask: continue
                p = prob_f32(ap, tx, ty); r = rich_f32(ap, tx, ty)
                if !(p > best[i] or (p == best[i] and r > bestRich[i])): continue
                if !tile_restriction_ok(ap, tx, ty): continue
                best[i] = p; winner[i] = ap; bestRich[i] = r
        for i in N-1 down to 0:
            ap = winner[i]
            if ap != null:
                (tx, ty) = (cx*32 + i%32, cy*32 + i/32)
                for attempt in 0 .. ap.placement_density:     # default 1
                    U = uniform(rng)
                    if (best[i] as f64) > U:
                        on_tile(ap, tx, ty, bestRich[i], rng, queue)
            best[i] = -inf; winner[i] = null                  # bestRich NOT reset
    return queue

fn on_tile(ap, tx, ty, rich, rng, queue):                     # positions in 1/256 tile
    pos = (tx*256, ty*256)
    if ap.is_resource:
        pos += (128, 128)
        if !(rich > 0): return
    elif ap.placeable_off_grid:
        dx = trunc(uniform(rng) * 256); dy = trunc(uniform(rng) * 256)   # x first
        pos = ((pos.x + dx) & ~15, (pos.y + dy) & ~15)
    else:
        pos = build_position(ap, pos, dir=0)                  # normal grid snap
    box = ap.map_gen_box + pos                                # defaults to collision_box
    for each tile t in [floor(box.lt) .. floor(box.rb)] (inclusive, both axes):
        if t outside chunk +-32 tiles: return
        if tile_mask(t) & ap.collision_mask: return
    queue.push({ap, pos, rich})

fn apply_chunk(queue, surface):                               # main thread, queue order
    for rec in queue:
        box = rec.ap.map_gen_box (direction 0) + rec.pos
        if surface.collides(box, rec.ap.collision_mask): continue   # tiles + existing entities
        surface.create(rec.ap, rec.pos, amount=rec.rich)
```

## Measured against the game (Aquilo, 2026-10-31)

All at map seed 123456, which gives the derived Aquilo surface seed
3111923328, at default levers.

### A real surface: 209 of 209 entities

Ground truth is `test/fixtures/oracle-aquilo-surface.seed123456.json`, written
by `scripts/probes/aquilo-entity-stream/capture.ts`. It holds the whole
surface at chunk radius 8 (289 chunks, -8..8), with the wells'
`created_effect` stripped so the tiles are the ones before the wells' tile
rewrite. 2.1.23 and 2.0.77 returned the same land, chunks and entities. It has
209 entities: 11 `crude-oil`, 4 `lithium-brine`, 4 `fluorine-vent`, 168
`lithium-iceberg-big`, 22 `lithium-iceberg-huge`. The probe's `README.md` has
the rest.

The replay (`aquilo_real_surface_replay_places_every_entity_the_game_did` in
`crates/fmw-noise/src/fixtures.rs`) runs `generate_chunk` with our probability
fields and **the game's own land and water** from the fixture. It then applies
each queue as `applyEntities` does: in queue order, dropping an entity whose
map-gen box meets an already placed one that shares a collision layer
(well with well, iceberg with iceberg). Result: **209 of 209 placed, at the
same positions to the 1/16 tile, and nothing extra.**

Two apply rules were MEASURED there, not read from the binary
(`Surface::collide` was not read):

- **Boxes that only touch collide.** With strict overlap instead, the replay
  keeps icebergs the game dropped: 214 placed, 201 of them the game's. The
  control is `aquilo_real_surface_replay_controls` (since #553; it was
  `aquilo_real_surface_replay_needs_touching_boxes_to_collide`).
- **Chunks are applied in columns order**, x outer and y inner (#589). The
  order decides which of two entities on either side of a chunk edge
  survives. In a scratch Python simulator (not kept in the repo), a spiral
  order gave 206 of 209 and the reverse order 191. This surface did not tell
  rows from columns: the 640 capture scores the same under both. This note
  used to say row-major, chosen because rows beat those two orders. #589 then
  measured the order itself: the game finishes one big request in columns
  order, 1,173 of 1,173 chunks on Nauvis, Gleba and Aquilo.

**Why it needs the game's land.** A real surface runs tile correction (see
`tile-correction-NOTES.md`), and our resolver does not. Tile correction moves
the shore by a few tiles: about 136 land/water flips against our tiles in the
640 by 640 window. Every land tile is an iceberg candidate and spends a draw,
so a moved shore shifts every later draw in the chunk. Replayed on OUR tiles
in the scratch simulator, only 60 of the 159 big icebergs in the census window
matched. That gap is how tile correction was found to matter. A change of land
subtype (snow against ice) changes nothing for the stream, because every land
tile admits an iceberg.

**Since #553 our own corrected tiles do the same job** (2026-11-27). The
corrected land matches this surface's at all 409,600 tiles, and the replay on
it places the same 209 of 209 (`aquilo_real_surface_replay_on_our_corrected_tiles`).
On the raw argmax it places 222, only 86 of them the game's. That is the path
the app's `all`, `resources` and `rocks` views now draw
(`placement::aquilo::real_surface_window`).

### A real surface over the app's default window: 635 of 635 (#553)

`test/fixtures/oracle-aquilo-real-surface-entities.seed123456.json`
(`scripts/probes/aquilo-real-surface-entities`) holds every well and iceberg
over -512..511 on the map a player gets: no data-stage mod, one radius-18
request. The shipped path (our corrected tiles over the window's chunks plus
one ring, then apply in columns order) places all 635 at the game's positions to the
1/256 tile, and nothing else (`aquilo_entities_whole_window_real_surface`,
release). Rows order gives the same 635 (a control in that test). Without the
ring, 3 of the 635 are wrong. The map preview queues
1,501 in the same window.

The wells' `created_effect` rewrites tiles near each well (2,756 tiles of the
window, up to 5 tiles from a well), but moves no entity: a run with the
effect stripped placed the same entities.

### The preview: the whole 1024 by 1024 PNG, 3 pixels at the edge

**Superseded by #553 as a grade of the shipped render, kept as the record of
the preview's drawing rule.** The engine no longer draws the preview's
entities, so the test named below is gone; the spec now compares the full PNG
as a reference only.

The game's map preview runs no tile correction, so on our raw tiles (the
preview's tiles) the stream reproduces the preview PNG. The preview draws by a
rule that was MEASURED against its PNG, not read from code
(`preview_footprint` in `generate.rs`):

- **No entity-against-entity collision.** Every queued entity is drawn.
- An entity covers the tiles from `floor(left)` to `ceil(right) - 1` on each
  axis. So a box edge that lands exactly on a tile line does not take the
  tile past it. (The generator's tile check is inclusive there; the drawing
  is not.)
- **Each entity is drawn only inside its own chunk**, the chunk that
  generated it.
- Where two entities overlap, the first in queue order wins.

The test is "matches the full PNG on every pixel" in
`test/wasmAquiloRenderParity.spec.ts`, against
`test/fixtures/oracle-preview-aquilo-full.seed123456.png` (tiles -512..511,
one tile per pixel). **0 pixels differ inside a 4-pixel border, and 3 differ
at the bottom edge.** Our per-colour pixel counts equal the game's (crude oil
475, lithium brine 451, fluorine vent 157), except 3 more iceberg pixels.

The 3 belong to one huge iceberg at (211.375, 511.6875). Its box reaches tile
row 512, one row past the capture, and the game did not draw it. The preview
generates no chunk past its own image, so the tile check reads the ground there
as out of map, which blocks an iceberg (0x20abdc7 in 2.1.23). Measured on 2.1.28
(#535): the middle 1024 pixels of a 1088-pixel capture differ from the 1024-pixel
one at exactly these 3 pixels, and there the iceberg is drawn. A real surface has
ground past any window, so the app has nothing to copy here.

### The tiny vent

`the_tiny_vent_lands_where_the_game_puts_it` (`fixtures.rs`): the radius-1
cone at distance 80 has probability 1 on each tile corner inside it, so the
generator queues a vent on each corner its chunk reaches. The first in queue
order is (-40.5, -67.5), which is the census's vent. The rounded centre would
be (-42, -68), but (-41, -68) comes first in decreasing tile order. A real
surface keeps only that first vent, because the others' 2.8-tile boxes
overlap it. The preview draws them all.

## Gleba (2026-11-26): the first group, and a resource that needs no stream

Read from the prototypes on a real Gleba surface
(`test/fixtures/oracle-gleba-real-surface-entities.seed123456.json`,
`scripts/probes/gleba-entities`). Sorted by (`order`, name):

| order | prototypes |
| --- | --- |
| `""` | copper-stromatolite, iron-stromatolite (one group of two) |
| `a[tree]-b[forest]-a` .. `-k`, `a[tree]-d[decorative]-a[water-cane]` | the twelve plants (`gleba_plants`) |
| `b` | stone, the only resource |
| `b[enemy]-c[spawner]-a[large]`, `-b[small]` | the two pentapod nests |

- **The stromatolites set no `order`**, so they share the empty one and form
  ONE group, the first the stream serves. That is the first group of two any
  port has needed: the richness tie-break (section 2) is now in
  `generate_chunk`. Neither autoplace sets a `richness_expression` in the
  Lua, and the port reads 0 for both, so a full tie goes to copper, which
  sorts first. The game's default richness for them was not read; it can only
  matter on a tile where both probabilities are equal and positive, and the
  replay windows hold none.
- **Stone needs no stream.** Its probability is `(size > 0) * (richness >
  1)`, exactly 0 or 1, and the roll is `p > U` with `U` in `[0, 1)`. So the
  plant groups between it and the stromatolites, unported, cannot move it.
- **MEASURED:** replayed on our corrected tiles and applied in columns order
  with touching boxes colliding, the stream places all 5,193 stone and
  stromatolites of the 1024 window at the game's positions, and nothing else.
  Without the apply step the queues hold 8,631. Rows order gives the same
  5,193, so this surface does not tell rows from columns; the order is
  columns because #589 measured the game finishing a big request that way.
  The replay was rows until #589, and `rows` stays as a test control.
- **Plants block stromatolites across chunk edges.** With every control at its
  default, one copper stromatolite of 5,193 is missing: a water-cane from the
  chunk above, applied first, stands where its box crosses the edge. So the
  apply step really does test later groups' entities of earlier chunks, which
  is section 7's rule seen from another planet.

## Gleba (2026-11-27): the plants, and stone removing them

Graded against `oracle-gleba-real-surface-plants.seed123456.json` (plants
on, nests and cliffs off). The whole story and its grades are "Gleba (#454),
slice 4" in `docs/rust-wasm-port.md`; the generator facts are here.

- **Twelve groups of one.** Every plant has its own `order`, so each is its
  own group, served in `order` order after the stromatolites. MEASURED: on
  our corrected tiles the stream places every one of the window's 30,451
  plants at the game's position; water-cane, the last of them, needed all
  eleven before it exact, because each group's draws start after the earlier
  groups' successes (two jitter draws each).
- **`tile_restriction`** (section 2, step 3), READ from the prototypes at
  runtime: only yumako-tree (three yumako soils) and jellystem (three
  jellynut soils). Stingfrond's Lua has a restriction in an `autoplace` key
  its own table overwrites. MEASURED: dropping the restriction, or giving
  stingfrond the overwritten one, each breaks the replay.
- **`ResourceEntity::postSetup` removes trees** (READ as decompiled C from
  2.1.23, file address `0x1fd0180`). Before the cliff search that Vulcanus
  measured, it checks the resource prototype's `tree_removal_probability`
  (prototype `+0x718`): if it is not 0, it takes the smallest squared distance
  in tiles from the resource to a list of positions on the surface (INFERRED:
  the starting positions) and, if that is within `tree_removal_max_distance`
  (`+0x728`) squared, builds an `EntitySearch<Entity>` over the resource's
  AABB widened outward to whole tiles. For each entity found that is not
  already being destroyed and answers a vtable query at `+0x1188` (INFERRED:
  "is a tree"), it draws `U` from a taus88 state at `+0x42c` of the object at
  the entity's `+0x78`, and calls `Entity::forceDestroy` when `U <=
  probability * (1 - d^2 / max^2)`. Stone sets 0.8 and `32 * 32`.
- **That generator is not the placement stream.** No other map-gen function
  reads `+0x42c`, and the object comes from a pointer every entity carries,
  not from the chunk. So its state at a roll depends on every draw before it
  in the whole generation. A tile-by-tile preview cannot reproduce the
  outcome; the port takes the expected one (a plant goes when its odds of
  surviving every stone that covers it fall below one half). MEASURED: the
  29 plants whose box meets a stone's tile, touching included, are all
  removed by that rule; on the plants arm the game kept 2 of them (odds 0.04
  and 0.19), and on the cliffs arm, another generation of the same plants,
  it kept 2 others (0.43 and 0.002) and removed those 2. The outcomes moving
  between generations is the shared generator at work.
- **The search counts a box that only touches** (MEASURED, not READ): the
  cliffs arm removed a sunnycomb whose box only touches its stones' tiles,
  which a real-overlap search could not reach.
- **NOT READ:** whether anything else draws from the shared generator during
  map generation.

## Gleba (2026-11-27): cliffs before entities

Graded against `oracle-gleba-real-surface-cliffs.seed123456.json`; the port
doc's "Gleba (#454), slice 5" has the grades.

- **Section 7's order holds for cliffs:** `applyCliffs` runs before
  `applyEntities` in each chunk's task, and a plant or stromatolite whose box
  meets a standing cliff's oriented box is not placed. MEASURED: without
  that, the 1024 window keeps 425 entities the game does not have.
- **A resource's `postSetup` removes cliffs as well as trees** (the cliff
  branch, `cliff_removal_probability` 1, which every base resource keeps).
  For stone the search box is its own tile. MEASURED: folded into the
  `applyCliffs` test with the queued orientation it is exact over the
  window; without it 12 cliffs stay that the game removed.

## Gleba (2026-11-27): the pentapod nests, a batch penalty and two boxes

Graded against `oracle-gleba-real-surface-nests.seed123456.json`, every
control at its default; the port doc's "Gleba (#454), slice 6" has the
grades.

- **The nests are the last two groups**, `b[enemy]-c[spawner]-a[large]`
  then `-b[small]`, after stone. MEASURED: on our corrected tiles the stream
  places all 67 of the window's nests at the game's positions. Stone's group
  draws one roll per land tile though stone needs no stream, and the nests
  read the stream after those draws.
- **`random_penalty` in a probability is batched per chunk.** The generator
  evaluates the chunk's probabilities as one batch of 1,024 tiles, row-major
  at integer corners, so `random_penalty` seeds once from the chunk's first
  tile and spends draws last to first on positive sources only. That was
  MEASURED for Vulcanus's solid ore (#437); the nests, whose source
  (`enemy_base_probability`, mostly near -1000) is positive on only a few
  tiles of a chunk, are a second planet that needs it.
- **Section 7's two boxes are different boxes** (MEASURED, matching the
  READ). `mapGeneratorWouldCollide` tests the NEW entity's
  `map_generator_bounding_box`, but what it tests against is the entities
  on the surface, which hold their `collision_box`. `gleba-spawner-small`
  is the first entity any port has met whose two boxes differ (+-2.35
  against +-1.35). With the larger box held after placement, the replay
  drops two copper stromatolites the game keeps beside one, and cascades to
  5 nests wrong; with the collision box it is exact.
- **Section 1's size-0 drop, measured.** `prepareAutoplacers` skips an
  autoplacer whose frequency, size or richness is "none", read through the
  autoplace's own `control` (point 7 of "What is not settled"). On Gleba
  every plant carries `gleba_plants` and both nests `gleba_enemy_base`;
  stone and the stromatolites carry none. MEASURED with the nests as the
  probe: at `gleba_plants` size 0 the nests match the game only with the
  plant groups skipped (77 of 77, against 0 of 77 with them run); at
  `gleba_stone` size 0 only with stone's group RUN (67 of 67, against 11 of
  67 skipped); at `gleba_enemy_base` size 0 the game has no nest where
  running the groups would place 27. So size 0 means "none" for a control
  the autoplace carries, and a control the probability reads but the
  autoplace does not carry drops nothing.

## Nauvis (2026-11-28): spawners, worms, and ores that always roll

Graded against `oracle-nauvis-real-surface-enemies.seed123456.json`
(cliffs and resources off, enemies on); the port doc's "Nauvis spawners and
worms against a real surface (#16, slice 2)" has the grades.

- **The ores' group runs with every resource at size 0.** Read at runtime,
  the autoplace of coal, copper-ore, iron-ore and stone names no `control`
  (it is nil), so section 1's size-0 drop does not apply: the probability
  `(size > 0) * clamp(...)` is just 0. Every land tile still wins with a
  finite value and draws one roll, and a resource draws nothing on success.
  MEASURED: the enemies arm's 91 spawners and worms stand at the default
  map's own positions, which they could not if the group had drawn nothing;
  with the group dropped, 1 of 14 lands right in one window.
- **Grid snapping, a second case.** A spawner is not `placeable-off-grid`,
  and its collision box (+-2.2) is 5 tiles wide, an odd number; it stands at
  its tile's centre (MEASURED, 46 of 46). The fish's box is 2 tiles wide and
  stands at the corner. So the snap follows the collision box's width in
  tiles, as `buildPosition` is expected to, though it was not read.
- **Each prototype's `random_penalty` is its own batch.** The six enemy
  probabilities pass `x + seed` with six different seeds, so the six batches
  seed from six first positions. MEASURED: all 91 placed; the batch at `x`
  alone places 11 of 41 in the graded windows.
- **A spawner of one chunk blocks a tree of the next** (MEASURED, once in
  the window): spawners and worms share the rocks' and trees' layers, so the
  later chunk's tree is tested against the spawner's collision box.

## Nauvis (2026-11-29): the six resources, and the trees they remove

Graded against `oracle-nauvis-real-surface-resources.seed123456.json`
(cliffs off, everything else on) and `oracle-nauvis-real-surface-oil.seed123456.json`
(the same over -2048..-1025); the port doc's "Nauvis resources against a
real surface (#16, slice 3, and #584)" has the grades.

- **Two resource groups, neither with a control.** The ores are one group,
  `b` (coal, copper-ore, iron-ore, stone by name), after the dead trees;
  crude oil and uranium are another, `c`, after the worms. Read at runtime,
  none of the six names a `control`, so both groups always run. MEASURED:
  on our corrected tiles the stream places every one of the 9,217 resources
  of the 1024 window and the 12,534 of the oil window at the game's
  positions, and no other.
- **Crude oil's penalty is the chunk batch** (#584): `random_penalty{source
  = 1, amplitude = 48}`, one batch of the chunk's 1,024 tiles, row-major at
  integer corners, seed 1. Its probability is `clamp(field, 0, 1) * (1 -
  48 U)`, the product in f32. What turns the issue's positive tiles into
  the game's few wells is the generator's roll, `p > U` with `p` mostly far
  below 1, then the apply step: wells block wells and ores (a well's box is
  2.8 tiles). MEASURED in the two graded windows: 39 of 39 wells, no extra.
- **A resource whose richness truncates to 0 is not created.** The
  generator queues a resource wherever its richness is above 0 (READ,
  `generateEntities`), but no game resource has an amount below 1, and
  amounts are `floor(richness)` (MEASURED, all 9,344). Iron at (107, -17) rolls a success at
  the game's probability 0.3849 (`calculate_tile_properties`), with richness
  0.3849, and is not there. Where it is dropped (apply or entity creation)
  was not read; the port drops it at the generator, which draws nothing
  for a resource either way.
- **The richness tie-break inside a resource group decided nothing in
  either window**: no two ores reach probability 1 on one tile. A tie at
  or below 0 never places (`p > U` needs `p > 0`), so the port reads a
  richness only for a tie above 0.
- **`ResourceEntity::postSetup` removes Nauvis trees too**, as Gleba's
  stone does (section "Gleba (2026-11-27): the plants, and stone removing
  them"): `tree_removal_probability` 0.8 for the ores and 0.7 for oil and
  uranium, `tree_removal_max_distance` 1,024 tiles, the search box the
  resource's collision box widened to whole tiles (an ore's tile, a well's
  3 by 3). MEASURED on the expected outcome: of the 329 trees in the window
  that some resource reaches, the odds of surviving match the game's
  outcome as odds should (game removed 208 of 219 at odds under 0.1, 34 of
  42 at 0.1 to 0.2, 24 of 36 at 0.2 to 0.3, 12 of 16, 1 of 4, then 6 of 12 at
  0.5 to 0.6); taking the expected outcome leaves 44 of them the other way.
  No tree's box only touches a searched tile here, so the touching rule
  Gleba measured is not graded on Nauvis.
- **That generator is shared with the wells' tile effect.** Crude oil's
  `created_effect` (the two `aquilo-tiles-*` explosions, with a random
  cluster) changes no Nauvis tile: MEASURED, 0 of the 2,197 tiles within 6
  of the 13 wells move when it is stripped. But stripping it moves 48 trees
  and with them the spawners at (-358, 323): the cluster's draws come from
  the same generator the tree removal rolls. So the outcome of a tree's roll
  depends even on effects that change nothing else.

## Nauvis (2026-11-29): the cliffs, and what the entities do to them

Graded against `oracle-nauvis-real-surface-cliffs.seed123456.json` (the
trees arm with the cliffs on), the default arm, and
`oracle-nauvis-real-surface-far.seed123456.json` (the default map over
-2048..-1025); the port doc's "Nauvis cliffs against a real surface (#16,
slice 4)" has the grades.

- **Each chunk's cliffs are created at the start of its own apply**, before
  its entities, and the entities then act on them in three ways. Gleba's
  windows needed only the first; Nauvis's need all three.
  1. **Blocking.** A rock, tree, spawner or worm whose map-gen box meets a
     standing cliff's oriented box (touching counts) is not placed. Only
     cliffs of the entity's own chunk and earlier ones in columns order
     stand by then. MEASURED: with the cliffs blocking nothing, the cliffs
     arm's whole window matches 32,827 of 32,909 entities with 654 extra;
     with them, 32,909 of 32,909.
  2. **`applyCliffs`' entity half.** A chunk's queued cliff whose QUEUED box
     meets an entity an earlier chunk placed is created and then destroyed,
     with the usual cascade (`Surface::wouldCollide`, known from #406 on
     Vulcanus). MEASURED twice in the far window: a big worm of chunk
     (-54, -63) at (-1696.19, -1986.31) takes the queued cliffs of chunk
     (-53, -63) by (-1694, -1987.5), and a second big worm then stands
     where they would have been; a medium worm by (-1374, -1145) does the
     same. Without this rule the far window places 781 cliffs for the
     game's 776 and misses those two worms. Reading the LIVE orientation
     instead of the queued one changes nothing in any window (a gap).
  3. **`ResourceEntity::postSetup` removes cliffs**
     (`cliff_removal_probability` 1 for every resource): every standing
     cliff whose LIVE oriented box the resource's collision box, widened to
     whole tiles, reaches is destroyed. The resources come after the trees
     in each chunk's stream, so a cliff an ore removes has already blocked
     that chunk's trees. MEASURED on the coal patch by (-490, -430), the only
     place in the 1024 window where a resource reaches a cliff: 10 cliffs
     removed and 2 trimmed, all exact.
- **`Cliff::destroyEnd`'s self-destroy is live on Nauvis.** A neighbour that
  loses an end to any of these destroys keeps a smaller box, searches it
  again, and destroys itself when a non-cliff entity meets it (#84's
  destroy trace). MEASURED once: on the coal patch, the cliff at (-494,
  -445.5) is trimmed to `none-to-north` when the coal removes its southern
  neighbour; the trimmed box meets a tree-07 at (-496.25, -445.56) that the
  full box did not, so it goes, and (-494, -449.5) is trimmed to
  `none-to-west`, as in the game. Folding the removal into `applyCliffs`
  with the queued box, as Gleba's stone is, keeps that cliff and misplaces
  the trees around the removed run.
- **Neither the tile half nor `updateConnections` changes a cliff in any of
  the three windows.** `cliffiness_nauvis` closes below an elevation of
  about 4 (`elevation_cliffiness`), so no Nauvis cliff reaches water at
  these settings, and the destroy cascades already trim every end
  `updateConnections` would. Both stay on as the game's rules.
- **`updateConnections` tests a side only against a finished chunk** (status
  above 0x31, 0x25a6c14 in 2.1.23; `apply` writes 0x32 last, 0x198bffe). A
  cliff keeps an end that points into a later chunk. MEASURED on Gleba
  (#606), where the old one-pass model misplaced 14 of 5,140 cliffs; it
  changes nothing in the three Nauvis windows.
- **A cascade reaches only cliffs that exist**, so it never trims a cliff of
  a later chunk.

## Vulcanus (2026-12-24): twelve groups, crater rings, and demolishers

Factorio 2.1.28 (build 88205), two real surfaces of 1024 by 1024 tiles at map
seed 123456 (`scripts/probes/vulcanus-real-surface-entities`): `default`, the
map a player gets, and `moved`, five controls changed and far from spawn. The
port is `crates/fmw-noise/src/placement/vulcanus.rs`.

**The groups, in stream order** (READ from the prototypes at runtime): crater
rings; the five chimneys, one group each; huge rocks, cold and hot; big rocks,
cold and hot; calcite, coal and tungsten; the flaming tree; the tree; the
geyser. None names a `control`, so no slider drops a group.

**What is the same as elsewhere:** columns chunk order, corrected tiles, one
penalty batch per chunk at `(x + 8, y)`, and an ore needs a richness of at
least 1 to exist.

**What is Vulcanus's own:**

- **Hot and cold rocks never compete.** Their tile lists split the ground.
- **A crater ring is one queued entity that becomes up to eight cliffs.** Each
  segment is kept on its own draw (0.9) from a stream seeded by the ring's
  position, then only if its tilted box is clear. Fewer than three segments
  and there is no ring. READ from `CliffCraterPlacer` at 2.1.23.
- **Ores and geysers destroy crater segments** as they do cliffs, even though
  segments are placed first.
- **The ground under a rock depends on the ore's own penalty draw.** The four
  hot tiles read `vulcanus_metal_tile`, which is tungsten's probability. With
  the penalty taken as 1, 535 tiles at patch edges were wrong and a few rocks
  with them.

**The replay**, matched / missing / extra:

| capture | no demolishers | a player's map |
| --- | --- | --- |
| default | 27,199 / 0 / 0 | 27,191 / 0 / 8 |
| moved | 38,634 / 0 / 0 | 38,592 / 0 / 42 |
| seed 987654321, default | 29,663 / 0 / 0 | 29,646 / 5 / 17 |
| seed 987654321, `sliders` | 36,728 / 0 / 2 | 36,714 / 1 / 16 |

The last two rows are an out-of-sample check: another map seed and slider
values nothing here was built against, graded with no change to the code. They
have no committed fixture; the probe's README has the commands.

- **An entity search reads a grid of 2 by 2 tile cells** (#84, 2026-12-25). A
  surface lists each entity in every cell its upright bounds cover, and a
  search looks only in the cells its own bounds cover
  (`Surface::addEntityWithoutSetup`, `HeuristicEntitySearch`). A tilted cliff
  box's bounds are cut down to 1/256 tile, so they can end one step short of a
  cell line the box itself touches. The search then never sees that cliff.
  Until this was in the port, the calcite at (176.5, 342.5) removed the cliff
  at (174, 342.5), which the game keeps, and reshaped the one at (174, 338.5).
  The rule is `cliffs::collision::entity_boxes_meet`, and
  `scripts/probes/cliff-entity-search` asks the game about it directly.
- **Demolishers** are what the second column adds. A surface has them as soon
  as it is generated, and they crush chimneys, rocks, trees and cliffs. A cliff
  beside a crushed one changes shape, which is the 5 and 1 missing at the
  second seed. With `territory_settings` cleared the game has every one of
  them. They are not modelled. **Where they stand depends on the seed alone,
  but what they crush also depends on the order the chunks are made in** (the
  probe's README has the measurement).
- **Tree removal by ores** (`tree_removal_probability`, 0.8) is in the data and
  not in the port. Switching it on changed nothing at the first seed. The 2
  extra trees in the last row fit it: both stand at a chunk's edge beside coal
  of the next chunk. No Vulcanus view draws trees.

**Each rule was switched off on its own** in one 128-tile window
(`vulcanus_replay_controls`): no crater rings costs 4 missing and 6 extra
entities, no crater removal 2 extra, and cliffs that do not block 11 missing
and 19 extra.

## Fulgora (2026-12-24): thirteen groups, and scrap that only removes cliffs

Factorio 2.1.28 (build 88205), real surfaces of 1024 by 1024 tiles
(`scripts/probes/fulgora-real-surface-entities`). The port is
`crates/fmw-noise/src/placement/fulgora.rs`.

**The groups, in stream order** (READ from the prototypes at runtime), one
prototype each, so nothing competes: fulgurite; the vault, attractor, colossal,
huge, big, stonehenge, medium and small ruins; scrap; the sunk medium-tall and
sunk big ruins; the big rock.

**What is Fulgora's own:**

- **The oil ocean blocks everything but the two sunk ruins and the cliffs.**
  Letting it block the sunk ruins too loses all 6 in one 256-tile window.
- **Scrap size 0 does not drop scrap's group.** The sunk ruins and rocks after
  it stand where the default map has them. Dropping the group, as Gleba does
  for its plants, lost 170 rocks of a no-scrap capture.
- **Scrap is blocked by nothing and destroys the cliffs it reaches.** The
  no-scrap map has 3,188 cliffs where the default one has 3,094.
- **Everything else is dropped where it touches a cliff or another entity**
  that is not scrap.
- **Scrap needs a richness of at least 1**, which only shows in vaults.
  Without the rule four captures gain 0, 130, 31 and 83 scrap.
- **The attractor stands at its tile's centre** and spends no jitter draws.

**Small fulgurites cause every miss (tested 2026-12-26).** Each fulgurite's
`created_effect` rolls twelve small ones at 0.15 each when it is created. With a
data-stage mod that removes only that effect, the replay of the same captures is
exact:

| capture | as the game ships: matched / missing / extra | effect removed |
| --- | ---: | ---: |
| 123456, default | 9,920 / 1 / 9 | 9,929 / 0 / 0 |
| 123456, moved | 12,929 / 0 / 8 | 12,937 / 0 / 0 |
| 123456, no-scrap | 6,230 / 1 / 9 | 6,239 / 0 / 0 |
| 314159265, default | 11,396 / 4 / 14 | 11,410 / 0 / 0 |
| 314159265, `sliders` | 13,336 / 5 / 10 | 13,346 / 0 / 0 |
| 777001, default | 10,060 / 0 / 4 | 10,064 / 0 / 0 |
| 42, default | 7,401 / 2 / 8 | 7,409 / 0 / 0 |
| 42, moved | 11,152 / 0 / 2 | 11,154 / 0 / 0 |

- **The one cliff missing and three extra at (-6, 30.5) are the same cause.** The
  fulgurite at (-3.25, 30.5) made a small one at (-5.85, 31.5). Its box ends at
  y = 32 and meets the box of the cliff at (-6, 34.5), in the next chunk down.
  `applyCliffs` destroys a cliff that meets an entity of an earlier chunk, so
  that cliff goes, its neighbour at (-2, 34.5) goes with it, and the one at
  (-6, 30.5) loses an end. Adding that one box to the port's replay before chunk
  (-1, 1) gives the game's cliffs exactly.
- **The rolls cannot be known.** `TriggerEffectItem::apply` (2.1.28, 0x16f5010)
  draws from one random generator that the whole map shares (`Map` + 0x444, saved
  with the map). In a gdb trace nothing reseeds it. Nauvis had already drawn 36
  times before the first Fulgora chunk, and each fulgurite draws 12 times, plus 2
  for each small one made. Any trigger effect with a chance below 1, on any
  surface, moves it, and so does the order the chunks are made in.
- **Shown with captures of one map.** Creating 7 fulgurites on Nauvis first
  brought all three cliffs back. So did making the chunks one by one in reverse
  order. Over 24 histories (500, 1,000, ... 12,000 fulgurites on Nauvis first) all
  24 maps differed. The cliff at (-6, 34.5) stood in 22. In those 24 and the first
  capture it was gone in the 3 where a small fulgurite met its box, and stood in
  the other 22.
- **We draw the likeliest cliffs.** In the 24 histories of each of three captures
  (314159265 default and `sliders`, 123456 default), every cliff the port draws
  stood in at least 18, and none it leaves out stood in more than 6. Cliffs
  differed from ours in 7, 0 and 3 of the 24. Of the fulgurites it draws, 13 stood
  in half the histories or fewer.
- **A trap for the next probe.** The stream slips back into step. A few extra
  fulgurites on Nauvis shift it by whole fulgurites, so once Fulgora places as many
  fewer, the rest of the map is the same again. One extra changed nothing in the
  window. Use hundreds to get a new history.

`FMW_NO_SMALL=1` and `FMW_HISTORY=<n>` on the probe make both kinds of capture.
The fixture `oracle-fulgora-real-surface-entities-default-no-small` holds the 64
tiles round the cliff with the effect removed. Seeds 314159265, 777001 and 42 are
an out-of-sample check, graded with no change to the code.

The `sliders` arm used to have four more cliffs missing and one extra beside
scrap, near (-38, 440) and (354, 332). The 2 by 2 cell rule (see Vulcanus above)
fixed all five.

**Each rule was switched off on its own** in the committed windows, and each
turned the replay red.

## What `generate.rs` does not port, and why each is unreachable today

- **`placement_density`.** The attempt count per tile. No entity prototype
  sets it (only decoratives do), so it is the default 1.
- **Grid snapping** (`buildPosition`) beyond its two measured cases, the
  tile corner for an even-width collision box and the centre for an odd one.
- **`tile_restriction`** is the caller's: Gleba's yumako tree and jellystem
  check it in `placement::gleba`'s `ChunkInputs::candidate`.

The richness tie-break inside a group of more than one prototype is ported
now (Gleba's stromatolites and Vulcanus's three solid ores).

Two smaller gaps in the Aquilo inputs:

- **The richness slider is not passed to the engine.** A well places only where
  its richness is above 0. The app's smallest richness step is 1/6, so
  richness is always above 0 and `aquilo.rs` treats it so. **An imported
  string with an Aquilo richness of 0 would draw wells the game does not
  place.**
- **The ABI's Aquilo `placement_sweep_box` slot is kept but not read.** A
  pixel reads only its own chunk, so a tiled render needs no halo. The slot
  stays so the request layout does not move.

## What is not settled

1. **`Surface::collide` internals (partly read, see "Inside
   `Surface::collide`" in section 7).** That it includes tiles, tests them
   first, and needs a shared layer is now READ. Still open: the existing
   entity's box test (vtable `+0x248`), and the meaning of the mask flag bits
   that skip a shared-layer pair. The edge rule (touching collides) is
   MEASURED above, on Aquilo only.
2. **Order of chunks in apply.** Row-major is MEASURED above on one surface,
   generated by `request_to_generate_chunks({0, 0}, 8)` and
   `force_generate_chunk_requests()`. The order comes from the chunk
   generator's scheduling, not from this function, and was not read. A map
   explored in another order might apply chunks differently.

   **Nauvis refutes row-major for a radius request (#16, 2026-11-28).** On a
   fresh Nauvis surface from one `request_to_generate_chunks({16, 16}, 18)`,
   the fish, rocks and trees of the 1024 window replay 33,481 of 33,481 with
   chunks applied in COLUMNS order (x outer, y inner), and 33,474 with 6
   extras in rows order. All 13 differing entities sit beside four chunk
   corners, where an entity of a diagonal neighbour comes first under one
   order and second under the other. Columns is also the order tile
   correction runs in for the same kind of request
   (`tile-correction-NOTES.md`). Aquilo's and Gleba's captures could not tell
   the two orders apart, so they were first written to apply rows. Both
   #589 and #590 now apply COLUMNS (Aquilo `columns(cx, cy)` in
   `real_surface_window`, Gleba `columns(ecx, ecy)` in
   `render_gleba_entities`). Those captures do not show which order is
   correct, and a capture that tells the two orders apart would settle it.
3. **The generation-time tile grid.** `buildArea` copies tiles from the
   surface (cpp:101-103). The replay shows they are the post-correction
   tiles, at least for this surface. Which stages have run on the
   neighbouring chunks when it copies was not read.
4. **Exactness of the probability value.** The roll compares the noise
   program's f32 output widened to f64. Our fields are bit-exact at tier 1;
   any 1-ULP difference would flip only rolls where `U` lands on that ULP.
5. **A -inf tie with a stale `bestRich`.** If a later group's first
   autoplacer reports exactly -inf, it wins only if its richness beats the
   previous group's stale value. Irrelevant unless an expression gives -inf.
6. **Modes 1 and 2 (`this+0x10`).** Only mode 0 (normal generation) was
   traced into its callees. Modes 1 and 2 look like regenerate paths that use
   the override lists at `+0x80`/`+0x88`.
7. **Whether `getAutoplaceFrequencySizeRichness` drops anything at other
   settings.** At default settings all 5 Aquilo entities are active (the
   209/209 replay depends on it). A control set to "none" would remove a
   group and shift every later group's draws. `generate_chunk` is always
   given all five groups; the wells' size-0 case is handled by the
   probability being 0, which still draws (section 3).
   **On Aquilo no slider can drop a group, read from the data (2.1.23).**
   That function reads the autoplace spec's own `control`, and none of the
   five has one. The wells come from `resource_autoplace_settings`, which
   leaves it commented out (`core/lualib/resource-autoplace.lua:137`,
   `--control = autoplace_control_name, -- doesn't work for planet-specific
   controls.`) and puts the size gate inside the probability instead (`:139`,
   `(var('control:<name>:size') > 0) * (...)`). The two icebergs' autoplace
   tables (`decoratives-aquilo.lua:430`, `:535`) hold only `order` and
   `probability_expression`. So size 0 makes the probability 0, and the group
   still spends its draws. A planet whose entities DO carry a `control` (base
   Nauvis resources outside Space Age's planet controls, for example) needs
   this checked before its port. Gleba's plants and nests do, and it was
   measured there ("Gleba (2026-11-27): the pentapod nests" above): size 0
   drops them, and their draws with them.

## How to re-check

```bash
# The model's unit tests, the Aquilo wiring, and the real-surface tests.
cargo test -p fmw-noise placement::
cargo test -p fmw-noise aquilo_real_surface_replay
cargo test -p fmw-noise aquilo_entit
cargo test -p fmw-noise --release aquilo_entities_whole_window -- --ignored
cargo test -p fmw-noise the_tiny_vent_lands_where_the_game_puts_it

# The render against the real surface, the overlap test and the tiling tests.
pnpm vp test test/wasmAquiloRenderParity.spec.ts

# Re-capture the 640 surface (about 10 seconds, needs both headless installs).
node --experimental-strip-types scripts/probes/aquilo-entity-stream/capture.ts
# Re-capture the 1024 window, the map a player gets (about 10 seconds, 2.1.23).
node --experimental-strip-types scripts/probes/aquilo-real-surface-entities/capture.ts
```

`scripts/verify-rust.sh` lists the two `fixtures.rs` tests under
`POISONED_TESTS`, so the poison phase must turn them red: the roll goes
through `poison::bool_result` in `generate.rs`.

## Appendix: the annotation helper

This joins `objdump` and `llvm-symbolizer --inlining` so each instruction shows
its inlined call chain and source line, printed only when the chain changes.
Usage: `python3 annotate.py <binary> <start-hex> <size> > out.txt`, with an
address and size from the table at the top.

```python
#!/usr/bin/env python3
"""Disassemble [start, start+size) and annotate each instruction with the
inlined call chain + source file:line from llvm-symbolizer, printing the
chain only when it changes.

usage: annotate.py <binary> <start-hex> <size> > out.txt
"""
import re
import subprocess
import sys

binary, start_s, size_s = sys.argv[1], sys.argv[2], sys.argv[3]
start = int(start_s, 16)
size = int(size_s, 0)

asm = subprocess.run(
    ["objdump", "-d", "-C", "--no-show-raw-insn", "-M", "intel",
     f"--start-address={start:#x}", f"--stop-address={start + size:#x}", binary],
    capture_output=True, text=True, check=True).stdout

lines = []
addrs = []
for ln in asm.splitlines():
    m = re.match(r"\s*([0-9a-f]+):\s*(.*)", ln)
    if m:
        a = int(m.group(1), 16)
        lines.append((a, m.group(2)))
        addrs.append(a)

inp = "\n".join(f"{a:#x}" for a in addrs) + "\n"
sym = subprocess.run(
    ["llvm-symbolizer", f"--obj={binary}", "--inlining", "--functions=short",
     "--demangle"],
    input=inp, capture_output=True, text=True, check=True).stdout

blocks = sym.strip("\n").split("\n\n")
chains = {}
for a, blk in zip(addrs, blocks):
    parts = blk.strip().split("\n")
    frames = []
    for i in range(0, len(parts) - 1, 2):
        fn = parts[i]
        loc = parts[i + 1]
        loc = re.sub(r"^.*/(src|Factorio|include)/", r"\1/", loc)
        if loc.startswith("include/"):
            continue
        loc = re.sub(r":0$", "", loc)
        frames.append(f"{fn} @ {loc.rsplit(':',1)[0] if loc.count(':')>=2 else loc}")
    chains[a] = frames

prev = None
for a, text in lines:
    ch = chains.get(a)
    key = tuple(ch) if ch else None
    if key != prev:
        if ch:
            print("    ;; " + "  <-  ".join(ch))
        prev = key
    print(f"{a:x}: {text}")
```
