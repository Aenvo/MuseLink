import { useLanguage } from "@/lib/i18n";
import { memo, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ScrollText, Copy, Check, Pause, Play, Search, FoldVertical, UnfoldVertical, ChevronLeft, ChevronRight, Upload } from "lucide-react";
import { toast } from "sonner";
import { Card, CardHeader, CardTitle, CardContent } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Table, TableHeader, TableHead, TableBody, TableRow, TableCell } from "@/components/ui/table";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "@/components/ui/dialog";
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle, EmptyDescription } from "@/components/ui/empty";
import { Tooltip, TooltipTrigger, TooltipContent } from "@/components/ui/tooltip";
import { Notice } from "@/components/feedback";
import LogExportDialog, {
  filterLogRows,
  isApprovalEntry,
  isSteadyHealthProbe,
  matchesLogScope,
  mergeCombinedLogs,
  parseLog,
  type LogKind,
  type LogScope,
  type ParsedLog,
} from "@/components/log-export-dialog";
import { formatTime, type BridgeModel, type LogRecord, type LogBatch } from "@/lib/use-bridge";

const kinds = ["audit", "runtime"] as const;
const logLimit = 1000;
const clock = { en: logClock("en"), "zh-CN": logClock("zh-CN"), ja: logClock("ja"), ko: logClock("ko") };
const dateClock = { en: logDateClock("en"), "zh-CN": logDateClock("zh-CN"), ja: logDateClock("ja"), ko: logDateClock("ko") };

function logClock(language: string) {
  return new Intl.DateTimeFormat(language, { hour: "numeric", minute: "numeric", second: "numeric", hour12: false });
}

function logDateClock(language: string) {
  return new Intl.DateTimeFormat(language, { month: "2-digit", day: "2-digit", hour: "numeric", minute: "numeric", second: "numeric", hour12: false });
}

function startOfTodayMs(nowMs = Date.now()) {
  const start = new Date(nowMs);
  start.setHours(0, 0, 0, 0);
  return start.getTime();
}

type LogEntries = Record<LogKind, ParsedLog[]>;

function useLogFeed(active: boolean) {
  const { t, diagnostic } = useLanguage();
  const [records, setRecords] = useState<LogEntries>({ audit: [], runtime: [] });
  const after = useRef<Record<LogKind, number | null>>({ audit: null, runtime: null });
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!active || !isTauri()) return;
    let disposed = false;
    let reading = false;
    let readAgain = false;
    let subscriptionFailed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let pending: Record<LogKind, LogRecord[]> = { audit: [], runtime: [] };

    const merge = (kind: LogKind, incoming: LogRecord[], replaceThrough?: number) => {
      if (incoming.length === 0 && replaceThrough === undefined) return;
      setRecords(previous => {
        const before = previous[kind];
        const cache = new Map(before.map(entry => [entry.record.seq, entry]));
        const entries = new Map(cache);
        if (replaceThrough !== undefined) {
          for (const seq of entries.keys()) {
            if (seq <= replaceThrough) entries.delete(seq);
          }
        }
        for (const record of incoming) {
          const cached = cache.get(record.seq);
          entries.set(record.seq, cached?.record.text === record.text && cached.record.persisted === record.persisted
            ? cached : parseLog(record));
        }
        const next = [...entries.values()].sort((a, b) => a.record.seq - b.record.seq).slice(-logLimit);
        return next.length === before.length && next.every((entry, index) => entry === before[index])
          ? previous : { ...previous, [kind]: next };
      });
    };

    const refresh = async () => {
      if (disposed) return;
      if (reading) { readAgain = true; return; }
      reading = true;
      try {
        const batches = await Promise.all(kinds.map(kind => invoke<LogBatch>("get_logs", { kind, after: after.current[kind] })));
        if (disposed) return;
        batches.forEach((batch, index) => {
          const kind = kinds[index];
          after.current[kind] = batch.last_seq;
          merge(kind, batch.entries, batch.gap ? batch.last_seq : undefined);
        });
        const errors = batches.flatMap(batch => batch.error ? [diagnostic(batch.error)] : []);
        if (subscriptionFailed) errors.push(t("日志事件订阅失败，已使用定时补齐。"));
        setError(errors.join(" · ") || null);
      } catch (e) {
        if (!disposed) setError(t("读取日志失败：{0}", diagnostic(String(e))));
      } finally {
        reading = false;
        if (readAgain && !disposed) { readAgain = false; void refresh(); }
      }
    };

    const subscriptions = Promise.allSettled([
      listen<LogRecord>("bridge-log", ({ payload }) => {
        if (disposed) return;
        const entries = pending[payload.kind];
        entries.push(payload);
        if (entries.length > logLimit) entries.shift();
        timer ??= setTimeout(() => {
          for (const kind of kinds) merge(kind, pending[kind]);
          pending = { audit: [], runtime: [] };
          timer = undefined;
        }, 100);
      }),
      listen("bridge-log-gap", () => { void refresh(); }),
    ]).then(results => {
      subscriptionFailed = results.some(result => result.status === "rejected");
      if (!disposed) void refresh();
      return results.flatMap(result => result.status === "fulfilled" ? [result.value] : []);
    });
    const fallback = setInterval(() => void refresh(), 15000);
    return () => {
      disposed = true;
      clearInterval(fallback);
      clearTimeout(timer);
      void subscriptions.then(stops => stops.forEach(stop => stop()));
    };
  }, [active, diagnostic, t]);
  return { records, error };
}

