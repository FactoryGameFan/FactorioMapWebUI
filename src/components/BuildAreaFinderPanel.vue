<!-- src/components/BuildAreaFinderPanel.vue -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { usePresetsStore } from "../store/presets";
import { useUiStore } from "../store/ui";
import { surfaceSeedForPlanet } from "../model/planetSurfaceSeed";
import { elevationCtxFromPreset } from "../model/elevationPreviewCtx";
import { overlayControls, previewMapKey, type PreviewOverlay } from "../model/previewOverlay";
import FButton from "../ui/FButton.vue";
import FCheckbox from "../ui/FCheckbox.vue";
import FNumberInput from "../ui/FNumberInput.vue";
import { createWorkerHost, defaultPoolSize } from "./useElevationPreview";
import {
  findBuildAreas,
  type BuildArea,
  type BuildAreaOptions,
  type BuildAreaResult,
} from "../noise/buildAreas/findBuildAreas";

/**
 * The largest clear rectangles near spawn on Vulcanus (#304), in two lists:
 * ground no demolisher holds, and demolisher ground. See
 * `src/noise/buildAreas/findBuildAreas.ts` for what counts as clear and how the
 * border between the two is handled.
 */

// `find` is the injection seam, as in TowerFinderPanel: tests drive the panel
// without Workers, which do not exist in the test environment.
const props = defineProps<{
  find?: (opts: BuildAreaOptions) => Promise<BuildAreaResult>;
}>();
const emit = defineEmits<{
  jump: [{ x: number; y: number }];
  overlay: [PreviewOverlay | null];
}>();

/** As the island finder's default: the ground a player walks to first. */
const DEFAULT_RADIUS = 1024;
/** Spawn is inside the demolisher-free patch, so even this finds some of it. */
const RADIUS_MIN = 128;
const RADIUS_MAX = 2048;

const store = usePresetsStore();
const ui = useUiStore();
const radius = ref(DEFAULT_RADIUS);
const radiusModel = computed({
  get: () => radius.value,
  // Clamped on blur and at the start of a search, not per keystroke, for the
  // reason IslandFinderPanel gives.
  set: (v: number) => {
    radius.value = v;
  },
});
function clampRadius() {
  radius.value = Math.min(RADIUS_MAX, Math.max(RADIUS_MIN, radius.value));
}

const cliffsRemoved = ref(false);
const running = ref(false);
const done = ref(0);
const total = ref(0);
const error = ref<string | null>(null);
const result = shallowRef<BuildAreaResult | null>(null);
/** Wall-clock ms of the last finished search, shown in dev mode. */
const elapsedMs = ref<number | null>(null);
const selected = ref<string | null>(null);
/** Set when the map changed under a result or a running search. */
const stale = ref(false);

/** The map a search would run on, as the preview names it, and its demolishers. */
interface SearchedMap {
  readonly map: string;
  readonly noEnemies: boolean;
}
const searched = shallowRef<SearchedMap | null>(null);
/** Reads the rolled seed, as TowerFinderPanel does: a computed must not roll one. */
const current = computed<SearchedMap | null>(() => {
  const preset = store.activePreset;
  const mapSeed = preset?.seed ?? store.rolledSeed;
  if (!preset || mapSeed === null) return null;
  return {
    map: previewMapKey(
      surfaceSeedForPlanet("vulcanus", mapSeed),
      overlayControls("vulcanus", elevationCtxFromPreset(preset)),
    ),
    noEnemies: preset.noEnemiesMode,
  };
});
const isCurrent = (s: SearchedMap | null) =>
  s?.map === current.value?.map && s?.noEnemies === current.value?.noEnemies;
// A new seed, preset, Vulcanus slider or "no enemies" setting makes the lists
// describe another map, so drop them.
watch(current, () => {
  if (result.value && !isCurrent(searched.value)) {
    result.value = null;
    selected.value = null;
    stale.value = true;
  }
});

