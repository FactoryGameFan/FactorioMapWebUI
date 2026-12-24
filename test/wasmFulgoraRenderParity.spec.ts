import { readFileSync } from "node:fs";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { afterAll, describe, expect, it } from "vite-plus/test";

import { withDiffArtifacts } from "./diffArtifacts";
import { decodePng, type DecodedImage } from "./oracle/decodePng";
import realSurface from "./fixtures/oracle-fulgora-real-surface-radius10.seed123456.json";
import {
  consultedCount,
  expectFrozen,
  expectRecordedRows,
  flushRecording,
  foldPixels,
  frozenCount,
  RECORDING,
} from "./tier3Frozen";
import { planTiles, stitchTiles, type ImageBox } from "../src/noise/preview/tiling";
import { compileEngine, instantiateEngine, renderThroughWasm } from "../src/noise/wasm/engine";
import {
  ABI_VERSION,
  ACCURACY,
  ACCURACY_OFFSET,
  COMMON_BYTES,
  encodeRenderRequest,
  AQUILO_PARAMS_BYTES,
  FULGORA_PARAMS_BYTES,
  GLEBA_PARAMS_BYTES,
  MAGIC,
  REQUEST_BYTES,
  NAUVIS_PARAMS_BYTES,
  PLANET,
  STATUS,
  VULCANUS_PARAMS_BYTES,
  type WasmRenderRequest,
} from "../src/noise/wasm/request";
import { surfaceSeedForPlanet } from "../src/model/planetSurfaceSeed";

/**
 * **Tier 3 of the Rust port's gate: byte-identical RGBA.**
 *
 * Tier 1 grades each port against the game and tier 2 folds field checksums;
 * this compares the thing the app actually ships - the pixels - through the
 * real boundary: encode a request into linear memory, call `render_request`,
 * read the output buffer back.
 *
 * It is the first test that exercises the ABI at all, so it is also where an
 * offset error, a byte-order mistake or a row-stride bug surfaces. Those are
 * exactly the failures a checksum over field values cannot see.
 */
const wasmPath = join(import.meta.dirname, "..", "src", "noise", "wasm", "engine.wasm");

async function engine(): Promise<Awaited<ReturnType<typeof instantiateEngine>>> {
  return instantiateEngine(await compileEngine(readFileSync(wasmPath)));
}

const SEED0 = surfaceSeedForPlanet("fulgora", 123456);

/**
 * The tier-3 freeze section for this spec. See `tier3Frozen.ts`.
 *
 * Fulgora was the last planet whose render parity got its reference arm from
 * the TypeScript renderers. #375 froze every one of those comparisons while
 * both arms existed and agreed; #371 then deleted the arm, the way #227
 * deleted the Nauvis and Vulcanus ones. Every render here is graded against
 * the value captured then - see `tier3Frozen.ts` for why a comparison against
 * a deleted arm would otherwise pass while grading nothing.
 */
const SECTION = "fulgora:render";

/**
 * Rows this spec must record, as a literal - the same guard the other three
 * sections carry: adding a window or a case makes a record run DROP the
 * section until this is updated, rather than quietly writing a short table.
 *
 * 2 views x 4 windows (land mask, terrain) + 2 views x 6 windows (resources,
 * all - the four parameter windows plus the two scrap windows) + 3 slider
 * cases.
 */
const ROWS = 23;

expectRecordedRows(SECTION, ROWS);
afterAll(flushRecording);

/**
 * Assert one render against its frozen checksum.
 *
 * The label/name pair is the row key, so it has to be unique across the
 * section. Window labels are unique across `WINDOWS` and `SCRAP_WINDOWS`,
 * and the slider block prefixes its rows with `scrap` because it renders one
 * scrap window three ways.
 */
function freeze(label: string, name: string, wasm: ArrayLike<number>): void {
  expectFrozen(SECTION, label, name, foldPixels(wasm));
}

interface Window {
  readonly label: string;
  readonly width: number;
  readonly height: number;
  readonly originX: number;
  readonly originY: number;
  readonly tilesPerPixel: number;
  readonly islandsFrequency: number;
  readonly islandsSize: number;
}

/**
 * Windows chosen to move the parameters INDEPENDENTLY, so a bug that reads the
 * wrong offset cannot hide behind another field happening to be equal.
 *
 * A single square window at the origin with default sliders would leave width,
 * height, originX, originY, frequency and size all indistinguishable from each
 * other or from a default.
 */
const WINDOWS: readonly Window[] = [
  {
    label: "origin, 1 tile/px",
    width: 64,
    height: 64,
    originX: -32,
    originY: -32,
    tilesPerPixel: 1,
    islandsFrequency: 1,
    islandsSize: 1,
  },
  {
    label: "non-square, off-origin, 8 tiles/px",
    width: 48,
    height: 27,
    originX: -1536.5,
    originY: 704.25,
    tilesPerPixel: 8,
    islandsFrequency: 1,
    islandsSize: 1,
  },
  {
    label: "both sliders moved",
    width: 40,
    height: 40,
    originX: 613,
    originY: -428,
    tilesPerPixel: 4,
    islandsFrequency: 2,
    islandsSize: 3,
  },
  {
    // The origin here is not arbitrary. The first choice, (-100.5, 250.75), is
    // 693 ocean pixels and 0 land - a perfectly valid parity comparison that
    // exercises none of the land branch. The anti-vacuity test below found
    // that; this one is 73 land against 620 ocean.
    label: "fractional tiles per pixel",
    width: 33,
    height: 21,
    originX: -200.5,
    originY: -140.25,
    tilesPerPixel: 0.5,
    islandsFrequency: 0.5,
    islandsSize: 1,
  },
];

/**
 * Windows chosen for SCRAP, which the four above have almost none of.
 *
 * Measured 2026-08-31 at seed 123456, counting pixels where the `all`
 * composite differs from plain terrain: the four parameter-varying windows
 * carry 0, 1, 11 and 0. That is 12 pixels of overlay in 7,685, so a
 * byte-identity test over them alone is very nearly a terrain test with extra
 * steps.
 *
 * These two carry 149 and 134. They were found by sweeping origins on a
 * +/-3000 grid. Near spawn there is no scrap at all, because the starting mask
 * suppresses it, which is why the "origin" window reads 0 rather than being
 * unlucky.
 */
