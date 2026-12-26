<!-- src/components/ElevationPreviewPanel.vue -->
<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ACCURACY_OPTIONS,
  finalAccuracy,
  firstPassAccuracy,
  type AccuracySetting,
} from "../model/accuracy";
import { elevationCtxFromPreset } from "../model/elevationPreviewCtx";
import {
  PLANET_CAPABILITIES,
  viewReadsAccuracy,
  type PreviewView,
} from "../model/planetCapabilities";
import { PLANET_LABELS, PLANETS, type Planet } from "../model/planets";
import { previewMapKey, type PreviewOverlay } from "../model/previewOverlay";
import type { ElevationRenderRequest } from "../noise/preview/elevationRenderRequest";
import { NAUVIS_MAX_STARTING_POINTS, type Accuracy } from "../noise/wasm/request";
import { surfaceSeedForPlanet } from "../model/planetSurfaceSeed";
import { usePresetsStore } from "../store/presets";
import { useUiStore } from "../store/ui";
import FButton from "../ui/FButton.vue";
import FCheckbox from "../ui/FCheckbox.vue";
import FDropdown from "../ui/FDropdown.vue";
import type { TilePaint } from "./renderPool";
import { useElevationPreview, type ElevationRenderer } from "./useElevationPreview";

// Fixed view matched to the server --generate-map-preview: 1024 tiles across at
// 1 tile/pixel (the game renders size-1024 previews at 1 meter/pixel), rendered at
// 1024px and centered on world origin (0,0) so the two previews overlay. See
// docs/superpowers/specs/2026-07-19-preview-lineup-design.md.
const PREVIEW_PX = 1024;
const TILES_PER_PIXEL = 1;

const props = defineProps<{
  renderer?: ElevationRenderer;
  planet?: Planet;
  /**
   * World coordinate the render window is centered on - the island finder's
   * jump-to target (#27). Both default to 0, which reproduces the original
   * "always centered on world origin" behavior exactly (`half` subtracted,
   * nothing else). Optional rather than required so every caller that
   * predates this - the whole app before Task 8, and most of this file's own
   * tests - is unaffected.
   */
  centerX?: number;
  centerY?: number;
  /**
   * Marks a Map Tools panel draws over the picture, in world tiles (the tower
   * finder's spots, #581). Drawn only over a picture of the overlay's own
   * planet and map (`PreviewOverlay.map`), and placed against the window that
   * picture was rendered for.
   */
  overlay?: PreviewOverlay | null;
}>();
// In the app no renderer is passed -> build the real worker-backed one (which
// registers its own onBeforeUnmount). Tests inject a fake, so no Worker is made.
const emit = defineEmits<{ "update:planet": [value: Planet] }>();
const planetOptions = PLANETS.map((p) => ({ value: p, label: PLANET_LABELS[p] }));
const renderer = props.renderer ?? useElevationPreview();
// Single source of truth for "which planet to render" - App.vue's
// selectedPlanet, chosen with the planet dropdown in this toolbar. Defaults to
// "nauvis" so a caller that never passes the prop (e.g. every pre-Task-11
// test) is unaffected.
const planet = computed<Planet>(() => props.planet ?? "nauvis");

const store = usePresetsStore();
const ui = useUiStore();
const canvas = ref<HTMLCanvasElement | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
const seed = ref<number | null>(null);
const hasRendered = ref(false);
/** Wall-clock ms of the last completed first pass, or null before/behind a failure. */
const elapsedMs = ref<number | null>(null);
/** The top-left world tile of the picture on screen, set when a render starts painting. */
const drawnOrigin = ref<{ x: number; y: number; planet: Planet; map: string } | null>(null);
const overlayShown = computed(() => {
  const o = props.overlay;
  const d = drawnOrigin.value;
  return (
    !!o &&
    !!d &&
    o.planet === d.planet &&
    o.planet === planet.value &&
    o.map === d.map &&
    hasRendered.value
  );
});
const overlayViewBox = computed(() => {
  const d = drawnOrigin.value;
  return d ? `${d.x} ${d.y} ${PREVIEW_PX * TILES_PER_PIXEL} ${PREVIEW_PX * TILES_PER_PIXEL}` : "";
});

