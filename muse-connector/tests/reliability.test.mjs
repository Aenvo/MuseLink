// Run with pnpm -C muse-connector test:reliability. Uses installed Chrome or CHROME_PATH.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test, before, after } from "node:test";
import { build } from "vite";
import { chromium } from "playwright-core";

let browser;
const assets = new Map();
const tokens = ["A", "B", "C"].map(id => ({
  id, note: id, display_name: id, enabled: true, effective_exec: true, token_hint: "test-" + id,
}));
const grant = id => ({ token_id: id, token_label: id, grant_id: "grant-" + id, tier: "sandbox",
  expires_at_ms: Date.now() + 600000, running_jobs: 0, active_sessions: 0 });
const log = (seq, id = "A", code = 403, path = "needle") => ({ kind: "audit", seq, persisted: true,
  text: JSON.stringify({ ts: new Date().toISOString(), endpoint: "/agent/v1/read", path, code,
    token_id: id, token_name: "A" }) });

before(async () => {
  const { output } = await build({
    logLevel: "error", build: { write: false, rollupOptions: { input: "tests/reliability.jsx" } },
  });
  for (const asset of output) {
    assets.set("/" + asset.fileName, asset.type === "chunk" ? asset.code : asset.source);
  }
  const entry = output.find(a => a.isEntry).fileName;
  const css = output.find(a => a.fileName.endsWith(".css")).fileName;
  assets.set("/approval/icon.png", await readFile("src-tauri/icons/128x128.png"));
  assets.set("/", '<link rel="stylesheet" href="/' + css + '"><div id="root"></div><script type="module" src="/' + entry + '"></script>');
  for (const file of ["index.html", "app.js", "app.css"]) {
    assets.set("/approval/" + file, await readFile("src-tauri/src/core/remote_approval_assets/" + file));
  }
  browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
});
after(async () => browser?.close());