type DisplayLogRow = {
  key: string;
  entry: ParsedLog;
  foldedHealthCount: number;
};

function formatDisplaySummary(entry: ParsedLog, foldedHealthCount: number, t: ReturnType<typeof useLanguage>["t"]) {
  if (foldedHealthCount > 0) {
    const endpoint = String(entry.object?.endpoint ?? "/agent/v1/health");
    return foldedHealthCount > 1
      ? t("{0} · 常规健康探测正常（已折叠 {1} 次）", endpoint, foldedHealthCount)
      : t("{0} · 常规健康探测正常", endpoint);
  }
  const endpoint = String(entry.object?.endpoint ?? "");
  if (endpoint === "/internal/approval-expired") {
    const root = entry.object?.root ? String(entry.object.root) : "";
    const detail = entry.object?.path ? String(entry.object.path) : "";
    const token = entry.object?.token_name ? `[${String(entry.object.token_name)}] ` : "";
    return `${token}${t("命令审批已超时")} ${[root, detail].filter(Boolean).join(" ")}`.trim();
  }
  if (endpoint === "/internal/timed-grant") {
    const token = entry.object?.token_name ? `[${String(entry.object.token_name)}] ` : "";
    const detail = entry.object?.path ? String(entry.object.path) : "";
    return `${token}${t("限时免审批变更")} ${detail}`.trim();
  }
  if (endpoint.startsWith("/approval/api/approvals/decide")) {
    const detail = entry.object?.path ? String(entry.object.path) : "";
    const actor = entry.object?.actor ? ` (${String(entry.object.actor)})` : "";
    return `${t("远程命令审批")} ${detail}${actor}`.trim();
  }
  return entry.summary;
}

function sourceBadgeLabel(entry: ParsedLog, t: ReturnType<typeof useLanguage>["t"]) {
  if (entry.record.kind === "runtime") return t("运行");
  if (isApprovalEntry(entry)) return t("审批");
  return t("访问");
}

function runtimeCategoryLabel(entry: ParsedLog, t: ReturnType<typeof useLanguage>["t"]): string | null {
  if (entry.record.kind !== "runtime") return null;
  const category = typeof entry.object?.category === "string" ? entry.object.category : null;
  switch (category) {
    case "tunnel": return t("通道");
    case "index": return t("索引");
    case "health": return t("健康");
    case "service": return t("服务");
    case "internal": return t("内部");
    default: return null;
  }
}

function resultBadgeVariant(code: string): "danger" | "warning" | "outline" {
  if (code === "error") return "danger";
  if (code === "warning" || code === "warn") return "warning";
  const num = Number(code);
  if (Number.isFinite(num)) {
    if (num >= 500 || num === 401 || num === 403) return "danger";
    if (num >= 400 && num < 500) return "warning";
  }
  return "outline";
}