const preview = computed(() =>
  store.activePreset ? elevationCtxFromPreset(store.activePreset) : null,
);
// Whether the CLIENT preview can render the currently-selected planet at all -
// a different axis from the preset's own elevation `mapType` (nauvis/lakes/
// island), which `preview.value.supported` already gates. Vulcanus (Task 11)
// needs none of the preset's Nauvis-specific fields (V1 renders it with
// neutral/default ctx), so it is unconditionally supported regardless of
// `mapType`. Every planet renders today. Without the `rendered` guard a planet
// with no renderer would fall through `runRenderRequest`'s dispatch.
// Only the Nauvis writer sends `startingPositions` to the engine (Vulcanus and
// Fulgora derive their own spawn), and it refuses more than the ABI cap. So the
// limit is checked here, for Nauvis only, to give a plain message up front.
const startingPointCount = computed(() => preview.value?.ctx.startingPositions.length ?? 0);
const tooManyStartingPoints = computed(
  () =>
    planet.value === "nauvis" &&
    (preview.value?.supported ?? false) &&
    startingPointCount.value > NAUVIS_MAX_STARTING_POINTS,
);
const supported = computed(() => {
  if (planet.value !== "nauvis") {
    return PLANET_CAPABILITIES[planet.value].rendered;
  }
  return (preview.value?.supported ?? false) && !tooManyStartingPoints.value;
});
/** The one "why not" message shown when the preview cannot render. */
const unsupportedMessage = computed(() => {
  if (tooManyStartingPoints.value) {
    return `Previews support up to ${NAUVIS_MAX_STARTING_POINTS} starting points; this preset has ${startingPointCount.value}.`;
  }
  const label =
    planet.value !== "nauvis"
      ? PLANET_LABELS[planet.value]
      : (preview.value?.mapTypeLabel ?? "this map type");
  return `Client preview is not available for ${label} yet.`;
});

// Which toggles a planet offers comes from PLANET_CAPABILITIES, the one table
// `runRenderRequest` also reads. The Nauvis map type does not change it: Lakes
// and Island draw every view the default map does (#486).

// The user's desired view. Defaults to the full composite, which is the closest
// thing to the game's own map preview - and with dev mode off (the default) it
// is the only view a user ever gets, since the toggles are hidden.
const view = ref<PreviewView>("all");
// A planet offers a toggle for each view in its PLANET_CAPABILITIES `views`, so
// turning a planet's toggles on is a table edit (the render path still needs a
// branch for it, and throws without one). A view in neither `views` nor
// `fallToTerrain` gets a disabled toggle, and the render path may refuse it -
// though Fulgora still renders `landmask` and `resources` internally.
const viewAvailable = (v: PreviewView): boolean =>
  PLANET_CAPABILITIES[planet.value].views.includes(v);
const elevationAvailable = computed(() => viewAvailable("elevation"));
const terrainAvailable = computed(() => viewAvailable("terrain"));
const resourcesAvailable = computed(() => viewAvailable("resources"));
const cliffsAvailable = computed(() => viewAvailable("cliffs"));
const rocksAvailable = computed(() => viewAvailable("rocks"));
const enemiesAvailable = computed(() => viewAvailable("enemies"));
const treesAvailable = computed(() => viewAvailable("trees"));
const allAvailable = computed(() => viewAvailable("all"));
/** Why a toggle is off, or nothing when it is on. */
const viewTitle = (v: PreviewView, name: string): string | undefined =>
  viewAvailable(v)
    ? undefined
    : `${name} view is not available for ${PLANET_LABELS[planet.value]} yet`;
// What actually renders: in dev mode, the user's pick when it is one of the
// planet's `views` in PLANET_CAPABILITIES; otherwise "all". `view` outlives the
// hidden toggles, so without the dev-mode test a stale pick from an earlier
// session could get stuck with no way back.
const effectiveView = computed<PreviewView>(() =>
  ui.devMode && viewAvailable(view.value) ? view.value : "all",
);

