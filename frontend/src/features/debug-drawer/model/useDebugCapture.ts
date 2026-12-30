/**
 * runtime/console/hooks/useDebugCapture.ts — debug 节点按钮 → 调试抽屉的数据（仅在抽屉打开时轮询）。
 * 增量游标：GET /flows/:id/debug?cursor=&nodeId=，新消息头插，最多保留 100 条。
 */
import { useEffect, useRef, useState } from "react";
import { fetchDebugCapture } from "../../../shared/api";

export interface DebugEntry {
  node_id?: string;
  payload?: unknown;
  ts?: number;
  [k: string]: unknown;
}

export function useDebugCapture(tabId: string, debugNode: string | null): DebugEntry[] {
  const [debugList, setDebugList] = useState<DebugEntry[]>([]);
  const cursorRef = useRef(0);

  useEffect(() => {
    if (!debugNode || !tabId) return;
    cursorRef.current = 0;
    setDebugList([]);
    let alive = true;
    const poll = async () => {
      try {
        const r = await fetchDebugCapture(tabId, cursorRef.current, debugNode);
        if (!alive) return;
        if (r.cursor !== cursorRef.current) cursorRef.current = r.cursor;
        if (r.debug.length) setDebugList((prev) => [...r.debug, ...prev].slice(0, 100));
      } catch { /* 流程未运行：静默 */ }
    };
    void poll();
    const timer = window.setInterval(poll, 1000);
    return () => { alive = false; window.clearInterval(timer); };
  }, [debugNode, tabId]);

  return debugList;
}
