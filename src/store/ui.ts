import { defineStore } from "pinia";
import { ACCURACY_STORAGE_KEY, resolveAccuracy } from "../model/accuracy";
import { DEV_MODE_STORAGE_KEY, resolveDevMode } from "../model/devMode";
import type { Accuracy } from "../noise/wasm/request";

function readStored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    // Storage can throw in private-browsing modes; the flag still works in-session.
    return null;
  }
}

function writeStored(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage unavailable - keep the in-session value and move on.
  }
}

/**
 * UI-only preferences, kept out of the preset store: this is panel chrome, not
 * map data, so it persists on every set instead of waiting for a Save.
 *
 * The URL and storage are read once, when the store is constructed. Toggling the
 * flag deliberately does NOT rewrite the URL, so a bookmarked `?dev=1` still
 * comes back in dev mode after a reload.
 */
export const useUiStore = defineStore("ui", {
  state: () => ({
    devMode: resolveDevMode(window.location.search, readStored(DEV_MODE_STORAGE_KEY)),
    /** The preview's Fast / High setting, for every planet and view. */
    accuracy: resolveAccuracy(readStored(ACCURACY_STORAGE_KEY)),
  }),
  actions: {
    setDevMode(value: boolean) {
      this.devMode = value;
      writeStored(DEV_MODE_STORAGE_KEY, value ? "1" : "0");
    },
    setAccuracy(value: Accuracy) {
      this.accuracy = value;
      writeStored(ACCURACY_STORAGE_KEY, value);
    },
  },
});