// Whether the picture being asked for depends on the accuracy setting. The
// engine reads it only for the entity views (see `ACCURACY_VIEWS`), so the dropdown, the note below and the
// re-render watcher all key off this one value.
const readsAccuracy = computed(() => viewReadsAccuracy(planet.value, effectiveView.value));

// The note under the picture, on the views that draw entities where the setting
// applies. A real surface places entities chunk by chunk, so a map explored in a
// different order can end up with some of them elsewhere (#589); the preview
// matches the order the game first generates.
const showEntityNote = computed(
  () => supported.value && hasRendered.value && !error.value && readsAccuracy.value,
);

// Everything that decides which map the picture shows, as one string. The
// second (High) pass is only worth finishing while this still matches the
// request it was started for. Over-wide like `previewMapKey`: it holds every
// planet's controls, so moving another planet's slider cancels it too.
const requestKey = computed(() =>
  JSON.stringify([
    planet.value,
    effectiveView.value,
    store.activePreset?.seed ?? store.rolledSeed,
    props.centerX,
    props.centerY,
    preview.value,
  ]),
);

/** True while the High pass runs behind a finished Fast picture. */
const improving = ref(false);
/** Why the High pass failed. The Fast picture stays, so this is not `error`. */
const improveError = ref<string | null>(null);
/** ms from the start of the render to the High picture, when there were two passes. */
const improvedMs = ref<number | null>(null);
/** True when the picture on screen was asked for as two passes. */
const twoPasses = ref(false);
/** The dev-mode readout: one bare time for a single pass, a named time per pass for two. */
const elapsedText = computed(() => {
  const ms = (n: number) => `${n.toLocaleString("en-US")} ms`;
  if (elapsedMs.value === null) return "";
  if (!twoPasses.value) return ms(elapsedMs.value);
  const fast = `Fast ${ms(elapsedMs.value)}`;
  return improvedMs.value === null ? fast : `${fast}, High ${ms(improvedMs.value)}`;
});
/** The finished picture on screen: what it was asked for, and its accuracy. */
let drawn: { key: string; accuracy: Accuracy } | null = null;

// Each generate() takes the next number, and so does every cancel. Results from
// an older number are ignored, so they cannot paint over, or reveal, a newer
// picture or another planet's box.
let generation = 0;

/** Drop whatever is running, and free its workers. The picture is left alone. */
function cancelRender() {
  generation++;
  renderer.cancel();
  loading.value = false;
  improving.value = false;
  improveError.value = null;
}

