"""Independently decode the WASM request bytes and build the v3 round-trip fixture.

This is deliberately NOT the TypeScript writer, and not the Rust reader either.
It is a third implementation, written straight from the layout table in
`crates/fmw-wasm/src/abi.rs`, so a wrong offset, a wrong field order or a wrong
byte order shows up as a disagreement rather than as two halves agreeing with
each other.

What it can and cannot check:

- It CAN check every offset, the endianness, the field order, the eleven
  Vulcanus scalars and both world boxes' edges against the request that produced
  them.
- It CANNOT reproduce the Fulgora and Vulcanus trig VALUES, because those are
  the game's own sin/cos polynomial (#531) computed in V8 from a seed-derived
  angle, which this script does not recompute for those two planets - and V8
  rather than the module computes them, which is the whole point of #270 and
  the reason the trig crosses the boundary as values in the first place. So it
  checks that trig
  block by a property instead: `sin^2 + cos^2 == 1` to within an f32 epsilon
  for each of the ten pairs, which a mis-offset or half-shifted block fails.
- For Aquilo it DOES reproduce them. The Aquilo arm's trig bytes are this
  script's own copy of the game's sin and cos polynomial (`game_poly`, #531) of
  the three bearings, and they equal what V8 gives: the TypeScript writer
  produces exactly these bytes (`wasmFulgoraRenderParity.spec.ts`). Before #531
  they were Python's libm `f32(sin)` and `f32(cos)`, which agreed with V8 only
  by luck at those three angles and sit one ULP from the game on about 5% of
  inputs. `decode_aquilo` still compares with a 2e-7 tolerance.

Usage: python3 verify-wasm-request.py <encoder-output.json> <fixture-output.json>
"""

import json
import math
import struct
import sys

MAGIC = 0x52574D46
ABI_VERSION = 3
COMMON_BYTES = 64
ACCURACY_OFFSET = 56
"""v3: a u32 accuracy at 56, then a u32 of padding, so the blocks start at 64."""
ACCURACY = {"high": 0, "fast": 1}
"""Must equal fmw_wasm::abi::Accuracy. An omitted accuracy is High."""
FULGORA_PARAMS_BYTES = 80
VULCANUS_PARAMS_BYTES = 312
PLANET = {"fulgora": 0, "vulcanus": 1, "nauvis": 2, "aquilo": 3, "gleba": 4}
GLEBA_PARAMS_BYTES = 88
"""Must equal fmw_wasm::abi::GLEBA_PARAMS_BYTES."""
VIEW = {
    "landmask": 0,
    "terrain": 1,
    "scrapFootprint": 2,
    "cliffs": 3,
    "rocks": 4,
    "resources": 5,
    "all": 6,
    "trees": 7,
    "enemies": 8,
    "elevationLakes": 9,
    "elevationNauvis": 10,
    "elevationIsland": 11,
    "entityFootprint": 12,
    "towerScores": 13,
    "buildTiles": 14,
}

BEARING_NAMES = [
    "spawnAshlands",
    "spawnMountains",
    "spawnBasalts",
    "biomeVolcanoSpot",
    "biomeProtector",
    "resourceTungsten",
    "resourceCoal",
    "resourceCalcite",
    "resourceSulfurFar",
    "resourceSulfurNear",
]


AQUILO_PARAMS_BYTES = 128
"""Must equal fmw_wasm::abi::AQUILO_PARAMS_BYTES."""

NAUVIS_MAX_STARTING_POINTS = 8
"""Must equal fmw_wasm::abi::NAUVIS_MAX_STARTING_POINTS."""

NAUVIS_STARTING_AREA_RADIUS_OFFSET = 376 + 8 + NAUVIS_MAX_STARTING_POINTS * 16
"""Must equal fmw_wasm::abi::NAUVIS_STARTING_AREA_RADIUS_OFFSET.

Just past the starting-point list.
"""

NAUVIS_ELEVATION_OFFSET = NAUVIS_STARTING_AREA_RADIUS_OFFSET + 8
"""Must equal fmw_wasm::abi::NAUVIS_ELEVATION_OFFSET; the override bits follow."""

NAUVIS_ELEVATION = {"nauvis": 0, "lakes": 1, "island": 2}
NAUVIS_OVERRIDE_BITS = {
    "moistureBasic": 1,
    "auxBasic": 2,
    "cliffinessBasic": 4,
    "cliffElevationFromElevation": 8,
    "noForestPaths": 16,
}

NAUVIS_PARAMS_BYTES = NAUVIS_ELEVATION_OFFSET + 16
"""Must equal fmw_wasm::abi::NAUVIS_PARAMS_BYTES.

376 bytes of levers and boxes, then the starting-point block: one count
plus NAUVIS_MAX_STARTING_POINTS [x, y] pairs, added by #227 so a moved
spawn no longer has to fall back to the TypeScript renderer, then one f64
for the starting-area radius (the enemy-base field's 20 / radius term),
appended with no version bump: the block grew 512 -> 520.
"""


def u32(b, off):
    return struct.unpack_from("<I", b, off)[0]


def f64(b, off):
    return struct.unpack_from("<d", b, off)[0]


def check(label, got, want):
    if got != want:
        raise AssertionError(f"{label}: decoded {got!r}, request says {want!r}")


def decode_common(b, req, params_bytes):
    check("magic", u32(b, 0), MAGIC)
    check("abiVersion", u32(b, 4), ABI_VERSION)
    check("planet", u32(b, 8), PLANET[req["planet"]])
    check("view", u32(b, 12), VIEW[req.get("view", "landmask")])
    check("seed0", u32(b, 16), req["seed0"])
    check("width", u32(b, 20), req["width"])
    check("height", u32(b, 24), req["height"])
    check("paramsBytes", u32(b, 28), params_bytes)
    check("originX", f64(b, 32), req["originX"])
    check("originY", f64(b, 40), req["originY"])
    check("tilesPerPixel", f64(b, 48), req["tilesPerPixel"])
    check("accuracy", u32(b, ACCURACY_OFFSET), ACCURACY[req.get("accuracy", "high")])
    check("padding", u32(b, ACCURACY_OFFSET + 4), 0)


