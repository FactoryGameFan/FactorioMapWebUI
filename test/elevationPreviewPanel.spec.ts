import { describe, it, expect, vi, afterEach } from "vite-plus/test";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import ElevationPreviewPanel from "../src/components/ElevationPreviewPanel.vue";
import { usePresetsStore } from "../src/store/presets";
import { useUiStore } from "../src/store/ui";
import { writeMapType } from "../src/model/mapType";
import type { ElevationRenderer } from "../src/components/useElevationPreview";
import type { AccuracySetting } from "../src/model/accuracy";
import type { Planet } from "../src/model/planets";
import { surfaceSeedForPlanet } from "../src/model/planetSurfaceSeed";
import { elevationCtxFromPreset } from "../src/model/elevationPreviewCtx";
import { overlayControls, previewMapKey, type PreviewOverlay } from "../src/model/previewOverlay";

afterEach(() => vi.restoreAllMocks());

function stubCanvas() {
  const putImageData = vi.fn();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    putImageData,
    clearRect: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
  return putImageData;
}

function setup(
  mapTypeId: string,
  renderer: ElevationRenderer,
  opts: { dev?: boolean; planet?: Planet; accuracy?: AccuracySetting | "unset" } = {},
) {
  localStorage.clear();
  history.replaceState(null, "", "/");
  setActivePinia(createPinia());
  // Dev mode is set explicitly (not left to whatever persisted) so tests cannot
  // leak the flag into each other through localStorage.
  useUiStore().setDevMode(opts.dev ?? true);
  // One pass unless a test asks for two: most of this file is about one render's
  // request. "unset" stores nothing, which is what a new visitor has.
  if (opts.accuracy !== "unset") useUiStore().setAccuracy(opts.accuracy ?? "fast");
  const store = usePresetsStore();
  store.createFromBuiltin("Default", "t");
  store.activePreset!.seed = 123456;
  writeMapType(store.activePreset!.propertyExpressionNames, mapTypeId);
  return mount(ElevationPreviewPanel, { props: { renderer, planet: opts.planet } });
}

/** Emits four 512x512 tiles covering the 1024x1024 preview, then completes. */
function okRenderer(tileOrder: number[][] = TILES): ElevationRenderer {
  return {
    render: vi.fn(async (_req, onTile) => {
      for (const [dx, dy] of tileOrder) {
        onTile({ dx, dy, width: 512, height: 512, buffer: new ArrayBuffer(512 * 512 * 4) });
      }
      return true;
    }),
    cancel: vi.fn(),
    dispose: vi.fn(),
  };
}

/** v-show hides with an inline display:none; happy-dom's isVisible() is not reliable here. */
function canvasHidden(w: ReturnType<typeof setup>): boolean {
  return (w.find('[data-test="preview-canvas"]').element as HTMLElement).style.display === "none";
}

/** setProps is typed against the mounted component's emits, which hides `planet`. */
function setPlanet(w: ReturnType<typeof setup>, planet: Planet): Promise<void> {
  return (w as unknown as { setProps(p: { planet: Planet }): Promise<void> }).setProps({ planet });
}

/** As `setPlanet`: the mounted type hides `overlay` too. */
function setOverlay(w: ReturnType<typeof setup>, overlay: PreviewOverlay): Promise<void> {
  return (w as unknown as { setProps(p: { overlay: PreviewOverlay }): Promise<void> }).setProps({
    overlay,
  });
}

const TILES = [
  [0, 0],
  [512, 0],
  [0, 512],
  [512, 512],
];

