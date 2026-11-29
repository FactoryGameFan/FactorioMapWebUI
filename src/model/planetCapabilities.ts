import type { Planet } from "./planets";

/** The views the preview panel can ask for. */
export type PreviewView =
  | "elevation"
  | "terrain"
  | "resources"
  | "enemies"
  | "cliffs"
  | "trees"
  | "rocks"
  | "all";

export interface PlanetCapability {
  /** false = "Client preview is not available for <label> yet." */
  readonly rendered: boolean;
  /**
   * The views the preview panel offers as toggles for this planet, in toggle
   * order. A view in neither `views` nor `fallToTerrain` gets no toggle, and
   * the render path may refuse it. It may also still serve it: Fulgora renders
   * `landmask` (for `findIslands`) and `resources` though neither is listed.
   */
  readonly views: readonly PreviewView[];
  /** Views that render this planet's terrain instead (what servedView does today). */
  readonly fallToTerrain: readonly (PreviewView | "landmask")[];
}

/**
 * What each planet's preview renders. One table, read by the renderer and the
 * panel. Setting `rendered: true` is not enough on its own: `runRenderRequest`
 * also needs a dispatch branch for the planet, and throws without one.
 */
export const PLANET_CAPABILITIES: Readonly<Record<Planet, PlanetCapability>> = {
  nauvis: {
    rendered: true,
    views: ["elevation", "terrain", "resources", "enemies", "cliffs", "trees", "rocks", "all"],
    fallToTerrain: ["landmask"],
  },
  vulcanus: {
    rendered: true,
    views: ["terrain", "resources", "cliffs", "rocks", "all"],
    fallToTerrain: ["enemies", "trees", "landmask"],
  },
  fulgora: {
    rendered: true,
    views: ["terrain", "all"],
    fallToTerrain: ["enemies", "cliffs", "trees", "rocks"],
  },
  // Open to every visitor (#454): the tiles a real surface holds (argmax plus
  // tile correction), and the entities a real surface places over them: the
  // plants (`trees`), the cliffs, stone and the two stromatolites
  // (`resources`), the two pentapod nests (`enemies`), and all of them. Each
  // layer is graded against a real surface; see docs/rust-wasm-port.md.
  gleba: {
    rendered: true,
    views: ["terrain", "trees", "cliffs", "resources", "enemies", "all"],
    fallToTerrain: ["rocks", "landmask"],
  },
  aquilo: {
    rendered: true,
    views: ["terrain", "resources", "rocks", "all"],
    fallToTerrain: ["enemies", "cliffs", "trees", "landmask"],
  },
};

/**
 * The views that read the Fast / High accuracy setting, per planet. The engine
 * reads `req.accuracy` only on the real-surface entity paths in
 * `crates/fmw-wasm/src/render.rs`: Aquilo's `render_aquilo_entities`, Gleba's
 * `render_gleba_entities` and Nauvis's `NauvisRealSurface`. Terrain and
 * elevation never read it, and Vulcanus and Fulgora have no such path. On
 * Nauvis the cliffs view runs the older pass, so only `trees`, `resources`,
 * `rocks`, `enemies` and `all` read it (and only for the "nauvis" map type,
 * since the other map types render elevation, which is not in this list).
 *
 * This is the ONE definition: the panel's dropdown, its note and its
 * re-render watcher all read it through `viewReadsAccuracy`, so they cannot
 * drift apart. Change it only alongside the engine.
 */
export const ACCURACY_VIEWS: Readonly<Record<Planet, readonly PreviewView[]>> = {
  nauvis: ["trees", "resources", "rocks", "enemies", "all"],
  vulcanus: [],
  fulgora: [],
  gleba: ["trees", "cliffs", "resources", "enemies", "all"],
  aquilo: ["resources", "rocks", "all"],
};

/** True when rendering `view` on `planet` makes the engine read the accuracy. */
export function viewReadsAccuracy(planet: Planet, view: PreviewView): boolean {
  return ACCURACY_VIEWS[planet].includes(view);
}
