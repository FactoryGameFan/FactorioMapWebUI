import type { Planet } from "./planets";

/**
 * Marks drawn over the map preview, in world tiles: a Map Tools panel hands
 * one to the preview, which draws it over the picture of the same planet only.
 * The tower finder (#581) is the first caller.
 */
export interface PreviewOverlay {
  readonly planet: Planet;
  /**
   * The map the marks were computed for, from `previewMapKey`. The preview
   * draws them only over a picture of the same map, so a new seed or a moved
   * slider never shows one map's marks on another.
   */
  readonly map: string;
  readonly rects: readonly OverlayRect[];
}

/**
 * Names one map: the surface seed and the planet's own controls. Over-wide on
 * purpose: any control of the planet that moves makes a new key, even one
 * the marks do not read. Both callers read the controls through
 * `elevationCtxFromPreset`, so the key order is the same.
 */
export function previewMapKey(seed0: number, controls: unknown): string {
  return `${seed0}:${JSON.stringify(controls)}`;
}

export interface OverlayRect {
  /** The top-left corner and size, in tiles. */
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
  /**
   * How to draw it. `reach` outlines a listed tower's reach, `selected` the
   * chosen one's, `tower` fills the tower itself, `plants` a cell that plants,
   * `blocked` a soil cell a cliff blocks.
   */
  readonly kind: "reach" | "selected" | "tower" | "plants" | "blocked";
}