const SCRAP_WINDOWS: readonly Window[] = [
  {
    label: "scrap-dense, south-west",
    width: 64,
    height: 64,
    originX: -500,
    originY: 3000,
    tilesPerPixel: 1,
    islandsFrequency: 1,
    islandsSize: 1,
  },
  {
    label: "scrap-dense, west",
    width: 64,
    height: 64,
    originX: -2000,
    originY: 1000,
    tilesPerPixel: 1,
    islandsFrequency: 1,
    islandsSize: 1,
  },
];

describe("the WASM engine renders Fulgora's land mask and terrain to their frozen bytes", () => {
  it.each(["landmask", "terrain"] as const)(
    "renders %s to its frozen bytes on every window",
    async (view) => {
      const e = await engine();
      for (const w of WINDOWS) {
        const wasm = renderThroughWasm(e, { planet: "fulgora", view, seed0: SEED0, ...w });
        expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
        freeze(w.label, view, wasm);
      }
    },
    120000,
  );

  it("the terrain view really is a different picture from the land mask", async () => {
    // Anti-vacuity for the parametrised test above: if the two views rendered
    // the same pixels, running it twice would be running it once.
    const e = await engine();
    const w = WINDOWS[0] as Window;
    const mask = renderThroughWasm(e, {
      planet: "fulgora",
      view: "landmask",
      seed0: SEED0,
      ...w,
    }).slice();
    const terrain = renderThroughWasm(e, {
      planet: "fulgora",
      view: "terrain",
      seed0: SEED0,
      ...w,
    });
    expect(Array.from(terrain)).not.toEqual(Array.from(mask));

    // And the terrain view paints more than the three colours the mask has -
    // it is the eight-way land argmax that makes it worth having.
    const colors = new Set<string>();
    for (let i = 0; i < terrain.length; i += 4) {
      colors.add(`${String(terrain[i])},${String(terrain[i + 1])},${String(terrain[i + 2])}`);
    }
    expect(colors.size).toBeGreaterThan(3);
  }, 120000);

  it("the windows are not all the same picture, so agreeing on all four says something", async () => {
    // Anti-vacuity. Four windows that happened to render identically would make
    // the test above one assertion repeated.
    const e = await engine();
    const digests = WINDOWS.map((w) => {
      const px = renderThroughWasm(e, { planet: "fulgora", seed0: SEED0, ...w });
      let h = 0;
      for (const v of px) h = (h * 31 + v) | 0;
      return `${String(px.length)}:${String(h)}`;
    });
    expect(new Set(digests).size).toBe(WINDOWS.length);
  });

  it("every window contains land AND ocean, so a constant image cannot pass", async () => {
    // The stronger anti-vacuity: an all-ocean window would agree between the
    // ports while testing nothing about the elevation chain.
    const e = await engine();
    for (const w of WINDOWS) {
      const px = renderThroughWasm(e, { planet: "fulgora", seed0: SEED0, ...w });
      let land = 0;
      let ocean = 0;
      for (let i = 0; i < px.length; i += 4) {
        if (px[i] === 255 && px[i + 1] === 0 && px[i + 2] === 255) land++;
        else ocean++;
      }
      expect(land, `${w.label}: land pixels`).toBeGreaterThan(0);
      expect(ocean, `${w.label}: ocean pixels`).toBeGreaterThan(0);
    }
  });
});

