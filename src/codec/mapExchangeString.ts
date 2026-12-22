import { base64ToBytes, bytesToBase64 } from "./base64";
import { BinaryReader } from "./binaryReader";
import { BinaryWriter } from "./binaryWriter";
import { crc32 } from "./crc32";
import { deflateLevel9, inflate } from "./deflate";
import { readFields, writeFields, type FieldValue, type Schema } from "./fieldSchema";

export interface AutoplaceSetting {
  frequency: number;
  size: number;
  richness: number;
}

export type FormatVersion = [number, number, number, number];

export interface MidBlock {
  /**
   * Count of the autoplace_settings dict (u8 at mid offset 0). Always 0 across
   * the corpus (empty dict). A non-zero count injects a variable-length dict
   * that the fixed-width mid-block schema cannot represent, so decode rejects
   * it (see decodeExchangeString) rather than silently misparsing.
   */
  autoplaceSettingsCount: number;
  /** default_enable_all_autoplace_controls (bool at mid offset 1, immediately before seed). */
  defaultEnableAllAutoplaceControls: boolean;
  /** Map generation seed (u32 LE at mid offset 2). */
  seed: number;
  /** Map width in tiles (u32 LE at mid offset 6). */
  width: number;
  /** Map height in tiles (u32 LE at mid offset 10). */
  height: number;
  /**
   * area_to_generate_at_start: the region the engine pre-generates around
   * spawn, serialized as a BoundingBox between height and starting_area. This
   * is a VESTIGIAL field - it is absent from the 2.x MapGenSettings Lua type
   * and from helpers.parse_map_exchange_string, and no map-gen-settings knob
   * moves it (confirmed by fixtures varying starting_area, map size and
   * starting_points, plus the ignored legacy JSON key). The engine always
   * writes the same constant (-224,-224)-(+224,+224) box. Typed structurally
   * from the same 0x7fff-sentinel + absolute-int32 MapPosition encoding
   * validated against the game for starting_points.
   */
  areaToGenerateAtStart: AreaToGenerateAtStart;
  /** Starting-area size scale (f32 LE at mid offset 38). */
  startingArea: number;
  /** peaceful_mode flag (bool at mid offset 42, first byte after starting_area). */
  peacefulMode: boolean;
  /** no_enemies_mode flag (bool at mid offset 43). */
  noEnemiesMode: boolean;
  /**
   * starting_points (MapGenSettings.starting_points, array[MapPosition]): the
   * variable-length trailer of the mid-block, immediately after no_enemies_mode.
   * Wire layout: a u8 count, then per point an int16 0x7fff sentinel ("absolute
   * int32 coords follow") plus x and y as signed int32 in Factorio 1/256
   * fixed-point. Stored here as TILE coordinates (raw int32 / 256, exact in
   * f64). Verified against four ground-truth fixtures incl. a two-point map.
   */
  startingPoints: MapPosition[];
}

/** A Factorio MapPosition in tile units (raw wire int32 / 256, exact in f64). */
export interface MapPosition {
  x: number;
  y: number;
}

/** A starting point is a plain MapPosition; kept as a named alias for clarity. */
export type StartingPoint = MapPosition;

export interface AreaToGenerateAtStart {
  /** Top-left corner (tile units). Constant (-224, -224) across the corpus. */
  leftTop: MapPosition;
  /** Bottom-right corner (tile units). Constant (+224, +224) across the corpus. */
  rightBottom: MapPosition;
  /**
   * 4 trailing bytes after the two corners: `00 00 01 80`, unidentified
   * (possibly an orientation or flag) and constant across the corpus. Carried
   * verbatim for byte-exact round-trip.
   */
  trailer: Uint8Array;
}

export interface DecodedExchange {
  version: FormatVersion;
  flagByte: number;
  autoplaceControls: Record<string, AutoplaceSetting>;
  /** The MapGenSettings block between autoplace and property_expression_names: a fixed head, the area_to_generate_at_start box, the starting_area/enemy-flag rest, and the variable-length starting_points trailer - all typed. */
  mid: MidBlock;
  propertyExpressionNames: Record<string, string>;
  /**
   * property_expressions: property name to an inline noise expression, such as
   * `"elevation_lakes - 10"`. New in 2.1.28 and `undefined` for every older
   * format, where the string has no slot for it. See PROPERTY_EXPRESSIONS_VERSIONS.
   */
  propertyExpressions?: Record<string, string>;
  /**
   * Payload bytes after the property dictionaries, excluding the trailing
   * CRC. The full cliff block plus every MapSettings section (pollution,
   * enemy_evolution, enemy_expansion, unit_group, path_finder, difficulty,
   * asteroids, max_failed_behavior_count) is typed via TAIL_SCHEMA;
   * `opaqueTail` is the dynamically-sized trailer that normally decodes to
   * length 0 for every known fixture.
   */
  tail: TailBlock;
  crc: number;
  /** The full inflated payload (including CRC), for round-trip tests. */
  payload: Uint8Array;
}

export class ExchangeStringError extends Error {}

// version (8) + flag (1) + autoplace count (1) + mid prefix (44) + starting_points
// count (>=1) + property count (1) + CRC (4). The mid-block is no longer fixed
// width: its starting_points trailer is variable-length.
const MIN_PAYLOAD_LENGTH = 60;

// int16 sentinel prefixing each serialized MapPosition: "absolute int32 coords
// follow". All observed data uses it; the alternative (delta-encoded positions)
// is rejected by decode rather than silently misparsed.
const MAP_POSITION_SENTINEL = 0x7fff;

// Factorio stores MapPosition coordinates as 1/256-tile fixed-point int32s.
const POSITION_FRACTIONAL_UNITS = 256;

// The 4 trailing bytes of area_to_generate_at_start after its two corners.
const AREA_TRAILER_LENGTH = 4;

