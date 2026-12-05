import type { Planet } from "./planets";

/**
 * Marks drawn over the map preview, in world tiles: a Map Tools panel hands
 * one to the preview, which draws it over the picture of the same planet only.
 * The tower finder (#581) is the first caller.
 */
export interface PreviewOverlay {
  readonly planet: Planet;
  readonly rects: readonly OverlayRect[];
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