describe("the request encoding is pinned on both sides", () => {
  it("agrees with the module about the header size and the ABI version", async () => {
    const e = await engine();
    expect(e.request_bytes()).toBe(REQUEST_BYTES);
    expect(e.abi_version()).toBe(ABI_VERSION);
  });

  /**
   * The committed round-trip fixture. Its bytes live in the repository rather
   * than being produced by the writer under test, so a change to either side of
   * the layout goes red instead of silently agreeing with itself.
   */
  it("writes exactly the committed bytes for a known request of each planet", async () => {
    const fixture = (await import("./fixtures/wasm-request.v3.json")).default;
    expect(fixture.magic).toBe(MAGIC);
    expect(fixture.abiVersion).toBe(ABI_VERSION);
    expect(fixture.commonBytes).toBe(COMMON_BYTES);

    // All FIVE planets (Aquilo and Gleba joined in #454; Nauvis in #226). A
    // block added without a version bump is exactly the change this fixture
    // exists to notice: the prefix declares its own length, so a wrong Nauvis
    // block would decode as a length error rather than as garbage - but only if
    // something writes it and compares.
    for (const planet of ["fulgora", "vulcanus", "nauvis", "aquilo", "gleba"] as const) {
      const arm = fixture[planet];
      const target = new Uint8Array(REQUEST_BYTES);
      const written = encodeRenderRequest(target, arm.request as WasmRenderRequest);
      expect(written, `${planet}: bytes written`).toBe(arm.totalBytes);
      expect(Array.from(target.slice(0, written)), `${planet}: bytes`).toEqual(arm.bytes);
    }
  });

  /**
   * A Fulgora request is 144 bytes and a Vulcanus one is 376, so the encoder
   * returns a LENGTH rather than the buffer's capacity.
   *
   * Asserted because v1 had one size and the two were interchangeable there;
   * a reader who remembers that would take `REQUEST_BYTES` for the length of
   * every request, which is now only true of the largest one.
   */
  it("returns each planet's own request length, not the buffer capacity", async () => {
    const fixture = (await import("./fixtures/wasm-request.v3.json")).default;
    expect(fixture.fulgora.totalBytes).toBe(COMMON_BYTES + FULGORA_PARAMS_BYTES);
    expect(fixture.vulcanus.totalBytes).toBe(COMMON_BYTES + VULCANUS_PARAMS_BYTES);
    expect(fixture.nauvis.totalBytes).toBe(COMMON_BYTES + NAUVIS_PARAMS_BYTES);
    // v3's prefix is 64 bytes (56 at v2), so every request below is 8
    // bytes longer than it was at v2.
    expect(COMMON_BYTES).toBe(64);
    // Aquilo's block is 128 bytes, so its request is 192 - smaller than
    // Vulcanus's, so `REQUEST_BYTES` stays Nauvis's 600.
    expect(fixture.aquilo.totalBytes).toBe(COMMON_BYTES + AQUILO_PARAMS_BYTES);
    expect(fixture.aquilo.totalBytes).toBe(192);
    // Gleba's block is eleven levers (three terrain, the gleba_stone control
    // the stone overlay reads, the plants' size, the cliff control's
    // frequency and size, then the enemy control's), 88 bytes, so its
    // request is 152.
    expect(fixture.gleba.totalBytes).toBe(COMMON_BYTES + GLEBA_PARAMS_BYTES);
    expect(fixture.gleba.totalBytes).toBe(152);
    // Nauvis is the LARGEST now, at 576 - the resource overlay's eighteen
    // per-resource levers took it past Vulcanus's 368, and #227's
    // starting-point block (a count plus eight `[x, y]` pairs) grew it again so
    // a moved spawn no longer falls back to the TypeScript renderer. It has
    // been 120, 152, 200, 216, 288 and 432 as each overlay grew that block, and
    // 8 bytes more (568 -> 576) when the starting-area radius was appended,
    // 584 with v3's 8-byte longer prefix, and 600 with the map type's two
    // slots (#486).
    //
    // So `REQUEST_BYTES` is Nauvis's, not Vulcanus's, and this is the first
    // time it has moved since the v2 split. The three assertions below say
    // that in the form that cannot go stale: the capacity is whichever block
    // is biggest, and every planet fits inside it.
    expect(fixture.nauvis.totalBytes).toBe(600);
    expect(REQUEST_BYTES).toBe(fixture.nauvis.totalBytes);
    expect(REQUEST_BYTES).toBeGreaterThan(fixture.vulcanus.totalBytes);
    expect(REQUEST_BYTES).toBeGreaterThan(fixture.aquilo.totalBytes);
    // Fulgora's block moved for the first time since v1: 48 to 64 bytes, so
    // 104 to 120, when #363 appended the two scrap sliders, and 128 at v3. #400
    // appended the cliff control's two: 80 bytes, so 144.
    expect(fixture.fulgora.totalBytes).toBe(144);
    expect(REQUEST_BYTES).toBeGreaterThan(fixture.fulgora.totalBytes);
  });

  it("refuses a planet the engine has no block for, rather than encoding it as Fulgora", () => {
    const fulgoraReq = {
      planet: "fulgora",
      seed0: 1,
      width: 1,
      height: 1,
      originX: 0,
      originY: 0,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    } as const;
    const buf = new Uint8Array(REQUEST_BYTES);
    // Control: the same request with a known planet encodes.
    expect(encodeRenderRequest(buf, fulgoraReq)).toBe(144);
    expect(() => encodeRenderRequest(buf, { ...fulgoraReq, planet: "venus" } as never)).toThrow(
      /unknown planet venus/,
    );
    // A missing planet is no longer read as Fulgora either.
    const { planet: _omitted, ...noPlanet } = fulgoraReq;
    expect(() => encodeRenderRequest(buf, noPlanet as never)).toThrow(/unknown planet undefined/);
  });

  it("refuses a planet that has a PLANET code but no params arm, rather than sending Fulgora's", () => {
    // The next planet will get its `PLANET` code before its params block. Add
    // a code by hand for this one test: the encoder must throw, not fall back
    // to Fulgora's 80-byte layout. Restored in `finally`.
    const codes = PLANET as Record<string, number>;
    codes.venus = 5;
    try {
      const buf = new Uint8Array(REQUEST_BYTES);
      const req = {
        planet: "venus",
        seed0: 1,
        width: 1,
        height: 1,
        originX: 0,
        originY: 0,
        tilesPerPixel: 1,
        islandsFrequency: 1,
        islandsSize: 1,
      };
      expect(() => encodeRenderRequest(buf, req as never)).toThrow(
        /no params layout for planet venus/,
      );
    } finally {
      delete codes.venus;
    }
    expect(Object.keys(PLANET)).toEqual(["fulgora", "vulcanus", "nauvis", "aquilo", "gleba"]);
  });

  it("refuses a target buffer too small to hold the request", () => {
    expect(() =>
      encodeRenderRequest(new Uint8Array(143), {
        planet: "fulgora",
        seed0: 1,
        width: 1,
        height: 1,
        originX: 0,
        originY: 0,
        tilesPerPixel: 1,
        islandsFrequency: 1,
        islandsSize: 1,
      }),
    ).toThrow(/fulgora request needs 144 bytes/);

    // A Vulcanus request does not fit in a buffer that a Fulgora one does, and
    // the message says which planet - the whole point of the per-planet length.
    expect(() =>
      encodeRenderRequest(new Uint8Array(128), {
        planet: "vulcanus",
        seed0: 1,
        width: 1,
        height: 1,
        originX: 0,
        originY: 0,
        tilesPerPixel: 1,
        volcanismFrequency: 1,
        volcanismSize: 1,
        temperatureBias: 0,
        tungstenOre: { frequency: 1, size: 1 },
        vulcanusCoal: { frequency: 1, size: 1 },
        calcite: { frequency: 1, size: 1 },
        sulfuricAcidGeyser: { frequency: 1, size: 1 },
      }),
    ).toThrow(/vulcanus request needs 376 bytes/);
  });

  /**
   * v3's accuracy word: High (0) when omitted, Fast (1) when asked, at
   * offset 56 with a zero padding word after it. The encoder refuses a name
   * it does not know, and the module refuses a code it does not know, each in
   * its own words.
   */
  it("writes the accuracy word, and both sides refuse an unknown one", async () => {
    const req = {
      planet: "fulgora",
      seed0: 1,
      width: 1,
      height: 1,
      originX: 0,
      originY: 0,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    } as const;
    const buf = new Uint8Array(REQUEST_BYTES).fill(0xab);
    const word = (at: number) => new DataView(buf.buffer).getUint32(at, true);
    encodeRenderRequest(buf, req);
    expect([word(ACCURACY_OFFSET), word(ACCURACY_OFFSET + 4)]).toEqual([ACCURACY.high, 0]);
    encodeRenderRequest(buf, { ...req, accuracy: "fast" });
    expect([word(ACCURACY_OFFSET), word(ACCURACY_OFFSET + 4)]).toEqual([ACCURACY.fast, 0]);
    expect(ACCURACY).toEqual({ high: 0, fast: 1 });
    expect(() => encodeRenderRequest(buf, { ...req, accuracy: "medium" } as never)).toThrow(
      /unknown accuracy medium/,
    );

    const e = await engine();
    const scratch = new Uint8Array(e.memory.buffer, e.scratch_ptr(), e.scratch_len());
    const n = encodeRenderRequest(scratch, req);
    new DataView(scratch.buffer, scratch.byteOffset).setUint32(ACCURACY_OFFSET, 2, true);
    expect(STATUS[e.render_request(n)]).toBe("accuracy is neither high nor fast");
  });

  it("reports a bad request by status rather than trapping", async () => {
    // Expected errors must not poison the instance: the same engine has to keep
    // working for every later request in that worker. This sends a deliberately
    // wrong magic, then renders normally through the SAME instance.
    const e = await engine();
    const scratch = new Uint8Array(e.memory.buffer, e.scratch_ptr(), e.scratch_len());
    scratch.fill(0, 0, REQUEST_BYTES);
    expect(e.render_request(REQUEST_BYTES)).toBe(2); // bad magic

    const w = WINDOWS[0] as Window;
    const recovered = renderThroughWasm(e, { planet: "fulgora", seed0: SEED0, ...w });
    expect(recovered.length).toBe(w.width * w.height * 4);
  });

  it("refuses a window larger than the render buffer, by status", async () => {
    const e = await engine();
    const side = 1024;
    expect(() =>
      renderThroughWasm(e, {
        planet: "fulgora",
        seed0: SEED0,
        width: side + 1,
        height: side,
        originX: 0,
        originY: 0,
        tilesPerPixel: 1,
        islandsFrequency: 1,
        islandsSize: 1,
      }),
    ).toThrow(/output too large/);
  });
});