// The mid-block splits into a fixed head (through height), the fixed-width but
// struct-shaped area_to_generate_at_start, a fixed rest (starting_area and the
// two enemy flags), then the variable-length starting_points trailer. The two
// struct fields (area corners + starting_points) use the 0x7fff-sentinel
// MapPosition encoding, which the generic fieldSchema cannot express, so they
// are read/written by custom loops around these two schemas.
//
// Head: a length-prefixed autoplace_settings dict (empty: one 0x00 count byte)
// followed by default_enable_all_autoplace_controls (0x01 = true) immediately
// before seed - matching flameSla's 1.x field order and the self-consistent
// `00 01` in every fixture. Field names/types cross-checked against the 2.x
// MapGenSettings type (https://lua-api.factorio.com/latest/types/MapGenSettings.html).
export const MID_BLOCK_HEAD_SCHEMA: Schema = [
  { name: "autoplaceSettingsCount", type: "u8" },
  { name: "defaultEnableAllAutoplaceControls", type: "bool" },
  { name: "seed", type: "u32" },
  { name: "width", type: "u32" },
  { name: "height", type: "u32" },
];

// Rest: starting_area (f32), then peaceful_mode and no_enemies_mode - the two
// bytes pinned by the single-toggle fixtures defaultgenwithpeaceful.txt and
// defaultmodenoenemiespeacefulunchecked.txt (each flips exactly its byte).
export const MID_BLOCK_REST_SCHEMA: Schema = [
  { name: "startingArea", type: "f32" },
  { name: "peacefulMode", type: "bool" },
  { name: "noEnemiesMode", type: "bool" },
];

/**
 * Read one serialized MapPosition: a 0x7fff int16 sentinel followed by x,y as
 * signed int32 in 1/256 fixed-point, returned as tile units (raw int32 / 256,
 * exact in f64). A non-sentinel value means a delta-encoded position, which
 * this codec does not support - it throws rather than silently misparse
 * (mirrors the autoplace count guard). `context` names the field for the error.
 */
function readMapPosition(reader: BinaryReader, context: string): MapPosition {
  const sentinel = reader.readUint16();
  if (sentinel !== MAP_POSITION_SENTINEL) {
    throw new ExchangeStringError(
      `unsupported ${context} encoding (sentinel ${sentinel.toString(16)}, expected 7fff); delta-encoded positions are not handled`,
    );
  }
  return {
    x: reader.readInt32() / POSITION_FRACTIONAL_UNITS,
    y: reader.readInt32() / POSITION_FRACTIONAL_UNITS,
  };
}

/** The exact inverse of readMapPosition. */
function writeMapPosition(writer: BinaryWriter, point: MapPosition): void {
  writer.writeUint16(MAP_POSITION_SENTINEL);
  writer.writeInt32(Math.round(point.x * POSITION_FRACTIONAL_UNITS));
  writer.writeInt32(Math.round(point.y * POSITION_FRACTIONAL_UNITS));
}

/** Read the area_to_generate_at_start BoundingBox: two corners + a 4-byte trailer. */
function readAreaToGenerateAtStart(reader: BinaryReader): AreaToGenerateAtStart {
  return {
    leftTop: readMapPosition(reader, "area_to_generate_at_start"),
    rightBottom: readMapPosition(reader, "area_to_generate_at_start"),
    trailer: reader.readBytes(AREA_TRAILER_LENGTH),
  };
}

/** The exact inverse of readAreaToGenerateAtStart. */
function writeAreaToGenerateAtStart(writer: BinaryWriter, area: AreaToGenerateAtStart): void {
  writeMapPosition(writer, area.leftTop);
  writeMapPosition(writer, area.rightBottom);
  writer.writeBytes(area.trailer);
}

/**
 * Read the variable-length starting_points trailer: a u8 count, then that many
 * serialized MapPositions.
 */
function readStartingPoints(reader: BinaryReader): MapPosition[] {
  const count = reader.readUint8();
  const points: MapPosition[] = [];
  for (let i = 0; i < count; i++) {
    points.push(readMapPosition(reader, "starting_points"));
  }
  return points;
}

/** The exact inverse of readStartingPoints. */
function writeStartingPoints(writer: BinaryWriter, points: MapPosition[]): void {
  writer.writeUint8(points.length);
  for (const point of points) {
    writeMapPosition(writer, point);
  }
}

