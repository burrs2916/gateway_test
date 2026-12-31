/**
 * features/debug-drawer/model/useDebugCapture.ts — 调试弹窗的数据面（debug 节点右侧按钮 → 捕获消息）。
 *
 * 增量游标：GET /flows/:id/debug?cursor=&nodeId=（nodeId 缺省 = 本流程全部 debug 节点）。
 *  - 每 500ms 拉一次；新消息头插（最新在上），最多保留 200 条；
 *  - 暂停 = 不拉（游标原地保留，继续后从断点续读）；清空只清显示，不动游标；
 *  - 拉取失败显式给出原因（流程未运行 / 网关不可达），不再静默空态；
 *  - refreshToken 变化 = 立刻拉一次（inject 注入后不等下一个周期）。
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { fetchDebugCapture } from "../../../shared/api";

export interface DebugEntry {
  node_id: string;
  flow_id?: string;
  name?: string;
  property?: string;
  msg_id?: string;
  value?: unknown;
  ts?: number;
  [k: string]: unknown;
}

/** node = 只看被点开的那个 debug 节点；flow = 本流程全部 debug 节点（Node-RED 调试侧栏口径）。 */
export type DebugScope = "node" | "flow";

export interface DebugCaptureOptions {
  tabId: string;
  /** 目标 debug 节点；null = 弹窗关闭，不拉取 */
  nodeId: string | null;
  scope?: DebugScope;
  paused?: boolean;
  intervalMs?: number;
  /** 变化即立刻拉一次（inject 之后） */
  refreshToken?: number;
}

export interface DebugCapture {
  /** 最新在上，最多 200 条 */
  entries: DebugEntry[];
  /** 本次打开以来累计捕获条数（含已清空 / 已滚出的） */
  total: number;
  /** 最近一次拉取失败的原因；null = 正常 */
  error: string | null;
  /** 最近一次拉取是否成功（实时在线） */
  live: boolean;
  clear: () => void;
  retry: () => void;
}

const MAX_ENTRIES = 200;

export function useDebugCapture(opts: DebugCaptureOptions): DebugCapture {
  const { tabId, nodeId, scope = "node", paused = false, intervalMs = 500, refreshToken = 0 } = opts;
  const [entries, setEntries] = useState<DebugEntry[]>([]);
  const [total, setTotal] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [live, setLive] = useState(false);
  const cursorRef = useRef(0);
  const pausedRef = useRef(paused);
  pausedRef.current = paused;
  const pollRef = useRef<() => void>(() => {});

  // 目标变化（换节点 / 换流程 / 换范围）：游标与列表归零，从头回读该目标的捕获
  useEffect(() => {
    cursorRef.current = 0;
    setEntries([]);
    setTotal(0);
    setError(null);
    setLive(false);
  }, [tabId, nodeId, scope]);

  useEffect(() => {
    if (!nodeId || !tabId) return;
    let alive = true;
    let inFlight = false;
    const poll = async () => {
      if (pausedRef.current || inFlight) return;
      inFlight = true;
      try {
        const r = await fetchDebugCapture(tabId, cursorRef.current, scope === "node" ? nodeId : undefined);
        if (!alive) return;
        cursorRef.current = r.cursor;
        setError(null);
        setLive(true);
        if (r.debug.length) {
          const added = r.debug.slice().reverse() as DebugEntry[];
          setTotal((n) => n + added.length);
          setEntries((prev) => [...added, ...prev].slice(0, MAX_ENTRIES));
        }
      } catch (e: unknown) {
        if (!alive) return;
        setLive(false);
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        inFlight = false;
      }
    };
    pollRef.current = () => { void poll(); };
    void poll();
    const timer = window.setInterval(() => { void poll(); }, intervalMs);
    return () => {
      alive = false;
      pollRef.current = () => {};
      window.clearInterval(timer);
    };
  }, [tabId, nodeId, scope, intervalMs]);

  // inject 之后立刻拉一次，不等下一个轮询周期
  useEffect(() => {
    if (refreshToken > 0) pollRef.current();
  }, [refreshToken]);

  const clear = useCallback(() => {
    setEntries([]);
    setTotal(0);
  }, []);
  const retry = useCallback(() => pollRef.current(), []);

  return { entries, total, error, live, clear, retry };
}
