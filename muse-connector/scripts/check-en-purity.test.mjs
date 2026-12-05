// Tests for scripts/check-en-purity.mjs.
//
// The guard resolves src/lib/messages.ts relative to its own location, so
// each case builds a throwaway mirror tree (scripts/ + src/lib/) inside
// this directory, drops a fixture messages.ts into it, and runs a copy of
// the guard against the fixture. A stray Han/Hangul/Kana value in the
// english table must exit non-zero; a clean table must exit zero.

import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const scriptSource = join(here, "check-en-purity.mjs");

function runWithFixture(messagesTs) {
  const root = mkdtempSync(join(here, ".purity-fixture-"));
  try {
    mkdirSync(join(root, "scripts"), { recursive: true });
    mkdirSync(join(root, "src", "lib"), { recursive: true });
    cpSync(scriptSource, join(root, "scripts", "check-en-purity.mjs"));
    writeFileSync(join(root, "src", "lib", "messages.ts"), messagesTs);
    return spawnSync(
      process.execPath,
      [join(root, "scripts", "check-en-purity.mjs")],
      { encoding: "utf8" },
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const cleanTable = `export const english = {
  "你好": "Hello",
  "谢谢": "Thank you",
} as const;
`;

const strayTable = `export const english = {
  "你好": "안녕하세요",
} as const;
`;

test("passes on a clean english table", () => {
  const result = runWithFixture(cleanTable);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /all pure/);
});

test("fails on a stray Hangul value in the english table", () => {
  const result = runWithFixture(strayTable);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /contain Han\/Hangul\/Kana/);
});

test("fails when a table parses zero entries", () => {
  const result = runWithFixture(`export const english = {} as const;\n`);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /parsed 0 entries/);
});

test("detects Hangul in japanese and Kana in korean tables", () => {
  const crossScript = `export const english = {
  "你好": "Hello",
} as const;

export const japanese = {
  "你好": "안녕하세요",
};

export const korean = {
  "你好": "こんにちは",
};
`;
  const result = runWithFixture(crossScript);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /japanese value\(s\) contain Hangul/);
  assert.match(result.stderr, /korean value\(s\) contain Kana/);
});
