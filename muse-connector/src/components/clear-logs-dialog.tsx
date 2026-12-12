import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { useLanguage } from "@/lib/i18n";
import { Notice } from "@/components/feedback";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { BridgeModel } from "@/lib/use-bridge";

export type ClearLogsScope = "deleted_muses" | "all";

type ClearLogsOutcome = {
  removed: number;
};

export default function ClearLogsDialog({
  open,
  onOpenChange,
  bridge,
  defaultScope = "all",
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  bridge: BridgeModel;
  defaultScope?: ClearLogsScope;
}) {
  const { t, diagnostic } = useLanguage();
  const [scope, setScope] = useState<ClearLogsScope>(defaultScope);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setScope(defaultScope);
    setError(null);
  }, [open, defaultScope]);

  const loaded = bridge.snapshot?.token_store_state === "loaded" && !bridge.snapshot.setup_error;
  const [verified, setVerified] = useState(false);
  useEffect(() => {
    setVerified(false);
    if (!open || !loaded) return;
    let current = true;
    void invoke<boolean>("can_prune_audit").then(ok => {
      if (current) setVerified(ok);
    }).catch(() => {});
    return () => { current = false; };
  }, [open, loaded, bridge.snapshot?.agent_token_version]);
  const trusted = loaded && verified;
  const blocked = scope === "deleted_muses" && !trusted;
  const busy = submitting || !!bridge.busy;

  const handleConfirm = async () => {
    if (blocked) return;
    setSubmitting(true);
    setError(null);
    const res = await bridge.run<ClearLogsOutcome>(t("正在清除日志"), "clear_logs", { scope });
    setSubmitting(false);
    if (!res.ok) {
      setError(res.error);
      return;
    }
    if (scope === "all") {
      toast.success(t("日志已清除"));
    } else if ((res.data?.removed ?? 0) > 0) {
      toast.success(t("已清除 {0} 条已删除 Muse 的历史日志", res.data.removed));
    } else {
      toast.info(t("未发现已删除 Muse 的历史日志"));
    }
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!busy) onOpenChange(next); }}>
      <DialogContent
        className="flex max-h-[90dvh] flex-col gap-4 overflow-hidden rounded-2xl border-border bg-card p-6 sm:max-w-[460px]"
        showCloseButton={!busy}
      >
        <DialogHeader className="gap-1.5">
          <DialogTitle className="text-[17px] leading-6 font-bold text-foreground">
            {t("清除日志")}
          </DialogTitle>
          <DialogDescription className="text-caption leading-[21px] text-muted-foreground">
            {t("请选择要清除的日志范围，此操作不可恢复。")}
          </DialogDescription>
        </DialogHeader>

        <div className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-y-auto pr-1" role="radiogroup" aria-label={t("清除日志")}>
          <label
            className={`flex cursor-pointer items-start gap-3 rounded-xl border p-3.5 transition-colors ${
              scope === "deleted_muses"
                ? "border-ring/80 bg-accent/60"
                : "border-border bg-transparent hover:bg-accent/40"
            }`}
          >
            <input
              type="radio"
              name="clear-logs-scope"
              value="deleted_muses"
              checked={scope === "deleted_muses"}
              disabled={busy || !trusted}
              onChange={() => setScope("deleted_muses")}
              className="mt-0.5 size-4 shrink-0 cursor-pointer accent-checkbox-info"
            />
            <div className="flex min-w-0 flex-col gap-1">
              <span className="text-sm font-medium text-foreground">
                {t("仅清除已删除 Muse 的日志")}
              </span>
              <span className="text-caption leading-5 text-muted-foreground">
                {trusted ? t("清理所有已删除 Muse 的访问日志及归档，不受当前筛选限制。保留归属不明的记录和运行日志。") : t("无法核实令牌列表，暂不能按 Muse 清理。")}
              </span>
            </div>
          </label>

          <label
            className={`flex cursor-pointer items-start gap-3 rounded-xl border p-3.5 transition-colors ${
              scope === "all"
                ? "border-ring/80 bg-accent/60"
                : "border-border bg-transparent hover:bg-accent/40"
            }`}
          >
            <input
              type="radio"
              name="clear-logs-scope"
              value="all"
              checked={scope === "all"}
              disabled={busy}
              onChange={() => setScope("all")}
              className="mt-0.5 size-4 shrink-0 cursor-pointer accent-checkbox-danger"
            />
            <div className="flex min-w-0 flex-col gap-1">
              <span className="text-sm font-medium text-foreground">
                {t("清除所有日志")}
              </span>
              <span className="text-caption leading-5 text-muted-foreground">
                {t("清空内存缓存并删除本机全部访问日志与运行日志文件。")}
              </span>
            </div>
          </label>

          {error ? (
            <Notice title={t("操作未完成")} error>
              {diagnostic(error)}
            </Notice>
          ) : null}
        </div>

        <DialogFooter className="shrink-0 gap-2 pt-1">
          <Button type="button" variant="secondary" disabled={busy} onClick={() => onOpenChange(false)}>
            {t("取消")}
          </Button>
          <Button
            type="button"
            variant={scope === "all" ? "danger" : "warning"}
            disabled={busy || blocked}
            onClick={() => void handleConfirm()}
          >
            {submitting ? t("正在处理…") : t("清除日志")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
