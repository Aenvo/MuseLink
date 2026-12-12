// Browser-only fixture. Nothing reaches native IPC, a real service, or a user profile.
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import Roots from "@/pages/roots";
import Logs from "@/pages/logs";
import ClearLogsDialog from "@/components/clear-logs-dialog";
import LogExportDialog from "@/components/log-export-dialog";
import { TooltipProvider } from "@/components/ui/tooltip";
import { LanguageProvider } from "@/lib/i18n";
import "@/index.css";

const root = createRoot(document.getElementById("root"));
const listeners = {};
window.isTauri = true;
window.calls = [];
window.reads = [];
window.batches = { audit: [], runtime: [] };
window.__TAURI_INTERNALS__ = {
  transformCallback: fn => fn,
  async invoke(command, args) {
    if (command === "plugin:event|listen") {
      listeners[args.event] = args.handler;
      return 1;
    }
    if (command === "list_local_disks") return ["drive-c", "drive-d"];
    if (command === "get_logs" || command === "read_export_logs") {
      window.reads.push({ command, args });
      const entries = await window.batches[args.kind];
      if (entries === "reject") throw new Error("read failed");
      if (!Array.isArray(entries)) return entries;
      return { entries, last_seq: entries.at(-1)?.seq ?? 0, gap: false, error: null };
    }
    if (command === "export_logs") {
      window.calls.push({ command, args });
      if (window.failSave) throw new Error("Disk full");
      return null;
    }
    throw new Error(command);
  },
};
window.emitLog = payload => listeners["bridge-log"]({ payload });

const state = {
  view: "roots", open: true, tokens: [], timed_grants: [],
  file_access: { mode: "folders", roots: { one: "/qa/one", two: "/qa/two" },
    search: "folders", read: "folders", write: "folders" },
};
window.renderQA = (patch) => {
  Object.assign(state, patch);
  const bridge = {
    snapshot: {
      profile: "development", platform: "macos", desktop: { exec_enabled: true },
      agent_enabled: true, exec_available: true, exec_enabled: true, exec_supported: true,
      exec_sessions: [], ...state, agent_tokens: state.tokens,
    },
    windowVisible: true,
    async run(_, command, args) {
      window.calls.push({ command, args });
      if (command === "pick_directory") return { ok: true, data: state.path ?? null };
      if (command === "save_file_access") {
        if (state.fail) return { ok: false, error: "save failed" };
        window.renderQA({ file_access: args.policy });
      }
      if (command === "clear_logs") {
        return { ok: true, data: { removed: state.clearRemoved ?? 2 } };
      }
      return { ok: true, data: { revoked_grants: 1, skipped_grants: 0, aborted_jobs: 0, cleared_sessions: 0 } };
    },
  };
  flushSync(() => root.render(
    <LanguageProvider language="zh-CN">
      <TooltipProvider>
        {state.view === "logs" ? (
          <>
            <Logs
              selected
              bridge={bridge}
              onOpenClearLogs={() => window.renderQA({ clearOpen: true, clearDefaultScope: "deleted_muses" })}
            />
            <ClearLogsDialog
              open={Boolean(state.clearOpen)}
              onOpenChange={clearOpen => window.renderQA({ clearOpen })}
              bridge={bridge}
              defaultScope={state.clearDefaultScope ?? "all"}
            />
          </>
        ) :
          state.view === "export" ? <LogExportDialog open={state.open} bridge={bridge}
            onOpenChange={open => window.renderQA({ open })} initialTokenFilter={state.filter} /> :
            <Roots bridge={bridge} />}
      </TooltipProvider>
    </LanguageProvider>,
  ));
};