const shown = computed(() =>
  result.value ? result.value[cliffsRemoved.value ? "cliffsRemoved" : "withCliffs"] : null,
);
const areaKey = (a: BuildArea) => `${a.x},${a.y},${a.width},${a.height}`;
// The other setting lists other rectangles, so a choice may not be among them.
watch(shown, (lists) => {
  const listed = lists ? [...lists.safe, ...lists.demolisher] : [];
  if (!listed.some((a) => areaKey(a) === selected.value)) selected.value = null;
});
const sections = computed(() => {
  if (!shown.value) return [];
  const safe = {
    id: "safe",
    title: searched.value?.noEnemies ? "No demolishers on this map" : "Safe from demolishers",
    areas: shown.value.safe,
  };
  // With no enemies there is no demolisher land to list.
  if (searched.value?.noEnemies) return [safe];
  return [safe, { id: "demolisher", title: "Demolisher land", areas: shown.value.demolisher }];
});

const formatNumber = (n: number) => n.toLocaleString("en-US");
/** The middle of the rectangle, on a whole tile: the row's position, jump and ping. */
const centre = (a: BuildArea) => ({
  x: Math.floor(a.x + a.width / 2),
  y: Math.floor(a.y + a.height / 2),
});
function gpsTag(a: BuildArea): string {
  const c = centre(a);
  return `[gps=${c.x},${c.y},vulcanus]`;
}

type CopyState = "idle" | "copied" | "failed";
const GPS_GLYPH: Record<CopyState, string> = { idle: "⧉", copied: "✔", failed: "✗" };
const gpsCopy = ref<{ key: string; state: Exclude<CopyState, "idle"> } | null>(null);
let gpsTimer: ReturnType<typeof setTimeout> | undefined;
function gpsState(a: BuildArea): CopyState {
  return gpsCopy.value?.key === areaKey(a) ? gpsCopy.value.state : "idle";
}
const gpsLiveText = computed(() => {
  if (!gpsCopy.value) return "";
  return gpsCopy.value.state === "copied" ? "Copied map position" : "Copy failed";
});

