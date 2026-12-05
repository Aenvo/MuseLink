// Locale parity guard for src/lib/messages.ts.
//
// The japanese and korean tables are typed Record<keyof typeof english,
// string>, so all three tables must carry exactly the same key set. This
// test extracts the key sets from the real messages.ts and asserts parity,
// and asserts that the 41 keys added by this change (extracted from the
// change itself) are present with non-empty values in all three tables.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "..", "src", "lib", "messages.ts"), "utf8");

function tableBlock(name) {
  const start = src.indexOf("export const " + name);
  assert.notEqual(start, -1, "table not found: " + name);
  const rest = src.slice(start);
  const end = rest.indexOf("\n};");
  assert.notEqual(end, -1, "table end not found: " + name);
  return rest.slice(0, end);
}

function entries(block) {
  const map = new Map();
  for (const line of block.split("\n")) {
    const km = line.match(/^\s*("(?:[^"\\]|\\.)*")\s*:/);
    if (!km) continue;
    const key = JSON.parse(km[1]);
    const vm = line.match(/:\s*("(?:[^"\\]|\\.)*")\s*,?\s*$/);
    map.set(key, vm ? JSON.parse(vm[1]) : "(multiline value)");
  }
  return map;
}

const en = entries(tableBlock("english"));
const ja = entries(tableBlock("japanese"));
const ko = entries(tableBlock("korean"));

test("japanese key set equals english key set", () => {
  assert.deepEqual([...ja.keys()].sort(), [...en.keys()].sort());
});

test("korean key set equals english key set", () => {
  assert.deepEqual([...ko.keys()].sort(), [...en.keys()].sort());
});

const NEW_KEYS = [
  "预生产",
  "命令执行模式",
  "沙箱（写受限）",
  "完全访问（无沙箱）",
  "该令牌的命令将不经沙箱直接运行。是否弹出审批由 Turbo 决定：未开启 Turbo 时仍会先弹出审批。请仅给完全可信的 Muse 使用。",
  "完全访问 · 无沙箱",
  "有令牌处于完全访问模式（无沙箱），其命令不受沙箱限制。",
  "可填自定义端口作为起点；若该端口不可用或 Funnel 不支持，应用会自动切换到可用端口，并在状态中告知实际运行的端口。",
  "要开启 Turbo 模式吗？",
  "选定的 Muse 令牌将直接运行全部命令（含高风险与非沙箱命令），无时间上限，直至您手动关闭；授权会保存到本机，重启应用后仍然有效。",
  "暂无可开启 Turbo 的 Muse 令牌（需已启用、具备命令执行权限且尚未开启 Turbo）",
  "与完全放行相同的覆盖范围",
  "Turbo 覆盖的命令范围与「完全放行」限时授权完全一致，包含跳出沙箱与敏感目录命令；超出该范围的请求仍会照常弹窗审批。",
  "没有到期时间，授权会保存",
  "Turbo 不会自动到期；关闭窗口不影响，重启应用后仍然有效。暂停连接只会暂时中止命令，恢复后授权继续生效。您可随时在本页、托盘提示或远程审批控制台中将其关闭（远程端只能关闭，不能开启）。",
  "风险与免责声明：Turbo 期间命令不再逐次确认，可能带来敏感数据丢失或泄露、提示注入（Prompt Injection）被利用等高危风险。授权会保存到本机且随时可一键关闭，开启后产生的一切后果由您自行承担。",
  "请输入「{0}」确认开启",
  "正在开启 Turbo 模式",
  "已开启 Turbo 模式",
  "Turbo 模式",
  "沙箱模式",
  "默认沙箱",
  "临时授权路径",
  "完全访问（按令牌模式）",
  "永久 · 按令牌",
  "完全访问保存在令牌上：该令牌的命令不经沙箱直接运行，重启后仍然有效，直至您手动改回沙箱模式。是否弹出审批由 Turbo 决定，与模式无关：Turbo 是可随时开启/关闭的临时授权，完全访问是令牌的常驻模式。",
  "在「连接」页的令牌行或编辑器中，可为每个令牌切换这两种模式。",
  "「{0}」的命令执行模式",
  "将「{0}」切换为完全访问？",
  "该令牌的命令将不经沙箱直接运行。是否弹出审批由 Turbo 决定：未开启 Turbo 时仍会先弹出审批。模式会保存到本机，重启后仍然有效。请仅给完全可信的 Muse 使用。",
  "切换为完全访问",
  "无时间上限",
  "开启后，指定 Muse 的全部命令（含高风险与非沙箱）直接执行、无需审批，直至手动关闭；授权会保存，重启后仍然有效",
  "正在关闭 Turbo 模式",
  "已关闭 Turbo 模式并中止运行中命令",
  "Turbo 开启中",
  "已持续 {0}",
  "已放行 {0} 条命令",
  "关闭 Turbo",
  "Turbo 模式开启中：{0}",
  "关闭 Turbo 并中止"
];

test("the 41 keys added by this change are present and non-empty in all three tables", () => {
  assert.equal(NEW_KEYS.length, 41);
  for (const k of NEW_KEYS) {
    for (const [name, table] of [["english", en], ["japanese", ja], ["korean", ko]]) {
      assert.ok(table.has(k), name + " is missing a key added by this change: " + k.slice(0, 40));
      assert.ok(table.get(k).length > 0, name + " has an empty value for a key added by this change: " + k.slice(0, 40));
    }
  }
});
