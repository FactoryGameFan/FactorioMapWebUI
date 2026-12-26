import type { Accuracy } from "../noise/wasm/request";

/**
 * What the visitor picks. The engine only knows `fast` and `high`;
 * `fast-then-high` is the panel drawing the same map twice, Fast first so
 * there is something to look at soon, then High over it.
 */
export type AccuracySetting = "fast-then-high" | Accuracy;

/**
 * The preview's accuracy setting. UI chrome rather than map data, so it
 * persists immediately under its own key, as `fmw.devMode` does.
 */
export const ACCURACY_STORAGE_KEY = "fmw.accuracy";

/**
 * A stored `fast` or `high` is kept: only the dropdown writes this key, so
 * either one was picked by hand. Anything else, an empty store included, is the
 * default, which ends on the accurate map.
 */
export function resolveAccuracy(stored: string | null): AccuracySetting {
  return stored === "fast" || stored === "high" ? stored : "fast-then-high";
}

/** The accuracy of the first (or only) picture a setting draws. */
export function firstPassAccuracy(setting: AccuracySetting): Accuracy {
  return setting === "high" ? "high" : "fast";
}

/** The accuracy of the picture a setting ends on. */
export function finalAccuracy(setting: AccuracySetting): Accuracy {
  return setting === "fast" ? "fast" : "high";
}

/** The settings, in the order the panel offers them. */
export const ACCURACY_OPTIONS: readonly { value: AccuracySetting; label: string }[] = [
  { value: "fast-then-high", label: "Fast, then High" },
  { value: "fast", label: "Fast only" },
  { value: "high", label: "High only" },
];
