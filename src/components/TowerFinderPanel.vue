<!-- src/components/TowerFinderPanel.vue -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { usePresetsStore } from "../store/presets";
import { useUiStore } from "../store/ui";
import { surfaceSeedForPlanet } from "../model/planetSurfaceSeed";
import { elevationCtxFromPreset } from "../model/elevationPreviewCtx";
import {
  overlayControls,
  previewMapKey,
  type OverlayRect,
  type PreviewOverlay,
} from "../model/previewOverlay";
import FButton from "../ui/FButton.vue";
import FDropdown from "../ui/FDropdown.vue";
import FNumberInput from "../ui/FNumberInput.vue";
import { createWorkerHost, defaultPoolSize } from "./useElevationPreview";
import {
  CELL_TILES,
  findTowerSpots,
  GROWTH_MINUTES,
  REACH_TILES,
  TOWER_CELLS,
  TOWER_RADIUS_CELLS,
  type Fruit,
  type TowerSearchOptions,
  type TowerSearchResult,
  type TowerSpot,
} from "../noise/towers/findTowerSpots";

/**
 * Where to build agricultural towers on Gleba for the most yumako or jellynut
 * (#581). The engine scores every tile of the searched square; see
 * `src/noise/towers/findTowerSpots.ts` for which spots are listed and why.
 */

// `find` is the injection seam, as in IslandFinderPanel: tests drive the
// panel without Workers, which do not exist in the test environment.
const props = defineProps<{
  find?: (opts: TowerSearchOptions) => Promise<TowerSearchResult>;
}>();
const emit = defineEmits<{
  jump: [{ x: number; y: number }];
  overlay: [PreviewOverlay | null];
}>();

/**
 * The default covers the preview's own 1024 x 1024 window, so every listed
 * spot can be drawn on a preview centred on spawn. Measured 2026-12-04 in
 * headless Chrome against a production build on 16 threads (see
 * `docs/rust-wasm-port.md`, "Gleba agricultural towers"): 1.3 s at 512,
 * 3.6 s at 1,024 and 10.5 s at 2,048, about 2.5 to 2.9x per doubling.
 */
const DEFAULT_RADIUS = 512;
const RADIUS_MIN = 64;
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

const fruit = ref<Fruit>("yumako");
const fruitOptions = [
  { value: "yumako", label: "Yumako" },
  { value: "jellynut", label: "Jellynut" },
];
const running = ref(false);
const done = ref(0);
const total = ref(0);
const error = ref<string | null>(null);
const result = shallowRef<TowerSearchResult | null>(null);
/** Wall-clock ms of the last finished search, shown in dev mode. */
const elapsedMs = ref<number | null>(null);
const selected = ref<string | null>(null);
/** The map the shown result was searched on (`previewMapKey`). */
const searchedMap = ref<string | null>(null);
/** Set when the map changed under a result or a running search. */
const stale = ref(false);

/**
 * The map the preview would draw now. Reads the rolled seed rather than
 * calling `previewSeed()`, which can roll one: a computed must not change
 * state. Null before any seed exists.
 */
const currentMap = computed<string | null>(() => {
  const preset = store.activePreset;
  const mapSeed = preset?.seed ?? store.rolledSeed;
  if (!preset || mapSeed === null) return null;
  return previewMapKey(
    surfaceSeedForPlanet("gleba", mapSeed),
    overlayControls("gleba", elevationCtxFromPreset(preset)),
  );
});
// A new seed, preset or Gleba slider makes the list describe another map, so
// drop it rather than show spots that are not on the map the preview draws.
watch(currentMap, (map) => {
  if (result.value && map !== searchedMap.value) {
    result.value = null;
    selected.value = null;
    stale.value = true;
  }
});

const spots = computed<readonly TowerSpot[]>(() => result.value?.[fruit.value] ?? []);
const totalFruit = computed(() => spots.value.reduce((n, s) => n + s.fruitPer5Min, 0));

const spotKey = (s: TowerSpot) => `${s.fruit}:${s.x},${s.y}`;
const formatNumber = (n: number) => n.toLocaleString("en-US");

/**
 * The tower's centre is the middle of its tile. Factorio's gps tag takes a
 * whole position, and pinging the tile puts the ping on the tower.
 */
function gpsTag(s: TowerSpot): string {
  return `[gps=${s.x},${s.y},gleba]`;
}