/**
 * The exchange formats this decoder understands, newest last.
 *
 * **This is a known-good list, not a range, and that is deliberate.** The
 * mid-block and tail schemas here are EMPIRICAL - derived by reading bytes, not
 * from a published spec - so accepting an unseen format would risk decoding a
 * changed layout into plausible-looking wrong values, which is far worse than a
 * clean rejection. A version earns its place here only once a fixture proves a
 * real string of that format decodes AND re-encodes byte-for-byte
 * (`test/mapExchangeVersions.spec.ts`).
 *
 * - `2.1.9.3` - the format the nine builtin presets were captured in.
 * - `2.1.12.2` - what Factorio 2.1.12 emits. Added 2026-07-28, when the fixture
 *   audit (#7) found the app rejected strings copied from the current game
 *   outright. The payload layout is unchanged: all five varied captures
 *   (seeds, autoplace controls, water/cliffs/starting_area, peaceful/no_enemies)
 *   round-trip byte-exact. Only the tag moved.
 *
 * - `2.1.14.1` - what Factorio 2.1.14 emits. Added 2026-08-13, found the same
 *   way and with the same symptom: the app rejected every string from the
 *   shipping game. Unlike 2.1.12, **the payload moved too** - see
 *   `TAIL_DISPATCH_COOLDOWN_FIELD` below.
 *
 * - `2.1.15.2` - what Factorio 2.1.15 emits. Added 2026-08-24, found the same
 *   way a THIRD time, hours after Steam auto-updated the binary. The payload did
 *   NOT move: all five cases re-captured at 2.1.15 inflate to exactly the byte
 *   counts their 2.1.14 counterparts do (711/711/750/711/711), and the game's
 *   own parse of the new default string is identical to the 2.1.14 one across
 *   all 186 leaf fields. So this is a tag-only move like 2.1.12, and it reuses
 *   the 2.1.14 tail layout rather than getting one of its own.
 *
 * - `2.1.16.0` - what Factorio 2.1.16 (experimental) emits. Added the SAME DAY
 *   as 2.1.15, because Wube shipped both on 2026-08-24. Another tag-only move,
 *   read the same three ways, and its data diff against 2.1.15 is nothing but
 *   `info.json` version bumps and the changelog.
 *
 *   **Note its fourth part is `0`.** The sequence across this list is 3, 2, 1,
 *   2, 0, 0 - it does not increase and does not track the patch number, so the
 *   tag can never be guessed. `factorio --version` prints
 *   `Map output version: X.Y.Z-W` and W is that part.
 *
 * - `2.1.17.0` - what Factorio 2.1.17 (experimental) emits. Added 2026-09-06, a
 *   FOURTH time the game moved out from under the app, and found the same way -
 *   a fixture captured from the shipping binary tripped
 *   `test/factorioTarget.spec.ts`. Another tag-only move, read the same three
 *   ways: `base/prototypes/map-settings.lua` is absent from the 2.1.16 -> 2.1.17
 *   data diff (which is four `info.json` bumps, the changelog and
 *   `elevated-rail-pictures.lua`); all five re-captured cases inflate to exactly
 *   their 2.1.16 counts (711/711/750/711/711); and the game's own parse of the
 *   new default string is identical to the 2.1.16 one on every leaf field. So it
 *   joins the 2.1.14 tail layout rather than getting one of its own.
 *
 * - `2.1.19.0` - what Factorio 2.1.19 (experimental) emits. Added 2026-09-16, a
 *   FIFTH incident, and the second time **the payload moved** - in the other
 *   direction. 2.1.18 REMOVED `pollution.max_pollution_to_restore_trees` (its
 *   changelog says so, and `base/prototypes/map-settings.lua` loses exactly that
 *   line 2.1.17 -> 2.1.18, nothing 2.1.18 -> 2.1.19). Every re-captured case is
 *   exactly 9 bytes shorter than its 2.1.17 twin (711 -> 702, 750 -> 741), one
 *   presence byte plus one f64, and the game's own parse lists 11 pollution
 *   fields where 2.1.17's lists 12. See
 *   `TAIL_MAX_POLLUTION_TO_RESTORE_TREES_FIELD` below. Steam went straight from
 *   2.1.17 to 2.1.19 on the capture machine, so 2.1.18 - if it ever carried a
 *   tag of its own - is not in this list and cannot be until someone captures
 *   on that build.
 *
 * - `2.1.20.4` - what Factorio 2.1.20 (experimental) emits. Added 2026-09-26, a
 *   SIXTH incident, and a tag-only move again, read the same three ways:
 *   `base/prototypes/map-settings.lua` is absent from the 2.1.19 -> 2.1.20 data
 *   diff; all five re-captured cases inflate to exactly their 2.1.19 counts
 *   (702/702/741/702/702); and the game's own parse of the new default string
 *   agrees with the 2.1.19 one on every leaf field. So it joins the 2.1.19 tail
 *   layout. The fourth part jumped from `0` to `4`, which is why it cannot be
 *   guessed from the patch number.
 *
 * - `2.1.21.11`, `2.1.22.1` and `2.1.23.2` - what Factorio 2.1.21, 2.1.22 and
 *   2.1.23 (experimental) emit. Added together 2026-10-22, captured from the
 *   free headless builds rather than from a Steam update. All three are tag-only
 *   moves, read the same three ways as 2.1.20: `map-settings.lua` is absent from
 *   every data diff, all five cases inflate to 702/702/741/702/702, and the
 *   game's parse of each default string is byte-identical to the 2.1.20 one. So
 *   they join the 2.1.19 tail layout. The fourth part went `.4`, `.11`, `.1`,
 *   `.2`.
 *
 * - `2.1.24.1` - what Factorio 2.1.24 (build 87808, experimental) emits. Added
 *   2026-11-24, captured from the free headless build. A tag-only move again:
 *   `map-settings.lua` is absent from the 2.1.23 -> 2.1.24 data diff, all five
 *   cases inflate to 702/702/741/702/702, and the game's parse of the default
 *   string is byte-identical to the 2.1.23 one. It joins the 2.1.19 tail layout.
 *   The fourth part went back to `.1`.
 *
 * - `2.1.25.10` - what Factorio 2.1.25 (build 88022, experimental) emits. Added
 *   2026-11-24, captured from the free headless build. Tag-only again:
 *   `base/prototypes/map-settings.lua` is byte-identical to 2.1.24's (the
 *   shipped `map-settings.example.json` changed `min_expansion_cooldown` to
 *   36000, but that only catches the example up to the Lua's `10 * 60 * 60`),
 *   all five cases inflate to 702/702/741/702/702, and the game's parse of the
 *   default string is byte-identical to the 2.1.24 one. The fourth part jumped
 *   to `.10`.
 *
 * - `2.1.26.9` - what Factorio 2.1.26 (build 88119, experimental) emits. Added
 *   2026-12-14, captured from the free headless build. Tag-only again:
 *   `base/prototypes/map-settings.lua` is absent from the 2.1.25 -> 2.1.26 data
 *   diff, all five cases inflate to 702/702/741/702/702, and the game's parse of
 *   the default string is byte-identical to the 2.1.25 one. Each payload differs
 *   from its 2.1.25 twin only in the version bytes and the trailing CRC. The
 *   changelog's "autoplace control limits from 255 to 65535" moved no byte of
 *   the `controls-off` case, which carries explicit autoplace controls. The fourth
 *   part went DOWN, from `.10` to `.9`.
 *
 * - `2.1.27.0` - what Factorio 2.1.27 (build 88162, experimental) emits. Added
 *   2026-12-14, captured from the free headless build. Tag-only again: the
 *   2.1.26 -> 2.1.27 data diff touches only `info.json` versions, the README and
 *   the changelog (bug fixes only), all five cases inflate to 702/702/741/702/702,
 *   and the game's parse of the default string is byte-identical to the 2.1.26
 *   one. Each payload differs from its 2.1.26 twin only in the version bytes and
 *   the trailing CRC. The fourth part fell to `.0`, from `.9`.
 *
 * - `2.1.28.4` - what Factorio 2.1.28 (build 88205, STABLE) emits. Added
 *   2026-12-21, captured from the headless build. NOT tag-only: 2.1.28 added
 *   `property_expressions` to MapGenSettings, a second string dictionary right
 *   after `property_expression_names`. An empty one is a single zero count byte,
 *   so the five cases inflate to 703/703/742/703/703, one byte more than their
 *   2.1.27 twins. See PROPERTY_EXPRESSIONS_VERSIONS. The tail did not move.
 *
 * Note the two directions are not symmetric, and only one has ever been broken:
 * 2.1.12 accepts a `2.1.9.3` string fine, 2.1.14 accepts one too, 2.1.15
 * parses all five `2.1.14.1` captures, and 2.1.19 parses all five `2.1.17.0`
 * ones (all verified through the game's own `helpers.parse_map_exchange_string`),
 * so EXPORT was never affected - the app's output stayed loadable throughout.
 * Import was the broken half every time: fifteen versions across twelve incidents,
 * since 2.1.15 and 2.1.16 landed the same day and 2.1.21 to 2.1.23 were added
 * together.
 */
