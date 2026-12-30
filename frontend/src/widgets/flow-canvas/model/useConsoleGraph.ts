/**
 * runtime/console/hooks/useConsoleGraph.ts — 画布数据（节点 / 连线）与编辑器同源：
 * 同一套 toFlowNodes / toFlowEdges + 同一套节点视觉（flowNodeVisual），只把数据换成运行时状态。
 *
 * 只读语义：节点不可拖动/连线/删除（ReactFlow 侧关掉），属性区只开放 runtimeTunable 字段。
 */
import { useMemo } from "react";
import { toFlowEdges, toFlowNodes } from "../../../entities/node";
import type { NodeStatus } from "../../../shared/types";
import type { FlowNodeDef } from "../../../shared/types";

export function useConsoleGraph(args: {
  flows: FlowNodeDef[];
  tabId: string;
  running: Set<string>;
  selectedId: string | null;
  statusMap: Record<string, NodeStatus>;
  debugNode: string | null;
  bgLum: number;
  gridBase: string;
  handleNodeButton: (nodeId: string, spec: Record<string, unknown>) => void;
}) {
  const { flows, tabId, running, selectedId, statusMap, debugNode, bgLum, gridBase, handleNodeButton } = args;

  const nodes = useMemo(
    () => toFlowNodes(flows, tabId, true, { dirty: false, running: running.has(tabId) }).map((n) => ({
      ...n,
      selected: n.id === selectedId,
      data: {
        ...n.data,
        bgLum,
        // 状态行底色取画布底色（Node-RED view-background 同口径）
        bgColor: gridBase,
        status: statusMap[n.id]
          ? { state: statusMap[n.id].state, shape: statusMap[n.id].shape, text: statusMap[n.id].text, ts: statusMap[n.id].ts }
          : undefined,
        // debug 节点按钮的 toggled = 调试抽屉是否正看着这个节点；
        // 只对 toggle 按钮写 toggled——inject 是「点一下触发」按钮，写成 false 会被渲染成 0.2 透明度像禁用。
        ...(n.data.button ? {
          button: {
            ...(n.data.button as Record<string, unknown>),
            ...((n.data.button as { action?: string }).action === "toggle" ? { toggled: debugNode === n.id } : {}),
          },
        } : {}),
        onNodeButton: handleNodeButton,
      },
    })),
    [flows, tabId, running, selectedId, bgLum, gridBase, statusMap, debugNode, handleNodeButton],
  );
  const edges = useMemo(() => toFlowEdges(flows, tabId), [flows, tabId]);

  return { nodes, edges };
}
