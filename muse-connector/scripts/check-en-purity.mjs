// English-table purity guard for src/lib/messages.ts.
//
// The `english` table maps Chinese source keys to English values. A value
// containing Han, Hangul, or Kana characters means a translation was
// pasted into the wrong locale slot (CONV-P10: nine Korean values sat in
// the english table and rendered in English mode). This check fails the
// build if any english value contains those ranges, outside the named
// allowlist below.
//
// Run directly:  node scripts/check-en-purity.mjs
// Runs as part of: pnpm build

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// Keys whose english value legitimately contains CJK characters (for
// example, a value that must quote a Chinese UI name verbatim). Add an
// entry only with a reason; an empty list is the expected steady state.
const ALLOWLIST = new Map([
  // ["中文键", "reason the english value may contain CJK"],
]);

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "..", "src", "lib", "messages.ts"), "utf8");

// The english table is the first exported table and ends at "} as const;".
const start = source.indexOf("export const english");
const end = source.indexOf("} as const;", start);
if (start < 0 || end < 0) {
  console.error("check-en-purity: could not locate the english table in messages.ts");
  process.exit(1);
}
const table = source.slice(start, end);

const pairPattern = /"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"/g;
const cjkPattern = /[㐀-鿿가-힯぀-ヿ]/;

let checked = 0;
const violations = [];
for (const match of table.matchAll(pairPattern)) {
  const [, key, value] = match;
  checked += 1;
  if (cjkPattern.test(value) && !ALLOWLIST.has(key)) {
    violations.push({ key, value });
  }
}

if (violations.length > 0) {
  console.error(
    `check-en-purity: ${violations.length} english value(s) contain Han/Hangul/Kana characters:`,
  );
  for (const { key, value } of violations) {
    console.error(`  key: ${key}\n  value: ${value}`);
  }
  console.error("Fix the locale slot or add a justified ALLOWLIST entry in scripts/check-en-purity.mjs.");
  process.exit(1);
}
console.log(`check-en-purity: ${checked} english values checked, all pure.`);