const LogTableRow = memo(function LogTableRow({
  row,
  showScopeTag,
  todayStartMs,
  show,
}: {
  row: DisplayLogRow;
  showScopeTag: boolean;
  todayStartMs: number;
  show: (entry: ParsedLog, trigger: HTMLButtonElement) => void;
}) {
  const { language, t } = useLanguage();
  const { entry, foldedHealthCount } = row;
  const text = formatDisplaySummary(entry, foldedHealthCount, t);
  const categoryLabel = runtimeCategoryLabel(entry, t);
  const formattedTime = entry.time && Number.isFinite(entry.timeMs)
    ? (entry.timeMs >= todayStartMs ? clock[language].format(entry.timeMs) : dateClock[language].format(entry.timeMs))
    : "—";
  return (
    <TableRow className="log-row">
      <TableCell className="whitespace-nowrap text-sm tabular-nums">{formattedTime}</TableCell>
      <TableCell className="max-w-72 text-sm">
        <div className="flex min-w-0 items-center gap-1.5">
          {showScopeTag ? (
            <Badge variant={entry.record.kind === "runtime" ? "secondary" : "outline"} className="shrink-0 text-[11px]">
              {sourceBadgeLabel(entry, t)}
            </Badge>
          ) : null}
          {categoryLabel ? (
            <Badge variant="outline" className="shrink-0 text-[11px]">
              {categoryLabel}
            </Badge>
          ) : null}
          <Tooltip>
            <TooltipTrigger asChild><span className="min-w-0 flex-1 truncate">{text}</span></TooltipTrigger>
            <TooltipContent className="max-w-sm break-all">{text}</TooltipContent>
          </Tooltip>
        </div>
      </TableCell>
      <TableCell>
        <div className="flex items-center gap-1.5">
          <Badge variant={resultBadgeVariant(entry.code)}>{entry.code}</Badge>
          {foldedHealthCount > 1 ? <Badge variant="secondary">×{foldedHealthCount}</Badge> : null}
        </div>
      </TableCell>
      <TableCell><Button variant="ghost" size="sm" onClick={event => show(entry, event.currentTarget)} aria-label={t("查看日志 {0} 详情", entry.record.seq)}>{t("详情")}</Button></TableCell>
    </TableRow>
  );
});

export default function Logs({ bridge, selected }: { bridge: BridgeModel; selected: boolean }) {
  const feed = useLogFeed(selected && bridge.windowVisible);
  return selected ? <LogView bridge={bridge} feed={feed} /> : null;
}

