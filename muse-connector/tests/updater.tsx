// Open tests/updater.html through the project Vite server. Only IPC and the startup timer are mocked.
import React, { act, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { mockIPC } from "@tauri-apps/api/mocks";
import { LanguageProvider } from "../src/lib/i18n";
import { useUpdater, type UpdaterModel } from "../src/lib/use-updater";
import { INITIAL_AUTO_CHECK_DELAY_MS } from "../src/lib/updater-schedule";
import type { Snapshot } from "../src/lib/use-bridge";

Object.assign(globalThis, { isTauri: true, IS_REACT_ACT_ENVIRONMENT: true });
let checks = 0;
let reject: (reason: Error) => void;
mockIPC(cmd => {
  if (cmd === "check_updates") {
    checks++;
    return new Promise((_, fail) => { reject = fail; });
  }
}, { shouldMockEvents: true });

let callback: (() => void) | undefined;
let scheduled = 0;
const later = window.setTimeout.bind(window);
const cancel = window.clearTimeout.bind(window);
window.setTimeout = (fn, delay, ...args) => {
  if (delay !== INITIAL_AUTO_CHECK_DELAY_MS) return later(fn, delay, ...args);
  scheduled++;
  callback = fn as () => void;
  return -1;
};
window.clearTimeout = id => {
  if (id === -1) callback = undefined;
  else cancel(id);
};

let model: UpdaterModel;
function View({ snapshot, visible }: { snapshot: Snapshot; visible: boolean }) {
  model = useUpdater(snapshot, visible);
  return <span>{model.phase}</span>;
}
function assert(ok: boolean, message: string) {
  if (!ok) throw new Error(message);
}
async function run() {
  let root = createRoot(document.querySelector("#app")!);
  const render = async (production = true, language: "en" | "ja" = "en", visible = true) => {
    const snapshot = { profile: production ? "production" : "development" } as Snapshot;
    await act(async () => root.render(<StrictMode><LanguageProvider language={language}>
      <View snapshot={snapshot} visible={visible} />
    </LanguageProvider></StrictMode>));
  };
  const fire = async () => { const fn = callback; callback = undefined; await act(async () => fn?.()); };
  await render(true, "en", false);
  assert(!callback, "hidden window scheduled a startup check");
  await render(false);
  assert(!callback, "ineligible profile scheduled an update");
  await render();
  const original = callback;
  const count = scheduled;
  await render();
  await render(true, "ja");
  assert(!!original && callback === original && scheduled === count, "polling or language change reset timer");
  await fire();
  assert(checks === 1, "startup invocation count");
  assert(await model.installUpdate() === false, "installation raced with update check");
  await act(async () => { void model.checkForUpdates(true); void model.checkForUpdates(true); });
  assert(checks === 1, "manual check duplicated startup request");
  await act(async () => reject(new Error("manual feedback")));
  assert(model.phase === "error" && model.errorMessage === "Error: manual feedback", "joined manual error missing");
  await act(async () => { void model.checkForUpdates(true); });
  assert(checks === 2, "manual retry suppressed");
  await act(async () => root.unmount());
  await act(async () => reject(new Error("late")));
  root = createRoot(document.querySelector("#app")!);
  await render();
  await act(async () => root.unmount());
  await fire();
  assert(checks === 2, "unmounted timer invoked IPC");
  root = createRoot(document.querySelector("#app")!);
  await render();
  await act(async () => { void model.checkForUpdates(true); });
  await act(async () => reject(new Error("early manual")));
  await fire();
  assert(checks === 3, "early manual check failed to consume startup check");
  await act(async () => root.unmount());
}
run().then(() => document.querySelector("output")!.textContent = "passed")
  .catch(error => { document.querySelector("output")!.textContent = String(error); });