/**
 * **Tier 3 against a REAL Fulgora surface** (Eric's ruling on 2026-11-26, the
 * one Gleba follows: match what the map will actually look like).
 *
 * The reference is `oracle-fulgora-real-surface-radius10.seed123456.json`:
 * `get_tile` at every tile of -128..127 on a generated Fulgora surface at map
 * seed 123456, terrain-only, its chunks made by one radius request of 10
 * chunks (`FMW_PLANET=fulgora FMW_MARGIN_CHUNKS=6
 * scripts/probes/gleba-real-surface/capture.ts`), each tile drawn in the
 * `map_color` the game reported for it. Radius 7 and 18 give the same window;
 * radius 6, whose edge is two chunks from the window, differs at 5 tiles, and
 * the Rust tests show why (`fulgora_corrected_tiles_near_the_edge_of_a_request`).
 *
 * A real surface runs tile correction after the tile argmax and the preview
 * PNG does not. At one tile per pixel on a whole-tile origin the engine runs
 * it (`FulgoraStack::corrected_tiles`) over the window's chunks plus one, in
 * columns order, as Gleba does. By tile name the Rust tests grade the same
 * window exactly as well (`crates/fmw-noise/src/fixtures/fulgora_real_surface.rs`).
 */
describe("the WASM engine against the real Fulgora surface", () => {
  const SIDE = realSurface.window.width;
  const WINDOW = {
    planet: "fulgora",
    view: "terrain",
    seed0: SEED0,
    width: SIDE,
    height: SIDE,
    originX: realSurface.window.x0,
    originY: realSurface.window.y0,
    tilesPerPixel: 1,
    islandsFrequency: 1,
    islandsSize: 1,
  } as const satisfies WasmRenderRequest;

  const key = (r: number, g: number, b: number): number => (r << 16) | (g << 8) | b;
  const oursKey = (px: ArrayLike<number>, i: number): number =>
    key(px[i * 4] as number, px[i * 4 + 1] as number, px[i * 4 + 2] as number);
  const imageKey = (img: DecodedImage, i: number): number =>
    key(img.rgb[i * 3] as number, img.rgb[i * 3 + 1] as number, img.rgb[i * 3 + 2] as number);

  type Surface = typeof realSurface;
  function surfaceImage(s: Surface): DecodedImage {
    const rgb = new Uint8Array(SIDE * SIDE * 3);
    let i = 0;
    for (const row of s.rows) {
      for (const c of row.split("")) {
        const name = s.names[s.alphabet.indexOf(c)] as keyof Surface["tiles"];
        rgb.set(s.tiles[name].mapColor, i * 3);
        i++;
      }
    }
    expect(i).toBe(SIDE * SIDE);
    return { width: SIDE, height: SIDE, rgb };
  }
  const realImage = surfaceImage(realSurface);

  function differing(img: DecodedImage, ours: ArrayLike<number>): number {
    let n = 0;
    for (let i = 0; i < img.width * img.height; i++) if (imageKey(img, i) !== oursKey(ours, i)) n++;
    return n;
  }

  let cached: Uint8ClampedArray | undefined;
  async function windowRender(): Promise<Uint8ClampedArray> {
    cached ??= renderThroughWasm(await engine(), WINDOW).slice();
    return cached;
  }

  it("is the derived seed's surface, terrain-only, with all twelve tiles in the window", () => {
    expect(realSurface.surfaceSeed).toBe(SEED0);
    expect(realSurface.buildLine).toContain("Version: 2.1.23 ");
    expect(realSurface.chunkOrder).toBe("radius");
    expect(realSurface.marginChunks).toBe(6);
    expect(Object.keys(realSurface.counts)).toHaveLength(12);
  });

  /**
   * **0 of 65,536 pixels.** Exact, not a bound. Before tile correction it was
   * 1,003, which is how far the preview PNG is from this surface.
   */
  const DIFFERING_PX = 0;

  it("matches the real surface at every pixel", async () => {
    const ours = await windowRender();
    const n = differing(realImage, ours);
    withDiffArtifacts(
      {
        spec: "wasmFulgoraRenderParity",
        case: "fulgora-terrain-vs-real-surface",
        game: realImage,
        ours: { width: SIDE, height: SIDE, rgba: ours },
      },
      () => {
        expect(n).toBe(DIFFERING_PX);
      },
    );
  }, 300000);

  /**
   * The control that the correction is in the render: the preview PNG, which
   * shows the raw argmax, differs from our render in this window at exactly
   * the 1,003 pixels where it differs from the real surface.
   */
  it("differs from the preview PNG exactly where the real surface does", async () => {
    const png = decodePng(
      new Uint8Array(
        readFileSync(
          join(import.meta.dirname, "fixtures", "oracle-preview-fulgora-terrain.seed123456.png"),
        ),
      ),
      (b) => new Uint8Array(inflateSync(b)),
    );
    const off = (png.width - SIDE) / 2;
    const rgb = new Uint8Array(SIDE * SIDE * 3);
    for (let y = 0; y < SIDE; y++) {
      rgb.set(
        png.rgb.subarray(
          ((y + off) * png.width + off) * 3,
          ((y + off) * png.width + off + SIDE) * 3,
        ),
        y * SIDE * 3,
      );
    }
    const cut: DecodedImage = { width: SIDE, height: SIDE, rgb };
    const ours = await windowRender();
    let onlyOne = 0;
    for (let i = 0; i < SIDE * SIDE; i++) {
      const p = imageKey(cut, i);
      if ((p !== oursKey(ours, i)) !== (p !== imageKey(realImage, i))) onlyOne++;
    }
    expect(differing(cut, ours)).toBe(1003);
    expect(onlyOne, "pixels where the PNG differs from one of the two only").toBe(0);
  }, 300000);

  /**
   * Correction reads neighbouring chunks, so each worker tile corrects its own
   * margin. Cut into 100-pixel tiles (not chunk aligned), the render must still
   * stitch back to the whole render byte for byte.
   */
  it("a tiled render stitches to the whole render", async () => {
    const e = await engine();
    const FULL: ImageBox = {
      originX: WINDOW.originX,
      originY: WINDOW.originY,
      width: SIDE,
      height: SIDE,
      tilesPerPixel: 1,
    };
    const whole = (await windowRender()).slice();
    const tiles = planTiles(FULL, 100).map((t) => ({
      ...t,
      data: renderThroughWasm(e, {
        ...WINDOW,
        originX: t.originX,
        originY: t.originY,
        width: t.width,
        height: t.height,
      }).slice(),
    }));
    expect(stitchTiles(FULL, tiles)).toEqual(whole);
  }, 300000);
});

