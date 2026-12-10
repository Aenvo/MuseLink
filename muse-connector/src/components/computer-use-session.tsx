import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { Monitor } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";
import { Field, FieldLabel } from "@/components/ui/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useLanguage } from "@/lib/i18n";

type Mode = "view" | "control";

interface Session {
  session_id: string;
  requester: string;
  token_hint: string;
  purpose: string;
  status: "awaiting_approval" | "active";
  remaining_seconds: number;
  mode: Mode | null;
  screenshot_allowed: boolean;
  window_title: string | null;
  application: string | null;
  pending_action: DesktopAction | null;
}

const actionLabels = {
  click: "点击控件",
  set_value: "设置控件值",
  check: "勾选控件",
  uncheck: "取消勾选",
} as const;

interface DesktopAction {
  id: string;
  requester: string;
  token_hint: string;
  application: string;
  window_title: string;
  window_handle: string;
  process_id: number;
  control: string;
  role: string;
  operation: keyof typeof actionLabels;
  value_preview: string | null;
  expected_text: string | null;
  remaining_seconds: number;
}

interface WindowChoice {
  id: string;
  title: string;
  application: string;
  process_id: number;
  position: string | null;
}

const errorLabels = {
  computer_use_engine_unavailable: "桌面协助需要 Windows x64 版 agent-desktop 1.4.0。",
  computer_use_engine_interrupted: "暂时无法读取窗口。请刷新后重试。",
  desktop_not_interactive: "请先解锁并返回 Windows 桌面。",
  window_changed: "窗口已变化，请刷新并重新选择。",
  reference_stale_or_action_unavailable: "这条桌面请求已失效，请让 Muse 重新读取窗口。",
  computer_use_busy: "桌面协助正忙，请稍后重试。",
} as const;

function errorLabel(error: unknown) {
  return errorLabels[error as keyof typeof errorLabels] ?? "操作未完成";
}

