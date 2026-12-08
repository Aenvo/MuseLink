import { useCallback, useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import { useLanguage } from "@/lib/i18n";
import type { Snapshot } from "@/lib/use-bridge";
import {
  resolvePhaseAfterSilentFailure,
  type UpdaterVisualPhase,
} from "@/lib/updater-schedule";

export const RELEASES_URL = "https://github.com/Aenvo/MuseLink/releases/latest";

export interface UpdateCheckResult {
  configured: boolean;
  available: boolean;
  current_version: string;
  version: string | null;
  notes: string | null;
  date: string | null;
  can_install_in_app: boolean;
  install_kind: string;
  releases_url: string;
  message: string | null;
}

export interface UpdateStateSnapshot {
  result: UpdateCheckResult | null;
  open_prompt: boolean;
}

export interface UpdateProgress {
  stage: "downloading" | "verifying" | "installing" | string;
  downloaded: number;
  total: number | null;
}

export type UpdatePhase = UpdaterVisualPhase;

export function useUpdater(
  snapshot: Snapshot | null,
  windowVisible: boolean,
  onOpenPrompt?: () => void,
) {
  const { t, diagnostic } = useLanguage();
  const [phase, setPhase] = useState<UpdatePhase>("idle");
  const [result, setResult] = useState<UpdateCheckResult | null>(null);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const tRef = useRef(t);
  tRef.current = t;
  const diagnosticRef = useRef(diagnostic);
  diagnosticRef.current = diagnostic;
  const onOpenPromptRef = useRef(onOpenPrompt);
  onOpenPromptRef.current = onOpenPrompt;

  const inFlightCheckRef = useRef(false);
  const inFlightPromiseRef = useRef<Promise<void> | null>(null);
  const manualRequestRef = useRef(false);
  const installingRef = useRef(false);
  const hasKnownUpdateRef = useRef(false);
  const hasResultRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const applyCheckResult = useCallback((checked: UpdateCheckResult, isManual: boolean) => {
    if (!mountedRef.current || installingRef.current) return;
    const available = Boolean(checked.available && checked.version);
    hasKnownUpdateRef.current = available;
    hasResultRef.current = true;
    setResult(checked);
    if (available) {
      setPhase("available");
      setErrorMessage(null);
      if (isManual) setDismissedVersion(null);
    } else {
      setPhase("up-to-date");
      setErrorMessage(null);
      if (isManual) toast.success(tRef.current("当前已是最新版本"));
    }
  }, []);

  const syncStateFromBackend = useCallback(async (consumePrompt: boolean) => {
    if (!isTauri()) return;
    try {
      const state = await invoke<UpdateStateSnapshot>("get_update_state", { consumePrompt });
      if (!mountedRef.current) return;
      if (state.result) {
        applyCheckResult(state.result, false);
      }
      if (state.open_prompt) {
        setDismissedVersion(null);
        onOpenPromptRef.current?.();
      }
    } catch {
      // 后台状态同步失败时保持现有界面，等待后续事件或手动检查
    }
  }, [applyCheckResult]);

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    void syncStateFromBackend(true);
    const subscriptions = Promise.allSettled([
      listen<UpdateProgress>("update-progress", ({ payload }) => {
        if (disposed || !payload || typeof payload !== "object") return;
        setProgress(payload);
        if (payload.stage === "verifying") setPhase("verifying");
        else if (payload.stage === "installing") setPhase("installing");
        else setPhase("downloading");
      }),
      listen<UpdateCheckResult>("update-status-changed", ({ payload }) => {
        if (disposed || !payload || typeof payload !== "object") return;
        applyCheckResult(payload, false);
      }),
      listen("update-open-prompt", () => {
        if (disposed) return;
        void syncStateFromBackend(true);
      }),
    ]).then(results => results.flatMap(r => r.status === "fulfilled" ? [r.value] : []));
    return () => {
      disposed = true;
      void subscriptions.then(stops => stops.forEach(stop => stop()));
    };
  }, [applyCheckResult, syncStateFromBackend]);

  useEffect(() => {
    if (!isTauri() || !windowVisible) return;
    void syncStateFromBackend(true);
  }, [windowVisible, syncStateFromBackend]);

  const checkForUpdates = useCallback(async (manual: boolean) => {
    if (!isTauri() || installingRef.current) return;
    if (inFlightCheckRef.current) {
      if (manual) {
        // 静默检查在途时用户点击手动检查，直接复用在途请求并升级为手动反馈
        manualRequestRef.current = true;
        setPhase("checking");
        setErrorMessage(null);
        await inFlightPromiseRef.current;
      }
      return;
    }

    inFlightCheckRef.current = true;
    manualRequestRef.current = manual;
    if (manual) {
      setPhase("checking");
      setErrorMessage(null);
    }

    const task = (async () => {
      try {
        const checked = await invoke<UpdateCheckResult>("check_updates");
        applyCheckResult(checked, manualRequestRef.current);
      } catch (error) {
        if (!mountedRef.current || installingRef.current) return;
        const isManual = manualRequestRef.current;
        if (isManual) {
          setPhase("error");
          setErrorMessage(diagnosticRef.current(String(error)));
        } else {
          // 启动或后台静默复查失败时不打扰用户，也绝不擦除此前已确认的新版本提示
          setPhase(previous => resolvePhaseAfterSilentFailure(previous, hasKnownUpdateRef.current));
        }
      } finally {
        inFlightCheckRef.current = false;
        manualRequestRef.current = false;
        inFlightPromiseRef.current = null;
      }
    })();

    inFlightPromiseRef.current = task;
    await task;
  }, [applyCheckResult]);

  const autoCheckEligible = Boolean(
    snapshot && (
      snapshot.profile === "production"
      || snapshot.in_app_update_supported
      || snapshot.auto_update_check_enabled
    ),
  );

  // 网络恢复且此前尚无任何更新检查结果时，在前端辅助触发一次静默复查；常规定时巡检由 Rust 后端在后台持续调度。
  useEffect(() => {
    if (!isTauri() || !autoCheckEligible || !windowVisible) return;
    const onOnline = () => {
      if (!hasResultRef.current && !inFlightCheckRef.current && !installingRef.current) {
        void checkForUpdates(false);
      }
    };
    window.addEventListener("online", onOnline);
    return () => {
      window.removeEventListener("online", onOnline);
    };
  }, [autoCheckEligible, windowVisible, checkForUpdates]);

  const installUpdate = useCallback(async () => {
    if (!isTauri() || installingRef.current) return false;
    installingRef.current = true;
    setErrorMessage(null);
    setProgress({ stage: "downloading", downloaded: 0, total: null });
    setPhase("downloading");
    try {
      // 若恰好有后台静默检查在途，先等其结束（installingRef 会阻止其覆盖界面状态），避免与安装竞态。
      if (inFlightPromiseRef.current) {
        await inFlightPromiseRef.current.catch(() => undefined);
      }
      if (!mountedRef.current) {
        installingRef.current = false;
        return false;
      }
      await invoke("install_update");
      // Windows NSIS passive 模式会在 Rust 侧自动退出并拉起安装器重启；
      // 若命令正常返回，保持 installing 态等待进程交接。
      if (mountedRef.current) setPhase("installing");
      return true;
    } catch (error) {
      installingRef.current = false;
      if (mountedRef.current) {
        setPhase("error");
        setErrorMessage(diagnosticRef.current(String(error)));
      }
      return false;
    }
  }, []);

  const openReleases = useCallback(async () => {
    try {
      await openUrl(result?.releases_url ?? RELEASES_URL);
    } catch {
      toast.error(tRef.current("无法打开发布页面，请稍后重试。"));
    }
  }, [result?.releases_url]);

  const dismissNotice = useCallback(() => {
    if (result?.version) setDismissedVersion(result.version);
  }, [result?.version]);

  const busy = phase === "checking" || phase === "downloading" || phase === "verifying" || phase === "installing";
  const hasUpdate = Boolean(result?.available && result.version);
  const noticeVisible = Boolean(
    hasUpdate
    && result?.version
    && dismissedVersion !== result.version
    && (phase === "available" || phase === "downloading" || phase === "verifying" || phase === "installing"),
  );

  return {
    phase,
    result,
    progress,
    errorMessage,
    busy,
    hasUpdate,
    noticeVisible,
    checkForUpdates,
    installUpdate,
    openReleases,
    dismissNotice,
  };
}

export type UpdaterModel = ReturnType<typeof useUpdater>;
