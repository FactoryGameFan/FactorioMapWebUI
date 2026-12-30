/**
 * Writes one caching rule per real file in `dist/assets/` into `dist/_headers`.
 *
 * **Why not a single `/assets/*` rule.** Cloudflare matches `_headers` rules on
 * the path, not on the result, so a wildcard also puts the one-year header on a
 * 404. During a deploy, Cloudflare locations run different versions for a short
 * time, so a page can name a file that another location does not have. With the
 * wildcard, the browser could then store that 404 for a year (#671). A rule per
 * real file means an unknown name matches nothing and gets no `Cache-Control`.
 *
 * **Why it runs in `writeBundle`.** Vite copies `public/` into `dist/` before it
 * writes the bundle. By `writeBundle` both are on disk, so this reads the file
 * names that really shipped, and the file it writes replaces the plain copy.
 */

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite-plus";

export const ASSET_CACHE_CONTROL = "public, max-age=31536000, immutable";

/** Cloudflare's limit on the number of rules in one `_headers` file. */
export const MAX_HEADER_RULES = 100;

interface HeaderRule {
  path: string;
  headers: string[];
}

/** Reads `_headers` text into rules, skipping comments and blank lines. */
export function parseHeaderRules(text: string): HeaderRule[] {
  const rules: HeaderRule[] = [];
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) continue;
    if (/^(\/|https:\/\/)/.test(line)) rules.push({ path: line, headers: [] });
    else rules.at(-1)?.headers.push(line);
  }
  return rules;
}

/**
 * `source` (the text of `public/_headers`) plus one rule per asset.
 *
 * `assets` holds paths relative to the site root, such as
 * `assets/index-abc.js`. Throws, and so fails the build, rather than write a
 * file that Cloudflare would cut short or that would bring the bug back.
 */
export function buildHeadersFile(source: string, assets: string[]): string {
  if (assets.length === 0) {
    throw new Error("_headers: found no files in assets/, so no caching rules could be written");
  }

  // `*` and `:` are pattern characters in a rule, and a name that needs URL
  // encoding would not match its own request.
  const unsafe = assets.filter((file) => !/^[\w./-]+$/.test(file));
  if (unsafe.length > 0) {
    throw new Error(`_headers: asset names that cannot be used as a rule: ${unsafe.join(", ")}`);
  }

  const sourceRules = parseHeaderRules(source);
  // Cloudflare joins the values when two matching rules set the same header, and
  // a pattern would match missing files again.
  const pattern = sourceRules.find(
    (rule) => /[*:]/.test(rule.path) && rule.headers.some((h) => /^cache-control\s*:/i.test(h)),
  );
  if (pattern) {
    throw new Error(
      `_headers: "${pattern.path}" sets Cache-Control for a pattern, which also covers 404s (#671)`,
    );
  }

  const total = sourceRules.length + assets.length;
  if (total > MAX_HEADER_RULES) {
    throw new Error(
      `_headers: ${total} rules (${assets.length} for assets), but Cloudflare allows ${MAX_HEADER_RULES}`,
    );
  }

  const rules = assets
    .toSorted()
    .map((file) => `/${file}\n  Cache-Control: ${ASSET_CACHE_CONTROL}\n`);
  return `${source.trimEnd()}\n\n# Written by scripts/assetHeaders.ts: one rule per built file.\n${rules.join("")}`;
}

/** Every file under `<outDir>/assets`, as paths relative to `outDir`. */
export function listAssets(outDir: string): string[] {
  const dir = join(outDir, "assets");
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) =>
      join(entry.parentPath, entry.name)
        .slice(outDir.length + 1)
        .replaceAll("\\", "/"),
    );
}

export function assetHeadersPlugin(): Plugin {
  let publicDir = "";
  return {
    name: "fmw:asset-headers",
    apply: "build",
    configResolved(config) {
      publicDir = config.publicDir;
    },
    writeBundle: {
      order: "post",
      sequential: true,
      handler({ dir }) {
        if (dir === undefined) throw new Error("_headers: the build has no output directory");
        const source = readFileSync(join(publicDir, "_headers"), "utf8");
        writeFileSync(join(dir, "_headers"), buildHeadersFile(source, listAssets(dir)));
      },
    },
  };
}
