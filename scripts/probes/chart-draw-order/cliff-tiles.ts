/**
 * Which tiles does the game's map paint for each cliff? (#84)
 *
 *   node --experimental-strip-types scripts/probes/chart-draw-order/cliff-tiles.ts <whole-window-dir>
 *
 * It reads the whole windows `capture.ts` wrote and compares every pixel in a
 * cliff's colour with the tiles `cliffBounds` gives the game's own cliffs. As a
 * control it scores the rule the app had before: one box per orientation,
 * wherever the cliff is.
 */
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { cliffBounds } from "../../../test/cliffFootprint.ts";

type Box = [number, number, number, number];
interface Whole {
  half: number;
  chunks: { x: number; y: number; rgb565: string }[];
  cliffs: [string, number, number][];
  others: Box[];
}

const CHUNK = 32;
/** `map_color` {144, 119, 87} in RGB565. */
const CLIFF = ((144 >> 3) << 11) | ((119 >> 2) << 5) | (87 >> 3);

const RULES: Record<string, (o: string, x: number, y: number) => number[]> = {
  "bounds at the cliff": cliffBounds,
  "one box per orientation": (o) => cliffBounds(o, 512, 640),
};

const dir = process.argv[2];
if (!dir) throw new Error("name the folder capture.ts wrote the whole windows to");
for (const file of readdirSync(dir).filter((f) => f.endsWith(".json"))) {
  const { half, chunks, cliffs, others } = JSON.parse(
    readFileSync(join(dir, file), "utf8"),
  ) as Whole;
  const edge = half * CHUNK;
  const side = 2 * edge;
  const fill = (on: Uint8Array, [x0, y0, x1, y1]: Box) => {
    for (let y = Math.max(y0, -edge); y < Math.min(y1, edge); y++) {
      for (let x = Math.max(x0, -edge); x < Math.min(x1, edge); x++) {
        on[(y + edge) * side + x + edge] = 1;
      }
    }
  };
  const painted = new Uint8Array(side * side);
  for (const { x, y, rgb565 } of chunks) {
    const raw = inflateSync(Buffer.from(rgb565, "base64"));
    for (let i = 0; i < CHUNK * CHUNK; i++) {
      const at = (y * CHUNK + Math.floor(i / CHUNK) + edge) * side + x * CHUNK + (i % CHUNK) + edge;
      painted[at] = raw.readUInt16LE(2 * i) === CLIFF ? 1 : 0;
    }
  }
  // Another entity can hide a cliff, so its tiles and one round them do not
  // count. A crater's cliffs are among them, and `bounding_box` is not turned.
  const hidden = new Uint8Array(side * side);
  for (const [l, t, r, b] of others) {
    const grow = 1 + (Math.max(r - l, b - t) > 2 ? 3 : 0);
    fill(hidden, [
      Math.floor(l) - grow,
      Math.floor(t) - grow,
      Math.ceil(r) + grow,
      Math.ceil(b) + grow,
    ]);
  }
  for (const [rule, bounds] of Object.entries(RULES)) {
    const ours = new Uint8Array(side * side);
    for (const [orientation, cx, cy] of cliffs) {
      const [x, y] = [cx * 256, cy * 256];
      const [l, t, r, b] = bounds(orientation, x, y) as Box;
      const low = (v: number) => Math.floor(v / 256);
      const high = (v: number) => Math.ceil(v / 256);
      fill(ours, [low(x + l), low(y + t), high(x + r), high(y + b)]);
    }
    const count = (a: number, b: number) =>
      ours.reduce((n, v, i) => n + (hidden[i] === 0 && v === a && painted[i] === b ? 1 : 0), 0);
    console.log(
      `${file} ${cliffs.length} cliffs, ${rule}: ${count(1, 1)} right, ${count(1, 0)} only ours, ${count(0, 1)} only the map's`,
    );
  }
}