async function generate(reroll = false) {
  const preset = store.activePreset;
  const info = preview.value;
  // `loading` covers the first pass only. During the High pass the panel is
  // free, and a new render replaces that pass.
  if (!preset || !info || !supported.value || loading.value) return;
  cancelRender();

  // The preset's seed is the MAP seed; a non-Nauvis planet's surface is
  // generated at `mapSeed + map_seed_offset` (see model/planetSurfaceSeed).
  // The readout keeps showing the map seed - that is the number the player
  // typed and the one they would enter in the game.
  const mapSeed = store.previewSeed(reroll);
  seed.value = mapSeed;
  const seed0 = surfaceSeedForPlanet(planet.value, mapSeed);

  const half = (PREVIEW_PX * TILES_PER_PIXEL) / 2; // 512
  const origin = {
    x: Math.round(props.centerX ?? 0) - half,
    y: Math.round(props.centerY ?? 0) - half,
    planet: planet.value,
    // Only Gleba draws an overlay today, so its controls name the map.
    map: previewMapKey(seed0, info.glebaControls),
  };
  const key = requestKey.value;
  const accuracy = firstPassAccuracy(ui.accuracy);
  const improve = readsAccuracy.value && finalAccuracy(ui.accuracy) !== accuracy;

  // Built once and sent for both passes, so the two always show the same map.
  // `info` holds plain copies of the preset's values, never the live preset.
  const request: Omit<ElevationRenderRequest, "id"> = {
    seed0,
    planet: planet.value,
    mapType: info.mapType,
    nauvisOverrides: info.nauvisOverrides,
    view: effectiveView.value,
    width: PREVIEW_PX,
    height: PREVIEW_PX,
    // Whole tiles, because the engine takes the game's chunk-grid noise
    // path only on whole-tile coordinates (`terrain_at` in
    // crates/fmw-wasm/src/render.rs); a fractional center sends every
    // pixel down the point path instead.
    originX: origin.x,
    originY: origin.y,
    tilesPerPixel: TILES_PER_PIXEL,
    accuracy,
    waterLevel: info.ctx.waterLevel,
    segmentationMultiplier: info.ctx.segmentationMultiplier,
    startingPositions: info.ctx.startingPositions,
    moistureFrequency: info.ctx.moistureFrequency,
    moistureBias: info.ctx.moistureBias,
    temperatureFrequency: info.ctx.temperatureFrequency,
    temperatureBias: info.ctx.temperatureBias,
    auxFrequency: info.ctx.auxFrequency,
    auxBias: info.ctx.auxBias,
    startingAreaMoistureSize: info.ctx.startingAreaMoistureSize,
    startingAreaMoistureFrequency: info.ctx.startingAreaMoistureFrequency,
    startingAreaRadius: info.ctx.startingAreaRadius,
    resourceControls: info.resourceControls,
    vulcanusResourceControls: info.vulcanusResourceControls,
    aquiloResourceControls: info.aquiloResourceControls,
    glebaControls: info.glebaControls,
    enemyControls: info.enemyControls,
    cliffControls: info.cliffControls,
    cliffSettings: info.cliffSettings,
    treeControls: info.treeControls,
    rockControls: info.rockControls,
    fulgoraIslandControls: info.fulgoraIslandControls,
    fulgoraScrapControls: info.fulgoraScrapControls,
    fulgoraCliffControls: info.fulgoraCliffControls,
    vulcanusVolcanismControls: info.vulcanusVolcanismControls,
  };

  loading.value = true;
  error.value = null;
  elapsedMs.value = null;
  improvedMs.value = null;
  twoPasses.value = improve;
  drawn = null;
  const startedAt = performance.now();
  const mine = ++generation;
  const el = canvas.value;
  const g = el?.getContext("2d");
  try {
    if (!el || !g) return;
    // Size and clear up front: tiles arrive one at a time and paint straight
    // into this canvas, so it has to be the right size before the first lands.
    el.width = PREVIEW_PX;
    el.height = PREVIEW_PX;
    g.clearRect(0, 0, PREVIEW_PX, PREVIEW_PX);

    const completed = await renderer.render(request, (tile) => {
      if (mine !== generation) return;
      paintTile(g, tile);
      // Reveal the canvas as soon as there is anything on it, so the fill-in
      // is visible rather than hidden until the last tile.
      hasRendered.value = true;
      drawnOrigin.value = origin;
    });
    if (!completed || mine !== generation) return;
    // Measured across the whole round trip (dispatch, compute, transfer,
    // blit) - that is the latency a user feels, and what tiling had to move.
    elapsedMs.value = Math.round(performance.now() - startedAt);
    drawn = { key, accuracy };
  } catch (e) {
    // The real cause, not a constant. A bare `catch` here discarded every
    // render failure's message - issue #341 - and produced the same
    // "Preview failed." that the old server-rendered panel produced from the
    // unrelated Docker preview service, which is what made the two hard to
    // tell apart.
    // Same idiom as `IslandFinderPanel.vue`.
    if (mine === generation) error.value = e instanceof Error ? e.message : "Preview failed.";
    return;
  } finally {
    if (mine === generation) loading.value = false;
  }

  // The settings may have moved while the first pass ran. The picture then
  // shows the old ones until the next Generate, so it is not worth improving.
  if (!improve || key !== requestKey.value) return;
  improving.value = true;
  try {
    // Held back and painted together, so the picture is never part Fast and
    // part High, and a pass that is cancelled or fails halfway leaves the Fast
    // picture whole. Little is lost by waiting: there is one tile per worker,
    // so they all finish at about the same time.
    const tiles: TilePaint[] = [];
    const completed = await renderer.render({ ...request, accuracy: "high" }, (tile) => {
      tiles.push(tile);
    });
    if (!completed || mine !== generation) return;
    for (const tile of tiles) paintTile(g, tile);
    improvedMs.value = Math.round(performance.now() - startedAt);
    drawn = { key, accuracy: "high" };
  } catch (e) {
    if (mine === generation) improveError.value = e instanceof Error ? e.message : "unknown error";
  } finally {
    if (mine === generation) improving.value = false;
  }
}