type CopyState = "idle" | "copied" | "failed";
const GPS_GLYPH: Record<CopyState, string> = { idle: "⧉", copied: "✔", failed: "✗" };
const gpsCopy = ref<{ key: string; state: Exclude<CopyState, "idle"> } | null>(null);
let gpsTimer: ReturnType<typeof setTimeout> | undefined;
function gpsState(s: TowerSpot): CopyState {
  return gpsCopy.value?.key === spotKey(s) ? gpsCopy.value.state : "idle";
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
async function copyGps(s: TowerSpot) {
  let state: Exclude<CopyState, "idle"> = "copied";
  try {
    if (!navigator.clipboard) throw new Error("Clipboard API unavailable");
    await writeWithTimeout(gpsTag(s));
  } catch {
    state = "failed";
  }
  gpsCopy.value = { key: spotKey(s), state };
  clearTimeout(gpsTimer);
  gpsTimer = setTimeout(() => {
    gpsCopy.value = null;
  }, 2000);
}

/** The marks for the preview: every listed reach, and the chosen tower's cells. */
const overlay = computed<PreviewOverlay | null>(() => {
  if (!result.value) return null;
  const rects: OverlayRect[] = [];
  const side = 2 * REACH_TILES + 1;
  let chosen: TowerSpot | undefined;
  for (const s of spots.value) {
    if (spotKey(s) === selected.value) {
      chosen = s;
      continue;
    }
    rects.push({ x: s.x - REACH_TILES, y: s.y - REACH_TILES, w: side, h: side, kind: "reach" });
  }
  if (chosen) {
    const n = 2 * TOWER_RADIUS_CELLS + 1;
    chosen.grid.forEach((cell, k) => {
      if (cell === "none") return;
      const i = (k % n) - TOWER_RADIUS_CELLS;
      const j = Math.floor(k / n) - TOWER_RADIUS_CELLS;
      rects.push({
        x: chosen.x + CELL_TILES * i - 1,
        y: chosen.y + CELL_TILES * j - 1,
        w: CELL_TILES,
        h: CELL_TILES,
        kind: cell,
      });
    });
    rects.push({ x: chosen.x - 1, y: chosen.y - 1, w: 3, h: 3, kind: "tower" });
    rects.push({
      x: chosen.x - REACH_TILES,
      y: chosen.y - REACH_TILES,
      w: side,
      h: side,
      kind: "selected",
    });
  }
  return { planet: "gleba", map: searchedMap.value ?? "", rects };
});
watch(overlay, (o) => emit("overlay", o));

function choose(s: TowerSpot) {
  selected.value = spotKey(s);
  emit("jump", { x: s.x, y: s.y });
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
    // The same map the preview shows: the preset's seed and Gleba levers.
    const seed0 = surfaceSeedForPlanet("gleba", store.previewSeed());
    const info = elevationCtxFromPreset(preset);
    const glebaControls = info.glebaControls;
    const map = previewMapKey(seed0, overlayControls("gleba", info));
    searchedMap.value = map;
    const run = props.find ?? findTowerSpots;
    const found = await run({
      seed0,
      glebaControls,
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
    // The map moved while the search ran: these spots are for the old one.
    if (currentMap.value !== map) {
      stale.value = true;
      return;
    }
    result.value = found;
    elapsedMs.value = Math.round(performance.now() - startedAt);
  } catch (e) {
    if (aborter?.signal.aborted) error.value = "Tower search cancelled.";
    else error.value = e instanceof Error ? e.message : "Tower search failed.";
  } finally {
    running.value = false;
    aborter = null;
  }
}

function cancel() {
  aborter?.abort();
  // A worker cannot be interrupted, and one block of a wide search runs for
  // seconds, so stop the busy workers rather than wait for them.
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
  <div class="tower-finder">
    <h3 class="title">Gleba agricultural towers</h3>
    <div class="tower-toolbar">
      <label class="radius-label">
        Search radius (tiles)
        <FNumberInput
          v-model="radiusModel"
          data-test="tower-radius"
          label="Search radius (tiles)"
          @blur="clampRadius"
        />
      </label>
      <FDropdown
        v-model="fruit"
        data-test="tower-fruit"
        aria-label="Fruit"
        :options="fruitOptions"
      />
      <FButton data-test="tower-search" :disabled="running" @click="search">
        {{ running ? "Searching..." : "Find tower spots" }}
      </FButton>
      <FButton v-if="running" data-test="tower-cancel" variant="danger" @click="cancel">
        Cancel
      </FButton>
      <span v-if="running && total > 0" class="progress" data-test="tower-progress">
        {{ done }} / {{ total }}
      </span>
      <span v-if="ui.devMode && elapsedMs !== null" class="progress" data-test="tower-elapsed"
        >{{ elapsedMs }} ms</span
      >
    </div>

    <p class="caveat">
      A tower plants a 7 x 7 grid of 3 x 3 cells around itself, {{ TOWER_CELLS }} cells in all. A
      cell plants only when all 9 of its tiles are the fruit's natural soil and no cliff is in the
      way. Each cell gives 50 fruit every {{ GROWTH_MINUTES }} minutes. Listed towers never share
      ground, so their fruit adds up. Click a row to see its cells on the preview. The copy icon
      <span aria-hidden="true">⧉</span> copies a <code>[gps=...]</code> tag for Factorio chat.
    </p>

    <p v-if="error" class="error" role="alert" data-test="tower-error">{{ error }}</p>
    <p v-if="stale && !running" class="caveat" role="status" data-test="tower-stale">
      The map changed, so the list was cleared. Search again for this map.
    </p>

    <template v-if="result">
      <p class="summary" data-test="tower-summary">
        {{ spots.length }} spots, {{ formatNumber(totalFruit) }} fruit every
        {{ GROWTH_MINUTES }} minutes if you build them all.
      </p>
      <table v-if="spots.length" class="tower-table">
        <thead>
          <tr>
            <th>#</th>
            <th>Position</th>
            <th title="Cells that plant, of 48">Cells</th>
            <th>Fruit / {{ GROWTH_MINUTES }} min</th>
            <th>From spawn</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(s, i) in spots"
            :key="spotKey(s)"
            data-test="tower-row"
            :class="{ selected: spotKey(s) === selected }"
            @click="choose(s)"
          >
            <td>{{ i + 1 }}</td>
            <td>
              <!-- A button, so a keyboard can choose a row too. `.stop`, as the
                   row's own click already chooses it. -->
              <button
                type="button"
                class="tower-pick"
                data-test="tower-pick"
                :aria-pressed="spotKey(s) === selected"
                :aria-label="`Show the tower at ${s.x}, ${s.y} on the preview`"
                @click.stop="choose(s)"
              >
                {{ s.x }}, {{ s.y }}
              </button>
              <!-- `.stop`: the row's own click jumps the preview. -->
              <button
                type="button"
                class="gps-copy"
                data-test="tower-gps"
                :data-state="gpsState(s)"
                :title="`Copy ${gpsTag(s)} - paste into Factorio chat for a clickable ping`"
                :aria-label="`Copy map position ${gpsTag(s)}`"
                @click.stop="copyGps(s)"
              >
                {{ GPS_GLYPH[gpsState(s)] }}
              </button>
            </td>
            <td>{{ s.cells }}</td>
            <td>{{ formatNumber(s.fruitPer5Min) }}</td>
            <td>{{ formatNumber(Math.round(s.distance)) }}</td>
          </tr>
        </tbody>
      </table>
      <p v-else class="dim" data-test="tower-none">No {{ fruit }} soil within this radius.</p>
    </template>
    <p v-else-if="!running" class="dim">No spots yet - run a search.</p>

    <span class="gps-live" role="status" aria-live="polite" data-test="tower-gps-status">
      {{ gpsLiveText }}
    </span>
  </div>
</template>

<style scoped>
.tower-finder {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.title {
  margin: 0;
  font-size: 1em;
}

.tower-toolbar {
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

.caveat,
.summary {
  margin: 0;
  font-size: 0.9em;
}

.caveat {
  opacity: 0.75;
}

.error {
  color: var(--f-red);
}

.dim {
  color: var(--f-text-dim);
}

.tower-table {
  width: 100%;
  border-collapse: collapse;
}

.tower-table th,
.tower-table td {
  padding: 4px 8px;
  text-align: left;
}

.tower-table tbody tr {
  cursor: pointer;
}

.tower-table tbody tr:hover,
.tower-table tbody tr.selected {
  background: var(--f-panel-raised);
}

.tower-pick {
  background: none;
  border: none;
  padding: 0;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.tower-pick:focus-visible {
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