/**
 * **Tier 3 against the GAME, not against the other port.**
 *
 * The block above proves the two renderers agree pixel for pixel. This asks a
 * different and stronger question: does the WASM render agree with the image
 * Factorio itself produced, from
 * `factorio --generate-map-preview --map-gen-seed 123456`?
 *
 * ## The seed trap, which looks exactly like a broken port
 *
 * That PNG comes from a **MAP** seed. Every `oracle-*.json` fixture in this
 * repository comes from `sampleExpression`, which forces the **SURFACE** seed.
 * The same number means two different worlds depending on which you compare
 * against. For Fulgora at map seed 123456 the surface seed is 2,967,702,466 -
 * and comparing a correct field against the PNG with the raw seed scored 0.5%
 * overlap where the derived seed scored 99.9%. Nothing about the 0.5% run
 * announced itself as a seed problem.
 */
describe("the game's own preview PNG, for reference only", () => {
  it("differs from the game's PNG by the tile-correction footprint", async () => {
    const png = readFileSync(
      join(import.meta.dirname, "fixtures", "oracle-preview-fulgora-terrain.seed123456.png"),
    );
    const game = decodePng(new Uint8Array(png), (b) => new Uint8Array(inflateSync(b)));
    const SIZE = 1024;
    expect([game.width, game.height]).toEqual([SIZE, SIZE]);

    const e = await engine();
    const wasm = renderThroughWasm(e, {
      planet: "fulgora",
      view: "terrain",
      // The SURFACE seed. See the block comment - this is the trap.
      seed0: SEED0,
      width: SIZE,
      height: SIZE,
      originX: -SIZE / 2,
      originY: -SIZE / 2,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    });

    // The rock colour. 1,980 pixels of the reference captured before the
    // terrain-only mod were this colour and the mod removed every one; no
    // terrain tile in this window has it. So a reference re-captured without
    // the mod is recognisable before the differing count reports it as a
    // render regression.
    const ENTITY_RGB = [129, 105, 78] as const;
    let entityPx = 0;
    let differing = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      const g = i * 3;
      const o = i * 4;
      if (
        game.rgb[g] === ENTITY_RGB[0] &&
        game.rgb[g + 1] === ENTITY_RGB[1] &&
        game.rgb[g + 2] === ENTITY_RGB[2]
      ) {
        entityPx++;
      }
      if (
        game.rgb[g] !== wasm[o] ||
        game.rgb[g + 1] !== wasm[o + 1] ||
        game.rgb[g + 2] !== wasm[o + 2]
      ) {
        differing++;
      }
    }

    // An EXACT count, not a bound. If it moves, the render or the reference
    // changed.
    //
    // The history of this number is the point, so it is kept:
    //
    //   34,976  before #273
    //   34,977  after  #273 - typing Fulgora's f32 constants took 13 named
    //           fields to bit-exact and moved the IMAGE by one pixel, in the
    //           wrong direction. Still the right change; the image is dominated
    //           by the `mix_*` chain, which #273 could not reach.
    //   34,788  after  #279 - narrowing `starting_spot_at_angle` per operation.
    //           **-189 pixels, and this is the change that reaches the
    //           picture**, because both starting cones feed that same `mix_*`
    //           chain. The comment above this line predicted 34,788 before the
    //           work was done, and the measurement landed on it exactly.
    //       22  after the 2026-09-14 re-capture - NOT a port change. The
    //           reference was re-captured with the terrain-only mod in
    //           `test/oracle/previewCompare.ts`, which removed Fulgora's ruins,
    //           fulgurite and big rocks. That changed 34,766 pixels, and every
    //           one went from disagreeing to agreeing: 34,766 of the 34,788 were
    //           entities drawn over terrain the port already had right.
    //       20  on 2026-10-18 (#451): the terrain sweep now evaluates each tile
    //           through the game's CHUNK-GRID noise path for every octave field
    //           on the raw coordinates (rock, dunes, scrap, the ruins fields
    //           and the shared wobble); the warped ones stay points, as in the
    //           game. frankh/factorio-mapgen's grid path predicted exactly 2.
    //        0  on 2026-11-25: ONE twelve-way tile argmax over the four ocean and
    //           eight land scores, as the game's `generateBasicTiles` runs it.
    //           The port had an ocean-first gate (a positive ocean score won
    //           outright), which painted shallow ocean over the 20 pixels where
    //           rock scores higher. All 20 were that pair, `[74,42,43]` against
    //           `[131,85,66]`; `land_probabilities` also rounds every step to f32
    //           now, as the game compares f32 registers.
    //   22,288  on 2026-11-26: the render now runs tile correction at 1 tile
    //           per pixel and matches a REAL surface (the block above), which
    //           the PNG is not: the PNG shows the raw argmax. So this is no
    //           longer the target and nothing may be tuned to it. 22,288 is the
    //           correction's footprint by map colour over the whole 1024 x 1024;
    //           in the centre 256 x 256 it is exactly the 1,003 pixels where the
    //           real surface differs from the PNG. The raw argmax still matches
    //           the PNG at every pixel (0, the entry above).
    //
    // So the lesson #273 recorded still stands - bit-exactness on named fields
    // is not the same thing as a better image - but it is not a rule that this
    // class of fix never helps. It depends on whether the field is upstream of
    // what the image is made of. The last entry adds a second lesson: -189 was
    // measured on a count that was 99.9% entity pixels, not terrain.
    //
    // Wrapped so a failure writes diff artifacts. Unwrapped, the entire report
    // for an exact image assertion is `expected 21 to be 20`.
    withDiffArtifacts(
      {
        spec: "wasmFulgoraRenderParity",
        case: "fulgora-terrain-vs-game",
        game,
        ours: { width: SIZE, height: SIZE, rgba: wasm },
      },
      () => {
        expect(entityPx, "entities in the reference - was it captured without the mod?").toBe(0);
        expect(differing).toBe(22288);
      },
    );
  }, 300000);

  it("the surface seed is what makes that comparison work at all", async () => {
    // The anti-vacuity for the seed trap, and it is worth the render: with the
    // MAP seed the same comparison collapses, so a future change that quietly
    // used the wrong one would be caught here rather than looking like a
    // regression in the expressions.
    const png = readFileSync(
      join(import.meta.dirname, "fixtures", "oracle-preview-fulgora-terrain.seed123456.png"),
    );
    const game = decodePng(new Uint8Array(png), (b) => new Uint8Array(inflateSync(b)));
    const SIZE = 256;
    const e = await engine();
    const withMapSeed = renderThroughWasm(e, {
      planet: "fulgora",
      view: "terrain",
      seed0: 123456,
      width: SIZE,
      height: SIZE,
      originX: -512,
      originY: -512,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    });
    let differing = 0;
    for (let py = 0; py < SIZE; py++) {
      for (let px = 0; px < SIZE; px++) {
        const g = (py * 1024 + px) * 3;
        const o = (py * SIZE + px) * 4;
        if (
          game.rgb[g] !== withMapSeed[o] ||
          game.rgb[g + 1] !== withMapSeed[o + 1] ||
          game.rgb[g + 2] !== withMapSeed[o + 2]
        ) {
          differing++;
        }
      }
    }
    // Nowhere near the 0.002% the surface seed reaches.
    expect(differing / (SIZE * SIZE)).toBeGreaterThan(0.4);
  }, 300000);
});