def decode_fulgora(b, req):
    want = COMMON_BYTES + FULGORA_PARAMS_BYTES
    if len(b) != want:
        raise AssertionError(f"fulgora request is {len(b)} bytes, expected {want}")
    decode_common(b, req, FULGORA_PARAMS_BYTES)
    p = COMMON_BYTES
    check("islandsFrequency", f64(b, p), req["islandsFrequency"])
    check("islandsSize", f64(b, p + 8), req["islandsSize"])
    # The two scrap sliders (#363), which grew this block from 48 to 64. They
    # sit AFTER the trig rather than beside the island sliders, because the
    # block is append-only - putting them with the other controls would move
    # the trig and break every reader that already knows its offsets.
    #
    # `req` may omit them, because `FulgoraRenderRequest` makes them optional
    # and `writeFulgoraParams` substitutes the neutral 1. This decoder
    # substitutes the same 1, from the layout table rather than from the
    # writer, so a writer that defaulted to 0 - the `Default` value on the Rust
    # side, and the plausible mistake - fails here.
    check("scrapFrequency", f64(b, p + 48), req.get("scrapFrequency", 1))
    check("scrapSize", f64(b, p + 56), req.get("scrapSize", 1))
    # The `fulgora_cliff` control (#400), appended the same way: 64 -> 80.
    check("cliffFrequency", f64(b, p + 64), req.get("cliffFrequency", 1))
    check("cliffContinuity", f64(b, p + 72), req.get("cliffContinuity", 1))
    trig = {
        "sinStart": f64(b, p + 16),
        "cosStart": f64(b, p + 24),
        "sinVault": f64(b, p + 32),
        "cosVault": f64(b, p + 40),
    }
    for name, (s, c) in [
        ("start", (trig["sinStart"], trig["cosStart"])),
        ("vault", (trig["sinVault"], trig["cosVault"])),
    ]:
        norm = s * s + c * c
        if abs(norm - 1.0) > 1e-6:
            raise AssertionError(f"fulgora {name}: sin^2+cos^2 = {norm}, not 1")
    return trig


