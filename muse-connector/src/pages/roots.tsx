import { useEffect, useState } from "react";
import { useLanguage } from "@/lib/i18n";
import FileAccessPanel from "@/components/file-access-panel";
import RemoteApprovalPanel from "@/components/remote-approval-panel";
import TimedGrantDialog from "@/components/timed-grant-dialog";
import TurboDialog from "@/components/turbo-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import type { Confirmation } from "@/components/feedback";
import type { BridgeModel } from "@/lib/use-bridge";

const SESSIONS_PAGE_SIZE = 6;

function formatElapsed(ms: number) {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}`;
}

function formatRemaining(msLeft: number) {
  const totalSec = Math.max(0, Math.ceil(msLeft / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}`;
}

export default function Roots({
  bridge,
  guided,
  guiding,
  onAccessSaved,
  confirm,
  onManageTokens,
  onOpenConnection,
}: {
  bridge: BridgeModel;
  guided: boolean;
  guiding: boolean;
  onAccessSaved: () => void;
  confirm: (value: Confirmation) => void;
  onManageTokens: () => void;
  onOpenConnection?: () => void;
}) {
  const { t } = useLanguage();
  const [timedOpen, setTimedOpen] = useState(false);
  const [turboOpen, setTurboOpen] = useState(false);
  const [sessionPage, setSessionPage] = useState(1);
  const [now, setNow] = useState(() => Date.now());
  const snapshot = bridge.snapshot;
  const timedGrants = snapshot?.timed_grants ?? [];
  const turboGrants = snapshot?.turbo_grants ?? [];
  const totalSessionPages = Math.max(1, Math.ceil((snapshot?.exec_sessions.length ?? 0) / SESSIONS_PAGE_SIZE));

  useEffect(() => {
    setSessionPage((prev) => Math.min(Math.max(1, prev), totalSessionPages));
  }, [totalSessionPages]);

  useEffect(() => {
    if (timedGrants.length === 0 && turboGrants.length === 0) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [timedGrants.length, turboGrants.length]);

  if (!snapshot) return null;

  const busy = !!bridge.busy;
  const execEnabled = snapshot.exec_enabled;
  const execAvailable = snapshot.exec_available;
  const execSessions = snapshot.exec_sessions;
  const safeSessionPage = Math.min(Math.max(1, sessionPage), totalSessionPages);
  const pagedExecSessions = execSessions.slice(
    (safeSessionPage - 1) * SESSIONS_PAGE_SIZE,
    safeSessionPage * SESSIONS_PAGE_SIZE,
  );
  const hasExecTokens = snapshot.agent_tokens.some((tok) => tok.enabled && tok.effective_exec);
  const hasFullAccessToken = snapshot.agent_tokens.some((tok) => tok.enabled && tok.exec_mode === "full_access");
  const hasActiveTimedGrants = timedGrants.length > 0;
  const hasActiveTurbo = turboGrants.length > 0;

  return (
    <div className="page-stack">
      <Card>
        <CardContent className="flex flex-col gap-5">
          <FileAccessPanel bridge={bridge} snapshot={snapshot} guided={guided} onSaved={onAccessSaved} />
        </CardContent>
      </Card>

      {!guided && !guiding && snapshot.exec_supported ? (
        <>
          <Card id="exec-and-remote-approval" tabIndex={-1} className="focus-visible:outline focus-visible:outline-ring">
            <CardHeader>
              <CardTitle>{t("命令授权")}</CardTitle>
            </CardHeader>
            <CardContent className="flex flex-col gap-5">
              {/* 1. Master command execution switch */}
              <div className="flex items-start justify-between gap-3">
                <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <label htmlFor="exec-enabled-switch" className="text-sm font-medium text-foreground">
                      {t("允许 Muse 执行本机命令")}
                    </label>
                    <Badge
                      variant="outline"
                      className={execEnabled ? "border-status-success text-status-success" : undefined}
                    >
                      {execEnabled ? t("默认沙箱") : t("已关闭")}
                    </Badge>
                  </div>
                  <p className="text-caption text-muted-foreground">
                    {t("开启后，Muse 可在已授权的非敏感项目文件夹内调用常见开发工具（如 git、cargo、pnpm、python）以及受控 PowerShell/cmd。命令默认运行在 Windows 写受限沙箱中；首次使用 Shell、安装依赖或请求跳出沙箱时将弹出审批窗确认。")}
                  </p>
                  {execEnabled && hasFullAccessToken ? (
                    <p className="text-caption font-medium text-status-warning" role="status">
                      {t("有令牌处于完全访问模式（无沙箱），其命令不受沙箱限制。")}
                    </p>
                  ) : null}
                  {!snapshot.agent_enabled ? (
                    <div className="flex flex-wrap items-center gap-2 pt-0.5">
                      <span className="text-caption text-status-warning">
                        {t("尚未创建 Muse 专用令牌，请先前往「连接」页创建令牌。")}
                      </span>
                      <Button type="button" size="sm" variant="outline" onClick={onManageTokens}>
                        {t("前往连接页")}
                      </Button>
                    </div>
                  ) : execEnabled && !execAvailable ? (
                    <p className="text-caption text-status-warning" role="status">
                      {t("需要授权可读写的项目目录")}
                    </p>
                  ) : null}
                </div>
                <Switch
                  id="exec-enabled-switch"
                  checked={execEnabled}
                  disabled={busy || !snapshot.agent_enabled}
                  onCheckedChange={(next) => {
                    if (next) {
                      confirm({
                        title: t("开启 Muse 本机命令执行？"),
                        description: t("开启后，持有当前 Muse 专用令牌的请求可在授权项目文件夹内运行开发工具与受控 PowerShell/cmd（默认限制于 Windows 写受限沙箱）。高风险与敏感目录操作仍需本机弹窗确认。开启后请重新复制接入说明发给 Muse。"),
                        action: t("开启命令执行"),
                        execute: async () =>
                          (
                            await bridge.run(
                              t("正在开启命令执行"),
                              "set_exec_enabled",
                              { enabled: true },
                              t("命令执行已开启，可重新复制接入说明发给 Muse"),
                            )
                          ).ok,
                      });
                    } else {
                      void bridge.run(t("正在关闭命令执行"), "set_exec_enabled", { enabled: false }, t("命令执行已关闭"));
                    }
                  }}
                />
              </div>

              {/* Active 4h directory sessions */}
              {execEnabled && execSessions.length > 0 ? (
                <>
                  <Separator />
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-caption text-muted-foreground">
                        {t("本会话已免打扰放行 {0} 项（按 Muse 令牌隔离）", execSessions.length)}
                      </span>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="text-status-error hover:text-status-error"
                        disabled={busy}
                        onClick={() =>
                          void bridge.run(
                            t("正在收回会话授权"),
                            "revoke_exec_sessions",
                            undefined,
                            t("已收回所有项目会话执行授权"),
                          )
                        }
                      >
                        {t("收回会话授权")}
                      </Button>
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {pagedExecSessions.map((session) => (
                        <Badge
                          key={`${session.token_id}:${session.workspace_path}`}
                          variant="outline"
                          className={`max-w-full truncate ${session.expired ? "opacity-60" : ""}`}
                        >
                          {session.token_label} · {session.workspace_path}
                          {session.expired ? ` · ${t("已过期")}` : ""}
                        </Badge>
                      ))}
                    </div>
                    {totalSessionPages > 1 ? (
                      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                        <span className="text-caption text-muted-foreground">
                          {t("第 {0}/{1} 页", safeSessionPage, totalSessionPages)}
                        </span>
                        <div className="flex items-center gap-1.5">
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={safeSessionPage <= 1}
                            onClick={() => setSessionPage((p) => Math.max(1, p - 1))}
                          >
                            {t("上一页")}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={safeSessionPage >= totalSessionPages}
                            onClick={() => setSessionPage((p) => Math.min(totalSessionPages, p + 1))}
                          >
                            {t("下一页")}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </div>
                </>
              ) : null}

              {/* 2. Tiered timed auto-approve (only shown when command execution is enabled) */}
              {execEnabled ? (
                <>
                  <Separator />
                  <div className="flex flex-col gap-5">
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                        <div className="flex flex-wrap items-center gap-2">
                          <label htmlFor="auto-exec-switch" className="text-sm font-medium text-foreground">
                            {t("允许 Muse 自动执行")}
                          </label>
                          <Badge variant="outline" className="border-status-warning text-status-warning">
                            {t("无需审批")}
                          </Badge>
                        </div>
                        <p className="text-caption text-muted-foreground">
                          {t("开启后，指定 Muse 可在限定时间内按档位完成命令执行，无需审批（到期自动收回）")}
                        </p>
                      </div>
                      <Switch
                        id="auto-exec-switch"
                        checked={hasActiveTimedGrants}
                        disabled={busy || (!hasActiveTimedGrants && (!execAvailable || !hasExecTokens))}
                        onCheckedChange={(next) => {
                          if (next) {
                            setTimedOpen(true);
                          } else {
                            void bridge.run(
                              t("正在收回限时免审批"),
                              "revoke_all_timed_auto_approve",
                              { abortRunning: true },
                              t("已收回限时免审批并中止运行中命令"),
                            );
                          }
                        }}
                      />
                    </div>

                    {!hasActiveTimedGrants && !execAvailable ? (
                      <div className="rounded-md border border-status-warning/40 bg-transparent px-3 py-2 text-caption text-status-warning">
                        {t("当前「文件权限」里还没有同时允许「读取」和「写入」的文件夹，命令执行暂不可用。请先在上方勾选写入并保存。")}
                      </div>
                    ) : !hasActiveTimedGrants && !hasExecTokens ? (
                      <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-status-warning/40 bg-transparent px-3 py-2.5">
                        <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-caption">
                          <span className="font-medium text-status-warning">{t("尚未为 Muse 令牌开启命令权限")}</span>
                          <span className="text-muted-foreground">
                            {t("请前往「连接」页，点对应 Muse 令牌的「编辑」，勾选「命令执行」并保存，回到这里即可开启。")}
                          </span>
                        </div>
                        <Button type="button" size="sm" variant="outline" onClick={onManageTokens}>
                          {t("前往连接页")}
                        </Button>
                      </div>
                    ) : null}

                    {hasActiveTimedGrants ? (
                      <div className="flex flex-col gap-2">
                        {timedGrants.map((grant) => (
                          <div
                            key={grant.grant_id}
                            className="flex min-h-11 flex-wrap items-center justify-between gap-2 rounded-md border border-border py-2 pl-3 pr-2"
                          >
                            <div className="flex flex-wrap items-center gap-2 font-mono">
                              <span className="text-caption text-foreground">{grant.token_label}</span>
                              <span className="text-xs text-foreground/90">
                                {grant.tier === "full" ? t("完全放行") : t("沙箱内免审批")}
                              </span>
                              <span className="text-xs text-foreground/90">·</span>
                              <span className="text-xs tabular-nums text-foreground/90">
                                {t("剩余 {0}", formatRemaining(grant.expires_at_ms - now))}
                              </span>
                            </div>
                            <Button
                              size="sm"
                              variant="ghost"
                              disabled={busy}
                              onClick={() =>
                                void bridge.run(
                                  t("正在收回限时免审批"),
                                  "revoke_timed_auto_approve",
                                  { tokenId: grant.token_id, abortRunning: true },
                                  t("已收回限时免审批并中止运行中命令"),
                                )
                              }
                            >
                              {t("收回授权")}
                            </Button>
                          </div>
                        ))}
                      </div>
                    ) : null}
                  </div>
                </>
              ) : null}

              {/* 2b. Turbo mode: untimed auto-approve grant (temporary path, persisted until revoked) */}
              {execEnabled ? (
                <>
                  <Separator />
                  <div className="flex flex-col gap-5">
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                        <div className="flex flex-wrap items-center gap-2">
                          <label htmlFor="turbo-switch" className="text-sm font-medium text-foreground">
                            {t("Turbo 模式")}
                          </label>
                          <Badge variant="outline" className="border-status-error text-status-error">
                            {t("无时间上限")}
                          </Badge>
                          <Badge variant="outline">{t("临时授权路径")}</Badge>
                        </div>
                        <p className="text-caption text-muted-foreground">
                          {t("开启后，指定 Muse 的全部命令（含高风险与非沙箱）直接执行、无需审批，直至手动关闭；授权会保存，重启后仍然有效")}
                        </p>
                      </div>
                      <Switch
                        id="turbo-switch"
                        checked={hasActiveTurbo}
                        disabled={busy || (!hasActiveTurbo && (!execAvailable || !hasExecTokens))}
                        onCheckedChange={(next) => {
                          if (next) {
                            setTurboOpen(true);
                          } else {
                            void bridge.run(
                              t("正在关闭 Turbo 模式"),
                              "revoke_all_turbo",
                              { abortRunning: true },
                              t("已关闭 Turbo 模式并中止运行中命令"),
                            );
                          }
                        }}
                      />
                    </div>

                    {hasActiveTurbo ? (
                      <div className="flex flex-col gap-2">
                        {turboGrants.map((grant) => (
                          <div
                            key={grant.grant_id}
                            className="flex min-h-11 flex-wrap items-center justify-between gap-2 rounded-md border border-status-error/50 py-2 pl-3 pr-2"
                          >
                            <div className="flex flex-wrap items-center gap-2 font-mono">
                              <span className="text-caption text-foreground">{grant.token_label}</span>
                              <span className="text-xs text-status-error">{t("Turbo 开启中")}</span>
                              <span className="text-xs text-foreground/90">·</span>
                              <span className="text-xs tabular-nums text-foreground/90">
                                {t("已持续 {0}", formatElapsed(now - grant.started_at_ms))}
                              </span>
                              <span className="text-xs text-foreground/90">·</span>
                              <span className="text-xs tabular-nums text-foreground/90">
                                {t("已放行 {0} 条命令", grant.jobs_approved)}
                              </span>
                            </div>
                            <Button
                              size="sm"
                              variant="ghost"
                              disabled={busy}
                              onClick={() =>
                                void bridge.run(
                                  t("正在关闭 Turbo 模式"),
                                  "revoke_turbo",
                                  { tokenId: grant.token_id, abortRunning: true },
                                  t("已关闭 Turbo 模式并中止运行中命令"),
                                )
                              }
                            >
                              {t("关闭 Turbo")}
                            </Button>
                          </div>
                        ))}
                      </div>
                    ) : null}
                  </div>
                </>
              ) : null}

              {/* 2c. Full access: standing per-token mode (permanent path) */}
              {execEnabled ? (
                <>
                  <Separator />
                  <div className="flex flex-col gap-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-medium text-foreground">{t("完全访问（按令牌模式）")}</span>
                      <Badge variant="outline" className="border-status-warning text-status-warning">
                        {t("永久 · 按令牌")}
                      </Badge>
                    </div>
                    <p className="text-caption text-muted-foreground">
                      {t("完全访问保存在令牌上：该令牌的命令不经沙箱直接运行，重启后仍然有效，直至您手动改回沙箱模式。是否弹出审批由 Turbo 决定，与模式无关：Turbo 是可随时开启/关闭的临时授权，完全访问是令牌的常驻模式。")}
                    </p>
                    <div className="flex flex-col gap-1.5">
                      {snapshot.agent_tokens.filter((tok) => tok.scopes.exec).map((tok) => (
                        <div key={tok.id} className="flex flex-wrap items-center gap-2">
                          <span className="text-caption text-foreground">
                            {tok.muse_name ?? tok.note ?? tok.token_hint}
                          </span>
                          {tok.exec_mode === "full_access" ? (
                            <Badge variant="destructive">{t("完全访问 · 无沙箱")}</Badge>
                          ) : (
                            <Badge variant="secondary">{t("沙箱模式")}</Badge>
                          )}
                          {turboGrants.some((g) => g.token_id === tok.id) ? (
                            <Badge variant="outline" className="border-status-error text-status-error">{t("Turbo 开启中")}</Badge>
                          ) : null}
                        </div>
                      ))}
                      <p className="text-caption text-muted-foreground">
                        {t("在「连接」页的令牌行或编辑器中，可为每个令牌切换这两种模式。")}
                      </p>
                    </div>
                  </div>
                </>
              ) : null}
            </CardContent>
          </Card>

          {/* 3. Cross-device remote approval console (independent card) */}
          <RemoteApprovalPanel
            bridge={bridge}
            confirm={confirm}
            execEnabled={execEnabled}
            onOpenConnection={onOpenConnection ?? onManageTokens}
          />
        </>
      ) : null}

      <TimedGrantDialog open={timedOpen} onOpenChange={setTimedOpen} bridge={bridge} />
      <TurboDialog open={turboOpen} onOpenChange={setTurboOpen} bridge={bridge} />
    </div>
  );
}