export const SUPPORTED_VERSIONS: readonly FormatVersion[] = [
  [2, 1, 9, 3],
  [2, 1, 12, 2],
  [2, 1, 14, 1],
  [2, 1, 15, 2],
  [2, 1, 16, 0],
  [2, 1, 17, 0],
  [2, 1, 19, 0],
  [2, 1, 20, 4],
  [2, 1, 21, 11],
  [2, 1, 22, 1],
  [2, 1, 23, 2],
  [2, 1, 24, 1],
  [2, 1, 25, 10],
  [2, 1, 26, 9],
  [2, 1, 27, 0],
  [2, 1, 28, 4],
];

/** Human-readable list for UI and error messages, e.g. "2.1.9.3, 2.1.12.2". */
export const SUPPORTED_VERSIONS_LABEL = SUPPORTED_VERSIONS.map((v) => v.join(".")).join(", ");

export interface TailBlock {
  [key: string]: string | number | boolean | Uint8Array | null | (string | number | boolean)[];
}

// The tail, walked as one flat schema (dotted names encode section membership).
// Grew across Phase 1c; the entire MapSettings tail is now typed and
// "opaqueTail" decodes to length 0 for every fixture. It stays as the final,
// dynamically-sized schema entry so round-trip remains byte-exact even if a
// future format revision adds fields we haven't typed yet.
export const TAIL_SCHEMA: Schema = [
  { name: "cliff.name", type: "string" },
  { name: "cliff.control", type: "string" },
  { name: "cliff.cliffElevation0", type: "f32" },
  { name: "cliff.cliffElevationInterval", type: "f32" },
  // Payload bytes 76-79 are cliff_smoothing, and 80-83 are richness. Both were
  // confirmed against the game itself (2.1.23): patching one slot of a string
  // and reading it back with helpers.parse_map_exchange_string changes the
  // field of that name. Slot 76-79 is the field 2.0 added to cliff settings
  // (the game reads it only above 1.2.1.2). Until 2026-11 these two were
  // labelled the other way round, and byte 84 was labelled "cliffSmoothing".
  { name: "cliff.cliffSmoothing", type: "f32" },
  { name: "cliff.richness", type: "f32" },
  // Byte 84 is the COUNT of territory_settings.units, not a cliff field. At 0
  // the game reads nothing more for the block. At 1 or more, unit names, two
  // expression strings and a u32 follow, which this schema does not read, so
  // decodeExchangeString refuses a non-zero count rather than decode garbage.
  { name: "territory.unitCount", type: "u8" },
  // Unlike a plain bool, this is presence-flag + value (2 bytes) - the byte
  // immediately preceding it (territory.unitCount) is NOT part of this
  // field; byte-fitting against pollution.diffusionRatio's known offset
  // proved the extra flag byte belongs here, matching every other section's
  // "enabled" convention (see enemyEvolution/enemyExpansion below).
  { name: "pollution.enabled", type: { optional: "bool" } },
  { name: "pollution.diffusionRatio", type: { optional: "f64" } },
  { name: "pollution.minToDiffuse", type: { optional: "f64" } },
  { name: "pollution.ageing", type: { optional: "f64" } },
  { name: "pollution.expectedMaxPerChunk", type: { optional: "f64" } },
  { name: "pollution.minToShowPerChunk", type: { optional: "f64" } },
  { name: "pollution.minPollutionToDamageTrees", type: { optional: "f64" } },
  { name: "pollution.pollutionWithMaxForestDamage", type: { optional: "f64" } },
  { name: "pollution.pollutionPerTreeDamage", type: { optional: "f64" } },
  { name: "pollution.pollutionRestoredPerTreeDamage", type: { optional: "f64" } },
  { name: "pollution.maxPollutionToRestoreTrees", type: { optional: "f64" } },
  { name: "pollution.enemyAttackPollutionConsumptionModifier", type: { optional: "f64" } },
  // Both "enabled" fields below decode as an optional bool (flag byte + value
  // byte), not a plain bool like pollution.enabled - byte-fitting showed a
  // plain bool is one byte short of the real layout for these two sections.
  { name: "enemyEvolution.enabled", type: { optional: "bool" } },
  { name: "enemyEvolution.timeFactor", type: { optional: "f64" } },
  { name: "enemyEvolution.destroyFactor", type: { optional: "f64" } },
  { name: "enemyEvolution.pollutionFactor", type: { optional: "f64" } },
  { name: "enemyExpansion.enabled", type: { optional: "bool" } },
  { name: "enemyExpansion.maxExpansionDistance", type: { optional: "u32" } },
  { name: "enemyExpansion.minExpansionDistance", type: { optional: "u32" } },
  { name: "enemyExpansion.friendlyBaseInfluenceRadius", type: { optional: "u32" } },
  { name: "enemyExpansion.enemyBuildingInfluenceRadius", type: { optional: "u32" } },
  { name: "enemyExpansion.buildingCoefficient", type: { optional: "f64" } },
  { name: "enemyExpansion.otherBaseCoefficient", type: { optional: "f64" } },
  { name: "enemyExpansion.neighbouringChunkCoefficient", type: { optional: "f64" } },
  { name: "enemyExpansion.neighbouringBaseChunkCoefficient", type: { optional: "f64" } },
  { name: "enemyExpansion.maxCollidingTilesCoefficient", type: { optional: "f64" } },
  { name: "enemyExpansion.settlerGroupMinSize", type: { optional: "u32" } },
  { name: "enemyExpansion.settlerGroupMaxSize", type: { optional: "u32" } },
  { name: "enemyExpansion.evolutionGroupSizeFactor", type: { optional: "f64" } },
  { name: "enemyExpansion.minExpansionCooldown", type: { optional: "u32" } },
  { name: "enemyExpansion.maxExpansionCooldown", type: { optional: "u32" } },
  // unit_group has no "enabled" field - it starts directly with its first value.
  { name: "unitGroup.minGroupGatheringTime", type: { optional: "u32" } },
  { name: "unitGroup.maxGroupGatheringTime", type: { optional: "u32" } },
  { name: "unitGroup.maxWaitTimeForLateMembers", type: { optional: "u32" } },
  { name: "unitGroup.maxGroupRadius", type: { optional: "f64" } },
  { name: "unitGroup.minGroupRadius", type: { optional: "f64" } },
  { name: "unitGroup.maxMemberSpeedupWhenBehind", type: { optional: "f64" } },
  { name: "unitGroup.maxMemberSlowdownWhenAhead", type: { optional: "f64" } },
  { name: "unitGroup.maxGroupSlowdownFactor", type: { optional: "f64" } },
  // These two decode as f64 despite their integer-looking JSON defaults (3, 10)
  // and "factor count"-sounding names - byte-fitting against the anchor offsets
  // (maxUnitGroupSize@339) confirms f64, not u32.
  { name: "unitGroup.maxGroupMemberFallbackFactor", type: { optional: "f64" } },
  { name: "unitGroup.memberDisownDistance", type: { optional: "f64" } },
  { name: "unitGroup.tickToleranceWhenMemberArrives", type: { optional: "u32" } },
  { name: "unitGroup.maxGatheringUnitGroups", type: { optional: "u32" } },
  { name: "unitGroup.maxUnitGroupSize", type: { optional: "u32" } },
  { name: "pathFinder.fwd2bwdRatio", type: { optional: "u32" } },
  { name: "pathFinder.goalPressureRatio", type: { optional: "f64" } },
  // Two unmapped bytes (01 01 in Default) between goalPressureRatio and
  // maxStepsWorkedPerTick; byte-fitting the anchor values around them (2000,
  // 8000, etc.) confirms this gap, round-trip-only, values unknown.
  { name: "pathFinder.trailingA", type: { opaque: 2 } },
  // f64, not u32 as the JSON's integer-looking default (1000) suggests -
  // byte-fitting against the exact 1000.0 double pattern confirms f64.
  { name: "pathFinder.maxStepsWorkedPerTick", type: { optional: "f64" } },
  { name: "pathFinder.maxWorkDonePerTick", type: { optional: "u32" } },
  { name: "pathFinder.usePathCache", type: "bool" },
  // Bare u32 (no presence flag), unlike every other numeric field in this
  // section - byte-fitting shows the byte right after usePathCache is the
  // raw value 5, not a 0/1 flag.
  { name: "pathFinder.shortCacheSize", type: "u32" },
  { name: "pathFinder.longCacheSize", type: { optional: "u32" } },
  // f64, not u32 - same anchor-driven correction as maxStepsWorkedPerTick.
  { name: "pathFinder.shortCacheMinCacheableDistance", type: { optional: "f64" } },
  { name: "pathFinder.shortCacheMinAlgoStepsToCache", type: { optional: "u32" } },
  { name: "pathFinder.longCacheMinCacheableDistance", type: { optional: "f64" } },
  { name: "pathFinder.cacheMaxConnectToCacheStepsMultiplier", type: { optional: "u32" } },
  { name: "pathFinder.cacheAcceptPathStartDistanceRatio", type: { optional: "f64" } },
  { name: "pathFinder.cacheAcceptPathEndDistanceRatio", type: { optional: "f64" } },
  { name: "pathFinder.negativeCacheAcceptPathStartDistanceRatio", type: { optional: "f64" } },
  { name: "pathFinder.negativeCacheAcceptPathEndDistanceRatio", type: { optional: "f64" } },
  // f64, not u32 - same anchor-driven correction as maxStepsWorkedPerTick.
  { name: "pathFinder.cachePathStartDistanceRatingMultiplier", type: { optional: "f64" } },
  { name: "pathFinder.cachePathEndDistanceRatingMultiplier", type: { optional: "f64" } },
  { name: "pathFinder.staleEnemyWithSameDestinationCollisionPenalty", type: { optional: "f64" } },
  { name: "pathFinder.ignoreMovingEnemyCollisionDistance", type: { optional: "f64" } },
  {
    name: "pathFinder.enemyWithDifferentDestinationCollisionPenalty",
    type: { optional: "f64" },
  },
  { name: "pathFinder.generalEntityCollisionPenalty", type: { optional: "f64" } },
  { name: "pathFinder.generalEntitySubsequentCollisionPenalty", type: { optional: "f64" } },
  { name: "pathFinder.extendedCollisionPenalty", type: { optional: "f64" } },
  { name: "pathFinder.maxClientsToAcceptAnyNewRequest", type: { optional: "u32" } },
  { name: "pathFinder.maxClientsToAcceptShortNewRequest", type: { optional: "u32" } },
  { name: "pathFinder.directDistanceToConsiderShortRequest", type: { optional: "u32" } },
  { name: "pathFinder.shortRequestMaxSteps", type: { optional: "u32" } },
  { name: "pathFinder.shortRequestRatio", type: { optional: "f64" } },
  { name: "pathFinder.minStepsToCheckPathFindTermination", type: { optional: "u32" } },
  {
    name: "pathFinder.startToGoalCostMultiplierToTerminatePathFind",
    type: { optional: "f64" },
  },
  // Both overload arrays are optional-wrapped (presence flag) with a single
  // BYTE count (countType: "u8"), not the u32 count a bare `{ array }` reads -
  // byte-fitting the exact [0,100,500] / [2.0,3.0,4.0] patterns pins the count
  // to one byte. overloadMultipliers' elements are f64, not u32 - the JSON's
  // integer-looking defaults (2, 3, 4) are floats on the wire.
  { name: "pathFinder.overloadLevels", type: { optional: { array: "u32", countType: "u8" } } },
  {
    name: "pathFinder.overloadMultipliers",
    type: { optional: { array: "f64", countType: "u8" } },
  },
  { name: "pathFinder.negativePathCacheDelayInterval", type: { optional: "u32" } },
  // Wire order for the final MapSettings fields does not follow the JSON key
  // order (difficulty_settings, ..., asteroids, max_failed_behavior_count) -
  // byte-fitting shows max_failed_behavior_count comes FIRST here, as a bare
  // u32 (no presence flag).
  { name: "maxFailedBehaviorCount", type: "u32" },
  // Bare f64s (no presence flag), unlike most numeric fields in this tail -
  // byte-fitting the exact 1.0/4.0 double patterns (Marathon flips
  // technologyPriceMultiplier to 4.0 right after maxFailedBehaviorCount)
  // confirms both are plain, not optional-wrapped.
  { name: "difficulty.technologyPriceMultiplier", type: "f64" },
  { name: "difficulty.spoilTimeModifier", type: "f64" },
  { name: "asteroids.spawningRate", type: { optional: "f64" } },
  { name: "asteroids.maxRayPortalsExpandedPerTick", type: { optional: "u32" } },
  { name: "opaqueTail", type: { opaque: 0 } }, // width set dynamically below
];

