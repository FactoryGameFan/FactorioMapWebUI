import type { NauvisElevationName, NauvisOverrides } from "../noise/wasm/request";
import { ELEVATION_KEY, MAP_TYPES } from "./mapType";

/**
 * The Nauvis property overrides the preview renders, read from a preset's
 * `property_expression_names` (#486).
 *
 * The map-type dropdown sets `elevation` alone. The game's own Lakes and Island
 * presets also set the other five, and Ribbon world sets two of the six. Each
 * is read on its own, so any mix renders as the game would. A name the engine
 * has no port of (a mod's, say) reads as the Nauvis default, as it always has;
 * an unknown `elevation` never gets here, because the panel refuses it.
 */
export function nauvisOverridesFromPen(pen: Record<string, string>): Required<NauvisOverrides> {
  const elevation = MAP_TYPES.find((t) => t.writeValue === pen[ELEVATION_KEY])?.id;
  return {
    elevation: (elevation ?? "nauvis") as NauvisElevationName,
    moistureBasic: pen.moisture === "moisture_basic",
    auxBasic: pen.aux === "aux_basic",
    cliffinessBasic: pen.cliffiness === "cliffiness_basic",
    cliffElevationFromElevation: pen.cliff_elevation === "cliff_elevation_from_elevation",
    noForestPaths: Number(pen.trees_forest_path_cutout) === 1,
  };
}