def decode_nauvis(b, req):
    """Nauvis's block: 21 scalar levers, TWO world boxes, and 18 more in six
    per-resource triples. No trig.

    The simplest of the three, and the only structural check available is that
    every field lands at its own offset - there is no unit-norm property to
    lean on and no box to check for inversion. That is fine here and it is
    worth saying WHY, because the Vulcanus block's history is the opposite
    lesson: a property check is not a structural check, and its unit-norm test
    passed a planted swap of two bearings.

    **The distinctness below is load-bearing, and it used to be a claim rather
    than a check.** This docstring already argued that "distinct scalars read
    back at distinct offsets cannot be swapped without one reading wrong" - but
    the fixture it was checking carried only two distinct values across eight
    fields (five 1.0s and three 0.0s), so a swap of `moistureFrequency` and
    `auxFrequency` passed every assertion here. The argument was sound and the
    DATA did not instantiate it, which is the same shape of failure as the
    bearing swap it cites. The fixture now uses twelve distinct values and the
    assertion below is what stops a future edit quietly undoing that.
    """
    expected = COMMON_BYTES + NAUVIS_PARAMS_BYTES
    if len(b) != expected:
        raise AssertionError(f"nauvis request is {len(b)} bytes, expected {expected}")
    decode_common(b, req, NAUVIS_PARAMS_BYTES)
    p = COMMON_BYTES
    fields = [
        "waterLevel",
        "segmentationMultiplier",
        "moistureFrequency",
        "moistureBias",
        "auxFrequency",
        "auxBias",
        "startingAreaMoistureSize",
        "startingAreaMoistureFrequency",
        # Read by the TREE overlay and by nothing else.
        "temperatureFrequency",
        "temperatureBias",
        "treesFrequency",
        "treesSize",
        "rocksFrequency",
        "rocksSize",
        "enemyFrequency",
        "enemySize",
        "cliffFrequency",
        "cliffContinuity",
        "cliffElevation0",
        "cliffElevationInterval",
        "cliffRichness",
    ]
    values = [req[name] for name in fields]
    if len(set(values)) != len(values):
        raise AssertionError(
            "the nauvis fixture must use a DISTINCT value per lever - "
            "with a repeat, a swap of the two that share it reads correct"
        )
    # The offsets are NOT a flat walk any more: the sweep box sits between the
    # rock levers and the enemy ones, so everything after index 14 is shifted by
    # the box's 32 bytes. Written as an explicit offset per field rather than
    # `p + i * 8`, because that expression silently read the box as two levers.
    for i, name in enumerate(fields):
        at = p + i * 8 if i < 14 else p + 32 + i * 8
        check(name, f64(b, at), req[name])

    # The sweep box is checked by SHAPE rather than by distinctness, the way
    # Vulcanus's two are. A rock mark is a symmetric 3x3 centred on its pixel,
    # so the halo has to be equal on all four sides and strictly positive - an
    # inverted or lopsided box would still decode as four fine scalars.
    sweep = [f64(b, p + 112 + i * 8) for i in range(4)]
    want = req["placementSweepBox"]
    for i, key in enumerate(("x0", "y0", "x1", "y1")):
        check(f"placementSweepBox.{key}", sweep[i], want[key])
    if not (sweep[0] < sweep[2] and sweep[1] < sweep[3]):
        raise AssertionError(f"placementSweepBox is inverted: {sweep}")
    px0 = req["originX"]
    py0 = req["originY"]
    px1 = px0 + req["width"] * req["tilesPerPixel"]
    py1 = py0 + req["height"] * req["tilesPerPixel"]
    lo_x, hi_x = px0 - sweep[0], sweep[2] - px1
    lo_y, hi_y = py0 - sweep[1], sweep[3] - py1
    if not (lo_x == hi_x == lo_y == hi_y > 0):
        raise AssertionError(
            f"placementSweepBox is not a symmetric halo: {lo_x}, {hi_x}, {lo_y}, {hi_y}"
        )

    # The cliff cell box is the SECOND one, and the whole reason Nauvis needs
    # two. It is checked by SHAPE against the first: this one must be
    # asymmetric on at least one axis where the sweep box must be symmetric on
    # both, so a writer that sent the same box twice - or swapped them - fails
    # one check or the other. Equality alone is also refused, because two
    # correct-looking rectangles that happen to match would satisfy every
    # per-value check.
    cells = [f64(b, p + 200 + i * 8) for i in range(4)]
    want_cells = req["cellQueryBox"]
    for i, key in enumerate(("x0", "y0", "x1", "y1")):
        check(f"cellQueryBox.{key}", cells[i], want_cells[key])
    if not (cells[0] < cells[2] and cells[1] < cells[3]):
        raise AssertionError(f"cellQueryBox is inverted: {cells}")
    if cells == sweep:
        raise AssertionError(
            "cellQueryBox equals placementSweepBox - the two halos are "
            "different shapes, so an equal pair means one was sent twice"
        )
    c_lo_x, c_hi_x = px0 - cells[0], cells[2] - px1
    c_lo_y, c_hi_y = py0 - cells[1], cells[3] - py1
    if c_lo_x == c_hi_x and c_lo_y == c_hi_y:
        raise AssertionError(
            f"cellQueryBox is symmetric on both axes - the cliff block spans "
            f"px-2..=px+1, so its halo cannot be: "
            f"{c_lo_x}, {c_hi_x}, {c_lo_y}, {c_hi_y}"
        )

    # Six per-resource triples, in RESOURCE_CATALOG order. Read as a table
    # rather than as eighteen more scalars, because the failure this guards
    # against is a whole TRIPLE landing at a neighbour's offset - which reads as
    # a plausible planet with two ores exchanged, and which a flat list of
    # eighteen names would describe but not make legible.
    want_res = req["resourceLevers"]
    if len(want_res) != 6:
        raise AssertionError(f"resourceLevers must hold 6 triples, got {len(want_res)}")
    res = []
    for i in range(6):
        at = p + 232 + i * 24
        triple = [f64(b, at), f64(b, at + 8), f64(b, at + 16)]
        for j, lever in enumerate(("frequency", "size", "richness")):
            check(f"resourceLevers[{i}].{lever}", triple[j], want_res[i][j])
        res.append(triple)

    # Distinctness across EVERY lever, scalar and per-resource together. Two
    # triples that shared a value would let a swap of those two resources read
    # back correct, which is the same hole the eight-lever fixture had.
    flat = values + [v for triple in res for v in triple]
    if len(set(flat)) != len(flat):
        raise AssertionError(
            "the nauvis fixture must use a DISTINCT value per lever, "
            "resource triples included"
        )

    # The starting-point block (#227). Written from the layout table rather
    # than from the encoder: count at p + 376, then eight [x, y] pairs.
    #
    # Checked as PAIRS, not as a flat run of sixteen scalars. Flattening is
    # what would let an [x, y] read transposed, or the list sit one slot out
    # against its count, and still line up - the same shape of hole the
    # bearing swap exposed on Vulcanus. So each pair is checked against its
    # own request entry, x and y separately, and the fixture must make x != y
    # within every pair or a transpose reads correct.
    want_spawn = req.get("startingPositions", [])
    if len(want_spawn) > NAUVIS_MAX_STARTING_POINTS:
        raise AssertionError(
            f"startingPositions holds {len(want_spawn)} points, over the cap "
            f"of {NAUVIS_MAX_STARTING_POINTS}"
        )
    count = f64(b, p + 376)
    check("startingPositionCount", count, float(len(want_spawn)))
    for i in range(NAUVIS_MAX_STARTING_POINTS):
        at = p + 384 + i * 16
        x, y = f64(b, at), f64(b, at + 8)
        if i < len(want_spawn):
            check(f"startingPositions[{i}].x", x, want_spawn[i]["x"])
            check(f"startingPositions[{i}].y", y, want_spawn[i]["y"])
            if x == y:
                raise AssertionError(
                    f"startingPositions[{i}] has x == y ({x}), so a transposed "
                    "pair would read back correct"
                )
        elif (x, y) != (0.0, 0.0):
            # Past the count the slots must be zeroed. A writer that left stale
            # bytes there is invisible today - nothing reads them - and becomes
            # a wrong spawn the moment the count grows.
            raise AssertionError(
                f"startingPositions[{i}] is past the count but holds ({x}, {y})"
            )
    # Distinct POINTS as well as distinct coordinates, so a swap of two whole
    # points cannot read back correct either.
    pts = [(pt["x"], pt["y"]) for pt in want_spawn]
    if len(set(pts)) != len(pts):
        raise AssertionError(
            "the nauvis fixture must use DISTINCT starting points - with a "
            "repeat, a swap of the two that share it reads correct"
        )

    # The starting-area radius, the block's LAST slot (appended after the
    # starting points). Read from the layout table's offset, and required to be
    # distinct from every other lever so a swap with one of them reads wrong.
    want_radius = req["startingAreaRadius"]
    got_radius = f64(b, p + NAUVIS_STARTING_AREA_RADIUS_OFFSET)
    check("startingAreaRadius", got_radius, want_radius)
    if want_radius in flat:
        raise AssertionError(
            "startingAreaRadius repeats another lever's value, so a swap "
            "with it would read back correct"
        )

    # The map type (#486), the block's last two slots: what `elevation` names,
    # then the other overrides as bits.
    overrides = req["overrides"]
    check(
        "overrides.elevation",
        f64(b, p + NAUVIS_ELEVATION_OFFSET),
        float(NAUVIS_ELEVATION[overrides["elevation"]]),
    )
    want_bits = sum(bit for k, bit in NAUVIS_OVERRIDE_BITS.items() if overrides[k])
    check("override bits", f64(b, p + NAUVIS_ELEVATION_OFFSET + 8), float(want_bits))
    if p + NAUVIS_ELEVATION_OFFSET + 16 != len(b):
        raise AssertionError("the override bits are not the block's last slot")

    # A planted reordering of two levers that happen to hold the SAME value
    # would slip past the loop above, so the fixture's request must not make
    # that possible for more than the defaults it deliberately uses.
    return {
        "levers": fields,
        "placementSweepBox": want,
        "cellQueryBox": want_cells,
        "resourceLevers": want_res,
        "startingPositions": want_spawn,
        "startingAreaRadius": want_radius,
        "overrides": overrides,
    }