// Fields of TAIL_SCHEMA excluding the trailing dynamic "opaqueTail".
const TAIL_FIXED_SCHEMA: Schema = TAIL_SCHEMA.filter((f) => f.name !== "opaqueTail");

/**
 * `enemy_expansion.build_base_unit_dispatch_cooldown`, added to
 * `base/prototypes/map-settings.lua` between 2.1.12 and 2.1.14 (default
 * `30 * 60` ticks). It serializes in section order, so it sits immediately
 * after `max_expansion_cooldown` and BEFORE `unit_group` - it shifts every
 * section after it rather than appending harmlessly at the end.
 *
 * This is the first field that exists in one format version and not another,
 * which is why the tail schema is selected per version instead of being a
 * single constant. Decoding a 2.1.14 string with the older schema does not
 * merely misread: it over-reads the payload end and throws.
 *
 * It is no longer 2.1.14-only. 2.1.15 carries the same field in the same place -
 * `base/prototypes/map-settings.lua` is byte-identical across the two tags, and
 * all five 2.1.15 captures inflate to the exact byte counts their 2.1.14
 * counterparts do. Hence the name is the FIELD rather than the version: a third
 * version sharing this layout should join the list below, not get a copy.
 *
 * 2.1.19 carries it too, and ALSO lacks a field 2.1.18 removed, which is why
 * `tailSchemaFor` composes the layout from independent per-field toggles rather
 * than holding one constant per version.
 */