function paintTile(g: CanvasRenderingContext2D, tile: TilePaint) {
  g.putImageData(
    new ImageData(new Uint8ClampedArray(tile.buffer), tile.width, tile.height),
    tile.dx,
    tile.dy,
  );
}

// Any change to what would be drawn cancels the High pass: a new view, a moved
// slider, another preset. The Fast picture stays until the next Generate, as a
// finished picture always has. The getter reads the key only during that pass,
// so a slider drag costs nothing extra the rest of the time.
watch(
  () => (improving.value ? requestKey.value : null),
  (now, before) => {
    if (now !== null && before !== null) cancelRender();
  },
);

// ONE watcher for the planet and the render center, because they change
// together on a jump to another planet (the island finder moves the preview to
// Fulgora and sets the center in the same tick). Two separate watchers made the
// outcome depend on which ran first: the planet reset cleared `hasRendered`
// before the center watcher read it, or bumped `generation` after it had started
// a render and so threw that render's tiles away.
//
// A picture of one planet must not sit under a dropdown that names another.
// A planet change goes back to the not-rendered state: the box shows its normal
// prompt or "not available" message, and any in-flight render is dropped. The
// seed readout is cleared too - it labels a finished picture, and with none on
// screen it would mislead (the map seed itself is the same on every planet and
// is shown again by the next Generate).
//
// A render starts by itself only when a picture was on screen or on its way, and
// either the center moved on the same planet, or the planet changed AND a center
// came with it (a jump). A plain planet switch has no center, so it still
// renders nothing until the user asks, and a jump before the first Generate
// click renders nothing either.
watch(
  () => [planet.value, props.centerX, props.centerY] as const,
  ([nextPlanet, x, y], [prevPlanet, prevX, prevY]) => {
    const planetChanged = nextPlanet !== prevPlanet;
    const centerChanged = x !== prevX || y !== prevY;
    const hadPicture = hasRendered.value || loading.value;
    if (planetChanged) {
      cancelRender();
      hasRendered.value = false;
      error.value = null;
      elapsedMs.value = null;
      improvedMs.value = null;
      drawn = null;
      seed.value = null;
    }
    const jumped = planetChanged ? x !== undefined && y !== undefined : centerChanged;
    if (!hadPicture || !jumped) return;
    // A first pass still running is for the old center, and generate() would
    // wait for it and drop the jump.
    cancelRender();
    void generate();
  },
);

// A change of accuracy redraws the picture on screen, if there is one, at the
// same seed. A render still in flight was asked for at the old setting, so it
// is cancelled rather than waited for. That holds before the first tile lands
// too, when there is no picture yet but a render is running. Where the view
// does not read the setting nothing changes, so nothing re-renders. Nor does it
// when the finished picture is already what the new setting ends on: picking
// "Fast only" during the High pass just stops that pass.
watch(
  () => ui.accuracy,
  (setting) => {
    if (!readsAccuracy.value) return;
    if (!hasRendered.value && !loading.value) return;
    cancelRender();
    if (drawn?.key === requestKey.value && drawn.accuracy === finalAccuracy(setting)) return;
    void generate();
  },
);

function setAccuracy(value: string) {
  ui.setAccuracy(value as AccuracySetting);
}
</script>

