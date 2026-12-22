import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vite-plus/test";
import { encodeExchangeString } from "../src/codec/mapExchangeString";
import { presetToEncodable } from "../src/model/convert";
import type { Preset } from "../src/model/types";
import { STORAGE_KEY, usePresetsStore } from "../src/store/presets";
import fixtures from "./fixtures/builtin-presets.json";

// Presets are saved to localStorage as JSON, which turns a Uint8Array into an
// object keyed by index. These round trips must still export the same bytes.
const builtins = Object.entries(fixtures.presets as Record<string, string>);

/** The trailer exactly as earlier builds left it in users' browsers. */
const SAVED_TRAILER = { "0": 0, "1": 0, "2": 1, "3": 128 };

const reload = (): ReturnType<typeof usePresetsStore> => {
  setActivePinia(createPinia());
  return usePresetsStore();
};

const encode = (preset: Preset): string => encodeExchangeString(presetToEncodable(preset));

describe("preset export after a JSON round trip", () => {
  beforeEach(() => {
    localStorage.clear();
    setActivePinia(createPinia());
  });

  it.each(builtins)("%s exports the same bytes after a reload", (name, original) => {
    const store = usePresetsStore();
    store.importExchangeString(name, original);
    expect(store.activeExchangeString).toBe(original);

    expect(reload().activeExchangeString).toBe(original);
  });

  it.each(builtins)("%s exports the same bytes from a duplicate", (name, original) => {
    const store = usePresetsStore();
    store.importExchangeString(name, original);
    store.duplicateActive();
    expect(store.activeExchangeString).toBe(original);

    // And again from the saved duplicate, which has been through JSON twice.
    expect(reload().activeExchangeString).toBe(original);
  });

  it("repairs a preset already saved with the trailer as an object", () => {
    const [name, original] = builtins[0] as [string, string];
    usePresetsStore().importExchangeString(name, original);
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) as string);
    saved.userPresets.at(-1).areaToGenerateAtStart.trailer = SAVED_TRAILER;
    localStorage.setItem(STORAGE_KEY, JSON.stringify(saved));

    expect(reload().activeExchangeString).toBe(original);
  });

  it.each([
    ["empty", {}],
    ["too short", { "0": 0, "1": 0, "2": 1 }],
    ["too long", [0, 0, 1, 128, 0]],
    ["not bytes", [0, 0, 1, 256]],
    ["missing", undefined],
  ])("refuses to export a trailer that is %s", (_label, trailer) => {
    const store = usePresetsStore();
    const preset = store.activePreset as Preset;
    const area = { ...preset.areaToGenerateAtStart, trailer: trailer as unknown as Uint8Array };

    expect(() => encode({ ...preset, areaToGenerateAtStart: area })).toThrow(
      /area_to_generate_at_start trailer/,
    );
  });
});