/**
 * The scrap half of #224's tier-3 gate.
 *
 * **A SUPERSET assertion, and against the FOOTPRINT rather than a rendered
 * overlay** - both deliberate, and both inherited from
 * `test/previewAgreement.spec.ts`, which asked the same question of the
 * TypeScript before #360 deleted it.
 *
 * Superset, never equality, because `ResourceEntityPrototype::map_grid` defaults
 * to true: the game draws solid ore as a 2x2-block checkerboard and shows about
 * 0.5 pixels per entity. Requiring equality would bake that 2x under-placement
 * into the renderer.
 *
 * Footprint, not the rolled overlay, because a roll paints only where a random
 * draw succeeds - about 40% of the positions where the probability is nonzero.
 * Diffing rolled pixels against the game's drawn pixels measures the salt, not
 * the model. Whether the model rolls at the right RATE is a separate question
 * with its own gate.
 */
describe("the WASM engine's scrap footprint contains the game's scrap", () => {
  it("covers every pixel the game drew scrap on", async () => {
    const SIZE = 1024;
    const load = (name: string) =>
      decodePng(
        new Uint8Array(readFileSync(join(import.meta.dirname, "fixtures", name))),
        (b) => new Uint8Array(inflateSync(b)),
      );
    const off = load("oracle-preview-fulgora-terrain.seed123456.png");
    const on = load("oracle-preview-fulgora-scrap.seed123456.png");

    const e = await engine();
    const footprint = renderThroughWasm(e, {
      planet: "fulgora",
      view: "scrapFootprint",
      seed0: SEED0,
      width: SIZE,
      height: SIZE,
      originX: -SIZE / 2,
      originY: -SIZE / 2,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    });

    let gameScrap = 0;
    let outside = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      const g = i * 3;
      // A pixel the scrap render changed is a pixel the game drew scrap on.
      if (
        off.rgb[g] === on.rgb[g] &&
        off.rgb[g + 1] === on.rgb[g + 1] &&
        off.rgb[g + 2] === on.rgb[g + 2]
      ) {
        continue;
      }
      gameScrap++;
      if (footprint[i * 4] === 0) outside++;
    }

    // `gameScrap` is a property of the PNG pair alone - it counts pixels the
    // game's own two renders differ on - so no change to this port can move it.
    // It is 1855 and must stay 1855; if it ever moves, a fixture changed.
    //
    // **It was 1825 until the 2026-09-14 re-capture** removed Fulgora's entities
    // from both PNGs. The pair now differs on 30 more pixels, and every one of
    // the 1855 is exactly `SCRAP_MAP_COLOR` - where before only 1098 of 1825
    // were. The footprint still contains all of them.
    //
    // **`outside` went 1 -> 0 with #279.** Narrowing `starting_spot_at_angle`
    // moved the starting cones onto the game's own values, and the single game
    // scrap pixel that used to fall outside the model's footprint is now inside
    // it. The footprint is a superset of the game's scrap with nothing left
    // over - which is the strongest form this assertion can take, so it is
    // pinned at 0 rather than at "at most 1".
    expect(gameScrap).toBe(1855);
    expect(outside).toBe(0);
  }, 300000);

  it("the footprint is neither empty nor everything, so the superset is not free", async () => {
    // Anti-vacuity. A view that painted every pixel would contain the game's
    // scrap trivially, and one that painted none would fail loudly - it is the
    // middle that makes the assertion mean something.
    const SIZE = 512;
    const e = await engine();
    const footprint = renderThroughWasm(e, {
      planet: "fulgora",
      view: "scrapFootprint",
      seed0: SEED0,
      width: SIZE,
      height: SIZE,
      originX: -SIZE / 2,
      originY: -SIZE / 2,
      tilesPerPixel: 1,
      islandsFrequency: 1,
      islandsSize: 1,
    });
    let painted = 0;
    for (let i = 0; i < SIZE * SIZE; i++) if (footprint[i * 4] !== 0) painted++;
    const share = painted / (SIZE * SIZE);
    expect(share).toBeGreaterThan(0.01);
    expect(share).toBeLessThan(0.5);
  }, 300000);
});

