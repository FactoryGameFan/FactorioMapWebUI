import { onBeforeUnmount } from "vue";
import type {
  ElevationRenderRequest,
  ElevationRenderResult,
} from "../noise/preview/elevationRenderRequest";
import { planForPool, type ImageBox, type TileBox } from "../noise/preview/tiling";
import { loadEngineModule } from "../noise/wasm/load";
import {
  createRenderPool,
  RenderCancelledError,
  type RenderPool,
  type TilePaint,
} from "./renderPool";

/** The minimal Worker surface the renderer uses, so tests can inject a fake. */
export interface WorkerLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
  onmessage: ((e: MessageEvent) => void) | null;
  onerror: ((e: unknown) => void) | null;
}

export interface ElevationRenderer {
  /**
   * Render tiled across the pool, calling `onTile` per finished tile so the
   * caller can paint progressively. Resolves true when every tile landed, false
   * when a newer render superseded this one.
   */
  render(req: Omit<ElevationRenderRequest, "id">, onTile: (t: TilePaint) => void): Promise<boolean>;
  /**
   * Give up the render in flight, if any: its promise resolves false, none of
   * its later tiles are painted, and its busy workers are replaced so the next
   * render does not wait for them.
   */
  cancel(): void;
  dispose(): void;
}

/**
 * How the preview is cut into worker tiles: `planForPool`, one tile per worker
 * (at least four tiles), all about the same size and cut on chunk boundaries.
 *
 * It was a fixed 256-pixel grid, 16 tiles at the 1024-pixel preview, and
 * before that 128 pixels (64 tiles). Every tile of the preview costs about the
 * same, so the grid only fit pools whose size divides 16. On a 16-thread
 * machine the pool is 15 workers, and the 16th tile ran alone at the end while
 * 14 workers sat idle: Vulcanus took 10.3 s where the same work cut one tile
 * per worker took 8.1 s (headless Chrome, no DevTools, medians). At 7 workers,
 * 16 tiles is three waves, and one tile per worker took Vulcanus from 9.6 s to
 * 7.4 s. The measurements are in `docs/rust-wasm-port.md`, "The tile plan
 * follows the pool". `test/tiledEqualityAppGeometry.spec.ts` and its Vulcanus
 * twin render the plans this produces on all five planets.
 */
export function defaultPlan(size: number): (full: ImageBox) => readonly TileBox[] {
  return (full) => planForPool(full, size);
}

/**
 * One worker per core, less one so the main thread stays free to blit tiles and
 * keep the UI responsive. Falls back to 4 cores when the browser will not say.
 *
 * `cores` is a required parameter rather than a defaulted one: passing
 * `undefined` to a defaulted parameter silently re-applies the default, which
 * would make the fallback untestable.
 */
export function defaultPoolSize(cores: number | undefined): number {
  return Math.max(1, (cores ?? 4) - 1);
}

function createRenderWorker(): WorkerLike {
  // A real Worker's onerror is ((ev: ErrorEvent) => any) | null, narrower than
  // WorkerLike's ((e: unknown) => void) | null (kept broad so tests can invoke
  // it with any value) - the real Worker structurally provides everything
  // WorkerLike needs, so assert the narrowing here rather than loosen the type.
  const worker = new Worker(
    new URL("../noise/preview/elevationRender.worker.ts", import.meta.url),
    { type: "module" },
  ) as unknown as WorkerLike;

  // Hand the worker the compiled Rust engine as soon as it is available (#223).
  // `loadEngineModule` memoises, so N workers cost ONE compile - a
  // `WebAssembly.Module` is structured-cloneable, which is the whole reason the
  // main thread compiles and the workers only instantiate.
  //
  // **This lives in the real worker factory rather than in `createWorkerHost`,
  // and that is deliberate.** The host is constructed with a fake factory by
  // every test that exercises it, and fetching from there made those tests
  // print a page of `ECONNREFUSED` while still passing - the module URL under
  // vitest points at a dev server that is not running. Loading beside the real
  // `new Worker` means only the real browser path ever reaches the network.
  //
  // **A render dispatched before the engine arrives is QUEUED by the worker**
  // (#227), so the handshake has to settle one way or the other: a failed
  // fetch or compile is REPORTED to the worker rather than swallowed. This
  // used to swallow it, on the grounds that the TypeScript path rendered the
  // same pixels more slowly - and once #227 removed that path the swallow
  // became a hang, with every tile waiting on an engine message that would
  // never come. With the failure posted, the worker fails each queued and
  // later request with the reason, which the host rejects by id.
  void loadEngineModule().then(
    (module) => {
      worker.postMessage({ kind: "engine", module });
    },
    (err: unknown) => {
      worker.postMessage({
        kind: "engine",
        error: err instanceof Error ? err.message : String(err),
      });
    },
  );
  return worker;
}

/**
 * A pool of `size` workers - one per slot, created lazily on first use and
 * reused for the host's lifetime - dispatched by request id. Owns the worker
 * lifecycle and id-keyed reply routing only; no tiling or supersede semantics,
 * so a second consumer that isn't a tiled renderer can share it.
 */
export interface WorkerHost {
  execute(req: ElevationRenderRequest, slot: number): Promise<ElevationRenderResult>;
  readonly size: number;
  /**
   * Terminate every worker that is still computing, and reject what it held
   * with `RenderCancelledError`. A worker cannot be interrupted, and with one
   * tile per worker a High tile runs for about as long as the whole High
   * render. The next `execute` for the slot makes a new worker. Idle workers
   * are kept.
   */
  cancelBusy(): void;
  dispose(): void;
}