const TAIL_DISPATCH_COOLDOWN_FIELD = "enemyExpansion.buildBaseUnitDispatchCooldown";
const TAIL_DISPATCH_COOLDOWN_ANCHOR = "enemyExpansion.maxExpansionCooldown";

const TAIL_FIXED_SCHEMA_WITH_DISPATCH_COOLDOWN: Schema = TAIL_FIXED_SCHEMA.flatMap((f) =>
  f.name === TAIL_DISPATCH_COOLDOWN_ANCHOR
    ? [f, { name: TAIL_DISPATCH_COOLDOWN_FIELD, type: { optional: "u32" } } as Schema[number]]
    : [f],
);

/**
 * The tail layout for a given format version. Matched on the exact tag, not a
 * `>=` range, for the same reason `SUPPORTED_VERSIONS` is a known-good list
 * rather than a floor: these schemas are empirical, so an unseen version must
 * be rejected outright rather than decoded on a guess.
 */
const TAIL_DISPATCH_COOLDOWN_VERSIONS: readonly FormatVersion[] = [
  [2, 1, 14, 1],
  [2, 1, 15, 2],
  [2, 1, 16, 0],
  [2, 1, 17, 0],
  [2, 1, 19, 0],
  [2, 1, 20, 4],
  [2, 1, 21, 11],
  [2, 1, 22, 1],
  [2, 1, 23, 2],
  [2, 1, 24, 1],
  [2, 1, 25, 10],
  [2, 1, 26, 9],
  [2, 1, 27, 0],
  [2, 1, 28, 4],
];

/**
 * `pollution.max_pollution_to_restore_trees`, REMOVED from
 * `base/prototypes/map-settings.lua` at 2.1.18 (changelog: "Removed
 * PollutionSettings::max_pollution_to_restore_trees"). The first field ever to
 * LEAVE the tail. It sat between `pollution_restored_per_tree_damage` and
 * `enemy_attack_pollution_consumption_modifier`, so its absence pulls every
 * later field back by 9 bytes - one presence byte plus one f64 - which is
 * exactly what every 2.1.19 capture measures against its 2.1.17 twin.
 *
 * **Decoding a 2.1.19 string WITH the field still in the schema is SILENT**,
 * unlike 2.1.14's addition, which over-read the payload end and threw. Planted
 * by emptying the list below and running the 2.1.19 tests: the decode
 * completes, `opaqueTail` still closes to zero bytes, and
 * `pollution.enemyAttackPollutionConsumptionModifier` reads as -7.67e33 where
 * the game says 1. The optional-field presence bytes re-synchronise the walk by
 * accident, so the length check that made 2.1.14 loud sees nothing. What does
 * catch it is the re-encode (no longer byte-exact), the game-parse agreement
 * and the "does NOT read" assertion in `test/mapExchangeVersions.spec.ts` -
 * which is why those exist rather than a length check alone.
 */
