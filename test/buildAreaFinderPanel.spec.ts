import { describe, expect, it, vi } from "vite-plus/test";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import BuildAreaFinderPanel from "../src/components/BuildAreaFinderPanel.vue";
import { elevationCtxFromPreset } from "../src/model/elevationPreviewCtx";
import { surfaceSeedForPlanet } from "../src/model/planetSurfaceSeed";
import { overlayControls, previewMapKey, type PreviewOverlay } from "../src/model/previewOverlay";
import type {
  BuildArea,
  BuildAreaOptions,
  BuildAreaResult,
} from "../src/noise/buildAreas/findBuildAreas";
import { usePresetsStore } from "../src/store/presets";

const cancelBusy = vi.hoisted(() => vi.fn());
vi.mock("../src/components/useElevationPreview", async (original) => ({
  ...(await original<typeof import("../src/components/useElevationPreview")>()),
  // A host whose one job never answers until its worker is stopped.
  createWorkerHost: () => {
    let stop: (e: Error) => void = () => {};
    cancelBusy.mockImplementation(() => stop(new Error("worker stopped")));
    return {
      size: 1,
      execute: () => new Promise((_unused, reject) => (stop = reject)),
      cancelBusy,
      dispose: () => {},
    };
  },
}));

const area = (over: Partial<BuildArea> = {}): BuildArea => ({
  x: 10,
  y: -60,
  width: 100,
  height: 171,
  distance: 63.4,
  clipped: false,
  ...over,
});
const result = (): BuildAreaResult => ({
  withCliffs: {
    safe: [area(), area({ x: 200, width: 45, height: 90 })],
    demolisher: [area({ x: -500, width: 181, height: 213, clipped: true })],
  },
  cliffsRemoved: {
    safe: [area({ x: 0, width: 233, height: 262 })],
    demolisher: [area({ x: -600, width: 300, height: 705 })],
  },
});

function setup(find: (opts: BuildAreaOptions) => Promise<BuildAreaResult> = async () => result()) {
  setActivePinia(createPinia());
  const store = usePresetsStore();
  store.createFromBuiltin("Default", "t");
  store.activePreset!.seed = 123456;
  return mount(BuildAreaFinderPanel, { props: { find } });
}
type Panel = ReturnType<typeof setup>;
async function search(w: Panel) {
  await w.find('[data-test="area-search"]').trigger("click");
  await flushPromises();
}
const rows = (w: Panel, list: "safe" | "demolisher") =>
  w.findAll(`[data-test="area-list-${list}"] [data-test="area-row"]`).map((r) => r.text());
const lastOverlay = (w: Panel) => (w.emitted("overlay") as [PreviewOverlay | null][]).at(-1)![0];

function stubClipboard(impl: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText: vi.fn(impl) },
    configurable: true,
  });
}

