import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vite-plus/test";

import {
  ASSET_CACHE_CONTROL,
  buildHeadersFile,
  MAX_HEADER_RULES,
  parseHeaderRules,
} from "../scripts/assetHeaders";

const repoRoot = join(import.meta.dirname, "..");
const SOURCE = "# a comment\n/*\n  X-Test: 1\n\n/version.json\n  Cache-Control: no-store\n";
const names = (count: number): string[] =>
  Array.from({ length: count }, (_, i) => `assets/file-${i}.js`);

describe("buildHeadersFile", () => {
  it("keeps the source rules and adds one exact rule per asset", () => {
    const rules = parseHeaderRules(buildHeadersFile(SOURCE, ["assets/b-2.css", "assets/a-1.js"]));
    expect(rules).toEqual([
      { path: "/*", headers: ["X-Test: 1"] },
      { path: "/version.json", headers: ["Cache-Control: no-store"] },
      { path: "/assets/a-1.js", headers: [`Cache-Control: ${ASSET_CACHE_CONTROL}`] },
      { path: "/assets/b-2.css", headers: [`Cache-Control: ${ASSET_CACHE_CONTROL}`] },
    ]);
  });

  it("fails when there are no assets", () => {
    expect(() => buildHeadersFile(SOURCE, [])).toThrow(/found no files/);
  });

  it("allows exactly 100 rules, counting the source rules, and fails at 101", () => {
    // Written as 98, not from the constant, so a changed constant fails here.
    const full = buildHeadersFile(SOURCE, names(98));
    expect(parseHeaderRules(full)).toHaveLength(100);
    expect(MAX_HEADER_RULES).toBe(100);
    expect(() => buildHeadersFile(SOURCE, names(99))).toThrow(/101 rules/);
  });

  it.each(["/assets/*", "/*", "/assets/:file"])("fails when %s sets Cache-Control", (path) => {
    const source = `${SOURCE}${path}\n  Cache-Control: ${ASSET_CACHE_CONTROL}\n`;
    expect(() => buildHeadersFile(source, names(1))).toThrow(/also covers 404s/);
  });

  it.each(["assets/a*.js", "assets/a:b.js", "assets/a b.js"])("fails on the name %s", (file) => {
    expect(() => buildHeadersFile(SOURCE, [file])).toThrow(/cannot be used as a rule/);
  });
});

/**
 * Runs the real build, because the parts most likely to break are outside the
 * function above: the plugin being wired into vite.config.ts, and the order in
 * which Vite copies `public/` and this plugin writes over the copy.
 */
describe("the built _headers", () => {
  let outDir = "";
  let rules: ReturnType<typeof parseHeaderRules> = [];

  beforeAll(() => {
    outDir = mkdtempSync(join(tmpdir(), "fmw-headers-"));
    execFileSync(
      join(repoRoot, "node_modules", ".bin", "vp"),
      ["build", "--outDir", outDir, "--emptyOutDir"],
      // Vitest sets NODE_ENV=test, which would make this a non-production build.
      { cwd: repoRoot, env: { ...process.env, NODE_ENV: "production" }, stdio: "pipe" },
    );
    rules = parseHeaderRules(readFileSync(join(outDir, "_headers"), "utf8"));
  }, 120_000);

  afterAll(() => {
    if (outDir !== "") rmSync(outDir, { recursive: true, force: true });
  });

  it("has exactly one rule for every file in assets/, and no other asset rule", () => {
    const files = readdirSync(join(outDir, "assets"));
    expect(files.some((f) => f.endsWith(".js"))).toBe(true);
    const assetRules = rules.filter((r) => r.path.startsWith("/assets"));
    expect(assetRules.map((r) => r.path).toSorted()).toEqual(
      files.map((f) => `/assets/${f}`).toSorted(),
    );
    for (const rule of assetRules) {
      expect(rule.headers).toEqual([`Cache-Control: ${ASSET_CACHE_CONTROL}`]);
    }
  });

  it("carries every rule of public/_headers over unchanged", () => {
    const source = parseHeaderRules(readFileSync(join(repoRoot, "public", "_headers"), "utf8"));
    expect(source.map((r) => r.path)).toEqual(["/*", "/version.json"]);
    expect(rules.slice(0, source.length)).toEqual(source);
  });
});