<template>
  <div class="elevation-preview">
    <div class="preview-toolbar">
      <FDropdown
        data-test="planet-select"
        aria-label="Planet to preview"
        :model-value="planet"
        :options="planetOptions"
        @update:model-value="emit('update:planet', $event as Planet)"
      />
      <span v-if="seed !== null" class="seed" data-test="preview-seed">Seed: {{ seed }}</span>
      <span
        v-if="ui.devMode && elapsedMs !== null"
        class="seed"
        data-test="preview-elapsed"
        title="Time from the start of the render to each picture on screen"
        >{{ elapsedText }}</span
      >
      <div
        v-if="ui.devMode && supported"
        class="view-toggle"
        role="group"
        aria-label="Preview view"
      >
        <FButton
          data-test="view-elevation"
          :variant="effectiveView === 'elevation' ? 'tool' : 'default'"
          :disabled="!elevationAvailable"
          :title="viewTitle('elevation', 'Elevation')"
          @click="view = 'elevation'"
        >
          Elevation
        </FButton>
        <FButton
          data-test="view-terrain"
          :variant="effectiveView === 'terrain' ? 'tool' : 'default'"
          :disabled="!terrainAvailable"
          :title="viewTitle('terrain', 'Terrain')"
          @click="view = 'terrain'"
        >
          Terrain
        </FButton>
        <FButton
          data-test="view-resources"
          :variant="effectiveView === 'resources' ? 'tool' : 'default'"
          :disabled="!resourcesAvailable"
          :title="viewTitle('resources', 'Resources')"
          @click="view = 'resources'"
        >
          Resources
        </FButton>
        <FButton
          data-test="view-enemies"
          :variant="effectiveView === 'enemies' ? 'tool' : 'default'"
          :disabled="!enemiesAvailable"
          :title="viewTitle('enemies', 'Enemies')"
          @click="view = 'enemies'"
        >
          Enemies
        </FButton>
        <FButton
          data-test="view-cliffs"
          :variant="effectiveView === 'cliffs' ? 'tool' : 'default'"
          :disabled="!cliffsAvailable"
          :title="viewTitle('cliffs', 'Cliffs')"
          @click="view = 'cliffs'"
        >
          Cliffs
        </FButton>
        <FButton
          data-test="view-trees"
          :variant="effectiveView === 'trees' ? 'tool' : 'default'"
          :disabled="!treesAvailable"
          :title="viewTitle('trees', 'Trees')"
          @click="view = 'trees'"
        >
          Trees
        </FButton>
        <FButton
          data-test="view-rocks"
          :variant="effectiveView === 'rocks' ? 'tool' : 'default'"
          :disabled="!rocksAvailable"
          :title="viewTitle('rocks', 'Rocks')"
          @click="view = 'rocks'"
        >
          Rocks
        </FButton>
        <FButton
          data-test="view-all"
          :variant="effectiveView === 'all' ? 'tool' : 'default'"
          :disabled="!allAvailable"
          :title="viewTitle('all', 'All-layers')"
          @click="view = 'all'"
        >
          All
        </FButton>
      </div>
      <span class="spacer" />
      <label v-if="readsAccuracy" class="accuracy">
        Accuracy
        <FDropdown
          data-test="accuracy-select"
          aria-label="Preview accuracy"
          title="Applies to the entity views on every planet. Fast draws them in about half the time. High matches the game more closely. The first choice shows the Fast map right away and replaces it with the High one when that is ready."
          :model-value="ui.accuracy"
          :options="[...ACCURACY_OPTIONS]"
          @update:model-value="setAccuracy"
        />
      </label>
      <FCheckbox
        data-test="dev-mode"
        label="Debug"
        :model-value="ui.devMode"
        @update:model-value="ui.setDevMode($event)"
      />
      <FButton
        v-if="store.activePreset && store.activePreset.seed === null"
        data-test="reroll"
        variant="tool"
        :disabled="!supported || loading"
        title="Render a new random seed"
        @click="generate(true)"
      >
        Re-roll
      </FButton>
      <FButton
        data-test="generate"
        variant="confirm"
        :disabled="!supported || loading"
        @click="generate()"
      >
        {{ loading ? "Rendering..." : "Generate" }}
      </FButton>
    </div>
    <div class="preview-stage f-bevel-in">
      <div v-show="supported && hasRendered && !error" class="preview-frame f-preview-media">
        <canvas
          v-show="supported && hasRendered && !error"
          ref="canvas"
          data-test="preview-canvas"
          class="preview-canvas"
        />
        <svg
          v-if="overlayShown && overlay"
          class="preview-overlay"
          data-test="preview-overlay"
          :viewBox="overlayViewBox"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <rect
            v-for="(r, i) in overlay.rects"
            :key="i"
            :class="`mark-${r.kind}`"
            :x="r.x"
            :y="r.y"
            :width="r.w"
            :height="r.h"
          />
        </svg>
        <!-- Plain text, not a live region: nothing here needs announcing. -->
        <span v-if="improving" class="improving" data-test="preview-improving">
          Improving accuracy...
        </span>
      </div>
      <p v-if="!supported" class="dim" data-test="unsupported">
        {{ unsupportedMessage }}
      </p>

      <p v-else-if="error" class="error" role="alert" data-test="preview-error">{{ error }}</p>
      <p v-else-if="!hasRendered" class="dim">Click "Generate" to render the map.</p>
    </div>
    <!-- Always in the page, so a screen reader announces the text when it appears. -->
    <p v-show="supported && improveError" class="dim note" role="status" data-test="improve-error">
      <template v-if="improveError"
        >The High version could not be drawn, so this is the Fast one ({{
          improveError
        }}).</template
      >
    </p>
    <p v-if="showEntityNote" class="dim note" data-test="entity-note">
      Entities match this map as the game first generates it.<br />
      Exploring in a different order can change some of them.
    </p>
  </div>