function DesktopApproval({ session }: { session: Session }) {
  const { t } = useLanguage();
  const [windows, setWindows] = useState<WindowChoice[] | null>(null);
  const [selected, setSelected] = useState("");
  const [mode, setMode] = useState<Mode>("view");
  const [allowScreenshot, setAllowScreenshot] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const sessionId = session.session_id;

  async function refresh() {
    setBusy(true);
    setSelected("");
    setWindows(null);
    setError(null);
    try {
      setWindows(await invoke<WindowChoice[]>("computer_use_windows", { sessionId }));
    } catch (error) {
      setError(error);
    } finally {
      setBusy(false);
    }
  }

  async function selectWindow(choice: string) {
    setBusy(true);
    setSelected("");
    setError(null);
    try {
      await invoke("select_computer_use_window", { sessionId, choice });
      setSelected(choice);
    } catch (error) {
      setError(error);
    } finally {
      setBusy(false);
    }
  }

  async function decide(allow: boolean) {
    setBusy(true);
    setError(null);
    try {
      await invoke(allow ? "approve_computer_use" : "end_computer_use",
        allow ? { sessionId, choice: selected, mode, allowScreenshot } : { sessionId });
    } catch (error) {
      setError(error);
      if (error === "window_changed") setSelected("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open>
      <DialogContent showCloseButton={false} onEscapeKeyDown={event => event.preventDefault()}
        onPointerDownOutside={event => event.preventDefault()} className="grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)_auto] gap-4 overflow-hidden">
        <DialogHeader className="gap-2">
          <DialogTitle>{t("允许 Muse 查看或操作一个窗口？")}</DialogTitle>
          <DialogDescription className="[overflow-wrap:anywhere]">
            {t("请求来自 {0}", session.requester)}
            {" · "}{session.token_hint}
            {" · "}{t("剩余 {0} 秒", session.remaining_seconds)}
          </DialogDescription>
        </DialogHeader>
        <div className="flex min-h-0 min-w-0 flex-col gap-4 overflow-x-hidden overflow-y-auto p-1 [&>*]:shrink-0">
          <p className="max-h-24 overflow-y-auto rounded-md border p-3 text-sm [overflow-wrap:anywhere]" dir="auto">
            {session.purpose}
          </p>
          <Field className="min-w-0">
            <FieldLabel htmlFor="desktop-target">{t("授权窗口")}</FieldLabel>
            <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-2">
              <Select value={selected} onValueChange={choice => void selectWindow(choice)} disabled={busy || !windows?.length}>
                <SelectTrigger id="desktop-target"
                  className="min-h-10 w-full min-w-0 py-2 text-left data-[size=default]:h-auto [&>[data-slot=select-value]]:min-w-0 [&>[data-slot=select-value]]:line-clamp-none">
                  <SelectValue placeholder={t("选择窗口")} />
                </SelectTrigger>
                <SelectContent position="popper" align="start"
                  className="w-(--radix-select-trigger-width) min-w-0 max-w-(--radix-select-content-available-width)">
                  {windows?.map(window => {
                    const label = [window.title || window.application, window.application, window.process_id, window.position]
                      .filter(part => part != null)
                      .join(" · ");
                    return (
                      <SelectItem key={window.id} value={window.id}>
                        <span className="line-clamp-3 min-w-0 whitespace-normal [overflow-wrap:anywhere]" title={label}>
                          {label}
                        </span>
                      </SelectItem>
                    );
                  })}
                </SelectContent>
              </Select>
              <Button type="button" variant="outline" onClick={() => void refresh()} disabled={busy}>
                {t(windows ? "刷新窗口列表" : "读取窗口列表")}
              </Button>
            </div>
            {windows?.length === 0 && <p className="text-sm text-muted-foreground">{t("没有可授权的窗口。")}</p>}
          </Field>
          <Field>
            <FieldLabel htmlFor="desktop-mode">{t("桌面权限")}</FieldLabel>
            <Select value={mode} onValueChange={value => setMode(value as Mode)} disabled={busy}>
              <SelectTrigger id="desktop-mode" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="view">{t("仅查看控件")}</SelectItem>
                <SelectItem value="control">{t("查看和操作控件")}</SelectItem>
              </SelectContent>
            </Select>
          </Field>
          <Field className="min-w-0">
            <div className="flex items-center justify-between gap-3">
              <FieldLabel htmlFor="desktop-screenshot">{t("允许 Muse 查看窗口截图")}</FieldLabel>
              <Switch id="desktop-screenshot" className="shrink-0" checked={allowScreenshot}
                onCheckedChange={setAllowScreenshot} disabled={busy} aria-describedby="desktop-screenshot-description" />
            </div>
            <p id="desktop-screenshot-description" className="text-sm text-muted-foreground">
              {t("Muse 可以按需查看所选窗口当前显示的内容，包括可见的敏感信息。")}
            </p>
          </Field>
          {mode === "control" && <p className="text-sm text-muted-foreground">{t("每项操作需要单独批准。")}</p>}
          {error != null && <p className="text-sm text-status-error" role="alert">{t(errorLabel(error))}</p>}
        </div>
        <DialogFooter className="flex-row flex-wrap justify-end">
          <Button variant="outline" disabled={busy} onClick={() => void decide(false)}>{t("拒绝")}</Button>
          <Button disabled={!selected || busy || session.remaining_seconds <= 0} onClick={() => void decide(true)}>
            {t("允许 10 分钟")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function DesktopActionDialog({ action }: { action: DesktopAction }) {
  const { t } = useLanguage();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  async function decide(allow: boolean) {
    setBusy(true);
    setError(null);
    try {
      await invoke("decide_computer_use_action", { approvalId: action.id, allow });
    } catch (failure) {
      setError(failure);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open>
      <DialogContent showCloseButton={false} onEscapeKeyDown={event => event.preventDefault()}
        onPointerDownOutside={event => event.preventDefault()} className="min-w-0 overflow-hidden">
        <DialogHeader>
          <DialogTitle>{t("批准一项桌面操作？")}</DialogTitle>
          <DialogDescription className="[overflow-wrap:anywhere]">
            {t("请求来自 {0}", action.requester)} · {action.token_hint} · {t("剩余 {0} 秒", action.remaining_seconds)}
          </DialogDescription>
        </DialogHeader>
        <dl className="grid max-h-[55vh] min-w-0 gap-2 overflow-y-auto text-sm [overflow-wrap:anywhere]">
          <dt className="text-muted-foreground">{t("授权窗口")}</dt>
          <dd dir="auto">{action.window_title || action.application} · {action.application} · {action.process_id} / {action.window_handle}</dd>
          <dt className="text-muted-foreground">{t("控件")}</dt>
          <dd dir="auto">{action.control || action.role}</dd>
          <dt className="text-muted-foreground">{t(actionLabels[action.operation])}</dt>
          {action.value_preview != null && <dd><pre className="whitespace-pre-wrap" dir="ltr">{action.value_preview}</pre></dd>}
          {action.expected_text != null && <>
            <dt className="text-muted-foreground">{t("预期显示的文字")}</dt>
            <dd dir="auto">{action.expected_text}</dd>
          </>}
        </dl>
        {error != null && <p className="text-sm text-status-error" role="alert">{t(errorLabel(error))}</p>}
        <DialogFooter className="flex-row flex-wrap justify-end">
          <Button variant="outline" disabled={busy} onClick={() => void decide(false)}>{t("拒绝")}</Button>
          <Button disabled={busy || action.remaining_seconds <= 0} onClick={() => void decide(true)}>
            {t("仅允许本次")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export default function ComputerUseSession({
  approvalBlocked,
  remoteOnly = false,
}: {
  approvalBlocked: boolean;
  remoteOnly?: boolean;
}) {
  const { t } = useLanguage();
  const [session, setSession] = useState<Session | null>(null);
  const [ending, setEnding] = useState(false);

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let revision = 0;
    const refresh = async () => {
      const current = ++revision;
      try {
        const next = await invoke<Session | null>("computer_use_state");
        if (!disposed && current === revision) setSession(next);
      } catch {
        // The next window event or active-session refresh covers a failed poll.
      }
    };
    const subscription = listen("computer-use-changed", () => void refresh());
    void subscription.then(() => { if (!disposed) void refresh(); });
    const interval = session ? window.setInterval(() => void refresh(), 1000) : null;
    return () => {
      disposed = true;
      if (interval !== null) window.clearInterval(interval);
      void subscription.then(unlisten => unlisten()).catch(() => {});
    };
  }, [session?.session_id]);

  if (!session) return null;
  if (session.status === "awaiting_approval") {
    return approvalBlocked ? null : <DesktopApproval key={session.session_id} session={session} />;
  }

  async function end(sessionId: string) {
    setEnding(true);
    try {
      await invoke("end_computer_use", { sessionId });
    } catch (error) {
      toast.error(t(errorLabel(error)));
    } finally {
      setEnding(false);
    }
  }

  return (
    <>
    {!approvalBlocked && !remoteOnly && session.pending_action && <DesktopActionDialog key={session.pending_action.id} action={session.pending_action} />}
    <div className="app-shell flex shrink-0 items-center justify-between gap-2 border-b bg-muted/40 py-2 text-sm">
      <div className="min-w-0">
        <div className="flex min-w-0 items-center gap-2">
          <Monitor className="size-4 shrink-0" aria-hidden="true" />
          <span className="truncate" title={session.window_title ?? undefined}>
            {session.requester} · {session.window_title || session.application}
          </span>
        </div>
        <div className="text-caption text-muted-foreground">
          {t(session.mode === "view" ? "仅查看控件" : "查看和操作控件")}
          {session.screenshot_allowed && <>{" · "}{t("已允许截图")}</>}
          {" · "}{t("剩余 {0} 秒", session.remaining_seconds)}
        </div>
      </div>
      <Button size="sm" variant="outline" disabled={ending} onClick={() => void end(session.session_id)}>
        {t("结束桌面协助")}
      </Button>
    </div>
    </>
  );
}
