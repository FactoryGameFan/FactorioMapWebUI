import type { Accuracy } from "../noise/wasm/request";

/**
 * The preview's Fast / High accuracy setting. UI chrome rather than map data,
 * so it persists immediately under its own key, as `fmw.devMode` does.
 */
export const ACCURACY_STORAGE_KEY = "fmw.accuracy";

/**
 * Fast unless High was stored. Fast is the default: it draws the same map at
 * about half the time, and High is there for anyone who wants the graded,
 * seam-free render.
 */
export function resolveAccuracy(stored: string | null): Accuracy {
  return stored === "high" ? "high" : "fast";
}

/** The two settings, in the order the panel offers them. */
export const ACCURACY_OPTIONS: readonly { value: Accuracy; label: string }[] = [
  { value: "fast", label: "Fast" },
  { value: "high", label: "High" },
];
