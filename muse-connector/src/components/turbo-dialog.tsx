import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, ShieldOff, TimerOff } from "lucide-react";
import { useLanguage } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { formatTokenLabel } from "@/lib/agent-setup";
import type { BridgeModel } from "@/lib/use-bridge";

const CONFIRM_WORD = "TURBO";
const DELAY_SECONDS = 5;

export default function TurboDialog({
  open,
  onOpenChange,
  bridge,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  bridge: BridgeModel;
}) {
  const { t } = useLanguage();
  const tokens = useMemo(
    () =>
      (bridge.snapshot?.agent_tokens ?? []).filter(
        (tok) =>
          tok.enabled &&
          tok.effective_exec &&
          !(bridge.snapshot?.turbo_grants ?? []).some((g) => g.token_id === tok.id),
      ),
    [bridge.snapshot?.agent_tokens, bridge.snapshot?.turbo_grants],
  );
  const [tokenId, setTokenId] = useState("");
  const [confirmInput, setConfirmInput] = useState("");
  const [acknowledged, setAcknowledged] = useState(false);
  const [countdown, setCountdown] = useState(DELAY_SECONDS);
  const [submitting, setSubmitting] = useState(false);

  const confirmOk = confirmInput.trim() === CONFIRM_WORD;

  useEffect(() => {
    if (!open) return;
    setConfirmInput("");
    setAcknowledged(false);
    setCountdown(DELAY_SECONDS);
    const timer = setInterval(() => {
      setCountdown((prev) => {
        if (prev <= 1) {
          clearInterval(timer);
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => clearInterval(timer);
  }, [open ]);

  useEffect(() => {
    if (!open) return;
    setTokenId((prev) => (tokens.some((tok) => tok.id === prev) ? prev : tokens[0]?.id ?? ""));
  }, [open, tokens]);

  const submit = async () => {
    if (!tokenId || !acknowledged || !confirmOk || countdown > 0 || submitting) return;
    setSubmitting(true);
    try {
      const res = await bridge.run(
        t("正在开启 Turbo 模式"),
        "grant_turbo",
        { tokenId },
        t("已开启 Turbo 模式"),
      );
      if (res.ok) onOpenChange(false);
    } finally {
      setSubmitting(false);
    }
  };

  const ackTemplate = t("我已充分理解 {0}，并愿意自行承担后果");
  const [ackBefore, ackAfter] = ackTemplate.split("{0}");

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[90dvh] sm:max-w-[512px] gap-4 overflow-y-auto rounded-2xl border-border bg-card p-6">
        <DialogHeader className="gap-1.5">
          <DialogTitle className="flex items-center gap-2 text-[17px] leading-6 font-bold text-foreground">
            <AlertTriangle className="size-[18px] shrink-0 text-status-error" />
            <span>{t("要开启 Turbo 模式吗？")}</span>
          </DialogTitle>
          <DialogDescription className="text-caption leading-[21px] text-muted-foreground">
            {t("选定的 Muse 令牌将直接运行全部命令（含高风险与非沙箱命令），无时间上限，直至您手动关闭；授权会保存到本机，重启应用后仍然有效。")}
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-4 text-sm">
          <div className="flex flex-col gap-1.5">
            <span className="text-caption font-medium text-muted-foreground">{t("Muse 令牌")}</span>
            {tokens.length > 0 ? (
              <Select value={tokenId} onValueChange={setTokenId}>
                <SelectTrigger className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {tokens.map((tok) => (
                    <SelectItem key={tok.id} value={tok.id}>
                      {formatTokenLabel(tok)} ({tok.token_hint})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : (
              <p className="text-caption text-status-warning">{t("暂无可开启 Turbo 的 Muse 令牌（需已启用、具备命令执行权限且尚未开启 Turbo）")}</p>
            )}
          </div>

          <div className="flex flex-col gap-3 rounded-2xl border border-border/80 bg-transparent p-4">
            <div className="flex items-start gap-3">
              <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-red-500/20 text-red-400">
                <ShieldOff className="size-4" />
              </div>
              <div className="min-w-0">
                <div className="text-sm font-medium text-foreground">{t("与完全放行相同的覆盖范围")}</div>
                <p className="text-caption leading-5 text-muted-foreground">
                  {t("Turbo 覆盖的命令范围与「完全放行」限时授权完全一致，包含跳出沙箱与敏感目录命令；超出该范围的请求仍会照常弹窗审批。")}
                </p>
              </div>
            </div>
            <div className="flex items-start gap-3">
              <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-sky-500/20 text-sky-400">
                <TimerOff className="size-4" />
              </div>
              <div className="min-w-0">
                <div className="text-sm font-medium text-foreground">{t("没有到期时间，授权会保存")}</div>
                <p className="text-caption leading-5 text-muted-foreground">
                  {t("Turbo 不会自动到期；关闭窗口不影响，重启应用后仍然有效。暂停连接只会暂时中止命令，恢复后授权继续生效。您可随时在本页、托盘提示或远程审批控制台中将其关闭（远程端只能关闭，不能开启）。")}
                </p>
              </div>
            </div>
          </div>

          <label className="flex cursor-pointer items-center gap-2 text-caption text-foreground">
            <input
              type="checkbox"
              className="size-4 shrink-0 cursor-pointer rounded accent-checkbox-danger"
              checked={acknowledged}
              onChange={(e) => setAcknowledged(e.target.checked)}
            />
            <span>
              {ackBefore}
              <Tooltip>
                <TooltipTrigger asChild>
                  <span
                    tabIndex={0}
                    className="cursor-help text-status-error underline underline-offset-2"
                    onClick={(e) => e.preventDefault()}
                  >
                    {t("风险与免责声明")}
                  </span>
                </TooltipTrigger>
                <TooltipContent className="max-w-80 leading-relaxed">
                  {t("风险与免责声明：Turbo 期间命令不再逐次确认，可能带来敏感数据丢失或泄露、提示注入（Prompt Injection）被利用等高危风险。授权会保存到本机且随时可一键关闭，开启后产生的一切后果由您自行承担。")}
                </TooltipContent>
              </Tooltip>
              {ackAfter}
            </span>
          </label>

          <div className="flex flex-col gap-1.5">
            <span className="text-caption font-medium text-status-error">
              {t("请输入「{0}」确认开启", CONFIRM_WORD)}
            </span>
            <Input
              type="text"
              value={confirmInput}
              onChange={(e) => setConfirmInput(e.target.value)}
              placeholder={CONFIRM_WORD}
              className="w-32 font-mono"
            />
          </div>
        </div>

        <DialogFooter className="gap-2 pt-1">
          <Button type="button" variant="secondary" onClick={() => onOpenChange(false)}>
            {t("取消")}
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!tokenId || !acknowledged || !confirmOk || countdown > 0 || submitting}
            onClick={() => void submit()}
            className="border-danger-border bg-danger-surface text-danger-foreground hover:bg-danger-surface-hover hover:text-banner-full-fg disabled:opacity-45"
          >
            <AlertTriangle data-icon="inline-start" className="size-4" />
            {countdown > 0 ? t("确认（{0}s）", countdown) : t("确认开启")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