def decode_vulcanus(b, req):
    if len(b) != COMMON_BYTES + VULCANUS_PARAMS_BYTES:
        raise AssertionError(f"vulcanus request is {len(b)} bytes, expected 376")
    decode_common(b, req, VULCANUS_PARAMS_BYTES)
    p = COMMON_BYTES
    check("volcanismFrequency", f64(b, p), req["volcanismFrequency"])
    check("volcanismSize", f64(b, p + 8), req["volcanismSize"])
    check("temperatureBias", f64(b, p + 16), req["temperatureBias"])
    for i, key in enumerate(
        ["tungstenOre", "vulcanusCoal", "calcite", "sulfuricAcidGeyser"]
    ):
        check(f"{key}.frequency", f64(b, p + 24 + i * 16), req[key]["frequency"])
        check(f"{key}.size", f64(b, p + 32 + i * 16), req[key]["size"])

    trig = {}
    seen = []
    for i, name in enumerate(BEARING_NAMES):
        at = p + 88 + i * 16
        s, c = f64(b, at), f64(b, at + 8)
        norm = s * s + c * c
        if abs(norm - 1.0) > 1e-6:
            raise AssertionError(f"{name}: sin^2+cos^2 = {norm}, not 1")
        trig[name] = {"sin": s, "cos": c}
        seen.append((s, c))
    # The volcano-spot disc IS the mountains bearing, so exactly one pair is a
    # legitimate duplicate. Any other repeat means two bearings collapsed.
    if seen[3] != seen[1]:
        raise AssertionError("biomeVolcanoSpot must equal spawnMountains")
    distinct = len(set(seen))
    if distinct != len(seen) - 1:
        raise AssertionError(
            f"{len(seen) - distinct} duplicate bearing pairs, expected exactly 1"
        )

    # The unit-norm property above cannot see two bearings SWAPPED - both pairs
    # are still unit-norm, and a swap is the failure that produces a plausible
    # planet with its biomes rotated. Measured: a planted swap of
    # resourceTungsten and resourceCoal passed every check above.
    #
    # So recover each angle with atan2 and check the RELATIONSHIPS the Lua
    # defines between them. That is independent of the writer - the offsets come
    # from planet-vulcanus-map-gen.lua, not from request.ts - and it pins which
    # slot is which rather than only that each slot holds an angle.
    #
    # atan2 recovers the angle modulo 360 to about 1e-7 degrees, and the f32
    # narrowing at a 3600-degree magnitude costs about 2.4e-4, so 0.01 is loose
    # enough to never fire on rounding and tight enough that the smallest real
    # offset here (10 degrees) is a thousand times the tolerance.
    def degrees_of(name):
        t = trig[name]
        return math.degrees(math.atan2(t["sin"], t["cos"])) % 360.0

    def circular_delta(x, y):
        """Signed shortest distance between two angles, in degrees.

        `(x - y) % 360` is wrong here: a true difference of -1e-13 comes back as
        359.999..., which reads as "not 120 degrees" and flips the inferred
        starting direction. Centring on 180 before the modulo is what makes a
        hair below and a hair above zero both read as zero.
        """
        return abs((x - y + 180.0) % 360.0 - 180.0)

    a = degrees_of("spawnAshlands")
    direction = 1.0 if circular_delta(degrees_of("spawnMountains") - a, 120.0) < 0.01 else -1.0
    expected = {
        "spawnMountains": 120.0 * direction,
        "spawnBasalts": 240.0 * direction,
        "biomeVolcanoSpot": 120.0 * direction,
        "biomeProtector": (120.0 + 180.0) * direction,
        "resourceTungsten": 240.0 * direction - 10.0 * direction,
        "resourceCoal": 15.0 * direction,
        "resourceCalcite": 120.0 * direction - 20.0 * direction,
        "resourceSulfurFar": 120.0 * direction + 10.0 * direction,
        "resourceSulfurNear": 120.0 * direction + 30.0 * direction,
    }
    for name, offset in expected.items():
        got = (degrees_of(name) - a) % 360.0
        want = offset % 360.0
        if circular_delta(got, want) > 0.01:
            raise AssertionError(
                f"{name}: sits {got:.4f} degrees from ashlands, expected {want:.4f}"
            )

    # The cliff cell query box, appended when the `cliffs` view landed.
    #
    # The value check below is what catches a wrong offset, a transposition or a
    # shifted block - all five planted breaks were caught by it. The two
    # structural checks after it are constraints on the FIXTURE rather than
    # break-catchers: they refuse a fixture whose edges repeat or whose box is
    # inverted, because against such a box the value check would stop
    # discriminating. Recorded that way round because "five breaks caught" is
    # true of the value check and would be a false claim about the other two.
    box = req.get("cellQueryBox")
    if box is None:
        raise AssertionError("the vulcanus arm must carry an explicit cellQueryBox")
    edges = [f64(b, p + 248 + i * 8) for i in range(4)]
    for i, key in enumerate(["x0", "y0", "x1", "y1"]):
        check(f"cellQueryBox.{key}", edges[i], box[key])
    if len(set(edges)) != 4:
        raise AssertionError(f"cellQueryBox edges are not all distinct: {edges}")
    if not (edges[0] < edges[2] and edges[1] < edges[3]):
        raise AssertionError(f"cellQueryBox is inverted on an axis: {edges}")
    cell_box = {"x0": edges[0], "y0": edges[1], "x1": edges[2], "y1": edges[3]}

    # The placement sweep box, appended when the rock and resource overlays
    # landed. Same value check, same reasoning.
    sweep_req = req.get("placementSweepBox")
    if sweep_req is None:
        raise AssertionError("the vulcanus arm must carry an explicit placementSweepBox")
    sweep = [f64(b, p + 280 + i * 8) for i in range(4)]
    for i, key in enumerate(["x0", "y0", "x1", "y1"]):
        check(f"placementSweepBox.{key}", sweep[i], sweep_req[key])
    if len(set(sweep)) != 4:
        raise AssertionError(f"placementSweepBox edges are not all distinct: {sweep}")
    if not (sweep[0] < sweep[2] and sweep[1] < sweep[3]):
        raise AssertionError(f"placementSweepBox is inverted on an axis: {sweep}")

    # The two boxes are adjacent, the same size and the same shape, which makes
    # them the pair most likely to be wired to one another. The per-edge value
    # check above already catches every mis-wiring that was planted - the cliff
    # box in both slots, the two swapped, a block shifted by one f64 - so the
    # two checks below are here for the one break it CANNOT catch: a halo of the
    # wrong shape whose request was edited to agree with it. Measured, not
    # assumed.
    # This one caught none of the six planted breaks and is a constraint on the
    # FIXTURE, like the distinctness checks above: it refuses a fixture in which
    # the two boxes have collapsed onto each other, where the value check would
    # stop discriminating between them.
    if any(a == c for a, c in zip(edges, sweep)):
        raise AssertionError(f"a cell-query edge coincides with a sweep edge: {edges} {sweep}")
    px0, py0 = req["originX"], req["originY"]
    px1 = px0 + req["width"] * req["tilesPerPixel"]
    py1 = py0 + req["height"] * req["tilesPerPixel"]
    lo_x, hi_x = px0 - sweep[0], sweep[2] - px1
    lo_y, hi_y = py0 - sweep[1], sweep[3] - py1
    if not (lo_x == hi_x == lo_y == hi_y > 0):
        raise AssertionError(
            f"placementSweepBox is not a symmetric halo: {lo_x}, {hi_x}, {lo_y}, {hi_y}"
        )
    # The cliff halo must be asymmetric on at least one axis. `cliffCellQueryBox`
    # is asymmetric on both, because the block spans `px - 2 ..= px + 1`; this
    # fixture's box happens to be symmetric on x and asymmetric on y, and one
    # axis is all the check needs to keep the two boxes distinguishable by
    # shape.
    if (px0 - edges[0]) == (edges[2] - px1) and (py0 - edges[1]) == (edges[3] - py1):
        raise AssertionError(
            "cellQueryBox is symmetric on both axes - it must not be, or the two "
            "boxes are indistinguishable by shape"
        )
    return trig, cell_box, {"x0": sweep[0], "y0": sweep[1], "x1": sweep[2], "y1": sweep[3]}