const TAIL_MAX_POLLUTION_TO_RESTORE_TREES_FIELD = "pollution.maxPollutionToRestoreTrees";

const TAIL_MAX_POLLUTION_TO_RESTORE_TREES_REMOVED_VERSIONS: readonly FormatVersion[] = [
  [2, 1, 19, 0],
  [2, 1, 20, 4],
  [2, 1, 21, 11],
  [2, 1, 22, 1],
  [2, 1, 23, 2],
  [2, 1, 24, 1],
  [2, 1, 25, 10],
  [2, 1, 26, 9],
  [2, 1, 27, 0],
  [2, 1, 28, 4],
];

/**
 * `property_expressions`, added to MapGenSettings in 2.1.28. It is the first
 * layout change OUTSIDE the tail: a packed count, then key and value strings,
 * written straight after `property_expression_names` and before the cliff block.
 *
 * Read off the game three ways: strings captured with the field set (see
 * `test/fixtures/map-exchange-property-expressions.2.1.28.json`), the one-byte
 * growth of every default capture, and the 2.1.28 binary, whose
 * `MapGenSettings(MapDeserialiser&)` reads the second dictionary only for
 * versions above 2.1.28-2. This list still holds exact tags, like the others.
 *
 * **Missing it is loud, but only by luck.** With this list emptied, the extra
 * zero byte reads as an empty `cliff.name` and every later field moves by one
 * byte. The five default captures are then refused because a byte of
 * `cliff.richness` lands in the territory unit count. A string whose shifted
 * byte is 0 would get past that check.
 *
 * **The game itself drops the field on import.** 2.1.28's
 * `ExchangeString::loadMapExchangeString` reads the dictionary but never copies
 * it to the result, so `helpers.parse_map_exchange_string` returns `{}` for it
 * and `--create --exchange-string` makes a map without it. This codec keeps it,
 * so that a string still re-encodes byte for byte.
 */
const PROPERTY_EXPRESSIONS_VERSIONS: readonly FormatVersion[] = [[2, 1, 28, 4]];

/** Whether `version` is one of `versions`, matched on all four parts. */
function isListed(versions: readonly FormatVersion[], version: FormatVersion): boolean {
  return versions.some((v) => v.every((part, i) => part === version[i]));
}

/**
 * Read a string-to-string dictionary. The count is a packed uint, not a u8: the
 * game writes 0xff and a u32 from 255 entries on.
 */
function readStringDict(reader: BinaryReader): Record<string, string> {
  const entries: [string, string][] = [];
  const count = reader.readPackedUint();
  for (let i = 0; i < count; i++) {
    entries.push([reader.readString(), reader.readString()]);
  }
  // Not `out[key] = value`, which would lose an entry named `__proto__`.
  return Object.fromEntries(entries);
}

/** The inverse of readStringDict. Keys go out in ordinal order, as the game writes them. */
function writeStringDict(writer: BinaryWriter, dict: Record<string, string>): void {
  const keys = Object.keys(dict).sort();
  writer.writePackedUint(keys.length);
  for (const key of keys) {
    writer.writeString(key);
    writer.writeString(dict[key] as string);
  }
}

function tailSchemaFor(version: FormatVersion): Schema {
  // Two independent toggles, not one constant per version: 2.1.19 takes BOTH
  // the 2.1.14 addition and the 2.1.18 removal, and a later version may take
  // either one alone.
  const schema = isListed(TAIL_DISPATCH_COOLDOWN_VERSIONS, version)
    ? TAIL_FIXED_SCHEMA_WITH_DISPATCH_COOLDOWN
    : TAIL_FIXED_SCHEMA;
  return isListed(TAIL_MAX_POLLUTION_TO_RESTORE_TREES_REMOVED_VERSIONS, version)
    ? schema.filter((f) => f.name !== TAIL_MAX_POLLUTION_TO_RESTORE_TREES_FIELD)
    : schema;
}

function readTail(reader: BinaryReader, version: FormatVersion): TailBlock {
  const out = readFields(reader, tailSchemaFor(version)) as TailBlock;
  out["opaqueTail"] = reader.remaining();
  return out;
}

function writeTail(writer: BinaryWriter, tail: TailBlock, version: FormatVersion): void {
  writeFields(writer, tailSchemaFor(version), tail as Record<string, FieldValue>);
  writer.writeBytes(tail["opaqueTail"] as Uint8Array);
}

/**
 * Bytes for the full tail (fixed prefix + opaque remainder), for the
 * Preset-model interim bridge. `version` selects the layout - a Preset carries
 * its own `formatVersion`, so a 2.1.14 import stays 2.1.14 through the bridge.
 */
export function tailToBytes(tail: TailBlock, version: FormatVersion): Uint8Array {
  const writer = new BinaryWriter();
  writeTail(writer, tail, version);
  return writer.toBytes();
}

/** The inverse of tailToBytes, for the Preset-model interim bridge. */
export function bytesToTail(bytes: Uint8Array, version: FormatVersion): TailBlock {
  return readTail(new BinaryReader(bytes), version);
}