/** As IslandFinderPanel: a clipboard write can hang rather than reject. */
const COPY_TIMEOUT_MS = 1500;
async function writeWithTimeout(text: string): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      navigator.clipboard.writeText(text),
      new Promise<never>((_unused, reject) => {
        timer = setTimeout(() => reject(new Error("Clipboard write timed out")), COPY_TIMEOUT_MS);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}
async function copyGps(a: BuildArea) {
  let state: Exclude<CopyState, "idle"> = "copied";
  try {
    if (!navigator.clipboard) throw new Error("Clipboard API unavailable");
    await writeWithTimeout(gpsTag(a));
  } catch {
    state = "failed";
  }
  gpsCopy.value = { key: areaKey(a), state };
  clearTimeout(gpsTimer);
  gpsTimer = setTimeout(() => {
    gpsCopy.value = null;
  }, 2000);
}

/** Every listed rectangle outlined on the preview, the chosen one last, on top. */
const overlay = computed<PreviewOverlay | null>(() => {
  if (!shown.value || !searched.value) return null;
  const listed = [...shown.value.safe, ...shown.value.demolisher];
  const isChosen = (a: BuildArea) => areaKey(a) === selected.value;
  return {
    planet: "vulcanus",
    map: searched.value.map,
    rects: [...listed.filter((a) => !isChosen(a)), ...listed.filter(isChosen)].map((a) => ({
      x: a.x,
      y: a.y,
      w: a.width,
      h: a.height,
      kind: isChosen(a) ? ("selected" as const) : ("reach" as const),
    })),
  };
});
watch(overlay, (o) => emit("overlay", o));

function choose(a: BuildArea) {
  selected.value = areaKey(a);
  emit("jump", centre(a));
}

let host: ReturnType<typeof createWorkerHost> | null = null;
let aborter: AbortController | null = null;

async function search() {
  const preset = store.activePreset;
  if (!preset || running.value) return;
  clampRadius();
  running.value = true;
  error.value = null;
  done.value = 0;
  total.value = 0;
  result.value = null;
  selected.value = null;
  stale.value = false;
  elapsedMs.value = null;
  aborter = new AbortController();
  const startedAt = performance.now();
  try {
    // The same map the preview shows: the preset's seed and Vulcanus levers.
    const seed0 = surfaceSeedForPlanet("vulcanus", store.previewSeed());
    const info = elevationCtxFromPreset(preset);
    const mine: SearchedMap = {
      map: previewMapKey(seed0, overlayControls("vulcanus", info)),
      noEnemies: preset.noEnemiesMode,
    };
    searched.value = mine;
    const run = props.find ?? findBuildAreas;
    const found = await run({
      seed0,
      volcanismControls: info.vulcanusVolcanismControls,
      resourceControls: info.vulcanusResourceControls,
      noEnemies: mine.noEnemies,
      radius: radius.value,
      concurrency: props.find
        ? 1
        : defaultPoolSize(
            typeof navigator === "undefined" ? undefined : navigator.hardwareConcurrency,
          ),
      // A closure, so an injected `find` never spawns a Worker.
      execute: (req, slot) => {
        host ??= createWorkerHost();
        return host.execute(req, slot);
      },
      signal: aborter.signal,
      onProgress: (d, t) => {
        done.value = d;
        total.value = t;
      },
    });
    // The map moved while the search ran: these areas are on the old one.
    if (!isCurrent(mine)) {
      stale.value = true;
      return;
    }
    result.value = found;
    elapsedMs.value = Math.round(performance.now() - startedAt);
  } catch (e) {
    if (aborter?.signal.aborted) error.value = "Area search cancelled.";
    else error.value = e instanceof Error ? e.message : "Area search failed.";
  } finally {
    running.value = false;
    aborter = null;
  }
}

function cancel() {
  aborter?.abort();
  // As TowerFinderPanel: stop the busy workers rather than wait for them.
  host?.cancelBusy();
}

onBeforeUnmount(() => {
  aborter?.abort();
  host?.dispose();
  host = null;
  clearTimeout(gpsTimer);
  emit("overlay", null);
});
</script>

<template>
  <div class="area-finder">
    <h3 class="title">Vulcanus build areas</h3>
    <div class="area-toolbar">
      <label class="radius-label">
        Search radius (tiles)
        <FNumberInput
          v-model="radiusModel"
          data-test="area-radius"
          label="Search radius (tiles)"
          @blur="clampRadius"
        />
      </label>
      <FCheckbox v-model="cliffsRemoved" data-test="area-cliffs" label="Cliffs removed" />
      <FButton data-test="area-search" :disabled="running" @click="search">
        {{ running ? "Searching..." : "Find build areas" }}
      </FButton>
      <FButton v-if="running" data-test="area-cancel" variant="danger" @click="cancel">
        Cancel
      </FButton>
      <span v-if="running && total > 0" class="progress" data-test="area-progress">
        {{ done }} / {{ total }}
      </span>
      <span v-if="ui.devMode && elapsedMs !== null" class="progress" data-test="area-elapsed"
        >{{ elapsedMs }} ms</span
      >
    </div>

    <p class="caveat">
      The largest rectangles with no lava or cliffs in them. Ore and rocks count as clear: you can
      build on ore and mine rocks. Tick "Cliffs removed" to see the room you get once you have cliff
      explosives. Demolishers hold all of Vulcanus except one patch beside spawn, so the two lists
      are split at its edge. Small crater rings are not counted, and a cliff can clip a tile or two
      at an edge, so look before you build. Click a row to see it on the preview. The copy icon
      <span aria-hidden="true">⧉</span> copies a <code>[gps=...]</code> tag for Factorio chat.
    </p>

    <p v-if="error" class="error" role="alert" data-test="area-error">{{ error }}</p>
    <p v-if="stale && !running" class="caveat" role="status" data-test="area-stale">
      The map changed, so the lists were cleared. Search again for this map.
    </p>

    <template v-if="result">
      <section v-for="s in sections" :key="s.id" :data-test="`area-list-${s.id}`">
        <h4 class="list-title">{{ s.title }}</h4>
        <table v-if="s.areas.length" class="area-table">
          <thead>
            <tr>
              <th>#</th>
              <th title="The middle of the rectangle">Position</th>
              <th title="Width x height, in tiles">Rectangle</th>
              <th>Tiles</th>
              <th>From spawn</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(a, i) in s.areas"
              :key="areaKey(a)"
              data-test="area-row"
              :class="{ selected: areaKey(a) === selected }"
              @click="choose(a)"
            >
              <td>{{ i + 1 }}</td>
              <td>
                <!-- A button, so a keyboard can choose a row too. `.stop`, as the
                     row's own click already chooses it. -->
                <button
                  type="button"
                  class="area-pick"
                  data-test="area-pick"
                  :aria-pressed="areaKey(a) === selected"
                  :aria-label="`Show the ${a.width} by ${a.height} area at ${centre(a).x}, ${centre(a).y} on the preview`"
                  @click.stop="choose(a)"
                >
                  {{ centre(a).x }}, {{ centre(a).y }}
                </button>
                <!-- `.stop`: the row's own click jumps the preview. -->
                <button
                  type="button"
                  class="gps-copy"
                  data-test="area-gps"
                  :data-state="gpsState(a)"
                  :title="`Copy ${gpsTag(a)} - paste into Factorio chat for a clickable ping`"
                  :aria-label="`Copy map position ${gpsTag(a)}`"
                  @click.stop="copyGps(a)"
                >
                  {{ GPS_GLYPH[gpsState(a)] }}
                </button>
              </td>
              <td>
                {{ a.width }} x {{ a.height }}
                <span
                  v-if="a.clipped"
                  class="clipped"
                  data-test="area-clipped"
                  title="It touches the edge of the search, so it may be larger. Search a wider radius to see."
                  >!</span
                >
              </td>
              <td>{{ formatNumber(a.width * a.height) }}</td>
              <td>{{ formatNumber(Math.round(a.distance)) }}</td>
            </tr>
          </tbody>
        </table>
        <p v-else class="dim" data-test="area-none">
          No clear rectangle at least 32 tiles wide and tall within this radius.
        </p>
      </section>
    </template>
    <p v-else-if="!running" class="dim">No areas yet - run a search.</p>

    <span class="gps-live" role="status" aria-live="polite" data-test="area-gps-status">
      {{ gpsLiveText }}
    </span>
  </div>
</template>

<style scoped>
.area-finder {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.title {
  margin: 0;
  font-size: 1em;
}

.area-toolbar {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}

.radius-label {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 700;
}

.progress {
  font-size: 12px;
  color: var(--f-text-dim);
}

.list-title {
  margin: 0 0 4px;
  font-size: 0.95em;
}

.clipped {
  color: var(--f-red);
  font-weight: 700;
}

.caveat {
  margin: 0;
  font-size: 0.9em;
  opacity: 0.75;
}

.error {
  color: var(--f-red);
}

.dim {
  color: var(--f-text-dim);
}

.area-table {
  width: 100%;
  border-collapse: collapse;
}

.area-table th,
.area-table td {
  padding: 4px 8px;
  text-align: left;
}

.area-table tbody tr {
  cursor: pointer;
}

.area-table tbody tr:hover,
.area-table tbody tr.selected {
  background: var(--f-panel-raised);
}

.area-pick {
  background: none;
  border: none;
  padding: 0;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.area-pick:focus-visible {
  outline: 1px solid var(--f-text);
  outline-offset: 2px;
}

.gps-copy {
  background: none;
  border: none;
  padding: 0 2px;
  margin-left: 4px;
  color: var(--f-text-dim);
  font: inherit;
  line-height: 1;
  cursor: pointer;
}

.gps-copy:hover,
.gps-copy:focus-visible {
  color: var(--f-text);
}

.gps-copy[data-state="copied"] {
  color: var(--f-green, #5eb663);
}

.gps-copy[data-state="failed"] {
  color: var(--f-red);
}

.gps-live {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}
</style>