/**
 * Own a pool of `size` workers - one per pool slot, created lazily on first use
 * and reused for the host's lifetime. Lifecycle-free; callers own dispose().
 */
export function createWorkerHost(
  createWorker: () => WorkerLike = createRenderWorker,
  size: number = defaultPoolSize(
    typeof navigator === "undefined" ? undefined : navigator.hardwareConcurrency,
  ),
): WorkerHost {
  const workers: (WorkerLike | null)[] = Array.from({ length: size }, () => null);

  // Keyed by request id, NOT by slot. A slot can legitimately hold two in-flight
  // tiles at once: when a new render supersedes an older one, the older tile is
  // still awaiting its worker while the newer tile is dispatched into the same
  // slot. A one-entry-per-slot map would overwrite the older tile's resolver,
  // stranding its promise forever so the superseded render never settles and the
  // panel sticks on "Rendering..." - a real hang, found in review. A worker
  // handles its messages in order, so both entries resolve in turn.
  const pending = new Map<
    number,
    { slot: number; resolve: (r: ElevationRenderResult) => void; reject: (e: unknown) => void }
  >();

  // Collect first, then settle: rejecting inside the loop would mutate `pending`
  // while iterating it.
  function rejectSlot(slot: number, reason: Error) {
    const doomed: { id: number; reject: (e: unknown) => void }[] = [];
    for (const [id, entry] of pending) {
      if (entry.slot === slot) doomed.push({ id, reject: entry.reject });
    }
    for (const { id, reject } of doomed) {
      pending.delete(id);
      reject(reason);
    }
  }

  /**
   * The cause out of a worker `error` event.
   *
   * This used to take no argument at all and substitute the constant below, so
   * a worker that died of a bad import, a syntax error or an out-of-memory
   * reported the same six words as one that died of anything else. `ErrorEvent`
   * carries `message`; a worker whose script failed to LOAD reports an empty
   * one, and a test's fake carries whatever it likes - both fall back to the
   * bare constant rather than to an empty string, which would read as no error
   * at all.
   */
  function workerErrorMessage(e: unknown): string {
    const raw =
      typeof e === "object" && e !== null && "message" in e
        ? String((e as { message: unknown }).message)
        : "";
    return raw === "" ? "Elevation render worker error" : `Elevation render worker error: ${raw}`;
  }

  function dropWorker(slot: number) {
    const w = workers[slot];
    workers[slot] = null;
    if (w) w.terminate();
  }

  function ensureWorker(slot: number): WorkerLike {
    const existing = workers[slot];
    if (existing) return existing;
    const w = createWorker();
    w.onmessage = (e: MessageEvent) => {
      const data = e.data as ElevationRenderResult | { id: number; error: string };
      const entry = pending.get(data.id);
      // An id with no pending entry is a reply to an already-settled request.
      if (!entry) return;
      pending.delete(data.id);
      // The worker cannot render at all - it has no engine and, since #227,
      // nothing to fall back to. Rejecting the one request rather than
      // dropping the worker: the failure is the MODULE, so a replacement
      // worker would fail the same way, and `onerror`'s dropWorker path exists
      // for the different case of a crashed worker.
      if ("error" in data) {
        entry.reject(new Error(data.error));
        return;
      }
      entry.resolve(data);
    };
    // A worker crash would otherwise leave its tiles' promises pending forever.
    // Every tile this slot holds fails, not just the newest.
    w.onerror = (e: unknown) => {
      dropWorker(slot);
      rejectSlot(slot, new Error(workerErrorMessage(e)));
    };
    workers[slot] = w;
    return w;
  }

  return {
    size,
    execute: (req, slot) =>
      new Promise<ElevationRenderResult>((resolve, reject) => {
        pending.set(req.id, { slot, resolve, reject });
        try {
          ensureWorker(slot).postMessage(req);
        } catch (e) {
          // Nothing will answer it, and a leftover entry reads as a busy worker.
          pending.delete(req.id);
          throw e;
        }
      }),
    cancelBusy() {
      for (const slot of new Set(Array.from(pending.values(), (entry) => entry.slot))) {
        dropWorker(slot);
        rejectSlot(slot, new RenderCancelledError());
      }
    },
    dispose() {
      for (let slot = 0; slot < size; slot++) {
        dropWorker(slot);
        rejectSlot(slot, new Error("Elevation renderer disposed"));
      }
    },
  };
}

/**
 * Own a pool of `size` workers and drive them through a RenderPool - the
 * tiling queue and supersede-on-new-render semantics layered on top of a
 * WorkerHost. Lifecycle-free; callers own dispose().
 */
export function createElevationRenderer(
  createWorker: () => WorkerLike = createRenderWorker,
  size: number = defaultPoolSize(
    typeof navigator === "undefined" ? undefined : navigator.hardwareConcurrency,
  ),
  plan: (full: ImageBox) => readonly TileBox[] = defaultPlan(size),
): ElevationRenderer {
  const host = createWorkerHost(createWorker, size);
  const pool: RenderPool = createRenderPool({
    size,
    plan,
    execute: (req, slot) => host.execute(req, slot),
  });

  return {
    render: (req, onTile) => pool.render(req, onTile),
    cancel() {
      pool.cancel();
      host.cancelBusy();
    },
    dispose() {
      pool.dispose();
      host.dispose();
    },
  };
}

/** Vue composable: a renderer auto-disposed when the calling component unmounts. */
export function useElevationPreview(
  createWorker: () => WorkerLike = createRenderWorker,
): ElevationRenderer {
  const renderer = createElevationRenderer(createWorker);
  onBeforeUnmount(() => renderer.dispose());
  return renderer;
}