export function decodeExchangeString(input: string): DecodedExchange {
  const compact = input.replaceAll(/\s+/g, "");
  if (!compact.startsWith(">>>") || !compact.endsWith("<<<") || compact.length < 7) {
    throw new ExchangeStringError("not a map exchange string (missing >>> <<< envelope)");
  }

  let compressed: Uint8Array;
  try {
    compressed = base64ToBytes(compact.slice(3, -3));
  } catch {
    throw new ExchangeStringError("envelope body is not valid base64");
  }

  let payload: Uint8Array;
  try {
    payload = inflate(compressed);
  } catch {
    throw new ExchangeStringError("body is not a valid zlib stream");
  }
  if (payload.length < MIN_PAYLOAD_LENGTH) {
    throw new ExchangeStringError(`payload too short (${payload.length} bytes)`);
  }

  const crcOffset = payload.length - 4;
  const storedCrc = new DataView(payload.buffer, payload.byteOffset + crcOffset, 4).getUint32(
    0,
    true,
  );
  const computedCrc = crc32(payload.subarray(0, crcOffset));
  if (storedCrc !== computedCrc) {
    throw new ExchangeStringError(
      `CRC mismatch: stored ${storedCrc.toString(16)}, computed ${computedCrc.toString(16)}`,
    );
  }

  try {
    const reader = new BinaryReader(payload.subarray(0, crcOffset));
    const version: FormatVersion = [
      reader.readUint16(),
      reader.readUint16(),
      reader.readUint16(),
      reader.readUint16(),
    ];
    if (!SUPPORTED_VERSIONS.some((sv) => version.every((v, i) => v === sv[i]))) {
      throw new ExchangeStringError(
        `unsupported exchange format ${version.join(".")} (supported: ${SUPPORTED_VERSIONS_LABEL})`,
      );
    }
    const flagByte = reader.readUint8();

    const autoplaceControls: Record<string, AutoplaceSetting> = {};
    const autoplaceCount = reader.readUint8();
    for (let i = 0; i < autoplaceCount; i++) {
      const name = reader.readString();
      autoplaceControls[name] = {
        frequency: reader.readFloat32(),
        size: reader.readFloat32(),
        richness: reader.readFloat32(),
      };
    }

    const midHead = readFields(reader, MID_BLOCK_HEAD_SCHEMA);
    if (midHead["autoplaceSettingsCount"] !== 0) {
      throw new ExchangeStringError(
        `unsupported autoplace_settings dict (count ${String(midHead["autoplaceSettingsCount"])}); only the empty dict is handled by the fixed mid-block schema`,
      );
    }
    const areaToGenerateAtStart = readAreaToGenerateAtStart(reader);
    const midRest = readFields(reader, MID_BLOCK_REST_SCHEMA);
    const mid = {
      ...midHead,
      areaToGenerateAtStart,
      ...midRest,
      startingPoints: readStartingPoints(reader),
    } as unknown as MidBlock;

    const propertyExpressionNames = readStringDict(reader);
    const propertyExpressions = isListed(PROPERTY_EXPRESSIONS_VERSIONS, version)
      ? readStringDict(reader)
      : undefined;

    const tail = readTail(reader, version);
    // Byte 84 of the tail is the territory_settings.units count. A non-zero
    // count is followed by territory data the schema does not read, so the
    // walk above would have decoded the rest of the tail as garbage with no
    // error (the game itself parses such a string cleanly).
    if (tail["territory.unitCount"] !== 0) {
      throw new ExchangeStringError(
        `unsupported territory_settings (units count ${String(tail["territory.unitCount"])}); the tail schema reads only an empty territory block`,
      );
    }

    return {
      version,
      flagByte,
      autoplaceControls,
      mid,
      propertyExpressionNames,
      propertyExpressions,
      tail,
      crc: storedCrc,
      payload,
    };
  } catch (error) {
    if (error instanceof RangeError) {
      throw new ExchangeStringError(`payload truncated: ${error.message}`);
    }
    throw error;
  }
}

export interface EncodableExchange {
  version: FormatVersion;
  flagByte: number;
  autoplaceControls: Record<string, AutoplaceSetting>;
  mid: MidBlock;
  propertyExpressionNames: Record<string, string>;
  /** See DecodedExchange. Absent means empty where the format has the field. */
  propertyExpressions?: Record<string, string>;
  tail: TailBlock;
}

/**
 * Assemble the uncompressed payload (through the trailing CRC) as the exact
 * inverse of decodeExchangeString. Autoplace keys and the keys of both property
 * dictionaries are emitted in code-point (ordinal) sort order (spec Sections 4 and
 * 5) so edited presets stay canonical; the mid-block and tail are re-emitted
 * verbatim. `.sort()` compares UTF-16 code units, which equals code-point order
 * for the ASCII prototype names Factorio uses.
 */
export function encodePayload(input: EncodableExchange): Uint8Array {
  const w = new BinaryWriter();
  for (const part of input.version) {
    w.writeUint16(part);
  }
  w.writeUint8(input.flagByte);

  const controlNames = Object.keys(input.autoplaceControls).sort();
  w.writeUint8(controlNames.length);
  for (const name of controlNames) {
    const control = input.autoplaceControls[name] as AutoplaceSetting;
    w.writeString(name);
    w.writeFloat32(control.frequency);
    w.writeFloat32(control.size);
    w.writeFloat32(control.richness);
  }

  writeFields(w, MID_BLOCK_HEAD_SCHEMA, input.mid as unknown as Record<string, FieldValue>);
  writeAreaToGenerateAtStart(w, input.mid.areaToGenerateAtStart);
  writeFields(w, MID_BLOCK_REST_SCHEMA, input.mid as unknown as Record<string, FieldValue>);
  writeStartingPoints(w, input.mid.startingPoints);

  writeStringDict(w, input.propertyExpressionNames);
  const propertyExpressions = input.propertyExpressions ?? {};
  if (isListed(PROPERTY_EXPRESSIONS_VERSIONS, input.version)) {
    writeStringDict(w, propertyExpressions);
  } else if (Object.keys(propertyExpressions).length > 0) {
    // An older format has no slot for these, so dropping them would be silent.
    throw new ExchangeStringError(
      `exchange format ${input.version.join(".")} cannot carry property_expressions`,
    );
  }

  writeTail(w, input.tail, input.version);

  const body = w.toBytes();
  const payload = new Uint8Array(body.length + 4);
  payload.set(body, 0);
  new DataView(payload.buffer).setUint32(body.length, crc32(body), true);
  return payload;
}

/**
 * Encode a full map-exchange string: payload -> zlib deflate@9 -> base64,
 * wrapped in the >>> <<< envelope on a single line (the game ignores interior
 * whitespace on import, and the captured fixtures carry none).
 */
export function encodeExchangeString(input: EncodableExchange): string {
  const compressed = deflateLevel9(encodePayload(input));
  return `>>>${bytesToBase64(compressed)}<<<`;
}
