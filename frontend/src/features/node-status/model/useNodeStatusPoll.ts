/**
 * runtime/console/hooks/useNodeStatusPoll.ts — 运行时状态轮询（与编辑器 800ms 同惯例，值相等不更新）。
 * 数据层只认网关 HTTP：GET /nodes/status（节点状态）+ GET /flows（哪些流程在跑 → 决定节点按钮是否可点）。
 */
import { useEffect, useState } from "react";
import { fetchNodeStatuses, fetchRunningFlows } from "../../../shared/api";
import type { NodeStatus } from "../../../shared/types";

export type ConnState = "init" | "live" | "off";

export function useNodeStatusPoll(): {
  statusMap: Record<string, NodeStatus>;
  running: Set<string>;
  conn: ConnState;
} {
  const [statusMap, setStatusMap] = useState<Record<string, NodeStatus>>({});
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [conn, setConn] = useState<ConnState>("init");

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const list = await fetchNodeStatuses();
        if (!alive) return;
        const next: Record<string, NodeStatus> = {};
        for (const s of list) next[s.node_id] = s;
        setStatusMap((prev) => {
          const keys = Object.keys(next);
          if (keys.length === Object.keys(prev).length
            && keys.every((k) => prev[k] && prev[k].state === next[k].state
              && (prev[k].shape ?? "dot") === (next[k].shape ?? "dot") && prev[k].text === next[k].text)) return prev;
          return next;
        });
        setConn("live");
      } catch {
        if (alive) setConn("off");
      }
      try {
        const snaps = await fetchRunningFlows();
        if (!alive) return;
        const next = new Set(snaps.filter((s) => s.running).map((s) => s.id));
        setRunning((prev) => (prev.size === next.size && [...next].every((id) => prev.has(id)) ? prev : next));
      } catch {
        // 离线：按钮置灰
      }
    };
    void poll();
    const timer = window.setInterval(poll, 1000);
    return () => { alive = false; window.clearInterval(timer); };
  }, []);

  return { statusMap, running, conn };
}