/**
 * **The composite, which is what an ordinary user actually sees.**
 *
 * `ElevationPreviewPanel.vue`'s `effectiveView` returns `"all"` for every
 * non-dev-mode Fulgora request, so until #363 the DEFAULT Fulgora render was
 * the one view still served by TypeScript, while the two dev-mode views went
 * to the engine. This block is what lets the gate widen.
 *
 * At one tile per pixel the overlay is what a real surface places
 * (`crates/fmw-noise/src/placement/fulgora.rs`, #400). At any other zoom it is a
 * placement ROLL - `FulgoraScrapPlacement` in
 * `crates/fmw-noise/src/resources/fulgora_catalog.rs`. Neither is the scrap
 * footprint. `VIEW_SCRAP_FOOTPRINT` paints every tile where the probability is
 * positive, which is a much larger set: 708 tiles against 177 over a 128x128
 * window at seed 123456. Substituting one for the other passes no test here.
 */
describe("the WASM engine renders Fulgora's composite to its frozen bytes", () => {
  it.each(["resources", "all"] as const)(
    "renders the %s composite to its frozen bytes on every window",
    async (view) => {
      const e = await engine();
      for (const w of [...WINDOWS, ...SCRAP_WINDOWS]) {
        const wasm = renderThroughWasm(e, { planet: "fulgora", view, seed0: SEED0, ...w });
        expect(wasm.length, `${w.label}: length`).toBe(w.width * w.height * 4);
        freeze(w.label, view, wasm);
      }
    },
  );

  /**
   * At one tile per pixel `"all"` also draws the ruins, cliffs and rocks a real
   * surface has (#400), so it paints more than `"resources"`. At any other zoom
   * both are the terrain with the same scrap roll on it.
   */
  it("draws more in all than in resources, and only at one tile per pixel", async () => {
    const e = await engine();
    for (const w of [...WINDOWS, ...SCRAP_WINDOWS]) {
      const of = (view: "resources" | "all") =>
        Array.from(renderThroughWasm(e, { planet: "fulgora", view, seed0: SEED0, ...w }));
      if (w.tilesPerPixel === 1) expect(of("all"), w.label).not.toEqual(of("resources"));
      else expect(of("all"), w.label).toEqual(of("resources"));
    }
  });

  /**
   * The overlay draws SOMETHING, and does not draw everything.
   *
   * Without this the byte-identity test above passes vacuously whenever the
   * window holds no scrap: two terrain renders agreeing is not a test of the
   * overlay. This counts the pixels the composite changed against plain
   * terrain, per window, and the count is reported so a future reader can see
   * which windows carry the weight.
   */
  it("the overlay actually paints, so the composite is not just terrain again", async () => {
    const e = await engine();
    const counts: string[] = [];
    const perWindow = new Map<string, number>();
    let total = 0;
    for (const w of [...WINDOWS, ...SCRAP_WINDOWS]) {
      const terrain = renderThroughWasm(e, {
        planet: "fulgora",
        view: "terrain",
        seed0: SEED0,
        ...w,
      }).slice();
      const all = renderThroughWasm(e, { planet: "fulgora", view: "all", seed0: SEED0, ...w });
      let changed = 0;
      for (let i = 0; i < terrain.length; i += 4) {
        if (
          all[i] !== terrain[i] ||
          all[i + 1] !== terrain[i + 1] ||
          all[i + 2] !== terrain[i + 2]
        ) {
          changed++;
        }
      }
      const pixels = w.width * w.height;
      perWindow.set(w.label, changed);
      counts.push(`${w.label}: ${String(changed)}/${String(pixels)}`);
      expect(changed, `${w.label}: the overlay painted the WHOLE window`).toBeLessThan(pixels);
      total += changed;
    }
    // The four parameter-varying windows are NOT required to carry scrap: they
    // are chosen to move the request's fields, and three of them hold
    // essentially none. The two scrap windows are, and they are the reason the
    // byte-identity test above grades the overlay rather than the terrain.
    for (const sw of SCRAP_WINDOWS) {
      const n = perWindow.get(sw.label) ?? 0;
      expect(n, `${sw.label}: overlay pixels`).toBeGreaterThan(50);
    }
    expect(total, `no window painted any scrap - ${counts.join(", ")}`).toBeGreaterThan(0);
    console.log(`MEASURED composite overlay pixels - ${counts.join(", ")}`);
  });
});