describe("BuildAreaFinderPanel", () => {
  it("searches the VULCANUS surface with the preset's levers, at the default radius", async () => {
    const find = vi.fn(async (_opts: BuildAreaOptions) => result());
    const w = setup(find);
    const preset = usePresetsStore().activePreset!;
    preset.autoplaceControls.vulcanus_volcanism = { frequency: 2, size: 0.5, richness: 1 };
    await search(w);
    const opts = find.mock.calls[0]![0];
    expect(opts.seed0).toBe(surfaceSeedForPlanet("vulcanus", 123456));
    expect(opts.radius).toBe(1024);
    expect(opts.volcanismControls).toEqual({ frequency: 2, size: 0.5 });
    expect(opts.resourceControls).toEqual(elevationCtxFromPreset(preset).vulcanusResourceControls);
    expect(opts.noEnemies).toBe(false);
  });

  it("lists safe ground first, then demolisher land, with size and distance", async () => {
    const w = setup();
    await search(w);
    expect(w.findAll("section").map((s) => s.attributes("data-test"))).toEqual([
      "area-list-safe",
      "area-list-demolisher",
    ]);
    expect(w.findAll("h4").map((h) => h.text())).toEqual([
      "Safe from demolishers",
      "Demolisher land",
    ]);
    const [first, second] = rows(w, "safe");
    // 10 + 100 / 2, and -60 + 171 / 2 rounded down.
    for (const text of ["60, 25", "100 x 171", "17,100", "63"]) expect(first).toContain(text);
    expect(second).toContain("45 x 90");
    expect(rows(w, "demolisher")).toHaveLength(1);
    // Only the area at the edge of the search is marked as maybe larger.
    expect(w.findAll('[data-test="area-clipped"]')).toHaveLength(1);
  });

  it("switches to the cliffs-removed lists without searching again", async () => {
    const find = vi.fn(async (_opts: BuildAreaOptions) => result());
    const w = setup(find);
    await search(w);
    await w.find('[data-test="area-row"]').trigger("click");
    await w.find('[data-test="area-cliffs"] input').setValue(true);
    expect(rows(w, "safe")).toHaveLength(1);
    expect(rows(w, "safe")[0]).toContain("233 x 262");
    expect(rows(w, "demolisher")[0]).toContain("300 x 705");
    expect(lastOverlay(w)!.rects.map((r) => r.w)).toEqual([233, 300]);
    // The chosen area is not in the new lists, so nothing stays chosen.
    expect(w.find("tr.selected").exists()).toBe(false);
    await w.find('[data-test="area-cliffs"] input').setValue(false);
    expect(rows(w, "safe")).toHaveLength(2);
    expect(find).toHaveBeenCalledTimes(1);
  });

  it("shows one list on a preset with no enemies, and drops it when that changes", async () => {
    const find = vi.fn(async (_opts: BuildAreaOptions) => result());
    const w = setup(find);
    const preset = usePresetsStore().activePreset!;
    preset.noEnemiesMode = true;
    await search(w);
    expect(find.mock.calls[0]![0].noEnemies).toBe(true);
    expect(w.find("h4").text()).toBe("No demolishers on this map");
    expect(w.find('[data-test="area-list-demolisher"]').exists()).toBe(false);
    preset.noEnemiesMode = false;
    await flushPromises();
    expect(w.find('[data-test="area-row"]').exists()).toBe(false);
    expect(w.find('[data-test="area-stale"]').exists()).toBe(true);
  });

  it("jumps to the middle of an area and outlines it on the preview", async () => {
    const w = setup();
    await search(w);
    const pick = w.find('[data-test="area-pick"]');
    expect(pick.element.tagName).toBe("BUTTON");
    await pick.trigger("click");
    expect(w.emitted("jump")).toEqual([[{ x: 60, y: 25 }]]);
    expect(pick.attributes("aria-pressed")).toBe("true");
    const o = lastOverlay(w)!;
    const info = elevationCtxFromPreset(usePresetsStore().activePreset!);
    expect(o.planet).toBe("vulcanus");
    expect(o.map).toBe(
      previewMapKey(surfaceSeedForPlanet("vulcanus", 123456), overlayControls("vulcanus", info)),
    );
    // The chosen one is drawn last, so its outline is on top.
    expect(o.rects).toHaveLength(3);
    expect(o.rects.at(-1)).toEqual({ x: 10, y: -60, w: 100, h: 171, kind: "selected" });
    expect(o.rects.filter((r) => r.kind === "reach")).toHaveLength(2);
  });

  it("copies a vulcanus gps tag without jumping", async () => {
    stubClipboard(() => Promise.resolve());
    const w = setup();
    await search(w);
    await w.find('[data-test="area-gps"]').trigger("click");
    await flushPromises();
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith("[gps=60,25,vulcanus]");
    expect(w.emitted("jump")).toBeUndefined();
    expect(w.find('[data-test="area-gps-status"]').text()).toBe("Copied map position");
  });

  it("clears the lists and the marks when the seed or a Vulcanus slider changes", async () => {
    for (const change of [
      () => (usePresetsStore().activePreset!.seed = 7),
      () =>
        (usePresetsStore().activePreset!.autoplaceControls.vulcanus_volcanism = {
          frequency: 2,
          size: 1,
          richness: 1,
        }),
    ]) {
      const w = setup();
      await search(w);
      expect(w.findAll('[data-test="area-row"]')).toHaveLength(3);
      change();
      await flushPromises();
      expect(w.findAll('[data-test="area-row"]')).toHaveLength(0);
      expect(w.find('[data-test="area-stale"]').exists()).toBe(true);
      expect(lastOverlay(w)).toBeNull();
    }
  });

  it("drops a result that lands after the seed changed", async () => {
    let finish!: (r: BuildAreaResult) => void;
    const w = setup(() => new Promise<BuildAreaResult>((r) => (finish = r)));
    await search(w);
    usePresetsStore().activePreset!.seed = 7;
    await flushPromises();
    finish(result());
    await flushPromises();
    expect(w.findAll('[data-test="area-row"]')).toHaveLength(0);
    expect(w.find('[data-test="area-stale"]').exists()).toBe(true);
  });

  it("clamps the radius before searching", async () => {
    const find = vi.fn(async (_opts: BuildAreaOptions) => result());
    const w = setup(find);
    await w.find('[data-test="area-radius"]').setValue("99999");
    await search(w);
    expect(find.mock.calls[0]![0].radius).toBe(2048);
  });

  it("shows the failure message", async () => {
    const w = setup(async () => {
      throw new Error("engine.wasm: 404 Not Found");
    });
    await search(w);
    expect(w.find('[data-test="area-error"]').text()).toBe("engine.wasm: 404 Not Found");
  });

  it("stops the busy workers on Cancel instead of waiting for them", async () => {
    const w = setup(async (opts) => {
      await opts.execute({} as never, 0);
      return result();
    });
    await search(w);
    await w.find('[data-test="area-cancel"]').trigger("click");
    await flushPromises();
    expect(cancelBusy).toHaveBeenCalledTimes(1);
    expect(w.find('[data-test="area-cancel"]').exists()).toBe(false);
    expect(w.find('[data-test="area-error"]').text()).toBe("Area search cancelled.");
  });
});
