/**
 * runtime/console/hooks/useNodeActions.ts — 节点按钮的行为（与编辑器同一条腿）。
 *
 * - inject 按钮：POST /flows/:id/probe（立即注入一次）；
 * - toggle 按钮（debug 节点）：开/关调试抽屉（同一节点再点一次收起）；
 * - 属性区底部「立即注入」（list-editor inlineFooterInject 派发的事件）同样走 probe。
 */
import { useCallback, useEffect, type Dispatch, type SetStateAction } from "react";
import { probeNode } from "../../../shared/api";

export function useNodeActions(opts: {
  tabId: string;
  showNotice: (message: string, ms?: number) => void;
  clearNotice: () => void;
  setDebugNode: Dispatch<SetStateAction<string | null>>;
}) {
  const { tabId, showNotice, clearNotice, setDebugNode } = opts;

  // inject 属性区底部「立即注入」（list-editor inlineFooterInject 派发的事件，与编辑器同一条腿）
  useEffect(() => {
    const onInject = (e: Event) => {
      const detail = (e as CustomEvent).detail as { nodeId?: string; flowId?: string } | undefined;
      const nodeId = String(detail?.nodeId ?? "");
      const flowId = String(detail?.flowId ?? tabId);
      if (!nodeId) return;
      void probeNode(flowId, nodeId).catch((err: unknown) => {
        showNotice(`注入失败：${err instanceof Error ? err.message : String(err)}`, 4000);
      });
    };
    window.addEventListener("idaq:flow-node-inject", onInject);
    return () => window.removeEventListener("idaq:flow-node-inject", onInject);
  }, [tabId, showNotice]);

  const handleNodeButton = useCallback((nodeId: string, spec: Record<string, unknown>) => {
    const flowId = String(spec.flowId ?? "");
    if (spec.action === "inject") {
      void probeNode(flowId, nodeId).then(() => clearNotice()).catch((e: unknown) => {
        showNotice(`注入失败：${e instanceof Error ? e.message : String(e)}`, 4000);
      });
      return;
    }
    if (spec.action === "toggle") {
      setDebugNode((prev) => (prev === nodeId ? null : nodeId));
    }
  }, [clearNotice, showNotice, setDebugNode]);

  return { handleNodeButton };
}
