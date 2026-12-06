/**
 * Calibrates the engine's expected-outcome rule for the Aquilo wells' tile
 * rewrite (#586) from the committed captures, and scores the three arms.
 *
 *   node --experimental-strip-types scripts/probes/aquilo-well-tile-rewrite/calibrate.ts
 *
 * Reads every `test/fixtures/oracle-aquilo-well-tile-rewrite.seed*.json`
 * (written by `capture.ts` beside this file) and prints, per seed and pooled:
 *
 * 1. Each offset of the 13 x 13 around a well's tile: how many water tiles
 *    (`ammoniacal-ocean`, `ammoniacal-ocean-2`, `brash-ice` in the stripped
 *    run) there are, and what share changed. Only tiles no other well
 *    reaches (no other well's tile within `NB` on both axes) count, so a
 *    share belongs to one well.
 * 2. The same by ring, under two metrics: Chebyshev distance between tiles
 *    (`max(|dx|, |dy|)`), and squared Euclidean distance between tile centres
 *    (`dx^2 + dy^2`).
 * 3. Three arms against the shipped surface, over the window: (a) no rewrite,
 *    (b) every water tile in a well's 3 x 3 painted `snow-lumpy`, (c) (b) plus
 *    the ring rule. The error count is the window's tiles whose name differs
 *    from the shipped run's.
 *
 * Nothing here is an assertion; the engine's tests freeze the numbers.
 */