def f32(v):
    """Round a Python float to the nearest f32, the noise machine's per-op step."""
    return struct.unpack("<f", struct.pack("<f", v))[0]


# The Aquilo arm's request, written HERE rather than read from the encoder's
# output. The bytes below are built by `encode_aquilo` from the layout table in
# abi.rs and then checked by `decode_aquilo`, so the committed arm comes from
# this file and not from running request.ts and pasting what it printed.
AQUILO_REQUEST = {
    "planet": "aquilo",
    "view": "all",
    "seed0": 3111923328,
    "width": 8,
    "height": 4,
    "originX": -512.5,
    "originY": 256.25,
    "tilesPerPixel": 2,
    # Distinct, non-default per lever, so a swapped field is visible. The
    # fluorine size is the f32 the game reads back for 1/6.
    "aquiloResourceControls": {
        "crudeOil": {"frequency": 1.5, "size": 0.5},
        "lithiumBrine": {"frequency": 0.75, "size": 2},
        "fluorineVent": {"frequency": 3, "size": 0.1666666716337204},
    },
    # A symmetric one-pixel (two-tile) halo, as the placement marks need.
    "placementSweepBox": {"x0": -514.5, "y0": 254.25, "x1": -494.5, "y1": 266.25},
}


def aquilo_angles(seed0):
    """The three bearings in degrees, from aquilo's map-gen Lua: the seed
    normalised, times 3600, then + 120 and + 240, each step narrowed to f32.

    The seed is normalised by 2^32 - 1, not 2^32 (#531): the game maps the whole
    u32 range onto the closed interval [0, 1]."""
    base = f32(f32(seed0 / 4294967295) * 3600)
    return [base, f32(base + 120), f32(base + 240)]


def game_poly(t):
    """The game's own sin/cos polynomial (#531), written here from the steps in
    the issue rather than copied from gameTrig.ts: t is the argument already
    scaled by 1 / 2pi (and shifted by -0.25 for sine). Python's round() is
    round-half-even, which is what the game's cvtpd2dq does."""
    f = abs(t - round(t))
    u = 0.25 - f
    u2 = u * u
    u4 = u2 * u2
    lo = u2 * -41.34167506665737 + 6.283185269630412
    hi = u2 * -76.56887678023256 + 81.60201529595571
    p = hi * u4 + lo
    return f32((u4 * u4 * 39.65735524898863 + p) * u)


