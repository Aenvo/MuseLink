// Locale-table purity guard for src/lib/messages.ts.
//
// - `english`: must not contain Han, Hangul, or Kana characters.
// - `japanese` (when present): must not contain Hangul characters.
// - `korean` (when present): must not contain Kana characters.
//
// Run directly:  node scripts/check-en-purity.mjs
// Runs as part of: pnpm build

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// Keys whose localized value legitimately contains cross-script characters.
// Add an entry only with a reason; an empty list is the expected steady state.
const ALLOWLIST = new Map([
  // ["en:中文键", "reason the english value may contain CJK"],
  // ["中文键", "legacy key-only allowlist format for english"],
]);

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "..", "src", "lib", "messages.ts"), "utf8");

function extractTable(name, required) {
  const marker = `export const ${name}`;
  const start = source.indexOf(marker);
  if (start < 0) {
    if (required) {
      console.error(`check-en-purity: could not locate the ${name} table in messages.ts`);
      process.exit(1);
    }
    return null;
  }
  const openBrace = source.indexOf("{", start);
  const nextExport = source.indexOf("\nexport const ", openBrace + 1);
  const end = nextExport >= 0 ? nextExport : source.length;
  if (openBrace < 0 || end <= openBrace) {
    console.error(`check-en-purity: could not parse the ${name} table bounds in messages.ts`);
    process.exit(1);
  }
  return source.slice(openBrace, end);
}

const pairPattern = /"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"/g;
const rules = [
  {
    name: "english",
    code: "en",
    required: true,
    pattern: /[\u3400-\u9FFF\uAC00-\uD7AF\u3130-\u318F\u3040-\u30FF]/,
    label: "Han/Hangul/Kana",
  },
  {
    name: "japanese",
    code: "ja",
    required: false,
    pattern: /[\uAC00-\uD7AF\u3130-\u318F]/,
    label: "Hangul",
  },
  {
    name: "korean",
    code: "ko",
    required: false,
    pattern: /[\u3040-\u30FF]/,
    label: "Kana",
  },
];

let failed = false;
const summary = [];

for (const rule of rules) {
  const table = extractTable(rule.name, rule.required);
  if (table === null) continue;
  let checked = 0;
  const violations = [];
  for (const match of table.matchAll(pairPattern)) {
    const [, key, value] = match;
    checked += 1;
    const allowed =
      ALLOWLIST.has(`${rule.code}:${key}`) ||
      (rule.code === "en" && ALLOWLIST.has(key));
    if (rule.pattern.test(value) && !allowed) {
      violations.push({ key, value });
    }
  }
  if (checked === 0) {
    console.error(`check-en-purity: parsed 0 entries from the ${rule.name} table in messages.ts`);
    process.exit(1);
  }
  if (violations.length > 0) {
    failed = true;
    console.error(
      `check-en-purity: ${violations.length} ${rule.name} value(s) contain ${rule.label} characters:`,
    );
    for (const { key, value } of violations) {
      console.error(`  key: ${key}\n  value: ${value}`);
    }
  } else {
    summary.push(`${checked} ${rule.name}`);
  }
}

if (failed) {
  console.error("Fix the locale slot or add a justified ALLOWLIST entry in scripts/check-en-purity.mjs.");
  process.exit(1);
}
console.log(`check-en-purity: ${summary.join(", ")} values checked, all pure.`);