import { readdir, readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const FIXTURES = join(REPO, "test", "fixtures");
const WATER = new Set(["ammoniacal-ocean", "ammoniacal-ocean-2", "brash-ice"]);

interface Fixture {
  mapSeed: number;
  window: { x0: number; y0: number; width: number; height: number };
  neighbourhood: number;
  legend: string[];
  wells: [string, number, number, string, string][];
  rewrite: [number, number, string, string][];
}

interface Well {
  name: string;
  tx: number;
  ty: number;
  stripped: string[];
  shipped: string[];
}

const decode = (legend: string[], s: string): string[] =>
  Array.from({ length: s.length }, (_, i) => legend[s.charCodeAt(i) - 97] ?? "?");

/** A ring rule: which ring metric, and for each ring value painted, the tile it gets. */
interface RingRule {
  metric: "chebyshev" | "euclid2";
  paint: Map<number, string>;
}

const metricOf = (m: RingRule["metric"], dx: number, dy: number): number =>
  m === "chebyshev" ? Math.max(Math.abs(dx), Math.abs(dy)) : dx * dx + dy * dy;

interface Tally {
  water: number;
  changed: number;
  to: Map<string, number>;
}
const tally = (): Tally => ({ water: 0, changed: 0, to: new Map() });
function add(t: Tally, before: string, after: string): void {
  if (!WATER.has(before)) return;
  t.water++;
  if (after !== before) {
    t.changed++;
    t.to.set(after, (t.to.get(after) ?? 0) + 1);
  }
}
const pct = (a: number, b: number): string => (b ? ((100 * a) / b).toFixed(1) : "-");
function row(label: string, t: Tally): string {
  const to = [...t.to.entries()].sort((a, b) => b[1] - a[1]);
  const unchanged = t.water - t.changed;
  return `| ${label} | ${String(t.water)} | ${String(unchanged)} | ${to
    .map(([n, c]) => `${n} ${String(c)}`)
    .join(", ")} | ${pct(t.changed, t.water)}% | ${pct(to[0]?.[1] ?? 0, t.water)}% |`;
}

function wellsOf(f: Fixture): Well[] {
  return f.wells.map(([name, x, y, s, h]) => ({
    name,
    tx: Math.floor(x),
    ty: Math.floor(y),
    stripped: decode(f.legend, s),
    shipped: decode(f.legend, h),
  }));
}

/** Per-offset and per-ring tallies over the tiles only one well reaches. */
function calibrate(f: Fixture, wells: Well[]) {
  const nb = f.neighbourhood;
  const side = 2 * nb + 1;
  const offsets = new Map<string, Tally>();
  const cheb = new Map<number, Tally>();
  const euc = new Map<number, Tally>();
  for (const w of wells) {
    for (let dy = -nb; dy <= nb; dy++) {
      for (let dx = -nb; dx <= nb; dx++) {
        const x = w.tx + dx;
        const y = w.ty + dy;
        const others = wells.some(
          (o) => o !== w && Math.abs(o.tx - x) <= nb && Math.abs(o.ty - y) <= nb,
        );
        if (others) continue;
        const i = (dy + nb) * side + (dx + nb);
        const before = w.stripped[i] ?? "";
        const after = w.shipped[i] ?? "";
        const k = `${String(dx)},${String(dy)}`;
        if (!offsets.has(k)) offsets.set(k, tally());
        add(offsets.get(k)!, before, after);
        const c = Math.max(Math.abs(dx), Math.abs(dy));
        if (!cheb.has(c)) cheb.set(c, tally());
        add(cheb.get(c)!, before, after);
        const e = dx * dx + dy * dy;
        if (!euc.has(e)) euc.set(e, tally());
        add(euc.get(e)!, before, after);
      }
    }
  }
  return { offsets, cheb, euc };
}

/**
 * The window's predicted tiles under an arm, as overrides of the stripped
 * run: `undefined` ring means arm (b), `null` block means arm (a).
 */
function score(f: Fixture, wells: Well[], block: boolean, ring: RingRule | undefined) {
  const nb = f.neighbourhood;
  const side = 2 * nb + 1;
  const { x0, y0, width, height } = f.window;
  const inWindow = (x: number, y: number) =>
    x >= x0 && x < x0 + width && y >= y0 && y < y0 + height;
  // The stripped and shipped names of every tile within nb of a well.
  const stripped = new Map<string, string>();
  for (const w of wells) {
    for (let dy = -nb; dy <= nb; dy++) {
      for (let dx = -nb; dx <= nb; dx++) {
        const i = (dy + nb) * side + (dx + nb);
        stripped.set(`${String(w.tx + dx)},${String(w.ty + dy)}`, w.stripped[i] ?? "");
      }
    }
  }
  const shipped = new Map<string, string>();
  for (const [x, y, , after] of f.rewrite) shipped.set(`${String(x)},${String(y)}`, after);
  // Predictions: ring first, then the block over it.
  const predicted = new Map<string, string>();
  if (ring) {
    for (const w of wells) {
      for (let dy = -nb; dy <= nb; dy++) {
        for (let dx = -nb; dx <= nb; dx++) {
          const name = ring.paint.get(metricOf(ring.metric, dx, dy));
          if (!name) continue;
          const k = `${String(w.tx + dx)},${String(w.ty + dy)}`;
          if (WATER.has(stripped.get(k) ?? "")) predicted.set(k, name);
        }
      }
    }
  }
  if (block) {
    for (const w of wells) {
      for (let dy = -1; dy <= 1; dy++) {
        for (let dx = -1; dx <= 1; dx++) {
          const k = `${String(w.tx + dx)},${String(w.ty + dy)}`;
          if (WATER.has(stripped.get(k) ?? "")) predicted.set(k, "snow-lumpy");
        }
      }
    }
  }
  let errors = 0;
  let painted = 0;
  let paintedRight = 0;
  // Tiles the shipped run rewrote but the arm left alone, or painted wrong.
  for (const [k, after] of shipped) {
    const [x, y] = k.split(",").map(Number) as [number, number];
    if (!inWindow(x, y)) continue;
    if (predicted.get(k) !== after) errors++;
  }
  // Tiles the arm painted that the shipped run did not rewrite.
  for (const [k, name] of predicted) {
    const [x, y] = k.split(",").map(Number) as [number, number];
    if (!inWindow(x, y)) continue;
    painted++;
    if (shipped.get(k) === name) paintedRight++;
    if (!shipped.has(k)) errors++;
  }
  return { errors, painted, paintedRight };
}

async function main(): Promise<void> {
  const files = (await readdir(FIXTURES))
    .filter((n) => /^oracle-aquilo-well-tile-rewrite\.seed\d+\.json$/.test(n))
    .sort();
  const all: { f: Fixture; wells: Well[] }[] = [];
  for (const n of files) {
    const f = JSON.parse(await readFile(join(FIXTURES, n), "utf8")) as Fixture;
    all.push({ f, wells: wellsOf(f) });
  }
  const pooled = { cheb: new Map<number, Tally>(), euc: new Map<number, Tally>() };
  const offsetsPooled = new Map<string, Tally>();
  const merge = (into: Map<number | string, Tally>, from: Map<number | string, Tally>) => {
    for (const [k, t] of from) {
      const m = into.get(k) ?? tally();
      m.water += t.water;
      m.changed += t.changed;
      for (const [n, c] of t.to) m.to.set(n, (m.to.get(n) ?? 0) + c);
      into.set(k, m);
    }
  };
  const header =
    "| ring | water tiles | unchanged | changed to | changed | most common |\n| --- | ---: | ---: | --- | ---: | ---: |";
  for (const { f, wells } of all) {
    const c = calibrate(f, wells);
    console.log(
      `\n## seed ${String(f.mapSeed)}: ${String(wells.length)} wells, ${String(f.rewrite.length)} tiles rewritten\n`,
    );
    console.log("Chebyshev:\n" + header);
    for (const k of [...c.cheb.keys()].sort((a, b) => a - b))
      console.log(row(String(k), c.cheb.get(k)!));
    console.log("\nSquared Euclidean (dx^2 + dy^2), up to 18:\n" + header);
    for (const k of [...c.euc.keys()].sort((a, b) => a - b))
      if (k <= 18) console.log(row(String(k), c.euc.get(k)!));
    merge(pooled.cheb as Map<number | string, Tally>, c.cheb as Map<number | string, Tally>);
    merge(pooled.euc as Map<number | string, Tally>, c.euc as Map<number | string, Tally>);
    merge(offsetsPooled as Map<number | string, Tally>, c.offsets as Map<number | string, Tally>);
  }
  console.log(`\n## pooled over ${String(all.length)} seeds\n`);
  console.log("Chebyshev:\n" + header);
  for (const k of [...pooled.cheb.keys()].sort((a, b) => a - b))
    console.log(row(String(k), pooled.cheb.get(k)!));
  console.log("\nSquared Euclidean, up to 25:\n" + header);
  for (const k of [...pooled.euc.keys()].sort((a, b) => a - b))
    if (k <= 25) console.log(row(String(k), pooled.euc.get(k)!));
  console.log("\nPer offset, pooled: changed share in % (water tiles), dy down, dx across, -4..4:");
  for (let dy = -4; dy <= 4; dy++) {
    const cells: string[] = [];
    for (let dx = -4; dx <= 4; dx++) {
      const t = offsetsPooled.get(`${String(dx)},${String(dy)}`) ?? tally();
      cells.push(pct(t.changed, t.water).padStart(5));
    }
    console.log(cells.join(" "));
  }
  console.log("\nPer offset, pooled: snow-lumpy share in % of water tiles, -2..2:");
  for (let dy = -2; dy <= 2; dy++) {
    const cells: string[] = [];
    for (let dx = -2; dx <= 2; dx++) {
      const t = offsetsPooled.get(`${String(dx)},${String(dy)}`) ?? tally();
      cells.push(pct(t.to.get("snow-lumpy") ?? 0, t.water).padStart(5));
    }
    console.log(cells.join(" "));
  }

  // The ring rules: every ring whose pooled change share is above one half,
  // painted with its most common result.
  const ruleFor = (
    metric: RingRule["metric"],
    tallies: Map<number, Tally>,
    floor: number,
  ): RingRule => {
    const paint = new Map<number, string>();
    for (const [k, t] of tallies) {
      if (metric === "chebyshev" ? k <= 1 : k <= 2) continue; // the block
      if (t.changed / t.water > 0.5) {
        const top = [...t.to.entries()].sort((a, b) => b[1] - a[1])[0];
        if (top && top[1] / t.water >= floor) paint.set(k, top[0]);
      }
    }
    return { metric, paint };
  };
  const rules: [string, RingRule][] = [
    ["chebyshev, change > 1/2", ruleFor("chebyshev", pooled.cheb, 0)],
    ["euclid2, change > 1/2", ruleFor("euclid2", pooled.euc, 0)],
  ];
  for (const [label, r] of rules) {
    console.log(
      `\nrule "${label}": ${JSON.stringify([...r.paint.entries()].sort((a, b) => a[0] - b[0]))}`,
    );
  }
  // Leave one seed out: the Euclidean rule the other seeds would pick.
  for (const left of all) {
    const euc = new Map<number, Tally>();
    for (const o of all) {
      if (o === left) continue;
      merge(
        euc as Map<number | string, Tally>,
        calibrate(o.f, o.wells).euc as Map<number | string, Tally>,
      );
    }
    const r = ruleFor("euclid2", euc, 0);
    console.log(
      `leaving seed ${String(left.f.mapSeed)} out: ${JSON.stringify([...r.paint.entries()].sort((a, b) => a[0] - b[0]))}`,
    );
  }
  console.log(
    "\n| seed | rewritten | (a) no rewrite | (b) 3 x 3 | " +
      rules.map(([l]) => `(c) ${l}`).join(" | ") +
      " |",
  );
  console.log("| ---: | ---: | ---: | ---: | " + rules.map(() => "---:").join(" | ") + " |");
  for (const { f, wells } of all) {
    const a = score(f, wells, false, undefined);
    const b = score(f, wells, true, undefined);
    const cs = rules.map(([, r]) => score(f, wells, true, r));
    console.log(
      `| ${String(f.mapSeed)} | ${String(f.rewrite.length)} | ${String(a.errors)} | ${String(b.errors)} (painted ${String(b.painted)}, right ${String(b.paintedRight)}) | ${cs
        .map(
          (c) =>
            `${String(c.errors)} (painted ${String(c.painted)}, right ${String(c.paintedRight)})`,
        )
        .join(" | ")} |`,
    );
  }
}

await main();
