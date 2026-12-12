import { useEffect, useMemo, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AlertTriangle, CheckCircle2, Download, FileSpreadsheet, FileText, Loader2, RefreshCw, Search, X } from "lucide-react";
import { toast } from "sonner";
import { useLanguage } from "@/lib/i18n";
import { formatTokenLabel } from "@/lib/agent-setup";
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { AgentTokenView, BridgeModel, LogBatch, LogRecord } from "@/lib/use-bridge";

export const logLimit = 1000;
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
  const counts = new Map<string, number>();
  for (const label of byKey.values()) counts.set(label, (counts.get(label) ?? 0) + 1);
  return Array.from(byKey.entries()).map(([value, label]) => ({
    value, label: counts.get(label)! > 1 && value.startsWith("id:") ? label + " · " + value.slice(3) : label,
  }));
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
  if (tokenFilter === "all") return true;
  const obj = entry.object;
  if (!obj) return false;
  if (tokenFilter.startsWith("id:")) {
    const targetId = tokenFilter.slice(3);
    return typeof obj.token_id === "string" && obj.token_id === targetId;
  }
  if (tokenFilter.startsWith("name:")) {
    const targetName = tokenFilter.slice(5);
    return !(typeof obj.token_id === "string" && obj.token_id.trim())
      && typeof obj.token_name === "string" && obj.token_name.trim() === targetName;
  }
  return false;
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

type ExportProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  bridge: BridgeModel;
  initialScope?: ExportScope;
  initialResult?: string;
  initialWindow?: string;
  initialQuery?: string;
  initialTokenFilter?: string;
};

export default function LogExportDialog(props: ExportProps) {
  // Each opening owns its requests, filters, and preview. Closing discards them together.
  return props.open ? <ExportSession {...props} /> : null;
}

