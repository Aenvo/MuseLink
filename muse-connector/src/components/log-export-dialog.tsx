import { useEffect, useMemo, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { CheckCircle2, Download, FileSpreadsheet, FileText, Loader2, Search, X } from "lucide-react";
import { toast } from "sonner";
import { useLanguage } from "@/lib/i18n";
import { formatTokenLabel } from "@/lib/agent-setup";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { AgentTokenView, BridgeModel, LogBatch, LogRecord } from "@/lib/use-bridge";

export type LogKind = "audit" | "runtime";
export type LogScope = "all" | "files" | "exec" | "approvals" | "audit" | "runtime";
export type ExportScope = LogScope;
export type ExportFormat = "jsonl" | "csv";

export const fileEndpoints = new Set([
  "/api/list",
  "/api/read",
  "/api/write",
  "/api/mkdir",
  "/agent/v1/list",
  "/agent/v1/read",
  "/agent/v1/write",
  "/agent/v1/mkdir",
  "/agent/v1/search",
  "/agent/v1/locations/desktop",
]);

export type ParsedLog = {
  record: LogRecord;
  time: string | null;
  timeMs: number;
  summary: string;
  code: string;
  searchText: string;
  object: Record<string, unknown> | null;
};

export type LogTokenOption = {
  value: string;
  label: string;
};

export function buildLogTokenOptions(
  agentTokens: AgentTokenView[] | undefined,
  auditEntries: ParsedLog[],
): LogTokenOption[] {
  const byKey = new Map<string, string>();
  for (const tok of agentTokens ?? []) {
    byKey.set(`id:${tok.id}`, formatTokenLabel(tok));
  }
  for (const entry of auditEntries) {
    const obj = entry.object;
    if (!obj) continue;
    const tid = typeof obj.token_id === "string" && obj.token_id.trim() ? obj.token_id.trim() : "";
    const tname = typeof obj.token_name === "string" && obj.token_name.trim() ? obj.token_name.trim() : "";
    if (tid) {
      if (!byKey.has(`id:${tid}`)) {
        byKey.set(`id:${tid}`, tname || tid);
      }
    } else if (tname && !byKey.has(`name:${tname}`)) {
      byKey.set(`name:${tname}`, tname);
    }
  }
  return Array.from(byKey.entries()).map(([value, label]) => ({ value, label }));
}

export function isSteadyHealthProbe(entry: ParsedLog): boolean {
  const endpoint = entry.object?.endpoint;
  return (endpoint === "/agent/v1/health" || endpoint === "/api/health") && Number(entry.code) === 200;
}

export function isApprovalEntry(entry: ParsedLog): boolean {
  const endpoint = String(entry.object?.endpoint ?? "");
  if (
    endpoint === "/internal/approval-expired"
    || endpoint === "/internal/timed-grant"
    || endpoint === "/internal/timed-grant-expired"
    || endpoint.startsWith("/approval/")
  ) {
    return true;
  }
  if (endpoint.startsWith("/agent/v1/exec")) {
    const code = Number(entry.code);
    const pathText = String(entry.object?.path ?? "");
    return (
      code === 202
      || (code === 403 && pathText.includes("denied:"))
      || pathText.includes("[approved_once]")
      || pathText.includes("[approved_session]")
      || pathText.includes("[timed_sandbox]")
      || pathText.includes("[timed_full]")
    );
  }
  return false;
}

export function isExecOrApprovalEntry(entry: ParsedLog): boolean {
  const endpoint = String(entry.object?.endpoint ?? "");
  return (
    endpoint.startsWith("/agent/v1/exec")
    || endpoint === "/internal/exec-abort"
    || isApprovalEntry(entry)
  );
}

export function mergeCombinedLogs(audit: ParsedLog[], runtime: ParsedLog[]): ParsedLog[] {
  return [...audit, ...runtime].sort((a, b) => {
    const ta = Number.isFinite(a.timeMs) ? a.timeMs : 0;
    const tb = Number.isFinite(b.timeMs) ? b.timeMs : 0;
    if (ta !== tb) return ta - tb;
    if (a.record.kind !== b.record.kind) return a.record.kind === "audit" ? -1 : 1;
    return a.record.seq - b.record.seq;
  });
}

export function matchesLogScope(entry: ParsedLog, scope: ExportScope): boolean {
  if (scope === "all") return true;
  if (scope === "runtime") return entry.record.kind === "runtime";
  if (entry.record.kind !== "audit") return false;
  if (scope === "files") return fileEndpoints.has(String(entry.object?.endpoint));
  if (scope === "exec") return isExecOrApprovalEntry(entry);
  if (scope === "approvals") return isApprovalEntry(entry);
  return true;
}

export function parseLog(record: LogRecord): ParsedLog {
  const searchText = record.text.toLocaleLowerCase();
  try {
    const object = JSON.parse(record.text) as Record<string, unknown>;
    const time = typeof object.ts === "string" ? object.ts : null;
    const timeMs = time ? Date.parse(time) : NaN;
    const tokenPrefix = typeof object.token_name === "string" && object.token_name.trim()
      ? `[${object.token_name.trim()}]`
      : null;
    const actorSuffix = typeof object.actor === "string" && object.actor.trim()
      && !String(object.endpoint ?? "").startsWith("/agent/v1/")
      ? `(${object.actor.trim()})`
      : null;
    const errorSuffix = typeof object.error === "string" && object.error.trim()
      ? `· ${object.error.trim()}`
      : null;
    const endpointStr = typeof object.endpoint === "string" ? object.endpoint : "";
    const pathPart = typeof object.path === "string" && object.path && !endpointStr.endsWith(`/${object.path}`)
      ? object.path
      : null;
    return {
      record, time, timeMs, searchText, object,
      summary: [tokenPrefix, object.method, object.endpoint, object.root, pathPart, errorSuffix, object.message, actorSuffix].filter(Boolean).join(" "),
      code: String(object.code ?? object.level ?? "—"),
    };
  } catch {
    return { record, time: null, timeMs: NaN, summary: record.text, code: "—", searchText, object: null };
  }
}

export function timeWindowStartMs(windowKey: string, nowMs: number): number | null {
  if (windowKey === "all") return null;
  if (windowKey === "today") {
    const start = new Date(nowMs);
    start.setHours(0, 0, 0, 0);
    return start.getTime();
  }
  const minutes = Number(windowKey);
  if (!Number.isFinite(minutes) || minutes <= 0) return null;
  return nowMs - minutes * 60000;
}

export function matchesTokenFilter(entry: ParsedLog, tokenFilter: string): boolean {
  if (!tokenFilter || tokenFilter === "all") return true;
  const obj = entry.object;
  if (!obj) return false;
  if (tokenFilter.startsWith("id:")) {
    const targetId = tokenFilter.slice(3);
    return typeof obj.token_id === "string" && obj.token_id === targetId;
  }
  if (tokenFilter.startsWith("name:")) {
    const targetName = tokenFilter.slice(5);
    return typeof obj.token_name === "string" && obj.token_name.trim() === targetName;
  }
  return true;
}

export function filterLogRows(
  entries: ParsedLog[],
  scope: ExportScope,
  search: string,
  windowMinutes: string,
  resultFilter: string,
  nowMs: number,
  tokenFilter = "all",
) {
  const startMs = timeWindowStartMs(windowMinutes, nowMs);
  return entries.filter(row => {
    if (!matchesLogScope(row, scope)) return false;
    if (!matchesTokenFilter(row, tokenFilter)) return false;
    if (search && !row.searchText.includes(search)) return false;
    if (startMs !== null && (!row.time || !Number.isFinite(row.timeMs) || row.timeMs < startMs)) return false;
    const failure = Number(row.code) >= 400 || row.code === "error" || row.code === "warning" || row.code === "warn";
    return resultFilter === "all" || (resultFilter === "errors" ? failure : !failure);
  });
}

function csvCell(value: unknown) {
  const text = value === null || value === undefined ? "" : String(value);
  return /[",\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

function formatExportContent(rows: ParsedLog[], format: ExportFormat, includeKind: boolean) {
  if (format === "jsonl") {
    return rows.map(entry => {
      if (entry.object) {
        return includeKind
          ? JSON.stringify({ kind: entry.record.kind, ...entry.object })
          : entry.record.text;
      }
      return JSON.stringify(
        includeKind
          ? { kind: entry.record.kind, message: entry.record.text }
          : { message: entry.record.text },
      );
    }).join("\n") + (rows.length ? "\n" : "");
  }
  const header = ["ts", "kind", "category", "token_id", "token_name", "actor", "result", "method", "endpoint", "root", "path", "error", "message", "bytes", "persisted"];
  const lines = [header.join(",")];
  for (const entry of rows) {
    const obj = entry.object;
    lines.push([
      entry.time ?? "",
      entry.record.kind,
      obj?.category ?? "",
      obj?.token_id ?? "",
      obj?.token_name ?? "",
      obj?.actor ?? "",
      entry.code,
      obj?.method ?? "",
      obj?.endpoint ?? "",
      obj?.root ?? "",
      obj?.path ?? "",
      obj?.error ?? "",
      obj ? (obj.message ?? "") : entry.record.text,
      obj?.bytes ?? "",
      entry.record.persisted ? "true" : "false",
    ].map(csvCell).join(","));
  }
  return `\uFEFF${lines.join("\r\n")}\r\n`;
}

function sanitizeFileSlug(label: string) {
  const cleaned = label
    .trim()
    .replace(/[<>:"/\\|?*\x00-\x1f]+/g, "-")
    .replace(/\s+/g, "-")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 28);
  return cleaned || "muse";
}

function defaultExportFileName(scope: ExportScope, format: ExportFormat, tokenLabel?: string | null) {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const musePart = tokenLabel ? `-${sanitizeFileSlug(tokenLabel)}` : "";
  return `muselink-logs-${scope}${musePart}-${stamp}.${format}`;
}

export default function LogExportDialog({
  open,
  onOpenChange,
  bridge,
  initialScope,
  initialResult,
  initialWindow,
  initialQuery,
  initialTokenFilter,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  bridge: BridgeModel;
  initialScope?: ExportScope;
  initialResult?: string;
  initialWindow?: string;
  initialQuery?: string;
  initialTokenFilter?: string;
}) {
  const { t, diagnostic } = useLanguage();
  const [records, setRecords] = useState<Record<LogKind, ParsedLog[]>>({ audit: [], runtime: [] });
  const [loading, setLoading] = useState(false);
  const [openedAtMs, setOpenedAtMs] = useState(() => Date.now());
  const [exportScope, setExportScope] = useState<ExportScope>(initialScope ?? "all");
  const [exportResult, setExportResult] = useState(initialResult ?? "all");
  const [exportWindow, setExportWindow] = useState(initialWindow ?? "all");
  const [exportQuery, setExportQuery] = useState(initialQuery ?? "");
  const [settledQuery, setSettledQuery] = useState(initialQuery ?? "");
  const [exportTokenFilter, setExportTokenFilter] = useState(initialTokenFilter ?? "all");
  const [exportFormat, setExportFormat] = useState<ExportFormat>("jsonl");
  const [redactPrivate, setRedactPrivate] = useState(true);
  const [exporting, setExporting] = useState(false);

  const helpersRef = useRef({ setError: bridge.setError, diagnostic, t });
  helpersRef.current = { setError: bridge.setError, diagnostic, t };
  const initialRef = useRef({ initialScope, initialResult, initialWindow, initialQuery, initialTokenFilter });
  initialRef.current = { initialScope, initialResult, initialWindow, initialQuery, initialTokenFilter };

  useEffect(() => {
    if (!open) return;
    const init = initialRef.current;
    if (init.initialScope !== undefined) setExportScope(init.initialScope);
    if (init.initialResult !== undefined) setExportResult(init.initialResult);
    if (init.initialWindow !== undefined) setExportWindow(init.initialWindow);
    if (init.initialQuery !== undefined) {
      setExportQuery(init.initialQuery);
      setSettledQuery(init.initialQuery);
    }
    if (init.initialTokenFilter !== undefined) setExportTokenFilter(init.initialTokenFilter);
    setOpenedAtMs(Date.now());
  }, [open]);

  useEffect(() => {
    if (!open) return;
    if (exportQuery === settledQuery) return;
    const timer = setTimeout(() => setSettledQuery(exportQuery), 160);
    return () => clearTimeout(timer);
  }, [open, exportQuery, settledQuery]);

  useEffect(() => {
    if (!open || !isTauri()) return;
    let disposed = false;
    setLoading(true);
    void Promise.all([
      invoke<LogBatch>("get_logs", { kind: "audit", after: null }),
      invoke<LogBatch>("get_logs", { kind: "runtime", after: null }),
    ]).then(([audit, runtime]) => {
      if (disposed) return;
      setRecords({
        audit: audit.entries.map(parseLog),
        runtime: runtime.entries.map(parseLog),
      });
    }).catch(e => {
      if (!disposed) {
        const { setError, diagnostic: diag, t: tr } = helpersRef.current;
        setError(tr("读取日志失败：{0}", diag(String(e))));
      }
    }).finally(() => {
      if (!disposed) setLoading(false);
    });
    return () => { disposed = true; };
  }, [open]);

  const tokenOptions = useMemo(
    () => buildLogTokenOptions(bridge.snapshot?.agent_tokens, records.audit),
    [bridge.snapshot?.agent_tokens, records.audit],
  );

  useEffect(() => {
    if (exportTokenFilter !== "all" && !loading && !tokenOptions.some(opt => opt.value === exportTokenFilter)) {
      setExportTokenFilter("all");
    }
  }, [exportTokenFilter, loading, tokenOptions]);

  const selectedTokenLabel = useMemo(
    () => tokenOptions.find(opt => opt.value === exportTokenFilter)?.label ?? null,
    [tokenOptions, exportTokenFilter],
  );

  const isQueryPending = exportQuery !== settledQuery;
  const isMatching = loading || isQueryPending;

  const exportRows = useMemo(() => {
    if (!open || loading) return [];
    const base = exportScope === "all"
      ? mergeCombinedLogs(records.audit, records.runtime)
      : exportScope === "runtime"
        ? records.runtime
        : records.audit;
    return filterLogRows(
      base,
      exportScope,
      settledQuery.toLocaleLowerCase(),
      exportWindow,
      exportResult,
      openedAtMs,
      exportTokenFilter,
    );
  }, [open, loading, exportScope, settledQuery, exportWindow, exportResult, openedAtMs, exportTokenFilter, records.audit, records.runtime]);

  const runtimeWithMuseSelected = exportScope === "runtime" && exportTokenFilter !== "all";
  const previewFileName = useMemo(
    () => defaultExportFileName(exportScope, exportFormat, selectedTokenLabel),
    [exportScope, exportFormat, selectedTokenLabel, openedAtMs],
  );

  const runExport = async () => {
    if (isMatching || !exportRows.length || exporting) return;
    setExporting(true);
    try {
      const content = formatExportContent(exportRows, exportFormat, exportScope === "all");
      const defaultName = defaultExportFileName(exportScope, exportFormat, selectedTokenLabel);
      const saved = await invoke<string | null>("export_logs", { defaultName, format: exportFormat, content, redactPrivate });
      if (saved) {
        toast.success(
          selectedTokenLabel
            ? t("已导出 {0} 的 {1} 条日志", selectedTokenLabel, exportRows.length)
            : t("已导出 {0} 条日志", exportRows.length),
        );
        onOpenChange(false);
      }
    } catch (e) {
      bridge.setError(t("导出日志失败：{0}", String(e)));
    } finally {
      setExporting(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={next => { if (!exporting) onOpenChange(next); }}>
      <DialogContent className="max-h-[90dvh] gap-4 overflow-y-auto rounded-2xl border-border bg-card p-6 sm:max-w-[520px]">
        <DialogHeader className="gap-1.5">
          <DialogTitle className="text-[17px] leading-6 font-bold text-foreground">{t("导出日志")}</DialogTitle>
          <DialogDescription className="text-caption leading-[21px] text-muted-foreground">
            {t("导出时会自动附带基础环境快照，并始终隐藏令牌。")}
          </DialogDescription>
        </DialogHeader>

        <FieldGroup className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
          <Field className={tokenOptions.length > 0 ? undefined : "sm:col-span-2"}>
            <FieldLabel htmlFor="export-scope">{t("日志范围")}</FieldLabel>
            <Select value={exportScope} onValueChange={value => setExportScope(value as ExportScope)}>
              <SelectTrigger id="export-scope" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  <SelectItem value="all">{t("全部类型")}</SelectItem>
                  <SelectItem value="files">{t("文件操作")}</SelectItem>
                  <SelectItem value="exec">{t("命令执行")}</SelectItem>
                  <SelectItem value="approvals">{t("审批记录")}</SelectItem>
                  <SelectItem value="audit">{t("访问日志")}</SelectItem>
                  <SelectItem value="runtime">{t("运行日志")}</SelectItem>
                </SelectGroup>
              </SelectContent>
            </Select>
          </Field>

          {tokenOptions.length > 0 ? (
            <Field>
              <FieldLabel htmlFor="export-token">{t("Muse 来源")}</FieldLabel>
              <Select value={exportTokenFilter} onValueChange={setExportTokenFilter}>
                <SelectTrigger id="export-token" className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    <SelectItem value="all">{t("全部 Muse")}</SelectItem>
                    {tokenOptions.map(opt => (
                      <SelectItem key={opt.value} value={opt.value}>{opt.label}</SelectItem>
                    ))}
                  </SelectGroup>
                </SelectContent>
              </Select>
            </Field>
          ) : null}

          <Field>
            <FieldLabel htmlFor="export-window">{t("时间范围")}</FieldLabel>
            <Select value={exportWindow} onValueChange={setExportWindow}>
              <SelectTrigger id="export-window" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  <SelectItem value="all">{t("全部时间")}</SelectItem>
                  <SelectItem value="5">{t("最近 5 分钟")}</SelectItem>
                  <SelectItem value="15">{t("最近 15 分钟")}</SelectItem>
                  <SelectItem value="60">{t("最近 1 小时")}</SelectItem>
                  <SelectItem value="360">{t("最近 6 小时")}</SelectItem>
                  <SelectItem value="today">{t("今天")}</SelectItem>
                  <SelectItem value="1440">{t("最近 24 小时")}</SelectItem>
                  <SelectItem value="10080">{t("最近 7 天")}</SelectItem>
                </SelectGroup>
              </SelectContent>
            </Select>
          </Field>

          <Field>
            <FieldLabel htmlFor="export-result">{t("结果")}</FieldLabel>
            <Select value={exportResult} onValueChange={setExportResult}>
              <SelectTrigger id="export-result" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  <SelectItem value="all">{t("所有结果")}</SelectItem>
                  <SelectItem value="errors">{t("错误与警告")}</SelectItem>
                  <SelectItem value="success">{t("正常记录")}</SelectItem>
                </SelectGroup>
              </SelectContent>
            </Select>
          </Field>

          <Field className="sm:col-span-2">
            <FieldLabel htmlFor="export-query">{t("关键词（可选）")}</FieldLabel>
            <div className="relative">
              <Search aria-hidden="true" className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                id="export-query"
                autoComplete="off"
                spellCheck={false}
                className="pl-9 pr-8"
                value={exportQuery}
                onChange={e => setExportQuery(e.target.value)}
                placeholder={t("查找记录…")}
              />
              {exportQuery ? (
                <button
                  type="button"
                  aria-label={t("清空")}
                  onClick={() => setExportQuery("")}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 cursor-pointer rounded p-0.5 text-muted-foreground hover:text-foreground"
                >
                  <X className="size-3.5" />
                </button>
              ) : null}
            </div>
          </Field>

          <Field className="sm:col-span-2">
            <FieldLabel>{t("导出格式")}</FieldLabel>
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                onClick={() => setExportFormat("jsonl")}
                className={`flex cursor-pointer items-start gap-2.5 rounded-xl border p-3 text-left transition-colors ${
                  exportFormat === "jsonl"
                    ? "border-ring/80 bg-accent/70 text-foreground"
                    : "border-border bg-transparent text-muted-foreground hover:bg-accent/40 hover:text-foreground"
                }`}
              >
                <FileText className="mt-0.5 size-4 shrink-0" />
                <div className="min-w-0">
                  <div className="text-sm font-medium text-foreground">JSONL</div>
                  <p className="text-xs leading-4 text-muted-foreground">
                    {t("保留原始字段，适合排查与反馈")}
                  </p>
                </div>
              </button>
              <button
                type="button"
                onClick={() => setExportFormat("csv")}
                className={`flex cursor-pointer items-start gap-2.5 rounded-xl border p-3 text-left transition-colors ${
                  exportFormat === "csv"
                    ? "border-ring/80 bg-accent/70 text-foreground"
                    : "border-border bg-transparent text-muted-foreground hover:bg-accent/40 hover:text-foreground"
                }`}
              >
                <FileSpreadsheet className="mt-0.5 size-4 shrink-0" />
                <div className="min-w-0">
                  <div className="text-sm font-medium text-foreground">CSV</div>
                  <p className="text-xs leading-4 text-muted-foreground">
                    {t("表格格式，适合 Excel 直接查看")}
                  </p>
                </div>
              </button>
            </div>
          </Field>

          <div className="rounded-xl border border-border/80 px-3.5 py-3 sm:col-span-2">
            <Field orientation="horizontal">
              <FieldContent>
                <FieldLabel htmlFor="export-redact-private">{t("脱敏本机路径与域名")}</FieldLabel>
                <FieldDescription>{t("推荐用于公开反馈，自动隐藏本机绝对路径、公网域名与隧道标识。")}</FieldDescription>
              </FieldContent>
              <Switch
                id="export-redact-private"
                checked={redactPrivate}
                disabled={exporting}
                onCheckedChange={setRedactPrivate}
              />
            </Field>
          </div>
        </FieldGroup>

        {runtimeWithMuseSelected ? (
          <div className="rounded-lg border border-status-warning/40 bg-status-warning/10 px-3 py-2 text-caption text-status-warning">
            {t("运行日志属于系统级事件，不归属单个 Muse；如需导出指定 Muse 的记录，请切换为「全部类型」或其他访问/命令分类。")}
          </div>
        ) : null}

        <div className="flex min-h-[58px] flex-col justify-center gap-1.5 rounded-xl border border-border/70 bg-muted/30 px-3.5 py-2.5" role="status">
          <div className="flex flex-wrap items-center justify-between gap-2 text-caption">
            <span className="inline-flex items-center gap-1.5 leading-4 font-medium text-foreground">
              {isMatching ? (
                <>
                  <Loader2 className="size-3.5 shrink-0 translate-y-[1px] animate-spin text-muted-foreground" />
                  <span>{t("正在匹配日志…")}</span>
                </>
              ) : exportRows.length > 0 ? (
                <>
                  <CheckCircle2 className="size-3.5 shrink-0 translate-y-[1px] text-status-success" />
                  <span>{t("匹配完成 · 共 {0} 条日志", exportRows.length)}</span>
                </>
              ) : (
                <span className="text-muted-foreground">{t("匹配完成 · 暂无符合条件的日志")}</span>
              )}
            </span>
            {selectedTokenLabel ? (
              <Badge variant="outline">{selectedTokenLabel}</Badge>
            ) : null}
          </div>
          <span className="truncate font-mono text-[11px] text-muted-foreground">
            {!isMatching && exportRows.length > 0 ? previewFileName : "\u00A0"}
          </span>
        </div>

        <DialogFooter className="gap-2 pt-1">
          <Button variant="secondary" disabled={exporting} onClick={() => onOpenChange(false)}>
            {t("取消")}
          </Button>
          <Button disabled={isMatching || exporting || exportRows.length === 0} onClick={() => void runExport()}>
            {isMatching ? (
              <Loader2 data-icon="inline-start" className="animate-spin" />
            ) : (
              <Download data-icon="inline-start" />
            )}
            {exporting
              ? t("正在导出…")
              : isMatching
                ? t("正在匹配…")
                : t("导出 ({0})", exportRows.length)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