def aquilo_trig(angle):
    """(sin, cos) of an angle through the same f32 lattice request.ts names:
    radians = f32(f32(a / 180) * f32(pi)), then the GAME's sin and cos.

    Before #531 this was Python's libm, which is correctly rounded and so one
    ULP off the game on about 5% of inputs. decode_aquilo still compares with a
    tolerance rather than exactly.
    """
    radians = f32(f32(angle / 180) * f32(math.pi))
    x = f32(radians)
    t = x * 0.15915494309189535
    return game_poly(t + -0.25), game_poly(t)


def encode_aquilo(req):
    """Build the 192-byte request from the layout table, with struct."""
    b = bytearray(COMMON_BYTES + AQUILO_PARAMS_BYTES)
    struct.pack_into(
        "<IIIIIII",
        b,
        0,
        MAGIC,
        ABI_VERSION,
        PLANET[req["planet"]],
        VIEW[req["view"]],
        req["seed0"],
        req["width"],
        req["height"],
    )
    struct.pack_into("<I", b, 28, AQUILO_PARAMS_BYTES)
    struct.pack_into("<ddd", b, 32, req["originX"], req["originY"], req["tilesPerPixel"])
    struct.pack_into("<I", b, ACCURACY_OFFSET, ACCURACY[req.get("accuracy", "high")])
    p = COMMON_BYTES
    c = req["aquiloResourceControls"]
    levers = [c["crudeOil"], c["lithiumBrine"], c["fluorineVent"]]
    for i, lv in enumerate(levers):
        struct.pack_into("<dd", b, p + i * 16, lv["frequency"], lv["size"])
    for i, angle in enumerate(aquilo_angles(req["seed0"])):
        s, co = aquilo_trig(angle)
        struct.pack_into("<dd", b, p + 48 + i * 16, s, co)
    box = req["placementSweepBox"]
    struct.pack_into("<dddd", b, p + 96, box["x0"], box["y0"], box["x1"], box["y1"])
    return bytes(b)


def decode_aquilo(b, req):
    """Aquilo's block: six levers, three (sin, cos) pairs, one sweep box."""
    want = COMMON_BYTES + AQUILO_PARAMS_BYTES
    if len(b) != want:
        raise AssertionError(f"aquilo request is {len(b)} bytes, expected {want}")
    decode_common(b, req, AQUILO_PARAMS_BYTES)
    p = COMMON_BYTES
    c = req["aquiloResourceControls"]
    names = ["crudeOil", "lithiumBrine", "fluorineVent"]
    flat = []
    for i, name in enumerate(names):
        check(f"{name}.frequency", f64(b, p + i * 16), c[name]["frequency"])
        check(f"{name}.size", f64(b, p + 8 + i * 16), c[name]["size"])
        flat += [c[name]["frequency"], c[name]["size"]]
    # Distinct per lever, or a swap of two that share a value reads correct.
    if len(set(flat)) != len(flat):
        raise AssertionError("the aquilo fixture must use a DISTINCT value per lever")

    # The trig: unit norm, then each angle recovered with atan2 and checked
    # against the offsets the Lua gives the three bearings. Unit norm alone
    # cannot see two bearings swapped, and a swap rotates the wells.
    trig = {}
    pairs = []
    for i, name in enumerate(names):
        s, co = f64(b, p + 48 + i * 16), f64(b, p + 56 + i * 16)
        if abs(s * s + co * co - 1.0) > 1e-6:
            raise AssertionError(f"{name}: sin^2+cos^2 = {s * s + co * co}, not 1")
        trig[name] = {"sin": s, "cos": co}
        pairs.append((s, co))
    if len(set(pairs)) != 3:
        raise AssertionError("two aquilo bearings collapsed onto each other")
    degrees = [math.degrees(math.atan2(s, co)) % 360.0 for s, co in pairs]
    for i, want_deg in enumerate(aquilo_angles(req["seed0"])):
        diff = abs((degrees[i] - want_deg + 180.0) % 360.0 - 180.0)
        if diff > 0.01:
            raise AssertionError(
                f"{names[i]}: bearing is {degrees[i]:.4f} degrees, expected "
                f"{want_deg % 360.0:.4f}"
            )
        # And the pair itself matches this script's game polynomial to a few f32 ULPs.
        es, ec = aquilo_trig(want_deg)
        if abs(pairs[i][0] - es) > 2e-7 or abs(pairs[i][1] - ec) > 2e-7:
            raise AssertionError(f"{names[i]}: trig {pairs[i]} is not ({es}, {ec})")

    sweep_req = req["placementSweepBox"]
    sweep = [f64(b, p + 96 + i * 8) for i in range(4)]
    for i, key in enumerate(["x0", "y0", "x1", "y1"]):
        check(f"placementSweepBox.{key}", sweep[i], sweep_req[key])
    if len(set(sweep)) != 4 or not (sweep[0] < sweep[2] and sweep[1] < sweep[3]):
        raise AssertionError(f"placementSweepBox is degenerate or inverted: {sweep}")
    px0, py0 = req["originX"], req["originY"]
    px1 = px0 + req["width"] * req["tilesPerPixel"]
    py1 = py0 + req["height"] * req["tilesPerPixel"]
    halos = (px0 - sweep[0], sweep[2] - px1, py0 - sweep[1], sweep[3] - py1)
    if not (halos[0] == halos[1] == halos[2] == halos[3] > 0):
        raise AssertionError(f"placementSweepBox is not a symmetric halo: {halos}")
    return trig, {"x0": sweep[0], "y0": sweep[1], "x1": sweep[2], "y1": sweep[3]}