function ExportSession({
  open,
  onOpenChange,
  bridge,
  initialScope,
  initialResult,
  initialWindow,
  initialQuery,
  initialTokenFilter,
}: ExportProps) {
  const { t, diagnostic } = useLanguage();
  const [records, setRecords] = useState<Record<LogKind, ParsedLog[]>>({ audit: [], runtime: [] });
  const [truncated, setTruncated] = useState<LogKind[]>([]);
  const [request, setRequest] = useState({ history: false, fresh: false });
  const { history } = request;
  const [notice, setNotice] = useState<"read" | "save" | "size" | null>(null);
  const [checkRead, setCheckRead] = useState(false);
  const [loading, setLoading] = useState(true);
  const [errors, setErrors] = useState<Partial<Record<LogKind, string>>>({});
  const [exportError, setExportError] = useState<string | null>(null);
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

  useEffect(() => {
    if (!open) return;
    if (exportQuery === settledQuery) return;
    const timer = setTimeout(() => setSettledQuery(exportQuery), 160);
    return () => clearTimeout(timer);
  }, [open, exportQuery, settledQuery]);

  useEffect(() => {
    let disposed = false;
    const read = async (kind: LogKind) => {
      if (!isTauri()) throw new Error("IPC unavailable");
      const batch = request.fresh
        ? await invoke<LogBatch>("read_export_logs", { kind, history })
        : await invoke<LogBatch>("get_logs", { kind, after: null });
      return {
        rows: (history ? batch.entries : batch.entries.slice(-logLimit)).map(parseLog),
        truncated: batch.truncated || (!history && batch.entries.length > logLimit),
        error: batch.error,
      };
    };
    void Promise.allSettled([read("audit"), read("runtime")]).then(([audit, runtime]) => {
      if (disposed) return;
      const results = { audit, runtime };
      const next: Record<LogKind, ParsedLog[]> = { audit: [], runtime: [] };
      const failures: Partial<Record<LogKind, string>> = {};
      const limited: LogKind[] = [];
      for (const kind of ["audit", "runtime"] as const) {
        const result = results[kind];
        if (result.status === "rejected") failures[kind] = String(result.reason);
        else {
          next[kind] = result.value.rows;
          if (result.value.error != null) failures[kind] = result.value.error;
          if (result.value.truncated) limited.push(kind);
        }
      }
      setRecords(next);
      setErrors(failures);
      setTruncated(limited);
      setCheckRead(true);
      setLoading(false);
    });
    return () => { disposed = true; };
  }, [request, history]);

  const reload = (includeHistory: boolean) => {
    setNotice(null);
    setCheckRead(false);
    setRecords({ audit: [], runtime: [] });
    setErrors({});
    setTruncated([]);
    setExportError(null);
    setLoading(true);
    setOpenedAtMs(Date.now());
    setRequest({ history: includeHistory, fresh: true });
  };

  const tokenOptions = useMemo(
    () => buildLogTokenOptions(bridge.snapshot?.agent_tokens, records.audit),
    [bridge.snapshot?.agent_tokens, records.audit],
  );

  const selectedTokenLabel = useMemo(
    () => tokenOptions.find(opt => opt.value === exportTokenFilter)?.label ?? null,
    [tokenOptions, exportTokenFilter],
  );

  const invalidToken = !loading && exportTokenFilter !== "all" && selectedTokenLabel === null;
  const requiredKinds: LogKind[] = exportScope === "all" && exportTokenFilter === "all" ? ["audit", "runtime"]
    : [exportScope === "runtime" ? "runtime" : "audit"];
  const failedKinds = requiredKinds.filter(kind => errors[kind] !== undefined);
  const limitedKinds = requiredKinds.filter(kind => truncated.includes(kind));
  const showTokens = tokenOptions.length > 0 || invalidToken;
  const isQueryPending = exportQuery !== settledQuery;
  const isMatching = loading || isQueryPending;

  const base = useMemo(() => exportScope === "all" && exportTokenFilter === "all"
    ? mergeCombinedLogs(records.audit, records.runtime)
    : exportScope === "runtime" ? records.runtime : records.audit,
    [records, exportScope, exportTokenFilter]);
  const exportRows = useMemo(() => {
    if (loading || invalidToken) return [];
    return filterLogRows(
      base,
      exportScope,
      settledQuery.toLocaleLowerCase(),
      exportWindow,
      exportResult,
      openedAtMs,
      exportTokenFilter,
    );
  }, [base, loading, invalidToken, exportScope, settledQuery, exportWindow, exportResult, openedAtMs, exportTokenFilter]);

  const hasUnsaved = useMemo(() => exportRows.some(row => !row.record.persisted), [exportRows]);
  const incomplete = failedKinds.length > 0 || hasUnsaved || (history && limitedKinds.length > 0);
  const runtimeWithMuseSelected = exportScope === "runtime" && exportTokenFilter !== "all";
  const canExport = !isMatching && !exporting && !runtimeWithMuseSelected && exportRows.length > 0;
  const retryOnly = incomplete && !canExport && !runtimeWithMuseSelected && !invalidToken;
  useEffect(() => {
    if (!checkRead || isMatching) return;
    setCheckRead(false);
    if (incomplete && !invalidToken && !runtimeWithMuseSelected) setNotice("read");
  }, [checkRead, isMatching, incomplete, invalidToken, runtimeWithMuseSelected]);

  const previewFileName = useMemo(
    () => defaultExportFileName(exportScope, exportFormat, selectedTokenLabel),
    [exportScope, exportFormat, selectedTokenLabel, openedAtMs],
  );

  const runExport = async () => {
    if (!canExport) return;
    setNotice(null);
    setExportError(null);
    setExporting(true);
    try {
      const content = formatExportContent(exportRows, exportFormat, exportScope === "all");
      // Match the native IPC limit before serializing a large history snapshot.
      if (new Blob([content]).size > 16 * 1024 * 1024) {
        setNotice("size");
        return;
      }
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
      setExportError(diagnostic(String(e)));
      setNotice("save");
    } finally {
      setExporting(false);
    }
  };

  const readTitle = hasUnsaved && !failedKinds.length
    ? t("部分日志仅保存在内存中")
    : exportRows.length ? t("部分日志不可用") : t("日志读取不完整");
  const kindLabel = (kind: LogKind) => kind === "audit" ? t("访问日志") : t("运行日志");
  const issueDetails = notice === "save" ? exportError : notice === "read"
    ? failedKinds.map(kind => [kindLabel(kind), diagnostic(errors[kind] ?? "")].filter(Boolean).join(" · ")).join("\n")
    : null;

  return (
    <Dialog open={open} onOpenChange={next => { if (!exporting) onOpenChange(next); }}>
      <DialogContent className="flex max-h-[92dvh] flex-col gap-0 overflow-hidden rounded-2xl border-border bg-card p-0 sm:max-w-[520px]" showCloseButton={!exporting}>
        <DialogHeader className="gap-1 px-5 pt-5 pb-3 pr-12">
          <DialogTitle className="text-[17px] leading-6 font-bold">{t("导出日志")}</DialogTitle>
          <DialogDescription className="text-caption leading-[21px] text-muted-foreground">{t("包含基础环境信息，令牌始终隐藏。")}</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 overflow-y-auto px-5 pt-1 pb-4">
          <Field orientation="horizontal" className="mb-3">
            <FieldContent>
              <FieldLabel htmlFor="export-history">{t("包含本地历史")}</FieldLabel>
              <FieldDescription>{history ? t("读取本机保留的日志和归档。") : t("默认每类取最近 1,000 条。")}</FieldDescription>
            </FieldContent>
            <Switch id="export-history" checked={history} disabled={exporting} onCheckedChange={reload} />
          </Field>
          <FieldGroup className="grid grid-cols-2 gap-3">
            <Field className={showTokens ? undefined : "col-span-2"}>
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

            {showTokens ? (
              <Field>
                <FieldLabel htmlFor="export-token">{t("Muse 来源")}</FieldLabel>
                <Select value={exportTokenFilter} onValueChange={setExportTokenFilter}>
                  <SelectTrigger id="export-token" className="w-full"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="all">{t("全部 Muse")}</SelectItem>
                      {invalidToken && <SelectItem disabled value={exportTokenFilter}>{exportTokenFilter}</SelectItem>}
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
                    <SelectItem value="all">{history ? t("全部时间") : t("缓存内全部时间")}</SelectItem>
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

            <Field className="col-span-2">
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

            <Field className="col-span-2">
              <FieldLabel id="export-format-label">{t("导出格式")}</FieldLabel>
              <div className="grid grid-cols-2 gap-2" role="group" aria-labelledby="export-format-label">
                {(["jsonl", "csv"] as const).map(format => {
                  const Icon = format === "jsonl" ? FileText : FileSpreadsheet;
                  return <Button key={format} type="button" variant={exportFormat === format ? "default" : "outline"}
                    aria-pressed={exportFormat === format}
                    title={format === "jsonl" ? t("保留原始字段，适合排查与反馈") : t("表格格式，适合 Excel 直接查看")}
                    onClick={() => setExportFormat(format)}>
                    <Icon />{format.toUpperCase()}
                  </Button>;
                })}
              </div>
            </Field>
            <Field orientation="horizontal" className="col-span-2">
              <FieldLabel htmlFor="export-redact-private" title={t("推荐用于公开反馈，自动隐藏本机绝对路径、公网域名与隧道标识。")}>
                {t("脱敏本机路径与域名")}
              </FieldLabel>
              <Switch id="export-redact-private" checked={redactPrivate} disabled={exporting} onCheckedChange={setRedactPrivate} />
            </Field>
          </FieldGroup>

        </div>
        <div className="shrink-0 border-t px-5 py-3">
          <div role="status" className="mb-2 flex flex-wrap items-center gap-2 text-caption text-muted-foreground">
            {isMatching ? <><Loader2 className="size-4 animate-spin" />{t("正在匹配日志…")}</>
              : invalidToken ? <span className="text-status-warning">{t("所选 Muse 已不在列表中，请重新选择。")}</span>
              : runtimeWithMuseSelected ? t("运行日志不区分 Muse，请选择全部 Muse。")
              : incomplete ? <button type="button" className="inline-flex items-center gap-1.5 text-status-warning underline-offset-2 hover:underline" onClick={() => setNotice("read")}>
                  <AlertTriangle className="size-4" />{readTitle} · {t("详情")}
                </button>
              : !history && limitedKinds.length > 0 ? <Button variant="link" size="xs" className="h-auto p-0" onClick={() => reload(true)}>
                  {t("加载更早的日志")}
                </Button>
              : exportRows.length ? <><CheckCircle2 className="size-4 text-status-success" />{t("匹配完成 · 共 {0} 条日志", exportRows.length)}</>
              : t("匹配完成 · 暂无符合条件的日志")}
            {selectedTokenLabel && <Badge variant="outline">{selectedTokenLabel}</Badge>}
          </div>
          <DialogFooter className="flex-row items-center justify-end gap-2">
            <span className="mr-auto truncate font-mono text-[11px] text-muted-foreground" title={previewFileName}>
              {canExport ? previewFileName : ""}
            </span>
            <Button variant="secondary" disabled={exporting} onClick={() => onOpenChange(false)}>{t("取消")}</Button>
            <Button disabled={exporting || isMatching || (!canExport && !retryOnly)}
              onClick={() => retryOnly ? reload(history) : incomplete ? setNotice("read") : void runExport()}>
              {exporting || isMatching ? <Loader2 data-icon="inline-start" className="animate-spin" /> : retryOnly ? <RefreshCw /> : <Download data-icon="inline-start" />}
              {exporting ? t("正在导出…") : isMatching ? t("正在匹配…")
                : retryOnly ? t("重试") : t("导出 ({0})", exportRows.length)}
            </Button>
          </DialogFooter>
        </div>

        <AlertDialog open={notice !== null} onOpenChange={next => { if (!next) setNotice(null); }}>
          <AlertDialogContent className="gap-4 rounded-2xl bg-card p-5 data-[size=default]:sm:max-w-[430px]">
            <AlertDialogHeader className="gap-2">
              <AlertDialogTitle className="flex items-center gap-2 text-base">
                <AlertTriangle className="size-5 shrink-0 text-status-warning" />
                {notice === "save" ? t("日志未能保存") : notice === "size" ? t("导出文件过大") : readTitle}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {notice === "save" ? t("请检查剩余空间和文件夹权限，或换个位置保存。")
                  : notice === "size" ? t("单次最多导出 16 MiB。请缩短时间范围或增加筛选条件。")
                  : exportRows.length ? t("可导出符合筛选条件的 {0} 条记录。", exportRows.length)
                  : t("目前没有可导出的记录。请重试或调整筛选条件。")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            {notice === "read" && <div className="grid gap-2 rounded-xl bg-muted/60 px-3 py-2.5 text-sm">
              {requiredKinds.map(kind => <div key={kind} className="flex items-center justify-between gap-2">
                <span>{kindLabel(kind)}</span>
                <span className={failedKinds.includes(kind) || (history && limitedKinds.includes(kind)) ? "text-status-warning" : "text-muted-foreground"}>
                  {failedKinds.includes(kind) && !records[kind].length ? t("未能读取")
                    : failedKinds.includes(kind) || (history && limitedKinds.includes(kind)) ? t("部分可用")
                    : t("已读取")}
                </span>
              </div>)}
            </div>}
            {issueDetails && <details className="min-w-0 break-all text-caption text-muted-foreground">
              <summary className="cursor-pointer">{t("详情")}</summary>
              <p className="mt-1 whitespace-pre-wrap">{issueDetails}</p>
            </details>}
            <AlertDialogFooter className="flex-row flex-wrap justify-end">
              <AlertDialogCancel variant="secondary">{t("返回修改")}</AlertDialogCancel>
              {notice === "read" && <AlertDialogAction variant={canExport ? "outline" : "default"} onClick={() => reload(history)}>{t("重试")}</AlertDialogAction>}
              {notice === "read" && canExport && <Button variant="warning" onClick={() => void runExport()}>
                {t("导出可用日志")}
              </Button>}
              {notice === "save" && <Button disabled={!canExport} onClick={() => void runExport()}>{t("重新保存")}</Button>}
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </DialogContent>
    </Dialog>
  );
}