async function setup(t, remote = false, patch = {}) {
  const page = await browser.newPage({ locale: "zh-CN", viewport: { width: 720, height: 680 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.setDefaultTimeout(10000);
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
  });
  await page.route("**/*", route => {
    const path = new URL(route.request().url()).pathname;
    const body = assets.get(path);
    if (!body) return route.abort();
    const contentType = path.endsWith(".png") ? "image/png" : path.endsWith(".css") ? "text/css" : path.endsWith(".js") ? "text/javascript" : "text/html";
    return route.fulfill({ contentType: contentType + "; charset=utf-8", body });
  });
  const state = { authenticated: true, csrf_token: "fake", seq: 10, exec_enabled: true,
    timed_grants: [], tokens, ...patch };
  if (remote) {
    await page.addInitScript(initial => {
      window.calls = [];
      window.fetch = async (path, options) => {
        if (path.includes("/poll?")) return new Promise(resolve => {
          window.poll = next => {
            delete window.poll;
            resolve(Response.json(next));
          };
        });
        if (options?.method === "POST") {
          calls.push({ command: path, args: JSON.parse(options.body) });
          return Response.json({ outcome: { revoked_grants: 1, skipped_grants: 0, aborted_jobs: 0, cleared_sessions: 0 } });
        }
        return Response.json(initial);
      };
    }, state);
  }
  await page.goto(remote ? "http://qa.invalid/approval/index.html" : "http://qa.invalid/");
  const update = async patch => {
    Object.assign(state, patch);
    if (remote) {
      await page.waitForFunction(() => !!window.poll);
      await page.evaluate(data => window.poll(data), state);
      await page.waitForFunction(() => !!window.poll);
    } else {
      await page.evaluate(data => window.renderQA(data), patch);
    }
  };
  if (!remote) await update(state);
  return { page, update, calls: () => page.evaluate(() => window.calls) };
}

for (const remote of [false, true]) {
  const surface = remote ? "remote" : "desktop";
  test(surface + " keeps empty selection through polls and token changes", async t => {
    const { page, update } = await setup(t, remote);
    const toggle = page.locator(remote ? "#timed-switch" : "#auto-exec-switch");
    await toggle.click();
    const selected = page.locator(remote ? '[name="tm-token-choice"]:checked' : '[name="timed-grant-token"]:checked');
    const ack = page.locator(remote ? "#tm-ack-checkbox" : '[role="dialog"] input[type=checkbox]:not([name])');
    await ack.check();
    await selected.click();
    for (const next of [tokens, tokens, tokens.slice(1, 2)]) {
      await update({ tokens: next });
      assert.equal(await selected.count(), 0);
      assert.equal(await ack.isChecked(), false);
    }
    await update({ tokens });
    const choices = page.locator(remote ? '[name="tm-token-choice"]' : '[name="timed-grant-token"]');
    for (const next of [[{ ...tokens[0], enabled: false }, ...tokens.slice(1)], tokens.slice(1)]) {
      await choices.first().click();
      await ack.check();
      await update({ tokens: next });
      assert.equal(await selected.count(), 0);
      assert.equal(await ack.isChecked(), false);
      await update({ tokens });
    }
    assert.equal(await selected.count(), 0);
  });

  test(surface + " requires one explicit choice when moving multiple grants to full", async t => {
    const { page, update } = await setup(t, remote);
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    const choices = page.locator(remote ? '[name="tm-token-choice"]' : '[name="timed-grant-token"]');
    const selected = () => choices.evaluateAll(inputs => inputs.map(input => input.checked));
    const tier = full => remote ? page.locator(full ? "#tm-tier-full" : "#tm-tier-sandbox")
      : page.getByRole("button", { name: full ? "完全放行" : "沙箱内免审批", exact: true });
    const checkboxStyle = () => choices.first().evaluate(el => {
      const style = getComputedStyle(el);
      return [el.type, style.borderWidth, style.borderRadius, style.accentColor];
    });
    const sandbox = await checkboxStyle();
    assert.equal(sandbox[0], "checkbox");
    // Deselect A, then choose B before A. Neither click order nor list order should decide.
    for (const index of [0, 1, 0]) await choices.nth(index).click();
    assert.deepEqual(await selected(), [true, true, false]);
    await tier(true).click();
    assert.deepEqual(await selected(), [false, false, false]);
    await update({ tokens: [...tokens].reverse() });
    assert.deepEqual(await selected(), [false, false, false]);
    await choices.first().click();
    await tier(false).click();
    await update({ tokens });
    await tier(true).click();
    assert.deepEqual(await selected(), [false, false, true]);
    await choices.first().click();
    assert.deepEqual(await selected(), [true, false, false]);
    const full = await checkboxStyle();
    assert.deepEqual(full.slice(0, 3), sandbox.slice(0, 3));
    assert.notEqual(full[3], sandbox[3]);
    await choices.first().click();
    assert.deepEqual(await selected(), [false, false, false]);
    assert.deepEqual((await checkboxStyle()).slice(0, 3), ["checkbox", "0px", "4px"]);
  });

  test(surface + " rejects invalid durations and resets long confirmations", async t => {
    const { page } = await setup(t, remote);
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    const button = (id, name) => remote ? page.locator(id) : page.getByRole("button", { name, exact: true });
    const ack = page.locator(remote ? "#tm-ack-checkbox" : '[role="dialog"] input[type=checkbox]:not([name])');
    const confirm = remote ? page.locator("#tm-confirm-btn") : page.getByRole("dialog").getByRole("button", { name: /^确认/ });
    const long = page.locator(remote ? "#tm-long-confirm-input" : '[aria-labelledby="long-duration-label"]');
    for (const days of [false, true]) {
      await button(days ? "#tm-tier-sandbox" : "#tm-tier-full", days ? "沙箱内免审批" : "完全放行").click();
      await button(days ? "#tm-custom-days-btn" : "#tm-custom-btn", days ? "自定义天数" : "自定义小时").click();
      const input = page.getByRole("spinbutton", { name: /小时|天/ });
      for (const raw of ["", "0", "-1", "1.5", days ? "8" : "25"]) {
        await input.fill(raw);
        assert.equal(await input.inputValue(), raw);
        assert.equal(await input.getAttribute("aria-invalid"), "true");
        await ack.check();
        assert(await confirm.isDisabled());
      }
      for (const raw of days ? ["1", "2", "7"] : ["4", "5", "24"]) {
        await input.fill(raw);
        assert.equal(await input.getAttribute("aria-invalid"), "false");
        assert.equal(await ack.isChecked(), false);
        const required = Number(raw) > (days ? 1 : 4);
        assert.equal(await long.isVisible(), required);
        if (required) {
          assert.equal(await long.inputValue(), "");
          await long.fill(raw);
        }
        await ack.check();
      }
      await page.locator(remote ? '[name="tm-token-choice"]' : '[name="timed-grant-token"]').nth(1).click();
      assert.equal(await long.inputValue(), "");
      assert.equal(await ack.isChecked(), false);
    }
  });

  test(surface + " submits only confirmed valid inputs after refresh", async t => {
    const { page, update, calls } = await setup(t, remote);
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    const ack = page.locator(remote ? "#tm-ack-checkbox" : '[role="dialog"] input[type=checkbox]:not([name])');
    const confirm = remote ? page.locator("#tm-confirm-btn") : page.getByRole("dialog").getByRole("button", { name: /^确认/ });
    await ack.check();
    await (remote ? page.locator("#tm-custom-btn") : page.getByText("自定义小时", { exact: true })).click();
    assert.equal(await ack.isChecked(), false);
    await page.getByRole("spinbutton", { name: /小时/ }).fill("1");
    await ack.check();
    await update({ tokens });
    assert(await ack.isChecked());
    await confirm.click();
    const [{ args }] = await calls();
    assert.deepEqual(remote ? args.token_ids : args.tokenIds, ["A"]);
    assert.equal(remote ? args.duration_sec : args.durationSec, 3600);
  });

  test(surface + " shows risk details without a toggle and keeps grant actions visible", async t => {
    const { page } = await setup(t, remote);
    await page.setViewportSize(remote ? { width: 390, height: 690 } : { width: 480, height: 400 });
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    const confirm = remote ? page.locator("#tm-confirm-btn") : page.getByRole("dialog").getByRole("button", { name: "确认开启" });
    const body = page.locator(remote ? "#timed-modal-backdrop .modal-body" : ".grant-body");
    assert.equal(await body.locator("details").count(), 0);
    const subtitle = page.locator(remote ? "#tm-lead" : '[data-slot="dialog-description"]');
    const mutedColor = await subtitle.evaluate(el => getComputedStyle(el).color);
    await body.getByText("限定在写受限沙箱内").waitFor();
    await body.evaluate(el => { el.scrollTop = el.scrollHeight; });
    await page.getByText("网络请求与高危拦截").waitFor();
    const box = await confirm.boundingBox();
    const content = await body.boundingBox();
    assert(box.y >= content.y + content.height - 1);
    assert(box.y + box.height <= page.viewportSize().height);
    await (remote ? page.locator("#tm-tier-full") : page.getByRole("button", { name: "完全放行", exact: true })).click();
    await body.getByText("网络访问与本机数据读取").waitFor();
    assert.equal(await subtitle.evaluate(el => getComputedStyle(el).color), mutedColor);
    assert.equal(await body.locator("details").count(), 0);
  });

  for (const optIn of [false, true]) {
    test(surface + " revocation needs explicit consent for commands and sessions: " + optIn, async t => {
      const active = { ...grant("A"), running_jobs: 1, active_sessions: 1 };
      const { page, update, calls } = await setup(t, remote, { timed_grants: [active] });
      await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
      const modal = page.getByRole("dialog");
      const abort = modal.getByRole("checkbox", { name: /同时中止/ });
      const sessions = modal.getByRole("checkbox", { name: /同时清除/ });
      assert(!await abort.isChecked());
      assert(!await sessions.isChecked());
      await abort.check();
      await sessions.check();
      await update({ timed_grants: [{ ...active, running_jobs: 2 }] });
      assert(!await abort.isChecked());
      assert(!await sessions.isChecked());
      if (optIn) {
        await abort.check();
        await sessions.check();
      }
      await (remote ? page.locator("#rm-confirm-btn") : modal.getByRole("button", { name: /^收回/ })).click();
      const [{ args }] = await calls();
      assert.equal(remote ? args.abort_running : args.abortRunning, optIn);
      assert.equal(remote ? args.clear_sessions : args.clearSessions, optIn);
      if (remote) await page.getByText("已收回 1 项授权", { exact: true }).waitFor();
    });
  }

  test(surface + " sends grant IDs for both single revoke and select all", async t => {
    const timed_grants = [grant("A"), grant("B")];
    const { page, calls } = await setup(t, remote, { timed_grants });
    const item = remote ? page.locator("#timed-list .btn-ghost").first()
      : page.getByRole("button", { name: "收回授权", exact: true }).first();
    await item.click();
    const first = (await calls())[0].args;
    assert.deepEqual(remote ? first.grant_ids : first.grantIds, ["grant-A"]);
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    await (remote ? page.locator("#rm-confirm-btn") : page.getByRole("button", { name: "收回 2 项授权" })).click();
    const second = (await calls())[1].args;
    assert.deepEqual(remote ? second.grant_ids : second.grantIds, ["grant-A", "grant-B"]);
  });

  test(surface + " selection tracks grants across concurrent additions and renewals", async t => {
    const { page, update, calls } = await setup(t, remote, { timed_grants: [grant("A")] });
    await page.setViewportSize({ width: 480, height: 400 });
    await page.locator(remote ? "#timed-switch" : "#auto-exec-switch").click();
    const choices = page.locator(remote ? "#rm-grant-list input" : '[role="dialog"] input[type=checkbox]');
    await choices.first().waitFor();
    await update({ timed_grants: [grant("A"), grant("B")] });
    assert.equal(await choices.nth(1).isChecked(), false);
    await update({ timed_grants: [{ ...grant("A"), grant_id: "renewed" }] });
    assert.equal(await choices.first().isChecked(), false);
    await choices.first().click();
    await (remote ? page.locator("#rm-confirm-btn") : page.getByRole("button", { name: "收回 1 项授权" })).click();
    const [{ args }] = await calls();
    assert.deepEqual(remote ? args.grant_ids : args.grantIds, ["renewed"]);
  });
}

test("last folder, failed save, and replacement preserve the visible saved scope", async t => {
  const { page, calls, update } = await setup(t);
  const remove = name => page.getByRole("button", { name: "移除目录 " + name }).click();
  await update({ fail: true });
  await remove("two");
  await page.getByText("save failed").waitFor();
  assert.match(await page.getByRole("status").first().innerText(), /one.*two/);
  await update({ fail: false });
  await remove("two");
  assert.deepEqual((await calls()).at(-1).args.policy.roots, { one: "/qa/one" });
  await remove("one");
  await page.getByText(/最后一个文件夹仍在共享/).waitFor();
  assert.equal((await calls()).length, 2);
  await page.locator("#add-directory").click(); // cancelled
  await page.getByText("/qa/one", { exact: true }).waitFor();
  await update({ path: "/qa/replacement" });
  await page.locator("#add-directory").click();
  await remove("one");
  assert.deepEqual((await calls()).at(-1).args.policy.roots, { replacement: "/qa/replacement" });
});

test("empty folder draft, cancelled picker and last disk do not narrow the displayed effective scope", async t => {
  const full = { mode: "full", roots: {}, disks: ["drive-c", "drive-d"],
    search: "all_local", read: "all_local", write: "all_local" };
  const { page, calls, update } = await setup(t, false, { file_access: full });
  await page.locator('input[value="folders"]').click();
  await page.locator("#add-directory").click();
  await page.getByText(/当前仍生效的范围.*C:.*D:/).waitFor();
  await page.getByText("恢复已保存设置").click();
  assert(await page.locator('input[value="full"]').isChecked());
  const disks = page.getByRole("button", { name: "选择磁盘" });
  const uncheck = async name => {
    await disks.click();
    await page.getByRole("menuitemcheckbox", { name }).click();
    await page.keyboard.press("Escape");
  };
  await uncheck("D:");
  assert.deepEqual((await calls()).at(-1).args.policy.disks, ["drive-c"]);
  await uncheck("C:");
  await page.getByText(/未更改磁盘授权/).waitFor();
  assert.equal((await calls()).length, 2);
  assert.equal(await disks.innerText(), "C:");
  await update({ fail: true, path: "/qa/project" });
  await page.locator('input[value="folders"]').click();
  await page.locator("#add-directory").click();
  await page.getByText(/当前仍生效的范围.*C:/).waitFor();
  await page.getByText("恢复已保存设置").click();
  assert.equal(await disks.innerText(), "C:");
});

test("failed sandbox probe disables effective controls and offers a recovery path", async t => {
  const { page, update, calls } = await setup(t, false, {
    exec_enabled: false, exec_available: false, sandbox_backend: "unsupported",
  });
  assert.equal(await page.locator("#exec-enabled-switch").getAttribute("aria-checked"), "false");
  await page.getByText("已暂停", { exact: true }).waitFor();
  assert(!await page.getByText(/Seatbelt/).isVisible());
  await page.getByText("详情", { exact: true }).click();
  await page.getByText(/Seatbelt/).waitFor();
  await page.getByRole("button", { name: "重新检测" }).click();
  assert.deepEqual((await calls()).map(call => call.command), ["recheck_sandbox"]);
  await update({ desktop: { exec_enabled: false } });
  assert.equal(await page.getByText("取消自动恢复").count(), 0);
  await page.getByText("已关闭", { exact: true }).waitFor();
  assert.equal(await page.locator("#auto-exec-switch").count(), 0);
  await update({ platform: "linux" });
  await page.getByText(/bubblewrap/).waitFor();
  await update({ sandbox_backend: "linux_landlock", exec_enabled: true, exec_available: true });
  assert(await page.locator("#auto-exec-switch").isEnabled());
});

async function choose(page, id, name) {
  await page.locator(id).click();
  await page.getByRole("option", { name, exact: true }).click();
}

async function exportFixture(t) {
  const fixture = await setup(t, false, { view: "export", open: false });
  const { page, update } = fixture;
  const show = async (audit, runtime = [], extra = {}) => {
    await update({ open: false });
    await page.evaluate(data => { window.batches = data; }, { audit, runtime });
    await update({ open: true, ...extra });
  };
  const alert = page.getByRole("alertdialog");
  const button = name => page.getByRole("button", { name, exact: true });
  return { ...fixture, alert, show, button };
}

test("read failure discards old results, retry reads disk and total failure cannot export", async t => {
  const { page, alert, show, button, calls } = await exportFixture(t);
  await show([log(1)]);
  await page.getByText(/匹配完成 · 共 1 条/).waitFor();
  await show("reject", "reject");
  await alert.getByText(/目前没有可导出的记录/).waitFor();
  assert.equal(await button("导出可用日志").count(), 0);
  await page.evaluate(rows => { window.batches = { audit: rows, runtime: [] }; }, [log(2)]);
  await button("重试").click();
  await page.getByText(/匹配完成 · 共 1 条/).waitFor();
  const reads = await page.evaluate(() => window.reads.slice(-2));
  assert(reads.every(r => r.command === "read_export_logs" && !r.args.history));
  assert.deepEqual(await calls(), []);
});

test("partial exports require consent and preserve source, query and memory-only entries", async t => {
  const { page, alert, show, button, calls } = await exportFixture(t);
  const unsaved = { ...log(1, "A", 403, "wanted"), persisted: false };
  await show({ error: "disk error", entries: [unsaved, log(2, "B")] }, "reject");
  await alert.getByText(/符合筛选条件的 2 条/).waitFor();
  await button("返回修改").click();
  await choose(page, "#export-token", "A");
  await page.locator("#export-query").fill("wanted");
  await button("导出 (1)").click();
  await alert.getByText(/符合筛选条件的 1 条/).waitFor();
  assert.deepEqual(await calls(), []);
  await button("导出可用日志").click();
  const [save] = await calls();
  assert.equal(save.command, "export_logs");
  assert.equal(save.args.redactPrivate, true);
  assert.equal(JSON.parse(save.args.content).path, "wanted");
  await show([unsaved], []);
  await alert.getByText("部分日志仅保存在内存中").waitFor();
});

test("unrelated category failure does not block export, and save failure supports retry", async t => {
  const { page, alert, show, button, calls } = await exportFixture(t);
  await show([log(1)], "reject");
  await alert.getByText("未能读取").waitFor();
  await page.keyboard.press("Escape");
  await choose(page, "#export-scope", "访问日志");
  await page.evaluate(() => { window.failSave = true; });
  await button("导出 (1)").click();
  await alert.getByText("日志未能保存").waitFor();
  await page.evaluate(() => { window.failSave = false; });
  await button("重新保存").click();
  await alert.waitFor({ state: "hidden" });
  assert.equal((await calls()).length, 2);
  await button("导出 (1)").waitFor();
});

test("late data is ignored and local history is opt-in, filterable and reversible", async t => {
  const { page, update, show, button, alert } = await exportFixture(t);
  await page.evaluate(() => {
    window.batches = { audit: new Promise(resolve => { window.late = resolve; }), runtime: [] };
  });
  await update({ open: true });
  await page.getByText("正在匹配日志…").waitFor();
  await show([]);
  await page.evaluate(old => window.late([old]), log(9));
  await page.getByText(/暂无符合条件的日志/).waitFor();
  assert(await button("导出 (0)").isDisabled());
  await show(Array.from({ length: 1001 }, (_, i) => log(i + 1, "A", 200, i ? "new" : "old")));
  await button("导出 (1000)").waitFor();
  assert.equal(await alert.count(), 0);
  await button("加载更早的日志").click();
  await button("导出 (1001)").waitFor();
  await page.locator("#export-query").fill("old");
  await button("导出 (1)").waitFor();
  await page.locator("#export-history").click();
  await button("导出 (0)").waitFor();
  assert.equal(await page.locator("#export-query").inputValue(), "old");
  await show({ entries: [log(1)], truncated: true, error: null });
  await button("加载更早的日志").click();
  await alert.getByText("部分可用").waitFor();
});

test("large history can be narrowed after the size dialog without submitting oversized content", async t => {
  const { page, show, alert, button, calls } = await exportFixture(t);
  await show([], []);
  await page.evaluate(() => {
    window.batches.audit = Array.from({ length: 2100 }, (_, i) => ({
      kind: "audit", seq: i + 1, persisted: true,
      text: JSON.stringify({ code: 200, path: i ? "x".repeat(8192) : "only-this-entry" }),
    }));
  });
  await page.locator("#export-history").click();
  await button("导出 (2100)").click();
  await alert.getByText("导出文件过大").waitFor();
  assert.deepEqual(await calls(), []);
  await button("返回修改").click();
  await page.locator("#export-query").fill("only-this-entry");
  await button("CSV").click();
  await button("导出 (1)").click();
  const [exported] = await calls();
  assert.equal(exported.args.format, "csv");
  assert.match(exported.args.content, /only-this-entry/);
});

test("missing Muse requires explicit reselection and legacy names cannot match IDs", async t => {
  const { page, update } = await setup(t, false, { view: "export", open: false, tokens: [] });
  await page.evaluate(logs => { window.batches.audit = logs; }, [log(1), log(2, "B"), log(3, null)]);
  await update({ open: true, filter: "id:gone" });
  await page.getByText(/所选 Muse 已不在列表中/).waitFor();
  assert(await page.getByRole("button", { name: "导出 (0)" }).isDisabled());
  await choose(page, "#export-token", "A");
  await page.getByText(/共 1 条日志/).waitFor();
  await choose(page, "#export-token", "A · B");
  await page.getByText(/共 1 条日志/).waitFor();
});

test("paused counts use the current Muse, result, time and query filters", async t => {
  const { page } = await setup(t, false, { view: "logs" });
  await page.getByText(/访问日志和运行日志各取最近 1,000 条/).waitFor();
  await choose(page, "#log-token", "A");
  await choose(page, "#log-result", "错误与警告");
  await choose(page, "#log-time", "今天");
  await page.locator("#log-query").fill("needle");
  await page.getByRole("button", { name: "暂停同步" }).click();
  const old = log(6);
  old.text = JSON.stringify({ ...JSON.parse(old.text), ts: "2000-01-01T00:00:00Z" });
  await page.evaluate(rows => rows.forEach(window.emitLog), [
    log(1), log(2, "B"), log(3, null), log(4, "A", 200), log(5, "A", 403, "other"), old,
  ]);
  await page.getByRole("button", { name: "继续同步 (1)" }).waitFor();
  await page.getByRole("button", { name: "继续同步 (1)" }).click();
  assert.equal(await page.locator(".log-row").count(), 1);
});

for (const range of ["最近 5 分钟", "今天"]) {
  test("paused rows keep their time anchor across " + range, async t => {
    const { page } = await setup(t, false, { view: "logs" });
    await choose(page, "#log-time", range);
    const now = await page.evaluate(() => new Date(2026, 0, 15, 23, 59, 59).getTime());
    const at = (seq, offset, path) => {
      const row = log(seq, "A", 403, path);
      return { ...row, text: JSON.stringify({ ...JSON.parse(row.text), ts: new Date(now + offset).toISOString() }) };
    };
    await page.clock.setFixedTime(new Date(now));
    await page.evaluate(row => window.emitLog(row), at(1, -299000, "previous"));
    const rows = page.locator(".log-row");
    await rows.waitFor();
    await page.getByRole("button", { name: "暂停同步" }).click();
    await page.clock.setFixedTime(new Date(now + 2000));
    await page.evaluate(batch => batch.forEach(window.emitLog), [at(2, -299000, "expired"), at(3, 2000, "current")]);
    const resume = page.getByRole("button", { name: "继续同步 (1)" });
    await resume.waitFor();
    assert.match(await rows.innerText(), /previous/);
    await resume.click();
    assert.match(await rows.innerText(), /current/);
  });
}