# The Gleba arm's request, written here for the same reason as Aquilo's. Eleven
# levers (three terrain, the gleba_stone control, the gleba_plants size, the
# gleba_cliff frequency and size, then the gleba_enemy_base frequency and size)
# and no trig: the module
# computes Gleba's sines itself, per position, with the game's own polynomial.
GLEBA_REQUEST = {
    "planet": "gleba",
    "view": "terrain",
    "seed0": 3215206427,
    "width": 8,
    "height": 4,
    "originX": -512.5,
    "originY": 256.25,
    "tilesPerPixel": 2,
    # Fast, so the fixture holds both accuracy codes (the Nauvis arm is Fast
    # too, written by request.ts; the other three omit it and are High).
    "accuracy": "fast",
    # Distinct and non-default, so a swapped field is visible.
    "glebaControls": {
        "waterFrequency": 1.5,
        "waterSize": 0.5,
        "plantsFrequency": 0.75,
        "stoneFrequency": 1.25,
        "stoneSize": 0.625,
        "stoneRichness": 3.0,
        "plantsSize": 2.5,
        "cliffFrequency": 4.0,
        "cliffContinuity": 0.375,
        "enemyFrequency": 5.0,
        "enemySize": 0.25,
    },
}


def encode_gleba(req):
    """Build the 152-byte request from the layout table, with struct."""
    b = bytearray(COMMON_BYTES + GLEBA_PARAMS_BYTES)
    struct.pack_into(
        "<IIIIIII",
        b,
        0,
        MAGIC,
        ABI_VERSION,
        PLANET[req["planet"]],
        VIEW[req["view"]],
        req["seed0"],
        req["width"],
        req["height"],
    )
    struct.pack_into("<I", b, 28, GLEBA_PARAMS_BYTES)
    struct.pack_into("<ddd", b, 32, req["originX"], req["originY"], req["tilesPerPixel"])
    struct.pack_into("<I", b, ACCURACY_OFFSET, ACCURACY[req.get("accuracy", "high")])
    c = req["glebaControls"]
    struct.pack_into(
        "<ddddddddddd",
        b,
        COMMON_BYTES,
        c["waterFrequency"],
        c["waterSize"],
        c["plantsFrequency"],
        c["stoneFrequency"],
        c["stoneSize"],
        c["stoneRichness"],
        c["plantsSize"],
        c["cliffFrequency"],
        c["cliffContinuity"],
        c["enemyFrequency"],
        c["enemySize"],
    )
    return bytes(b)


def decode_gleba(b, req):
    """Gleba's block: eleven levers at +0, +8, ..., +80."""
    want = COMMON_BYTES + GLEBA_PARAMS_BYTES
    if len(b) != want:
        raise AssertionError(f"gleba request is {len(b)} bytes, expected {want}")
    decode_common(b, req, GLEBA_PARAMS_BYTES)
    c = req["glebaControls"]
    names = [
        "waterFrequency",
        "waterSize",
        "plantsFrequency",
        "stoneFrequency",
        "stoneSize",
        "stoneRichness",
        "plantsSize",
        "cliffFrequency",
        "cliffContinuity",
        "enemyFrequency",
        "enemySize",
    ]
    values = [c[n] for n in names]
    if len(set(values)) != len(values) or 1 in values:
        raise AssertionError("the gleba fixture must use a DISTINCT, non-neutral value per lever")
    for i, n in enumerate(names):
        check(n, f64(b, COMMON_BYTES + i * 8), c[n])


