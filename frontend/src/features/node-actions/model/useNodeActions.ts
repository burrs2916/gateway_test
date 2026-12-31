/**
 * runtime/console/hooks/useNodeActions.ts — 节点按钮的行为（与编辑器同一条腿）。
 *
 * - inject 按钮：POST /flows/:id/probe（立即注入一次）；
 * - toggle 按钮（debug 节点）：开/关调试输出弹窗（同一节点再点一次关闭）；
 * - 属性区底部「立即注入」（list-editor inlineFooterInject 派发的事件）同样走 probe。
 */
import { useCallback, useEffect, useRef, type Dispatch, type SetStateAction } from "react";
import { probeNode } from "../../../shared/api";

export function useNodeActions(opts: {
  tabId: string;
  showNotice: (message: string, ms?: number) => void;
  clearNotice: () => void;
  setDebugNode: Dispatch<SetStateAction<string | null>>;
  /** 注入成功后回调：调试弹窗立刻拉一次（不等下一个轮询周期） */
  onProbed?: () => void;
}) {
  const { tabId, showNotice, clearNotice, setDebugNode, onProbed } = opts;
  const onProbedRef = useRef(onProbed);
  onProbedRef.current = onProbed;

  // inject 属性区底部「立即注入」（list-editor inlineFooterInject 派发的事件，与编辑器同一条腿）
  useEffect(() => {
    const onInject = (e: Event) => {
      const detail = (e as CustomEvent).detail as { nodeId?: string; flowId?: string; props?: unknown[] } | undefined;
      const nodeId = String(detail?.nodeId ?? "");
      const flowId = String(detail?.flowId ?? tabId);
      if (!nodeId) return;
      // 表单当前值（可能未保存）随 `__user_inject_props__` 带给运行时（Node-RED 同款）。
      const props = Array.isArray(detail?.props) ? detail.props : [];
      const payload = props.length > 0 ? { __user_inject_props__: props } : undefined;
      void probeNode(flowId, nodeId, payload).then(() => onProbedRef.current?.()).catch((err: unknown) => {
        showNotice(`注入失败：${err instanceof Error ? err.message : String(err)}`, 4000);
      });
    };
    window.addEventListener("idaq:flow-node-inject", onInject);
    return () => window.removeEventListener("idaq:flow-node-inject", onInject);
  }, [tabId, showNotice]);

  const handleNodeButton = useCallback((nodeId: string, spec: Record<string, unknown>) => {
    const flowId = String(spec.flowId ?? "");
    if (spec.action === "inject") {
      void probeNode(flowId, nodeId).then(() => {
        clearNotice();
        onProbedRef.current?.();
      }).catch((e: unknown) => {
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