function LogView({ bridge, feed }: { bridge: BridgeModel; feed: ReturnType<typeof useLogFeed> }) {
  const { language, t } = useLanguage();
  const [scope, setScope] = useState<LogScope>("all");
  const [collapseHealth, setCollapseHealth] = useState(true);
  const [query, setQuery] = useState("");
  const search = useDeferredValue(query.toLocaleLowerCase());
  const [resultFilter, setResultFilter] = useState("all");
  const [windowMinutes, setWindowMinutes] = useState("all");
  const [frozen, setFrozen] = useState<LogEntries | null>(null);
  const [detail, setDetail] = useState<ParsedLog | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  const detailTrigger = useRef<HTMLButtonElement | null>(null);
  const closeDetailButton = useRef<HTMLButtonElement | null>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  useEffect(() => {
    setPage(1);
  }, [scope, search, windowMinutes, resultFilter, collapseHealth, pageSize]);
  const activeRecords = frozen ?? feed.records;
  const source = useMemo(() => {
    if (scope === "all") return mergeCombinedLogs(activeRecords.audit, activeRecords.runtime);
    if (scope === "runtime") return activeRecords.runtime;
    return activeRecords.audit;
  }, [activeRecords, scope]);
  const rows = useMemo<DisplayLogRow[]>(() => {
    const filtered = filterLogRows(source, scope, search, windowMinutes, resultFilter, Date.now()).reverse();
    const shouldFoldHealth = collapseHealth && (scope === "all" || scope === "audit");
    if (!shouldFoldHealth) {
      return filtered.map(entry => ({
        key: `${entry.record.kind}:${entry.record.seq}`,
        entry,
        foldedHealthCount: 0,
      }));
    }
    const grouped: DisplayLogRow[] = [];
    for (const entry of filtered) {
      if (isSteadyHealthProbe(entry)) {
        const last = grouped[grouped.length - 1];
        if (last && last.foldedHealthCount > 0) {
          last.foldedHealthCount += 1;
        } else {
          grouped.push({
            key: `health:${entry.record.kind}:${entry.record.seq}`,
            entry,
            foldedHealthCount: 1,
          });
        }
      } else {
        grouped.push({
          key: `${entry.record.kind}:${entry.record.seq}`,
          entry,
          foldedHealthCount: 0,
        });
      }
    }
    return grouped;
  }, [source, scope, search, windowMinutes, resultFilter, collapseHealth]);
  const newCount = useMemo(() => {
    if (!frozen) return 0;
    const countKind = (kind: LogKind) => {
      const lastSeq = frozen[kind][frozen[kind].length - 1]?.record.seq ?? 0;
      return feed.records[kind].filter(entry => entry.record.seq > lastSeq && matchesLogScope(entry, scope)).length;
    };
    if (scope === "all") return countKind("audit") + countKind("runtime");
    if (scope === "runtime") return countKind("runtime");
    return countKind("audit");
  }, [frozen, feed.records, scope]);
  const show = useCallback((entry: ParsedLog, trigger: HTMLButtonElement) => { detailTrigger.current = trigger; setDetail(entry); }, []);
  const showHealthToggle = scope === "all" || scope === "audit";
  const totalPages = Math.max(1, Math.ceil(rows.length / pageSize));
  const currentPage = Math.min(page, totalPages);
  const pagedRows = useMemo(
    () => rows.slice((currentPage - 1) * pageSize, currentPage * pageSize),
    [rows, currentPage, pageSize],
  );
  const todayStartMs = startOfTodayMs();

  const healthToggleLabel = collapseHealth
    ? t("已折叠连续健康探测，点击展开")
    : t("已展开全部健康探测，点击折叠");

  return <div className="page-stack">
    {feed.error ? <Notice title={t("日志存储需要检查")} error>{feed.error}</Notice> : null}
    <Card>
      <CardHeader>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <CardTitle>{t("日志")}</CardTitle>
          <div className="flex items-center gap-2">
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  className="size-9"
                  aria-label={t("导出日志")}
                  onClick={() => setExportOpen(true)}
                >
                  <Upload />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t("导出日志")}</TooltipContent>
            </Tooltip>
            <Button size="sm" onClick={() => setFrozen(value => value ? null : { audit: [...feed.records.audit], runtime: [...feed.records.runtime] })}>
              {frozen ? <Play data-icon="inline-start" /> : <Pause data-icon="inline-start" />}
              {frozen ? t("继续同步") + (newCount > 0 ? ` (${newCount})` : "") : t("暂停同步")}
            </Button>
          </div>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <div className="grid grid-cols-2 gap-3 min-[600px]:grid-cols-[auto_auto_auto_minmax(0,1fr)]">
          <Select value={windowMinutes} onValueChange={setWindowMinutes}>
            <SelectTrigger id="log-time" aria-label={t("时间范围")} className="w-full min-[600px]:w-auto">
              <SelectValue />
            </SelectTrigger>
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
          <Select value={resultFilter} onValueChange={setResultFilter}>
            <SelectTrigger id="log-result" aria-label={t("结果")} className="w-full min-[600px]:w-auto">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                <SelectItem value="all">{t("所有结果")}</SelectItem>
                <SelectItem value="errors">{t("错误与警告")}</SelectItem>
                <SelectItem value="success">{t("正常记录")}</SelectItem>
              </SelectGroup>
            </SelectContent>
          </Select>
          <Select value={scope} onValueChange={value => setScope(value as LogScope)}>
            <SelectTrigger id="log-kind" aria-label={t("显示内容")} className="w-full min-[600px]:w-auto">
              <SelectValue />
            </SelectTrigger>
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
          <div className="col-span-2 flex items-center gap-2 min-[600px]:col-span-1">
            <div className="relative min-w-0 flex-1">
              <Search aria-hidden="true" className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                ref={searchInput}
                id="log-query"
                name="log_query"
                aria-label={t("检索")}
                autoComplete="off"
                spellCheck={false}
                className="pl-9"
                value={query}
                onChange={e => setQuery(e.target.value)}
                placeholder={t("查找记录…")}
              />
            </div>
            {showHealthToggle ? (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button
                    type="button"
                    variant={collapseHealth ? "secondary" : "outline"}
                    size="icon"
                    aria-pressed={collapseHealth}
                    aria-label={healthToggleLabel}
                    onClick={() => setCollapseHealth(value => !value)}
                  >
                    {collapseHealth ? <FoldVertical /> : <UnfoldVertical />}
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{healthToggleLabel}</TooltipContent>
              </Tooltip>
            ) : null}
          </div>
        </div>
        {rows.length ? (
          <>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t("时间")}</TableHead>
                  <TableHead>{t("操作或消息")}</TableHead>
                  <TableHead>{t("结果")}</TableHead>
                  <TableHead><span className="sr-only">{t("详情操作")}</span></TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>{pagedRows.map(row => <LogTableRow key={row.key} row={row} showScopeTag={scope === "all" || scope === "exec" || scope === "approvals"} todayStartMs={todayStartMs} show={show} />)}</TableBody>
            </Table>
            <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
              <div className="flex items-center gap-2 text-caption text-muted-foreground">
                <span className="tabular-nums">{t("共 {0} 条", rows.length)}</span>
                <Select value={String(pageSize)} onValueChange={value => setPageSize(Number(value))}>
                  <SelectTrigger aria-label={t("每页条数")} className="h-8 w-auto text-caption">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="20">{t("{0} 条/页", 20)}</SelectItem>
                      <SelectItem value="50">{t("{0} 条/页", 50)}</SelectItem>
                      <SelectItem value="100">{t("{0} 条/页", 100)}</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </div>
              <div className="flex items-center gap-2">
                <span className="text-caption tabular-nums text-muted-foreground">
                  {t("第 {0}/{1} 页", currentPage, totalPages)}
                </span>
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  disabled={currentPage <= 1}
                  aria-label={t("上一页")}
                  onClick={() => setPage(value => Math.max(1, value - 1))}
                >
                  <ChevronLeft className="size-4" />
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  disabled={currentPage >= totalPages}
                  aria-label={t("下一页")}
                  onClick={() => setPage(value => Math.min(totalPages, value + 1))}
                >
                  <ChevronRight className="size-4" />
                </Button>
              </div>
            </div>
          </>
        ) : (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon"><ScrollText /></EmptyMedia>
              <EmptyTitle>{t("暂无匹配记录")}</EmptyTitle>
              <EmptyDescription>{t("连接器收到请求或发生状态变化后会记录日志，也可以调整筛选条件。")}</EmptyDescription>
            </EmptyHeader>
          </Empty>
        )}
      </CardContent>
    </Card>
    <Dialog open={detail !== null} onOpenChange={open => { if (!open) { setDetail(null); setCopied(false); } }}>
      <DialogContent
        onOpenAutoFocus={event => {
          event.preventDefault();
          closeDetailButton.current?.focus();
        }}
        onCloseAutoFocus={event => {
          event.preventDefault();
          (detailTrigger.current?.isConnected ? detailTrigger.current : searchInput.current)?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t("日志详情")}</DialogTitle>
          <DialogDescription>{detail?.time ? formatTime(detail.time, language) : t("尚无记录")} · {detail?.record.persisted ? t("已写入日志文件") : t("尚未写入文件，请检查存储")}</DialogDescription>
        </DialogHeader>
        <div className="relative">
          <pre className="max-h-[55vh] overflow-auto whitespace-pre-wrap break-all rounded-md bg-muted p-3 pr-11 text-caption">{detail?.object ? JSON.stringify(detail.object, null, 2) : detail?.record.text}</pre>
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={copied ? t("已复制") : t("复制日志")}
                className="absolute right-2 top-2 bg-muted/80 text-muted-foreground hover:bg-background/80 hover:text-foreground"
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(detail?.record.text ?? "");
                    setCopied(true);
                    toast.success(t("日志已复制"));
                  } catch {
                    toast.error(t("日志复制失败，请选择内容后手动复制。"));
                  }
                }}
              >
                {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
              </Button>
            </TooltipTrigger>
            <TooltipContent>{copied ? t("已复制") : t("复制日志")}</TooltipContent>
          </Tooltip>
        </div>
        <DialogFooter>
          <Button ref={closeDetailButton} onClick={() => setDetail(null)}>{t("关闭")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
    <LogExportDialog
      open={exportOpen}
      onOpenChange={setExportOpen}
      bridge={bridge}
      initialScope={scope}
      initialResult={resultFilter}
      initialWindow={windowMinutes}
      initialQuery={query}
    />
  </div>;
}
