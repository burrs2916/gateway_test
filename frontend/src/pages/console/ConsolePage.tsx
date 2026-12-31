/**
 * pages/console/ConsolePage.tsx — 网关运行时控制台（预览/发布后打开的那一页）· FSD pages 层。
 *
 * 与编辑器画布同源：同一套 React Flow 画布构件 + 同一套 CapabilityNode / nodeTypes / toFlowNodes / toFlowEdges
 * （entities/node/ui/CapabilityNode.tsx）+ 同一个 MUI 主题（shared/theme/buildTheme.ts）+ 同一套画布底色/
 * 浮层色调（entities/canvas/model/canvasStyle.ts）+ 同一套只读属性视图（entities/node/ui/PropertyView.tsx）。
 * 差异只在数据层（shared/api/runtimeClient.ts → 网关 HTTP）：状态轮询 /nodes/status、运行态 /flows。
 *
 * 本文件只做编排（不写 DOM 细节、不直接引用画布库、不发请求），按 FSD 向下依赖：
 *   widgets/   console-header（顶栏）/ flow-canvas（画布 + useConsoleGraph）/ inspector-panel（右侧面板）
 *   features/  console-tabs / node-status / node-actions / debug-drawer / runtime-tuning
 *   entities/  node · flow · group · canvas（模型与节点 UI）
 *   shared/    api（唯一 fetch 点）· lib（useNotice）· theme · types
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { Box } from "@mui/material";
import { colorLuminance } from "../../entities/node";
import { canvasBackgroundStyle, canvasBaseColor, TOOLBAR_TONES } from "../../entities/canvas";
import type { GatewayConsoleBootstrap } from "../../shared/api";
import type { FlowNodeDef } from "../../shared/types";
import { ConsoleHeader } from "../../widgets/console-header";
import { FlowCanvasPanel } from "../../widgets/flow-canvas";
import { InspectorPanel } from "../../widgets/inspector-panel";
import { useConsoleTabs } from "../../features/console-tabs";
import { useNotice } from "../../shared/lib";
import { useNodeStatusPoll } from "../../features/node-status";
import { DebugDialog } from "../../features/debug-drawer";
import { useRuntimeOverrides } from "../../features/runtime-tuning";
import { useNodeActions } from "../../features/node-actions";
import { useConsoleGraph } from "../../widgets/flow-canvas";

export function GatewayConsole({ boot }: { boot: GatewayConsoleBootstrap }) {
  const { flows, tabs, tabId, setTabId, tabName } = useConsoleTabs(boot);
  const { notice, showNotice, clearNotice } = useNotice();
  const { statusMap, running, conn } = useNodeStatusPoll();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [debugNode, setDebugNode] = useState<string | null>(null);
  // inject 成功后自增 → 调试弹窗立刻拉一次（不等下一个 500ms 轮询周期）
  const [debugTick, setDebugTick] = useState(0);
  const [minimapVisible, setMinimapVisible] = useState(boot.minimapVisible !== false);
  // 视口与编辑器同源：scene.flowViewports[tabId]（没有存档才 fitView）
  const savedViewport = boot.viewports?.[tabId];
  const [zoom, setZoom] = useState(() => savedViewport?.zoom ?? 1);
  // 切流程：缩放读数跟随该流程视口存档（无存档时由 fitView 的 onInit 回读）
  useEffect(() => {
    setZoom(boot.viewports?.[tabId]?.zoom ?? 1);
  }, [tabId, boot.viewports]);

  const { overrides, saving, patchParams } = useRuntimeOverrides(tabId, showNotice, clearNotice);
  const { handleNodeButton } = useNodeActions({ tabId, showNotice, clearNotice, setDebugNode, onProbed: () => setDebugTick((n) => n + 1) });
  // 被调试的 debug 节点：运行态是否启用 = 覆盖值优先，其次流程定义（缺省 true）
  const debugNodeDef = useMemo(() => flows.find((n) => n.id === debugNode) ?? null, [flows, debugNode]);
  const debugActive = (overrides[debugNode ?? ""]?.active ?? debugNodeDef?.active ?? true) !== false;

  const canvasBg = boot.canvasBg;
  const canvasStyle = useMemo(() => canvasBackgroundStyle(canvasBg), [canvasBg]);
  const gridBase = useMemo(() => canvasBaseColor(canvasBg), [canvasBg]);
  const bgLum = useMemo(() => colorLuminance(gridBase), [gridBase]);
  const gridGap = boot.gridGap && boot.gridGap > 0 ? boot.gridGap : 20;
  // 与编辑器同款浮层色调：画布亮底 → 浅色浮层深字；画布暗底 → 深色浮层浅字
  const toolbarTone = colorLuminance(gridBase) > 0.5 ? "light" : "dark";
  const overlayTone = TOOLBAR_TONES[toolbarTone];

  const { nodes, edges } = useConsoleGraph({
    flows, tabId, running, selectedId, statusMap, debugNode, bgLum, gridBase, handleNodeButton,
  });
  const selected = useMemo(() => flows.find((n) => n.id === selectedId) ?? null, [flows, selectedId]);

  // 大屏节点（idaq-spatial-screen）就是「视图画面」的入口：点这个组件即打开它的运行画面
  // （/screens/<screenId>/index.html）。顶栏不再有「视图画面」按钮——没有组件就没有入口。
  const screenIdOf = useCallback((n: FlowNodeDef): string => {
    const cfg = (n.config ?? {}) as Record<string, unknown>;
    return String(n.screenId ?? cfg.screenId ?? "").trim();
  }, []);
  const openScreen = useCallback((n: FlowNodeDef) => {
    if (n.type !== "idaq-spatial-screen") return;
    const sid = screenIdOf(n);
    if (!sid || !(boot.screens ?? []).includes(sid)) {
      showNotice(sid ? `大屏 ${sid} 的画面尚未生成到运行时（重新预览/发布后可用）` : "该大屏节点尚未生成画面 ID", 4000);
      return;
    }
    window.open(`/screens/${encodeURIComponent(sid)}/index.html`, "_blank", "noopener");
  }, [boot.screens, screenIdOf, showNotice]);

  const selectNode = useCallback((id: string) => {
    setSelectedId(id);
    const node = flows.find((f) => f.id === id);
    if (node) openScreen(node);
  }, [flows, openScreen]);

  const selectTab = useCallback((id: string) => {
    setTabId(id);
    setSelectedId(null);
    setDebugNode(null);
  }, [setTabId]);

  return (
    <Box sx={{ display: "flex", flexDirection: "column", height: "100vh", bgcolor: "background.default" }}>
      <ConsoleHeader name={boot.name} tabs={tabs} tabId={tabId} conn={conn} onSelectTab={selectTab} />
      <Box sx={{ flex: 1, display: "flex", minHeight: 0 }}>
        <FlowCanvasPanel
          tabId={tabId}
          nodes={nodes}
          edges={edges}
          canvasStyle={canvasStyle}
          gridBase={gridBase}
          gridGap={gridGap}
          toolbarTone={toolbarTone}
          overlayTone={overlayTone}
          minimapVisible={minimapVisible}
          onToggleMinimap={() => setMinimapVisible((v) => !v)}
          zoom={zoom}
          onZoom={setZoom}
          notice={notice}
          savedViewport={savedViewport}
          onSelectNode={selectNode}
          onPaneClick={() => setSelectedId(null)}
        />
        {selected && (
          <InspectorPanel
            selected={selected}
            overrides={overrides}
            saving={saving}
            statusMap={statusMap}
            flows={flows}
            screens={boot.screens ?? []}
            screenIdOf={screenIdOf}
            openScreen={openScreen}
            patchParams={patchParams}
          />
        )}
      </Box>
      <DebugDialog
        open={debugNode !== null}
        tabId={tabId}
        tabName={tabName(tabId)}
        node={debugNodeDef}
        active={debugActive}
        enabling={saving}
        onEnable={() => { if (debugNode) void patchParams(debugNode, { active: true }); }}
        refreshToken={debugTick}
        onClose={() => setDebugNode(null)}
      />
    </Box>
  );
}
