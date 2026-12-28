import { describe, expect, it, vi } from "vite-plus/test";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import TowerFinderPanel from "../src/components/TowerFinderPanel.vue";
import { surfaceSeedForPlanet } from "../src/model/planetSurfaceSeed";
import { usePresetsStore } from "../src/store/presets";
import { previewMapKey, type PreviewOverlay } from "../src/model/previewOverlay";
import { elevationCtxFromPreset } from "../src/model/elevationPreviewCtx";
import type {
  CellState,
  TowerSearchOptions,
  TowerSearchResult,
  TowerSpot,
} from "../src/noise/towers/findTowerSpots";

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

function spot(over: Partial<TowerSpot> = {}): TowerSpot {
  const grid: CellState[] = Array.from({ length: 49 }, () => "none");
  grid[0] = "plants";
  grid[1] = "blocked";
  return {
    fruit: "yumako",
    x: 173,
    y: -144,
    cells: 37,
    fruitPer5Min: 1850,
    distance: 225.3,
    grid,
    ...over,
  };
}

function result(over: Partial<TowerSearchResult> = {}): TowerSearchResult {
  return {
    yumako: [spot(), spot({ x: 163, y: -166, cells: 24, fruitPer5Min: 1200 })],
    jellynut: [spot({ fruit: "jellynut", x: -182, y: 122, cells: 37, fruitPer5Min: 1850 })],
    area: { x0: -512, y0: -512, side: 1024 },
    candidates: { yumako: 10, jellynut: 5 },
    ...over,
  };
}

function setup(find: (opts: TowerSearchOptions) => Promise<TowerSearchResult>) {
  setActivePinia(createPinia());
  const store = usePresetsStore();
  store.createFromBuiltin("Default", "t");
  store.activePreset!.seed = 123456;
  return mount(TowerFinderPanel, { props: { find } });
}

function glebaControlsNow() {
  return elevationCtxFromPreset(usePresetsStore().activePreset!).glebaControls;
}

function stubClipboard(impl: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText: vi.fn(impl) },
    configurable: true,
  });
}

describe("TowerFinderPanel", () => {
  it("searches the GLEBA surface of the preset's map seed, at the default radius", async () => {
    const find = vi.fn(async (_opts: TowerSearchOptions) => result());
    const w = setup(find);
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    const opts = find.mock.calls[0]![0];
    expect(opts.seed0).toBe(surfaceSeedForPlanet("gleba", 123456));
    expect(opts.radius).toBe(512);
  });

  it("lists one row per spot with its cells and fruit, for the chosen fruit", async () => {
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    let rows = w.findAll('[data-test="tower-row"]');
    expect(rows.length).toBe(2);
    expect(rows[0]!.text()).toContain("173, -144");
    expect(rows[0]!.text()).toContain("37");
    expect(rows[0]!.text()).toContain("1,850");
    expect(w.find('[data-test="tower-summary"]').text()).toContain("3,050 fruit");
    await w.find('[data-test="tower-fruit"]').setValue("jellynut");
    rows = w.findAll('[data-test="tower-row"]');
    expect(rows.length).toBe(1);
    expect(rows[0]!.text()).toContain("-182, 122");
  });

  it("jumps to the tower's tile and draws its cells on the preview", async () => {
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    await w.find('[data-test="tower-row"]').trigger("click");
    expect(w.emitted("jump")?.[0]).toEqual([{ x: 173, y: -144 }]);
    const overlays = w.emitted("overlay") as [PreviewOverlay | null][];
    const last = overlays[overlays.length - 1]![0]!;
    expect(last.planet).toBe("gleba");
    // Cell (-3, -3) plants and covers tiles x - 10 .. x - 8.
    expect(last.rects).toContainEqual({ x: 163, y: -154, w: 3, h: 3, kind: "plants" });
    expect(last.rects).toContainEqual({ x: 166, y: -154, w: 3, h: 3, kind: "blocked" });
    expect(last.rects).toContainEqual({ x: 172, y: -145, w: 3, h: 3, kind: "tower" });
    expect(last.rects).toContainEqual({ x: 163, y: -154, w: 21, h: 21, kind: "selected" });
    // The other listed spot keeps a plain reach outline.
    expect(last.rects).toContainEqual({ x: 153, y: -176, w: 21, h: 21, kind: "reach" });
  });

  it("copies a gleba gps tag without jumping", async () => {
    stubClipboard(() => Promise.resolve());
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    await w.find('[data-test="tower-gps"]').trigger("click");
    await flushPromises();
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith("[gps=173,-144,gleba]");
    expect(w.emitted("jump")).toBeUndefined();
    expect(w.find('[data-test="tower-gps-status"]').text()).toBe("Copied map position");
  });

  it("shows the failure message", async () => {
    const w = setup(async () => {
      throw new Error("engine.wasm: 404 Not Found");
    });
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-test="tower-error"]').text()).toBe("engine.wasm: 404 Not Found");
  });

  it("chooses a row from a keyboard-operable button", async () => {
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    const pick = w.find('[data-test="tower-pick"]');
    expect(pick.element.tagName).toBe("BUTTON");
    await pick.trigger("click");
    expect(w.emitted("jump")).toEqual([[{ x: 173, y: -144 }]]);
    expect(pick.attributes("aria-pressed")).toBe("true");
  });

  it("names the searched map on the overlay", async () => {
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    const overlays = w.emitted("overlay") as [PreviewOverlay | null][];
    const last = overlays[overlays.length - 1]![0]!;
    expect(last.map).toBe(previewMapKey(surfaceSeedForPlanet("gleba", 123456), glebaControlsNow()));
  });

  it("clears the list when the seed changes", async () => {
    const w = setup(async () => result());
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    expect(w.findAll('[data-test="tower-row"]').length).toBe(2);
    usePresetsStore().activePreset!.seed = 7;
    await flushPromises();
    expect(w.findAll('[data-test="tower-row"]').length).toBe(0);
    expect(w.find('[data-test="tower-stale"]').exists()).toBe(true);
    const overlays = w.emitted("overlay") as [PreviewOverlay | null][];
    expect(overlays[overlays.length - 1]![0]).toBeNull();
  });

  it("drops a result that lands after the seed changed", async () => {
    let finish!: (r: TowerSearchResult) => void;
    const w = setup(() => new Promise<TowerSearchResult>((r) => (finish = r)));
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    usePresetsStore().activePreset!.seed = 7;
    await flushPromises();
    finish(result());
    await flushPromises();
    expect(w.findAll('[data-test="tower-row"]').length).toBe(0);
    expect(w.find('[data-test="tower-stale"]').exists()).toBe(true);
  });

  it("clamps the radius before searching", async () => {
    const find = vi.fn(async (_opts: TowerSearchOptions) => result());
    const w = setup(find);
    await w.find('[data-test="tower-radius"]').setValue("99999");
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    expect(find.mock.calls[0]![0].radius).toBe(2048);
  });

  it("stops the busy workers on Cancel instead of waiting for them", async () => {
    const w = setup(async (opts) => {
      await opts.execute({} as never, 0);
      return result();
    });
    await w.find('[data-test="tower-search"]').trigger("click");
    await flushPromises();
    await w.find('[data-test="tower-cancel"]').trigger("click");
    await flushPromises();
    expect(cancelBusy).toHaveBeenCalledTimes(1);
    expect(w.find('[data-test="tower-cancel"]').exists()).toBe(false);
    expect(w.find('[data-test="tower-error"]').text()).toBe("Tower search cancelled.");
  });
});