/**
 * **The two new ABI fields, graded end to end and INDEPENDENTLY.**
 *
 * `scrapFrequency` and `scrapSize` grew the Fulgora block from 48 to 64 bytes
 * (#363). Nothing else in this file would notice if the module ignored either:
 * every other test sends the neutral 1, and a module reading neither field
 * would still be byte-identical to a TypeScript renderer also running at
 * neutral.
 *
 * **One field at a time, because moving both together hides one of them.** The
 * first version of this test moved `frequency` to 4 and `size` to 3 at once,
 * and hard-coding `scrap_frequency` to the neutral 1 in the module passed it.
 * Two things were wrong with it. The picture still changed, because `size` was
 * still moving; and the two sides still agreed, because of what the sweep below
 * then turned up.
 *
 * **`scrapFrequency` above neutral does not move this window at all.** Measured
 * 2026-08-31 on the scrap-dense south-west window, counting scrap pixels: at
 * `(1, 1)` there are 149, and at `(4, 1)` there are 149 and every byte is
 * identical. Below neutral it moves: `(0.25, 1)` gives 104. So 4 was in a dead
 * zone. `size` moves in both directions - `(1, 3)` gives 194 and `(1, 0.25)`
 * gives 118.
 *
 * That is consistent with the probability being capped by the Lua's own `min`,
 * which `expressions::fulgora_scrap`'s module docs record, but it is stated
 * here as the measurement rather than as the mechanism: what the test needs is
 * a value that demonstrably moves the picture, and 4 is not one.
 */
describe("the scrap sliders cross the ABI and are read", () => {
  const w = SCRAP_WINDOWS[0] as Window;

  /**
   * Each case moves ONE slider off neutral to a value the sweep above showed
   * moving the picture. `frequency` goes DOWN because up is a dead zone.
   */
  const CASES = [
    { label: "frequency below neutral", scrap: { frequency: 0.25, size: 1 } },
    { label: "size above neutral", scrap: { frequency: 1, size: 3 } },
    { label: "size below neutral", scrap: { frequency: 1, size: 0.25 } },
  ] as const;

  it.each(CASES)("$label changes the engine's picture", async ({ scrap }) => {
    const e = await engine();
    const neutral = renderThroughWasm(e, {
      planet: "fulgora",
      view: "all",
      seed0: SEED0,
      ...w,
    }).slice();
    const moved = renderThroughWasm(e, {
      planet: "fulgora",
      view: "all",
      seed0: SEED0,
      ...w,
      scrapFrequency: scrap.frequency,
      scrapSize: scrap.size,
    });
    expect(Array.from(moved)).not.toEqual(Array.from(neutral));
  });

  it.each(CASES)("$label renders to its frozen bytes", async ({ label, scrap }) => {
    const e = await engine();
    const wasm = renderThroughWasm(e, {
      planet: "fulgora",
      view: "all",
      seed0: SEED0,
      ...w,
      scrapFrequency: scrap.frequency,
      scrapSize: scrap.size,
    });
    expect(wasm.length).toBe(w.width * w.height * 4);
    freeze(`scrap ${label}`, "all", wasm);
  });

  /**
   * The dead zone itself, pinned so it is a known property rather than a
   * surprise the next person rediscovers by writing the test I wrote first.
   */
  it("raising frequency above neutral is a no-op on this window, which is why the cases lower it", async () => {
    const e = await engine();
    const neutral = renderThroughWasm(e, {
      planet: "fulgora",
      view: "all",
      seed0: SEED0,
      ...w,
    }).slice();
    const raised = renderThroughWasm(e, {
      planet: "fulgora",
      view: "all",
      seed0: SEED0,
      ...w,
      scrapFrequency: 4,
      scrapSize: 1,
    });
    expect(Array.from(raised)).toEqual(Array.from(neutral));
  });
});

describe("the tier-3 freeze covers this spec rather than merely existing", () => {
  // `expectRecordedRows` guards only a RECORD run - it feeds `flushRecording`,
  // which returns immediately unless the environment variable is set. So on a
  // normal run nothing above checks that the rows are actually consulted: a
  // deleted `freeze` call site would leave its row in the table un-consulted
  // and every gate would stay green while coverage shrank. Once #371 deletes
  // the TypeScript arm this table is the only thing grading these renders.
  //
  // BOTH numbers are asserted because they fail on opposite mistakes. The table
  // count catches a re-record that wrote a different surface; the consulted
  // count catches a call site that stopped asking. A literal compared only
  // against the file would move with neither.
  //
  // Under `-t` this test is filtered out like any other, so a partial run does
  // not fail it - it simply does not run, the same way a partial RECORD run
  // falls short of its declared total instead of writing a short table.
  it.skipIf(RECORDING)("consults every frozen row exactly once", () => {
    expect(frozenCount(SECTION), "rows in the committed table").toBe(ROWS);
    expect(consultedCount(SECTION), "distinct rows this run looked up").toBe(ROWS);
  });
});