describe("ElevationPreviewPanel", () => {
  it.each(["gleba", "vulcanus"] as const)(
    "draws a tool's overlay only over a picture of the overlay's own map (%s)",
    async (planet) => {
      stubCanvas();
      const w = setup("nauvis", okRenderer(), { planet });
      const store = usePresetsStore();
      const map = (seed: number) =>
        previewMapKey(
          surfaceSeedForPlanet(planet, seed),
          overlayControls(planet, elevationCtxFromPreset(store.activePreset!)),
        );
      const overlay = (m: string): PreviewOverlay => ({
        planet,
        map: m,
        rects: [{ x: 0, y: 0, w: 3, h: 3, kind: "tower" }],
      });
      await setOverlay(w, overlay(map(123456)));
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(w.find('[data-test="preview-overlay"]').exists()).toBe(true);
      // Marks searched on another seed are not drawn over this picture.
      await setOverlay(w, overlay(map(7)));
      expect(w.find('[data-test="preview-overlay"]').exists()).toBe(false);
    },
  );

  it("blits each tile at its own offset even when they arrive out of order", async () => {
    const putImageData = stubCanvas();
    // Tiles land bottom-right first: a panel that tracked "the last offset" or
    // reused one tile object across callbacks would put them in the wrong place.
    const renderer = okRenderer([
      [512, 512],
      [0, 512],
      [512, 0],
      [0, 0],
    ]);
    const w = setup("nauvis", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(putImageData.mock.calls.map((c) => [c[1], c[2]])).toEqual([
      [512, 512],
      [0, 512],
      [512, 0],
      [0, 0],
    ]);
    // The elapsed readout is stamped once, after the last tile.
    expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(true);
  });

  it("does not stamp the elapsed readout for a superseded render", async () => {
    stubCanvas();
    const renderer: ElevationRenderer = {
      render: vi.fn(async () => false),
      cancel: vi.fn(),
      dispose: vi.fn(),
    };
    const w = setup("nauvis", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);
  });

  it("renders a Lakes preset to the canvas on Generate", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("lakes", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({
      seed0: 123456,
      mapType: "lakes",
      view: "all",
      width: 1024,
      height: 1024,
      tilesPerPixel: 1,
      originX: -512,
      originY: -512,
    });
    expect(putImageData).toHaveBeenCalledTimes(4);
    expect(w.find('[data-test="preview-seed"]').text()).toContain("123456");
  });

  it("renders a Nauvis preset to the canvas on Generate", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ seed0: 123456, mapType: "nauvis" });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("centers the view on world origin (0,0), not the preset spawn point", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    const store = usePresetsStore();
    store.activePreset!.startingPoints = [{ x: 300, y: -400 }];
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    // window recentred on origin ...
    expect(arg).toMatchObject({
      originX: -512,
      originY: -512,
      width: 1024,
      height: 1024,
      tilesPerPixel: 1,
    });
    // ... but the tree still gets the real spawn for its distance-gated terms
    expect(arg.startingPositions).toEqual([{ x: 300, y: -400 }]);
  });

  it("shows a message and does not render for an unsupported map type", async () => {
    const renderer = okRenderer();
    const w = setup("elevation_modded_x", renderer);
    expect(w.find('[data-test="unsupported"]').text()).toContain("elevation_modded_x");
    expect(w.find('[data-test="generate"]').attributes("disabled")).toBeDefined();
    await w.find('[data-test="generate"]').trigger("click");
    expect(renderer.render).not.toHaveBeenCalled();
  });

  it("passes view:'terrain' after selecting the Terrain toggle on a Nauvis preset", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-terrain"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-terrain"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "terrain", mapType: "nauvis" });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("passes view:'resources' + resourceControls after selecting the Resources toggle (Nauvis)", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-resources"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-resources"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "resources", mapType: "nauvis" });
    // Every catalog resource has a lever entry (defaults 1/1/1).
    expect(arg.resourceControls["iron-ore"]).toEqual({ frequency: 1, size: 1, richness: 1 });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("passes view:'enemies' + enemyControls after selecting the Enemies toggle (Nauvis)", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-enemies"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-enemies"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "enemies", mapType: "nauvis" });
    expect(arg.enemyControls).toEqual({ frequency: 1, size: 1 });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("passes view:'cliffs' + cliffControls/cliffSettings after selecting the Cliffs toggle (Nauvis)", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-cliffs"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-cliffs"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "cliffs", mapType: "nauvis" });
    expect(arg.cliffControls).toEqual({ frequency: 1, continuity: 1 });
    expect(arg.cliffSettings).toEqual({
      cliffElevation0: 10,
      cliffElevationInterval: 40,
      richness: 1,
    });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("passes view:'trees' + treeControls after selecting the Trees toggle (Nauvis)", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-trees"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-trees"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "trees", mapType: "nauvis" });
    expect(arg.treeControls).toEqual({ frequency: 1, size: 1 });
  });

  it.each(["lakes", "island"])("offers every view toggle on the %s map type", (mapType) => {
    // #486: these two drew the elevation view alone until their terrain was ported.
    const w = setup(mapType, okRenderer());
    const toggles = w.findAll('.view-toggle [data-test^="view-"]');
    expect(toggles).toHaveLength(8);
    for (const t of toggles) {
      expect(t.attributes("disabled"), t.text()).toBeUndefined();
      expect(t.attributes("title"), t.text()).toBeUndefined();
    }
  });

  it("passes view:'rocks' + rockControls after selecting the Rocks toggle (Nauvis)", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-rocks"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-rocks"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "rocks", mapType: "nauvis" });
    expect(arg.rockControls).toEqual({ frequency: 1, size: 1 });
  });

  it("passes view:'all' + all overlay controls after selecting the All toggle (Nauvis)", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    expect(w.find('[data-test="view-all"]').attributes("disabled")).toBeUndefined();

    await w.find('[data-test="view-all"]').trigger("click");
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "all", mapType: "nauvis" });
    // the composite view carries every overlay's controls
    expect(arg.resourceControls["iron-ore"]).toEqual({ frequency: 1, size: 1, richness: 1 });
    expect(arg.enemyControls).toEqual({ frequency: 1, size: 1 });
    expect(arg.cliffControls).toEqual({ frequency: 1, continuity: 1 });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("defaults to the composite All view on a Nauvis preset with no toggle clicked", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "all", mapType: "nauvis" });
  });

  it("restores the chosen view when a preset switches away from Nauvis and back", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    const store = usePresetsStore();

    await w.find('[data-test="view-terrain"]').trigger("click");
    writeMapType(store.activePreset!.propertyExpressionNames, "lakes");
    await w.vm.$nextTick();
    writeMapType(store.activePreset!.propertyExpressionNames, "nauvis");
    await w.vm.$nextTick();

    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "terrain" });
  });

  it("keeps the picked view and sends the overrides after switching to a Lakes map type", async () => {
    const putImageData = stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer);
    const store = usePresetsStore();

    await w.find('[data-test="view-terrain"]').trigger("click");
    writeMapType(store.activePreset!.propertyExpressionNames, "lakes");
    await w.vm.$nextTick();

    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({
      view: "terrain",
      mapType: "lakes",
      nauvisOverrides: { elevation: "lakes", moistureBasic: false },
    });
    expect(putImageData).toHaveBeenCalledTimes(4);
  });

  it("shows the render's OWN message when it rejects, not a constant", async () => {
    // Issue #341. This asserted only that the element existed, which stayed
    // true while a bare `catch` replaced every cause with "Preview failed." -
    // the same string the old server-rendered panel produced from its
    // unrelated Docker preview service, which is what made the two
    // impossible to tell apart.
    stubCanvas();
    const renderer: ElevationRenderer = {
      render: vi.fn(async () => {
        throw new Error("engine.wasm speaks ABI v3, this bundle writes v4");
      }),
      cancel: vi.fn(),
      dispose: vi.fn(),
    };
    const w = setup("lakes", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const shown = w.find('[data-test="preview-error"]');
    expect(shown.exists()).toBe(true);
    expect(shown.text()).toContain("engine.wasm speaks ABI v3, this bundle writes v4");
  });

  it("falls back to a readable line when the render throws a non-Error", async () => {
    // `e instanceof Error` is false for a thrown string or a rejected promise
    // carrying one, and `String(e)` on some of those reads as "[object Object]".
    // The constant is the floor rather than the default.
    stubCanvas();
    const renderer: ElevationRenderer = {
      render: vi.fn(async () => {
        throw "not an Error";
      }),
      cancel: vi.fn(),
      dispose: vi.fn(),
    };
    const w = setup("lakes", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-test="preview-error"]').text()).toContain("Preview failed.");
  });

  it("hides the view toggles when dev mode is off", () => {
    const w = setup("nauvis", okRenderer(), { dev: false });
    for (const t of [
      "elevation",
      "terrain",
      "resources",
      "enemies",
      "cliffs",
      "trees",
      "rocks",
      "all",
    ]) {
      expect(w.find(`[data-test="view-${t}"]`).exists()).toBe(false);
    }
    expect(w.find('[data-test="generate"]').exists()).toBe(true);
    expect(w.find('[data-test="dev-mode"]').exists()).toBe(true);
  });

  it("still renders the composite view with the toggles hidden (Nauvis)", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer, { dev: false });
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "all", mapType: "nauvis" });
  });

  it("sends the built-in Island preset's overrides with the composite view", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer, { dev: false });
    usePresetsStore().createFromBuiltin("Island", "i");
    await w.vm.$nextTick();
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({
      view: "all",
      nauvisOverrides: {
        elevation: "island",
        moistureBasic: true,
        auxBasic: true,
        cliffinessBasic: true,
        cliffElevationFromElevation: true,
        noForestPaths: true,
      },
    });
  });

  it("reveals the view toggles when the dev-mode checkbox is ticked", async () => {
    const w = setup("nauvis", okRenderer(), { dev: false });
    expect(w.find('[data-test="view-all"]').exists()).toBe(false);

    await w.find('[data-test="dev-mode"] input').setValue(true);

    expect(w.find('[data-test="view-all"]').exists()).toBe(true);
    expect(useUiStore().devMode).toBe(true);
  });

  it("reports the elapsed render time after a render, and nothing before one", async () => {
    stubCanvas();
    const w = setup("nauvis", okRenderer());
    expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);

    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    // The clock is real, so assert the shape, not a duration.
    expect(w.find('[data-test="preview-elapsed"]').text()).toMatch(/^\d[\d,]* ms$/);
  });

  it("hides the elapsed readout when dev mode is off", async () => {
    stubCanvas();
    const w = setup("nauvis", okRenderer(), { dev: false });
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);
  });

  it("reports no elapsed time when the render fails", async () => {
    stubCanvas();
    const renderer: ElevationRenderer = {
      render: vi.fn(async () => {
        throw new Error("boom");
      }),
      cancel: vi.fn(),
      dispose: vi.fn(),
    };
    const w = setup("nauvis", renderer);
    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);
  });

  it("always renders the composite view once dev mode is turned back off, even after picking a non-composite toggle", async () => {
    stubCanvas();
    const renderer = okRenderer();
    const w = setup("nauvis", renderer); // dev mode on by default

    await w.find('[data-test="view-elevation"]').trigger("click");
    await w.find('[data-test="dev-mode"] input').setValue(false);

    await w.find('[data-test="generate"]').trigger("click");
    await flushPromises();

    expect(renderer.render).toHaveBeenCalledOnce();
    const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(arg).toMatchObject({ view: "all", mapType: "nauvis" });
  });

  it("reveals the view toggles when the URL carries ?dev=1, without an explicit setDevMode call", () => {
    localStorage.clear();
    history.replaceState(null, "", "/?dev=1");
    setActivePinia(createPinia());
    const store = usePresetsStore();
    store.createFromBuiltin("Default", "t");
    store.activePreset!.seed = 123456;
    writeMapType(store.activePreset!.propertyExpressionNames, "nauvis");
    const w = mount(ElevationPreviewPanel, { props: { renderer: okRenderer() } });

    try {
      expect(w.find('[data-test="view-all"]').exists()).toBe(true);
    } finally {
      history.replaceState(null, "", "/");
    }
  });

  describe("planet: vulcanus (Task 11 + V2 resources, Task 7)", () => {
    it("passes planet:'vulcanus' and defaults to view:'all' on Generate", async () => {
      const putImageData = stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus" });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      expect(renderer.render).toHaveBeenCalledOnce();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      // "all" on Vulcanus composites the three ported layers: terrain, cliffs
      // (V3) and resources (V2). It was "resources" until cliffs got a port.
      expect(arg).toMatchObject({ planet: "vulcanus", view: "all" });
      expect(putImageData).toHaveBeenCalledTimes(4);
    });

    it("renders Vulcanus at the DERIVED surface seed, not the raw map seed", async () => {
      // A save at map seed 123456 does not generate Vulcanus at 123456 - the
      // planet's `map_seed_offset` shifts it to 1249936247. Passing the raw map
      // seed through renders a world no player will ever land on (measured
      // against a real save: 9.7% tile agreement at the raw seed, 96.6% at the
      // derived one). See `src/model/planetSurfaceSeed.ts`.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus" });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg.seed0).toBe(surfaceSeedForPlanet("vulcanus", 123456));
      expect(arg.seed0).toBe(1249936247);
    });

    it("still shows the user's MAP seed in the readout, not the shifted surface seed", async () => {
      stubCanvas();
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      expect(w.get('[data-test="preview-seed"]').text()).toContain("123456");
    });

    it("passes vulcanusResourceControls on Generate for Vulcanus", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus" });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg.vulcanusResourceControls).toEqual({
        tungstenOre: { frequency: 1, size: 1 },
        vulcanusCoal: { frequency: 1, size: 1 },
        calcite: { frequency: 1, size: 1 },
        sulfuricAcidGeyser: { frequency: 1, size: 1 },
      });
    });

    it("passes the preset's vulcanus_volcanism levers on Generate for Vulcanus", async () => {
      // Non-default values on purpose: the request layer used to write a
      // literal 1 for both, and a default preset cannot tell that from a
      // wired slider.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus" });
      usePresetsStore().activePreset!.autoplaceControls.vulcanus_volcanism = {
        frequency: 2,
        size: 3,
        richness: 1,
      };

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg.vulcanusVolcanismControls).toEqual({ frequency: 2, size: 3 });
    });

    it("enables the Terrain toggle for Vulcanus even on a non-Nauvis map type", async () => {
      const w = setup("lakes", okRenderer(), { planet: "vulcanus" });
      expect(w.find('[data-test="view-terrain"]').attributes("disabled")).toBeUndefined();
    });

    it("enables the Resources toggle on Vulcanus", async () => {
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });
      const btn = w.get('[data-test="view-resources"]');
      expect(btn.attributes("disabled")).toBeUndefined();
    });

    it("selects view:'terrain' on Vulcanus after clicking the Terrain toggle in dev mode", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus" });

      await w.find('[data-test="view-terrain"]').trigger("click");
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "vulcanus", view: "terrain" });
    });

    it("keeps the Nauvis-only overlay toggles (Enemies/Trees) disabled for Vulcanus", async () => {
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });
      for (const t of ["enemies", "trees"]) {
        expect(
          w.find(`[data-test="view-${t}"]`).attributes("disabled"),
          `view-${t} should be disabled for Vulcanus`,
        ).toBeDefined();
      }
    });

    it("enables the Cliffs, Rocks and All toggles for Vulcanus (each has a port)", async () => {
      // Cliffs and rocks gained Vulcanus ports in V3, and "All" is meaningful
      // there now that the planet has more than one overlay to composite.
      // Leaving any of them disabled would hide a control that does real work.
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });
      for (const t of ["terrain", "resources", "cliffs", "rocks", "all"]) {
        expect(
          w.find(`[data-test="view-${t}"]`).attributes("disabled"),
          `view-${t} should be enabled for Vulcanus`,
        ).toBeUndefined();
      }
    });

    it("disables the Elevation toggle for Vulcanus", async () => {
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });
      expect(w.find('[data-test="view-elevation"]').attributes("disabled")).toBeDefined();
    });

    it("falls back to view:'all' for Vulcanus even after the Elevation toggle was previously clicked", async () => {
      // Elevation is disabled for Vulcanus (so a real user cannot click it), but
      // `view` is shared component state - prove effectiveView overrides a
      // stale unported pick regardless, rather than relying only on the
      // disabled attribute to keep users out.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "nauvis" });
      await w.find('[data-test="view-elevation"]').trigger("click");
      // vue-test-utils' setProps loses the SFC's inferred prop types here (a
      // pre-existing toolchain quirk, unrelated to this task - `w`'s wrapper
      // type falls back to the generic VNodeProps shape), so this one call is
      // cast through `any` rather than fighting the inference.
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ planet: "vulcanus" });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "vulcanus", view: "all" });
    });

    it("still resolves effectiveView to 'all' for Vulcanus with dev mode off", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "vulcanus", dev: false });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "vulcanus", view: "all" });
    });

    it("defaults planet to 'nauvis' when the prop is omitted (existing behavior unchanged)", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer); // no planet prop
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "nauvis", view: "all" });
    });
  });

  describe("centerX/centerY (island-finder jump-to, #27)", () => {
    it("defaults to centered on world origin (0,0) when centerX/centerY are omitted", async () => {
      // The existing behavior every other test in this file relies on -
      // -512/-512 - must stay a no-op default.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ originX: -512, originY: -512 });
    });

    it("offsets the render origin by the centerX/centerY props on Generate", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "nauvis" });
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 1234, centerY: -567 });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({
        originX: 1234 - 512,
        originY: -567 - 512,
        width: 1024,
        height: 1024,
      });
    });

    it("snaps a fractional center to a whole tile, so the sweep stays on the chunk grid", async () => {
      // The island finder's centroids are survey sample points, and its step is
      // `grid / 8` - 21.875 tiles at the default grid of 175 - so most of them
      // are fractional. An origin off whole tiles sends every pixel down the
      // point path (`terrain_at` in crates/fmw-wasm/src/render.rs takes the
      // grid only on whole-tile coordinates) and shifts the view by part of a
      // tile. Rounded the same way as the finder's Position column.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "nauvis" });
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 1234.875, centerY: -567.125 });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ originX: 1235 - 512, originY: -567 - 512 });
    });

    it("auto re-renders when the center changes AFTER a render has already happened", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(renderer.render).toHaveBeenCalledOnce();

      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 100, centerY: 200 });
      await flushPromises();

      expect(renderer.render).toHaveBeenCalledTimes(2);
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[1][0];
      expect(arg).toMatchObject({ originX: 100 - 512, originY: 200 - 512 });
    });

    it("renders the new planet at the jump center when a render was shown and planet and center change together", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(renderer.render).toHaveBeenCalledOnce();

      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ planet: "fulgora", centerX: 100, centerY: 200 });
      await flushPromises();

      expect(renderer.render).toHaveBeenCalledTimes(2);
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[1][0];
      expect(arg).toMatchObject({ planet: "fulgora", originX: 100 - 512, originY: 200 - 512 });
      expect(canvasHidden(w)).toBe(false);
    });

    it("a cross-planet jump before the first Generate click renders nothing", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ planet: "fulgora", centerX: 100, centerY: 200 });
      await flushPromises();
      expect(renderer.render).not.toHaveBeenCalled();
      expect(canvasHidden(w)).toBe(true);
    });

    it("a planet switch with no jump still clears the picture and renders nothing, even if a center is dropped with it", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "fulgora" });
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 100, centerY: 200 });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(renderer.render).toHaveBeenCalledOnce();

      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ planet: "nauvis", centerX: undefined, centerY: undefined });
      await flushPromises();
      expect(renderer.render).toHaveBeenCalledOnce();
      expect(canvasHidden(w)).toBe(true);
    });

    it("does NOT auto-render when the center changes before any render has happened", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 100, centerY: 200 });
      await flushPromises();
      expect(renderer.render).not.toHaveBeenCalled();
    });
  });

  describe("planet: fulgora (V1 terrain, V2 land tiles, V3 scrap)", () => {
    it("resolves view:'all' on a NON-Nauvis map type, so the scrap overlay still paints", async () => {
      // The regression this pins: `effectiveView` gated on the PRESET's own
      // elevation map type - a Nauvis-only concept (nauvis/lakes/island) that
      // says nothing about Fulgora. On a Lakes or Island preset it returned
      // "elevation", and `runRenderRequest`'s Fulgora branch only paints scrap
      // for "resources" or "all". Measured at 256x256 around the origin, seed0
      // 123456: "all" and "resources" paint 177 scrap pixels, "elevation" and
      // "terrain" paint 0. So this path silently dropped the whole V3 layer.
      //
      // Vulcanus never had the bug because its branch returns before the
      // map-type check. Fulgora reached `supported` and `terrainAvailable` but
      // not that early return.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("lakes", renderer, { planet: "fulgora", dev: false });

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "fulgora", view: "all" });
    });

    it("never asks for view:'elevation', which would render the NAUVIS field", async () => {
      // The severity behind the row above. `runRenderRequest` keeps its planet
      // dispatch inside a view test that excludes "elevation", so that view
      // falls through to `renderElevation` and returns bytes IDENTICAL to
      // `planet: "nauvis"` at the same seed - see the KNOWN HOLE test in
      // elevationRenderRequest.spec.ts. So this was not "scrap went missing",
      // it was "the user was shown Nauvis and told it was Fulgora".
      stubCanvas();
      for (const mapType of ["lakes", "island", "nauvis"]) {
        const renderer = okRenderer();
        const w = setup(mapType, renderer, { planet: "fulgora", dev: false });
        await w.find('[data-test="generate"]').trigger("click");
        await flushPromises();
        const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
        expect(arg.view, `map type ${mapType}`).not.toBe("elevation");
      }
    });

    it("sends the preset's scrap and cliff sliders", async () => {
      // Until #400 no control but the islands one reached a Fulgora preview.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "fulgora", dev: false });
      const controls = usePresetsStore().activePreset!.autoplaceControls;
      controls.scrap = { frequency: 3, size: 2, richness: 1 };
      controls.fulgora_cliff = { frequency: 0.5, size: 0, richness: 1 };
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect((renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0]).toMatchObject({
        planet: "fulgora",
        fulgoraScrapControls: { frequency: 3, size: 2 },
        fulgoraCliffControls: { frequency: 0.5, continuity: 0 },
      });
    });

    it("disables the Elevation toggle, since Fulgora has no elevation view", () => {
      const w = setup("nauvis", okRenderer(), { planet: "fulgora", dev: true });
      const toggle = w.find('[data-test="view-elevation"]');
      expect(toggle.attributes("disabled")).toBeDefined();
      expect(toggle.attributes("title")).toBe("Elevation view is not available for Fulgora yet");
    });

    it("honors the Terrain toggle on Fulgora in dev mode", async () => {
      // Fulgora enables the Terrain toggle (`terrainAvailable` includes it), so
      // "terrain" has to be in the branch's ported list or the enabled button
      // would silently render the composite instead.
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "fulgora", dev: true });

      await w.find('[data-test="view-terrain"]').trigger("click");
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "fulgora", view: "terrain" });
    });
  });

  describe("Gleba is open to every visitor (#454)", () => {
    it("with dev mode off, picking Gleba shows no unsupported note and renders the composite", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { dev: false });
      expect(useUiStore().devMode).toBe(false);
      // The planet picker offers Gleba with dev mode off and no ?dev=1.
      const values = w
        .findAll('[data-test="planet-select"] option')
        .map((o) => (o.element as HTMLOptionElement).value);
      expect(values).toContain("gleba");

      await setPlanet(w, "gleba");

      expect(w.find('[data-test="unsupported"]').exists()).toBe(false);
      expect(w.find('[data-test="generate"]').attributes("disabled")).toBeUndefined();

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "gleba", view: "all" });
    });

    it("with dev mode on, also offers the six view toggles, and renders with the preset's levers", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "gleba", dev: true });
      expect(w.find('[data-test="unsupported"]').exists()).toBe(false);
      for (const t of ["terrain", "trees", "cliffs", "resources", "enemies", "all"]) {
        expect(w.find(`[data-test="view-${t}"]`).attributes("disabled"), t).toBeUndefined();
      }
      for (const t of ["rocks"]) {
        expect(w.find(`[data-test="view-${t}"]`).attributes("disabled"), t).toBeDefined();
      }

      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();

      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({
        planet: "gleba",
        glebaControls: {
          waterFrequency: 1,
          waterSize: 1,
          plantsFrequency: 1,
          stoneFrequency: 1,
          stoneSize: 1,
          stoneRichness: 1,
          plantsSize: 1,
          cliffFrequency: 1,
          cliffContinuity: 1,
          enemyFrequency: 1,
          enemySize: 1,
        },
      });
    });
  });

  describe("Aquilo", () => {
    it("shows its four toggles and no unsupported note", async () => {
      const w = setup("nauvis", okRenderer(), { planet: "aquilo", dev: true });
      expect(w.find('[data-test="unsupported"]').exists()).toBe(false);
      expect(w.find('[data-test="generate"]').attributes("disabled")).toBeUndefined();
      for (const t of ["terrain", "resources", "rocks", "all"]) {
        expect(
          w.find(`[data-test="view-${t}"]`).attributes("disabled"),
          `view-${t} should be enabled for Aquilo`,
        ).toBeUndefined();
      }
      for (const t of ["elevation", "enemies", "cliffs", "trees"]) {
        expect(
          w.find(`[data-test="view-${t}"]`).attributes("disabled"),
          `view-${t} should be disabled for Aquilo`,
        ).toBeDefined();
      }
    });

    it("passes the preset's Aquilo levers on Generate", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "aquilo" });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const arg = (renderer.render as ReturnType<typeof vi.fn>).mock.calls[0][0];
      expect(arg).toMatchObject({ planet: "aquilo", view: "all" });
      expect(arg.aquiloResourceControls).toEqual({
        crudeOil: { frequency: 1, size: 1 },
        lithiumBrine: { frequency: 1, size: 1 },
        fluorineVent: { frequency: 1, size: 1 },
      });
    });
  });

  describe("changing the planet", () => {
    it("returns to the Generate prompt when the planet changes after a render", async () => {
      stubCanvas();
      const w = setup("nauvis", okRenderer());
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(canvasHidden(w)).toBe(false);
      expect(w.find('[data-test="preview-seed"]').exists()).toBe(true);

      await setPlanet(w, "vulcanus");
      expect(canvasHidden(w)).toBe(true);
      expect(w.text()).toContain('Click "Generate" to render the map.');
      expect(w.find('[data-test="preview-seed"]').exists()).toBe(false);
      expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);
    });

    it("drops tiles from a render that was in flight when the planet changed", async () => {
      const putImageData = stubCanvas();
      let release!: () => void;
      const gate = new Promise<void>((resolve) => (release = resolve));
      const renderer: ElevationRenderer = {
        render: vi.fn(async (_req, onTile) => {
          await gate;
          onTile({ dx: 0, dy: 0, width: 512, height: 512, buffer: new ArrayBuffer(512 * 512 * 4) });
          return true;
        }),
        cancel: vi.fn(),
        dispose: vi.fn(),
      };
      const w = setup("nauvis", renderer);
      await w.find('[data-test="generate"]').trigger("click");
      await setPlanet(w, "vulcanus");
      release();
      await flushPromises();

      expect(putImageData).not.toHaveBeenCalled();
      expect(canvasHidden(w)).toBe(true);
      expect(w.find('[data-test="preview-elapsed"]').exists()).toBe(false);
      // The in-flight render no longer blocks asking for the new planet.
      expect(w.find('[data-test="generate"]').attributes("disabled")).toBeUndefined();
    });
  });

  describe("planet picker, Re-roll and limits", () => {
    it("offers all five planets in the planet dropdown", () => {
      const w = setup("nauvis", okRenderer());
      const values = w
        .findAll('[data-test="planet-select"] option')
        .map((o) => (o.element as HTMLOptionElement).value);
      expect(values).toEqual(["nauvis", "vulcanus", "gleba", "fulgora", "aquilo"]);
    });

    it("emits update:planet when a planet is picked", async () => {
      const w = setup("nauvis", okRenderer());
      await w.find('[data-test="planet-select"]').setValue("vulcanus");
      expect(w.emitted("update:planet")).toEqual([["vulcanus"]]);
    });

    it("hides Re-roll when the preset has a fixed seed", () => {
      const w = setup("nauvis", okRenderer());
      expect(w.find('[data-test="reroll"]').exists()).toBe(false);
    });

    it("re-rolls a random-seed preset to a new seed and renders it", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      usePresetsStore().activePreset!.seed = null;
      await w.vm.$nextTick();
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      await w.find('[data-test="reroll"]').trigger("click");
      await flushPromises();
      const calls = vi.mocked(renderer.render).mock.calls;
      expect(calls).toHaveLength(2);
      expect(calls[1][0].seed0).not.toBe(calls[0][0].seed0);
    });

    function nine() {
      return Array.from({ length: 9 }, (_, i) => ({ x: i * 100, y: 0 }));
    }

    it("refuses a preset with more than the supported starting points, with a plain message", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer);
      usePresetsStore().activePreset!.startingPoints = nine();
      await w.vm.$nextTick();
      const msg = w.find('[data-test="unsupported"]').text();
      expect(msg).toContain("up to 8 starting points");
      expect(msg).toContain("9");
      const gen = w.find('[data-test="generate"]');
      expect(gen.attributes("disabled")).toBeDefined();
      await gen.trigger("click");
      await flushPromises();
      expect(renderer.render).not.toHaveBeenCalled();
    });

    it("does not apply the starting-point limit where starting points are not sent", async () => {
      // Only the Nauvis writer passes startingPositions to the engine.
      const w = setup("nauvis", okRenderer(), { planet: "vulcanus" });
      usePresetsStore().activePreset!.startingPoints = nine();
      await w.vm.$nextTick();
      expect(w.find('[data-test="unsupported"]').exists()).toBe(false);
      expect(w.find('[data-test="generate"]').attributes("disabled")).toBeUndefined();
    });
  });

  describe("the accuracy setting", () => {
    const NOTE =
      "Entities match this map as the game first generates it. " +
      "Exploring in a different order can change some of them.";
    const calls = (r: ElevationRenderer) => (r.render as ReturnType<typeof vi.fn>).mock.calls;

    it("offers three settings beside the preview, Fast then High by default, with dev mode off", () => {
      const w = setup("nauvis", okRenderer(), { dev: false, accuracy: "unset" });
      const select = w.find('[data-test="accuracy-select"]');
      expect(select.exists()).toBe(true);
      expect(
        select.findAll("option").map((o) => [(o.element as HTMLOptionElement).value, o.text()]),
      ).toEqual([
        ["fast-then-high", "Fast, then High"],
        ["fast", "Fast only"],
        ["high", "High only"],
      ]);
      expect((select.element as HTMLSelectElement).value).toBe("fast-then-high");
      // Showing the default must not store it as if it had been picked.
      expect(localStorage.getItem("fmw.accuracy")).toBeNull();
      expect(w.find(".accuracy").text()).toContain("Accuracy");
    });

    it.each([
      ["nauvis", true],
      ["vulcanus", true],
      ["fulgora", true],
      ["gleba", true],
      ["aquilo", true],
    ] as const)(
      "sends the setting with every %s render, and re-renders on a change only where it is read (%s)",
      async (planet, read) => {
        stubCanvas();
        const renderer = okRenderer();
        const w = setup("nauvis", renderer, { planet, dev: false });
        await w.find('[data-test="generate"]').trigger("click");
        await flushPromises();
        expect(calls(renderer)[0][0]).toMatchObject({ planet, accuracy: "fast" });
        // The default "all" view: the dropdown is there only where it counts.
        expect(w.find('[data-test="accuracy-select"]').exists()).toBe(read);

        useUiStore().setAccuracy("high");
        await flushPromises();
        expect(calls(renderer)).toHaveLength(read ? 2 : 1);
        if (read) expect(calls(renderer)[1][0]).toMatchObject({ planet, accuracy: "high" });
        // Hiding the control never resets the stored preference.
        expect(useUiStore().accuracy).toBe("high");
        expect(localStorage.getItem("fmw.accuracy")).toBe("high");
      },
    );

    it.each([
      ["nauvis", "trees", true],
      ["nauvis", "rocks", true],
      ["nauvis", "enemies", true],
      ["nauvis", "all", true],
      ["nauvis", "elevation", false],
      ["nauvis", "terrain", false],
      ["nauvis", "resources", true],
      ["nauvis", "cliffs", true],
      ["gleba", "terrain", false],
      ["gleba", "trees", true],
      ["gleba", "cliffs", true],
      ["gleba", "resources", true],
      ["gleba", "enemies", true],
      ["gleba", "all", true],
      ["aquilo", "terrain", false],
      ["aquilo", "resources", true],
      ["aquilo", "rocks", true],
      ["aquilo", "all", true],
      ["vulcanus", "terrain", false],
      ["vulcanus", "resources", true],
      ["vulcanus", "cliffs", true],
      ["vulcanus", "rocks", true],
      ["vulcanus", "all", true],
      ["fulgora", "terrain", false],
      ["fulgora", "all", true],
    ] as const)(
      "on %s, the %s view shows the dropdown and the note: %s",
      async (planet, view, shown) => {
        stubCanvas();
        const renderer = okRenderer();
        const w = setup("nauvis", renderer, { planet, dev: true });
        await w.find(`[data-test="view-${view}"]`).trigger("click");
        expect(w.find('[data-test="accuracy-select"]').exists()).toBe(shown);
        await w.find('[data-test="generate"]').trigger("click");
        await flushPromises();
        expect(w.find('[data-test="entity-note"]').exists()).toBe(shown);
        useUiStore().setAccuracy("high");
        await flushPromises();
        expect(calls(renderer)).toHaveLength(shown ? 2 : 1);
      },
    );

    it.each(["lakes", "island"])("shows the dropdown on the %s map type", (mapType) => {
      const w = setup(mapType, okRenderer(), { dev: false });
      expect(w.find('[data-test="accuracy-select"]').exists()).toBe(true);
    });

    it("stores the choice at once, under fmw.accuracy", async () => {
      const w = setup("nauvis", okRenderer());
      await w.find('[data-test="accuracy-select"]').setValue("high");
      expect(useUiStore().accuracy).toBe("high");
      expect(localStorage.getItem("fmw.accuracy")).toBe("high");
      await w.find('[data-test="accuracy-select"]').setValue("fast");
      expect(localStorage.getItem("fmw.accuracy")).toBe("fast");
    });

    it("re-renders the picture on screen at the same seed when it changes", async () => {
      stubCanvas();
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "gleba" });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(calls(renderer)).toHaveLength(1);

      await w.find('[data-test="accuracy-select"]').setValue("high");
      await flushPromises();
      expect(calls(renderer)).toHaveLength(2);
      const [first, second] = [calls(renderer)[0][0], calls(renderer)[1][0]];
      expect(second.seed0).toBe(first.seed0);
      expect([first.accuracy, second.accuracy]).toEqual(["fast", "high"]);
    });

    it("renders nothing on a change before the first Generate", async () => {
      const renderer = okRenderer();
      const w = setup("nauvis", renderer, { planet: "gleba" });
      await w.find('[data-test="accuracy-select"]').setValue("high");
      await flushPromises();
      expect(renderer.render).not.toHaveBeenCalled();
    });

    it("supersedes a render still in flight rather than waiting for it", async () => {
      stubCanvas();
      let release: (done: boolean) => void = () => {};
      const renderer: ElevationRenderer = {
        render: vi
          .fn()
          .mockImplementationOnce(async (_req, onTile) => {
            onTile({
              dx: 0,
              dy: 0,
              width: 512,
              height: 512,
              buffer: new ArrayBuffer(512 * 512 * 4),
            });
            return new Promise<boolean>((r) => (release = r));
          })
          .mockImplementation(okRenderer().render),
        cancel: vi.fn(),
        dispose: vi.fn(),
      };
      const w = setup("nauvis", renderer, { planet: "aquilo" });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(w.find('[data-test="generate"]').text()).toBe("Rendering...");

      await w.find('[data-test="accuracy-select"]').setValue("high");
      await flushPromises();
      expect(calls(renderer)).toHaveLength(2);
      expect(calls(renderer)[1][0]).toMatchObject({ accuracy: "high" });
      release(false);
      await flushPromises();
      expect(w.find('[data-test="generate"]').text()).toBe("Generate");
    });

    it("supersedes a render in flight that has not painted a tile yet", async () => {
      stubCanvas();
      let release: (done: boolean) => void = () => {};
      const renderer: ElevationRenderer = {
        render: vi
          .fn()
          // The first render emits no tile and waits: there is no picture yet.
          .mockImplementationOnce(() => new Promise<boolean>((r) => (release = r)))
          .mockImplementation(okRenderer().render),
        cancel: vi.fn(),
        dispose: vi.fn(),
      };
      const w = setup("nauvis", renderer, { planet: "gleba" });
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(w.find('[data-test="generate"]').text()).toBe("Rendering...");
      expect(calls(renderer)[0][0]).toMatchObject({ accuracy: "fast" });

      await w.find('[data-test="accuracy-select"]').setValue("high");
      await flushPromises();
      expect(calls(renderer)).toHaveLength(2);
      expect(calls(renderer)[1][0]).toMatchObject({ accuracy: "high" });
      release(false);
      await flushPromises();
      expect(w.find('[data-test="generate"]').text()).toBe("Generate");
    });

    it("shows the two-line note under the picture on the views that draw entities", async () => {
      stubCanvas();
      const w = setup("nauvis", okRenderer(), { planet: "gleba", dev: true });
      // No picture yet, no note.
      expect(w.find('[data-test="entity-note"]').exists()).toBe(false);
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      const note = w.find('[data-test="entity-note"]');
      expect(note.exists()).toBe(true);
      expect(note.text().replace(/\s+/g, " ")).toBe(NOTE);
      expect(note.findAll("br")).toHaveLength(1);
      expect(note.classes()).toEqual(expect.arrayContaining(["dim", "note"]));

      for (const view of ["trees", "cliffs", "resources", "enemies", "all"]) {
        await w.find(`[data-test="view-${view}"]`).trigger("click");
        expect(w.find('[data-test="entity-note"]').exists(), view).toBe(true);
      }
      await w.find('[data-test="view-terrain"]').trigger("click");
      expect(w.find('[data-test="entity-note"]').exists()).toBe(false);
    });

    it("shows no note on the elevation view", async () => {
      stubCanvas();
      const w = setup("lakes", okRenderer());
      await w.find('[data-test="view-elevation"]').trigger("click");
      await w.find('[data-test="generate"]').trigger("click");
      await flushPromises();
      expect(w.find('[data-test="entity-note"]').exists()).toBe(false);
    });
  });

  describe("Fast, then High", () => {
    type Tile = Parameters<Parameters<ElevationRenderer["render"]>[1]>[0];
    interface Pass {
      req: Parameters<ElevationRenderer["render"]>[0];
      /** Deliver one 512-pixel tile. */
      tile(i: number): void;
      finish(completed?: boolean): Promise<void>;
      fail(message: string): Promise<void>;
    }

    /** A renderer whose passes the test drives by hand, one entry per render() call. */
    function manualRenderer() {
      const passes: Pass[] = [];
      const cancel = vi.fn();
      const renderer: ElevationRenderer = {
        render: (req, onTile) =>
          new Promise<boolean>((resolve, reject) => {
            passes.push({
              req,
              tile(i) {
                const [dx, dy] = TILES[i];
                const tile: Tile = {
                  dx,
                  dy,
                  width: 512,
                  height: 512,
                  buffer: new ArrayBuffer(512 * 512 * 4),
                };
                onTile(tile);
              },
              async finish(completed = true) {
                resolve(completed);
                await flushPromises();
              },
              async fail(message) {
                reject(new Error(message));
                await flushPromises();
              },
            });
          }),
        cancel,
        dispose: vi.fn(),
      };
      return { renderer, passes, cancel };
    }

    /** Generate, with the Fast pass finished and the High pass running. */
    async function improvingPanel(opts: { planet?: Planet; seed?: null } = {}) {
      const putImageData = stubCanvas();
      const m = manualRenderer();
      const w = setup("nauvis", m.renderer, {
        planet: opts.planet ?? "vulcanus",
        accuracy: "unset",
      });
      if (opts.seed === null) usePresetsStore().activePreset!.seed = null;
      await w.find('[data-test="generate"]').trigger("click");
      TILES.forEach((_, i) => m.passes[0].tile(i));
      await m.passes[0].finish();
      expect(m.passes).toHaveLength(2);
      m.cancel.mockClear();
      putImageData.mockClear();
      return { w, putImageData, ...m };
    }

    const shown = (w: ReturnType<typeof setup>, t: string) => w.find(`[data-test="${t}"]`).exists();
    const improveError = (w: ReturnType<typeof setup>) =>
      w.find('[data-test="improve-error"]').text();

    /** Deliver the whole of an old High pass, as a worker that was too late would. */
    async function deliverLate(pass: Pass) {
      TILES.forEach((_, i) => pass.tile(i));
      await pass.finish();
    }

    it("draws Fast, then High, from the same request", async () => {
      const { w, passes, putImageData } = await improvingPanel();
      expect(passes.map((p) => p.req.accuracy)).toEqual(["fast", "high"]);
      expect(passes[1].req).toEqual({ ...passes[0].req, accuracy: "high" });
      expect(shown(w, "preview-improving")).toBe(true);
      expect(w.find('[data-test="preview-elapsed"]').text()).toMatch(/^Fast \d[\d,]* ms$/);

      await deliverLate(passes[1]);
      expect(putImageData).toHaveBeenCalledTimes(4);
      expect(passes).toHaveLength(2);
      expect(shown(w, "preview-improving")).toBe(false);
      expect(w.find('[data-test="preview-elapsed"]').text()).toMatch(
        /^Fast \d[\d,]* ms, High \d[\d,]* ms$/,
      );
    });

    it("does not roll a second seed for the High pass of a random-seed preset", async () => {
      const { passes } = await improvingPanel({ seed: null });
      expect(passes[1].req.seed0).toBe(passes[0].req.seed0);
    });

    it("keeps the Fast picture whole until every High tile is in", async () => {
      const { w, passes, putImageData } = await improvingPanel();
      const clearRect = vi.mocked(
        (w.find("canvas").element as HTMLCanvasElement).getContext("2d")!.clearRect,
      );
      clearRect.mockClear();
      [0, 1, 2].forEach((i) => passes[1].tile(i));
      await flushPromises();
      expect(putImageData).not.toHaveBeenCalled();
      expect(canvasHidden(w)).toBe(false);
      passes[1].tile(3);
      await passes[1].finish();
      expect(putImageData).toHaveBeenCalledTimes(4);
      expect(clearRect).not.toHaveBeenCalled();
    });

    it("leaves the panel usable during the High pass, but not during the Fast one", async () => {
      stubCanvas();
      const { renderer, passes } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy: "unset" });
      const generate = w.find('[data-test="generate"]');
      await generate.trigger("click");
      expect(generate.attributes("disabled")).toBeDefined();
      expect(shown(w, "preview-improving")).toBe(false);
      await passes[0].finish();
      expect(generate.attributes("disabled")).toBeUndefined();
      expect(generate.text()).toBe("Generate");
    });

    it.each(["generate", "reroll"])("a click on %s replaces the High pass", async (button) => {
      const { w, passes, cancel, putImageData } = await improvingPanel({ seed: null });
      await w.find(`[data-test="${button}"]`).trigger("click");
      expect(cancel).toHaveBeenCalled();
      expect(passes).toHaveLength(3);
      expect(passes[2].req.accuracy).toBe("fast");
      expect(passes[2].req.seed0 === passes[0].req.seed0).toBe(button === "generate");
      await deliverLate(passes[1]);
      expect(putImageData).not.toHaveBeenCalled();
      // The old pass ending does not end the new one.
      expect(w.find('[data-test="generate"]').text()).toBe("Rendering...");
    });

    it("a jump on the same planet replaces the High pass", async () => {
      const { w, passes, cancel, putImageData } = await improvingPanel();
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 100, centerY: 200 });
      expect(cancel).toHaveBeenCalled();
      expect(passes).toHaveLength(3);
      expect(passes[2].req).toMatchObject({ accuracy: "fast", originX: 100 - 512 });
      await deliverLate(passes[1]);
      expect(putImageData).not.toHaveBeenCalled();
    });

    it.each([
      ["before the first tile", 0],
      ["after a tile", 1],
    ])("a jump during the Fast pass, %s, replaces it", async (_name, tiles) => {
      const putImageData = stubCanvas();
      const { renderer, passes, cancel } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy: "unset" });
      await w.find('[data-test="generate"]').trigger("click");
      if (tiles) passes[0].tile(0);
      cancel.mockClear();
      putImageData.mockClear();
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ centerX: 100, centerY: 200 });
      expect(cancel).toHaveBeenCalled();
      await deliverLate(passes[0]);
      expect(putImageData).not.toHaveBeenCalled();
      await passes[1].finish();
      expect(passes.slice(1).map((p) => [p.req.originX, p.req.accuracy])).toEqual([
        [100 - 512, "fast"],
        [100 - 512, "high"],
      ]);
    });

    it("a jump to another planet replaces the High pass, and gets its own", async () => {
      const { w, passes } = await improvingPanel();
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      await (w as any).setProps({ planet: "fulgora", centerX: 100, centerY: 200 });
      await passes[2].finish();
      expect(passes.slice(2).map((p) => [p.req.planet, p.req.accuracy])).toEqual([
        ["fulgora", "fast"],
        ["fulgora", "high"],
      ]);
    });

    it.each<[string, (w: ReturnType<typeof setup>) => unknown]>([
      ["planet", (w) => setPlanet(w, "gleba")],
      ["view", (w) => w.find('[data-test="view-terrain"]').trigger("click")],
      ["seed", () => (usePresetsStore().activePreset!.seed = 7)],
      [
        "slider",
        () =>
          (usePresetsStore().activePreset!.autoplaceControls.vulcanus_volcanism = {
            frequency: 2,
            size: 3,
            richness: 1,
          }),
      ],
      ["preset", () => usePresetsStore().createFromBuiltin("Island", "i")],
    ])("a change of %s cancels the High pass and starts nothing", async (_name, change) => {
      const { w, passes, cancel, putImageData } = await improvingPanel();
      await change(w);
      await flushPromises();
      expect(cancel).toHaveBeenCalled();
      expect(shown(w, "preview-improving")).toBe(false);
      await deliverLate(passes[1]);
      expect(putImageData).not.toHaveBeenCalled();
      expect(passes).toHaveLength(2);
    });

    it("skips the High pass when a slider moved during the Fast one", async () => {
      stubCanvas();
      const { renderer, passes } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy: "unset" });
      await w.find('[data-test="generate"]').trigger("click");
      usePresetsStore().activePreset!.autoplaceControls.trees = {
        frequency: 2,
        size: 2,
        richness: 1,
      };
      await passes[0].finish();
      expect(passes).toHaveLength(1);
      expect(shown(w, "preview-improving")).toBe(false);
    });

    it("picking Fast only stops the High pass and keeps the picture", async () => {
      const { w, passes, cancel, putImageData } = await improvingPanel();
      await w.find('[data-test="accuracy-select"]').setValue("fast");
      expect(cancel).toHaveBeenCalled();
      expect(shown(w, "preview-improving")).toBe(false);
      await deliverLate(passes[1]);
      expect(putImageData).not.toHaveBeenCalled();
      expect(passes).toHaveLength(2);
      expect(canvasHidden(w)).toBe(false);
    });

    it("picking High only during the High pass starts a High render", async () => {
      const { w, passes, putImageData } = await improvingPanel();
      await w.find('[data-test="accuracy-select"]').setValue("high");
      expect(passes).toHaveLength(3);
      expect(passes[2].req.accuracy).toBe("high");
      await deliverLate(passes[1]);
      expect(putImageData).not.toHaveBeenCalled();
      await passes[2].finish();
      expect(passes).toHaveLength(3);
    });

    it("keeps the finished High picture when the setting changes to High only", async () => {
      const { w, passes } = await improvingPanel();
      await deliverLate(passes[1]);
      await w.find('[data-test="accuracy-select"]').setValue("high");
      expect(passes).toHaveLength(2);
      // Fast only is a different picture, so that one is drawn.
      await w.find('[data-test="accuracy-select"]').setValue("fast");
      expect(passes).toHaveLength(3);
    });

    it("keeps the Fast picture and says so when the High pass fails", async () => {
      const { w, passes, putImageData } = await improvingPanel();
      expect(improveError(w)).toBe("");
      passes[1].tile(0);
      await passes[1].fail("out of memory");
      expect(putImageData).not.toHaveBeenCalled();
      expect(canvasHidden(w)).toBe(false);
      expect(shown(w, "preview-error")).toBe(false);
      expect(shown(w, "preview-improving")).toBe(false);
      expect(improveError(w)).toContain("out of memory");
      expect(w.find('[data-test="preview-elapsed"]').text()).toMatch(/^Fast/);

      await w.find('[data-test="generate"]').trigger("click");
      expect(improveError(w)).toBe("");
    });

    it("does not start the High pass when the Fast one fails", async () => {
      stubCanvas();
      const { renderer, passes } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy: "unset" });
      await w.find('[data-test="generate"]').trigger("click");
      await passes[0].fail("boom");
      expect(passes).toHaveLength(1);
      expect(w.find('[data-test="preview-error"]').text()).toBe("boom");
    });

    it("draws a view that does not read the setting once", async () => {
      stubCanvas();
      const { renderer, passes } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy: "unset" });
      await w.find('[data-test="view-terrain"]').trigger("click");
      await w.find('[data-test="generate"]').trigger("click");
      await passes[0].finish();
      expect(passes).toHaveLength(1);
      expect(passes[0].req).toMatchObject({ view: "terrain", accuracy: "fast" });
      expect(w.find('[data-test="preview-elapsed"]').text()).toMatch(/^\d[\d,]* ms$/);
    });

    it.each(["fast", "high"] as const)("draws once when %s is stored", async (accuracy) => {
      stubCanvas();
      const { renderer, passes } = manualRenderer();
      const w = setup("nauvis", renderer, { accuracy });
      await w.find('[data-test="generate"]').trigger("click");
      await passes[0].finish();
      expect(passes.map((p) => p.req.accuracy)).toEqual([accuracy]);
    });
  });
});