</template>

<style scoped>
.elevation-preview {
  display: flex;
  flex-direction: column;
  gap: 8px;
  height: 100%;
}
.preview-toolbar {
  display: flex;
  align-items: center;
  /* In dev mode the row carries the six view toggles as well as the seed, the
     elapsed readout, the Debug checkbox and Generate - about 700px of content,
     more than the panel gets below a ~1420px window. Without wrapping, Generate
     is pushed outside the panel and becomes unclickable. Nothing wraps at widths
     where the row already fits, so the normal (non-dev) toolbar is unaffected. */
  flex-wrap: wrap;
  gap: 8px;
}
.spacer {
  flex: 1;
}
.view-toggle {
  display: flex;
  /* The toolbar above already wraps, but that does not help these eight buttons:
     the group is a single flex ITEM of the toolbar, so without its own wrap the
     buttons form one unbreakable line and run off the right edge on a phone.
     `min-width: 0` is the other half - a flex item defaults to `min-width: auto`
     and refuses to shrink below its content's intrinsic width, which is what
     pushed the group past the panel in the first place. */
  flex-wrap: wrap;
  min-width: 0;
  gap: 4px;
}
.seed {
  font-size: 12px;
  color: var(--f-text-dim);
}
.accuracy {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
}
.preview-stage {
  flex: 1;
  min-height: 320px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--f-inset);
  padding: 8px;
}
.preview-frame {
  position: relative;
}
.preview-canvas {
  display: block;
  width: 100%;
  height: 100%;
  image-rendering: pixelated;
}
/* Over the picture's corner, so its coming and going moves nothing. The delay
   keeps it from flashing up on a planet whose High pass is short. */
.improving {
  position: absolute;
  left: 6px;
  bottom: 6px;
  padding: 2px 6px;
  font-size: 12px;
  color: var(--f-text);
  background: rgb(0 0 0 / 70%);
  pointer-events: none;
  animation: improving-in 0.2s 0.4s both;
}
@keyframes improving-in {
  from {
    opacity: 0;
  }
}
.preview-overlay {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.preview-overlay rect {
  vector-effect: non-scaling-stroke;
  fill: none;
}
.preview-overlay .mark-reach {
  stroke: #ffe08a;
  stroke-width: 1.5;
}
.preview-overlay .mark-selected {
  stroke: #ffffff;
  stroke-width: 2.5;
}
.preview-overlay .mark-tower {
  fill: #ffffff;
}
.preview-overlay .mark-plants {
  fill: rgba(94, 182, 99, 0.65);
  stroke: #1d3d1f;
  stroke-width: 0.5;
}
.preview-overlay .mark-blocked {
  fill: rgba(220, 60, 50, 0.55);
  stroke: #3d1d1d;
  stroke-width: 0.5;
}
.error {
  color: var(--f-red);
}
.dim {
  color: var(--f-text-dim);
}
.note {
  margin: 0;
  font-size: 12px;
}
</style>