def main():
    src, dest = sys.argv[1], sys.argv[2]
    d = json.load(open(src))
    fb = bytes(d["fulgora"]["bytes"])
    vb = bytes(d["vulcanus"]["bytes"])
    ftrig = decode_fulgora(fb, d["fulgora"]["request"])
    vtrig, vbox, vsweep = decode_vulcanus(vb, d["vulcanus"]["request"])
    nb = bytes(d["nauvis"]["bytes"])
    nlevers = decode_nauvis(nb, d["nauvis"]["request"])
    ab = encode_aquilo(AQUILO_REQUEST)
    atrig, abox = decode_aquilo(ab, AQUILO_REQUEST)
    gb = encode_gleba(GLEBA_REQUEST)
    decode_gleba(gb, GLEBA_REQUEST)
    print(f"gleba: all eleven levers agree and are pairwise distinct, {len(gb)} bytes")
    print("fulgora: all fields agree, both bearings unit-norm")
    print(
        "vulcanus: all fields agree, ten bearings unit-norm, 1 legitimate duplicate, "
        "both world boxes distinct and non-inverted, placement halo symmetric"
    )
    print(
        "aquilo: all six levers agree and are pairwise distinct, three bearings "
        f"unit-norm and at their Lua offsets, placement halo symmetric, {len(ab)} bytes"
    )
    print(
        f"nauvis: all {len(nlevers['levers'])} levers agree at their own "
        f"offsets and are pairwise distinct, six resource triples distinct "
        f"too, placement halo symmetric, cliff halo asymmetric and distinct "
        f"from it, {len(nlevers['startingPositions'])} starting points paired "
        f"and the rest zeroed, {len(nb)} bytes"
    )

    fixture = {
        "_comment": (
            "The WASM render boundary's request encoding at ABI v3, pinned (#225, v3 for the "
            "Fast / High accuracy setting). NOT Factorio "
            "ground truth - this is our own ABI, so it has no game version, which is why "
            "PROVENANCE.json declares it under notFixtures. It IS read by a spec: "
            "test/wasmFulgoraRenderParity.spec.ts asserts src/noise/wasm/request.ts writes exactly "
            "these bytes. The layout tables are in crates/fmw-wasm/src/abi.rs. v2 replaced v1's "
            "single fixed 104-byte struct with a common 56-byte prefix plus a per-planet block "
            "whose length the prefix declares. At v2 a Fulgora request was 120 bytes - it was 104 "
            "until #363 appended the two scrap sliders for the scrap overlay - and a "
            "Vulcanus one 368 - it grew from 304 to 336 when the cliffs view added a cell query "
            "box and from 336 to 368 when the rock and resource overlays added a placement sweep "
            "box. None of the three bumped the version, because the prefix declares its own block "
            "length, so a planet's block can grow without moving any other planet's request. "
            "v3 added a u32 accuracy word at offset 56 (0 = High, 1 = Fast) and four bytes of "
            "padding, so the prefix is 64 bytes and every request is 8 bytes longer: Fulgora 128 (144 since #400), "
            "Vulcanus 376, Aquilo 192, Gleba 152, Nauvis 584 (600 since #486). That moved every block, so it bumped "
            "the version. The Nauvis and Gleba arms are Fast and the other three omit it and are "
            "High, so the fixture holds both codes. "
            "These bytes were checked by an INDEPENDENT Python decoder - a "
            "third implementation written from the layout table, not the TypeScript writer under "
            "test and not the Rust reader - which agreed on every offset and every scalar field. "
            "It deliberately does NOT check the Fulgora and Vulcanus trig VALUES: those are the "
            "game's own sin/cos polynomial (#531) computed in V8 from a seed-derived angle, and "
            "V8 rather than the module computes them, which is the whole point "
            "of #270. It checks the trig block three other ways instead: sin^2+cos^2 = 1 for each "
            "pair; exactly one legitimate duplicate pair (the volcano-spot disc sits at the "
            "mountains bearing); and - the one that matters - each bearing's angle recovered with "
            "atan2 and checked against the OFFSET the Lua gives it from the ashlands bearing, "
            "which pins which slot is which. That third check was added because the first two were "
            "measured MISSING a planted swap of two bearings: both pairs are still unit-norm, and "
            "a swap is the failure that renders a plausible planet with its biomes rotated. Seven "
            "planted breaks are now caught - a shifted block, two different bearing swaps, a "
            "sin/cos transposition, an offset sign flip, a wrong declared length and a big-endian "
            "field. The cell query box added five more, all caught by its per-edge value check: a "
            "transposed x0/x1, four identical edges, a block shifted by one f64, a mismatched y0, "
            "and a declared length still saying 248. Two further checks on that box - four "
            "distinct edges, and not inverted on either axis - constrain the FIXTURE rather than "
            "catching a break, because against a degenerate box the value check would stop "
            "discriminating. The placement sweep box added five more planted breaks, each run "
            "rather than listed: the cliff box written into both slots, the two boxes swapped, a "
            "block shifted by one f64, one edge wrong, and a declared length still saying 280. "
            "All five are caught by the per-edge value check. A SIXTH is not, and is why the "
            "halo is also checked for symmetry: a halo one tile wider on the low x side than the "
            "high one, with the request edited to agree, passes every value check - and the "
            "placement halo really is symmetric about the pixel box, where the cliff halo is not, "
            "which is the whole reason there are two boxes rather than one. The no-coinciding-edge "
            "check caught none of the six and is a fixture constraint like the distinctness ones. "
            "The Aquilo arm (192 bytes, six levers, three bearings and a placement sweep box) "
            "is built and decoded by this script from the layout table, so its bytes did not "
            "come from request.ts at all; the trig pairs are checked by unit norm, by each "
            "angle's offset from the first bearing, and against this script's own copy of the game's sin and cos polynomial to "
            "2e-7. "
            "The Gleba arm (152 bytes, eleven distinct non-neutral levers and no trig, because "
            "Gleba's sines are per position and the module computes them with the game's own "
            "polynomial) is built and decoded by this script from the layout table too. Its "
            "block grew 24 -> 48 when the gleba_stone control's three levers were appended for "
            "the stone overlay (#454), and 48 -> 56 when control:gleba_plants:size was appended "
            "for the plants (#454, slice 4), 56 -> 72 when the gleba_cliff control's "
            "frequency and size were appended for the cliffs, and 72 -> 88 when the "
            "gleba_enemy_base control's frequency and size were appended for the pentapod "
            "nests (#454, slice 6). "
            "The Nauvis block grew 512 -> 520 (request 568 -> 576 at v2) when the starting-area radius "
            "was appended as its last slot, after the starting points; the independent decoder "
            "reads it at the layout table's offset and requires it to be distinct from every other "
            "lever. "
            "It grew 520 -> 536 (request 600) when the map type's two slots were appended (#486): "
            "what `elevation` names, then the other property overrides as bits. Those 16 bytes were "
            "packed by hand from the layout table, not taken from the encoder. "
            "Regenerating "
            "these bytes from the encoder would make the fixture agree with itself and prove "
            "nothing; if the layout changes, bump ABI_VERSION on both sides and re-verify the "
            "same way."
        ),
        "magic": MAGIC,
        "abiVersion": ABI_VERSION,
        "commonBytes": COMMON_BYTES,
        "fulgora": {
            "paramsBytes": FULGORA_PARAMS_BYTES,
            "totalBytes": len(fb),
            "request": d["fulgora"]["request"],
            "decoded": {"trig": ftrig},
            "bytes": d["fulgora"]["bytes"],
        },
        "vulcanus": {
            "paramsBytes": VULCANUS_PARAMS_BYTES,
            "totalBytes": len(vb),
            "request": d["vulcanus"]["request"],
            "decoded": {
                "trig": vtrig,
                "cellQueryBox": vbox,
                "placementSweepBox": vsweep,
            },
            "bytes": d["vulcanus"]["bytes"],
        },
        "nauvis": {
            "paramsBytes": NAUVIS_PARAMS_BYTES,
            "totalBytes": len(nb),
            "request": d["nauvis"]["request"],
            "decoded": nlevers,
            "bytes": d["nauvis"]["bytes"],
        },
        "aquilo": {
            "paramsBytes": AQUILO_PARAMS_BYTES,
            "totalBytes": len(ab),
            "request": AQUILO_REQUEST,
            "decoded": {"trig": atrig, "placementSweepBox": abox},
            "bytes": list(ab),
        },
        "gleba": {
            "paramsBytes": GLEBA_PARAMS_BYTES,
            "totalBytes": len(gb),
            "request": GLEBA_REQUEST,
            "bytes": list(gb),
        },
    }
    with open(dest, "w") as f:
        json.dump(fixture, f, indent=2)
        f.write("\n")
    print(f"wrote {dest}")


main()
