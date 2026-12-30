/**
 * runtime/console/components/FlowCanvasPanel.tsx — 运行画布（React Flow，只读）。
 *
 * 与编辑器同源：同一套 nodeTypes / 画布底色 / 浮层色调 / 网格；差异是交互被关掉
 * （不可拖动、不可连线、deleteKeyCode=null），节点按钮仍可点（inject / debug）。
 */
import { Box, Chip } from "@mui/material";
import { ReactFlow, ReactFlowProvider, Background, BackgroundVariant, Controls, ControlButton, MiniMap, useReactFlow } from "@xyflow/react";
import type { Edge, Node } from "@xyflow/react";
import RadioButtonUncheckedIcon from "@mui/icons-material/RadioButtonUnchecked";
import MapOutlinedIcon from "@mui/icons-material/MapOutlined";
import VisibilityOffOutlinedIcon from "@mui/icons-material/VisibilityOffOutlined";
import { nodeTypes, gridColorFor } from "../../../entities/node";
import type { TOOLBAR_TONES, ToolbarTone } from "../../../entities/canvas";

/** 重设缩放（Node-RED zoomZero / 编辑器同款：回到 100%）。 */
function ResetZoomButton() {
  const { zoomTo } = useReactFlow();
  return (
    <ControlButton title="重设缩放（100%）" aria-label="重设缩放" onClick={() => zoomTo(1)}>
      <RadioButtonUncheckedIcon sx={{ fontSize: 14 }} />
    </ControlButton>
  );
}

export interface FlowCanvasPanelProps {
  tabId: string;
  nodes: Node[];
  edges: Edge[];
  canvasStyle: React.CSSProperties | undefined;
  gridBase: string;
  gridGap: number;
  toolbarTone: ToolbarTone;
  overlayTone: (typeof TOOLBAR_TONES)[ToolbarTone];
  minimapVisible: boolean;
  onToggleMinimap: () => void;
  zoom: number;
  onZoom: (zoom: number) => void;
  notice: string | null;
  savedViewport: { x: number; y: number; zoom: number } | undefined;
  onSelectNode: (id: string) => void;
  onPaneClick: () => void;
}

export function FlowCanvasPanel(props: FlowCanvasPanelProps) {
  const {
    tabId, nodes, edges, canvasStyle, gridBase, gridGap, toolbarTone, overlayTone,
    minimapVisible, onToggleMinimap, zoom, onZoom, notice, savedViewport, onSelectNode, onPaneClick,
  } = props;
  return (
    <Box sx={{ flex: 1, position: "relative", minWidth: 0, ...canvasStyle }}>
      {/* key=tabId：切流程时按该流程的视口存档重新挂载（与编辑器切 tab 恢复视口同语义） */}
      <ReactFlowProvider key={tabId}>
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          nodesDraggable={false}
          nodesConnectable={false}
          elementsSelectable
          onNodeClick={(_e, n) => onSelectNode(n.id)}
          onPaneClick={onPaneClick}
          onMove={(_e, vp) => onZoom(vp.zoom)}
          onInit={(inst) => onZoom(inst.getViewport().zoom)}
          defaultViewport={savedViewport ?? { x: 0, y: 0, zoom: 1 }}
          fitView={!savedViewport}
          fitViewOptions={{ maxZoom: 1, padding: 0.25 }}
          minZoom={0.2}
          maxZoom={2}
          deleteKeyCode={null}
          proOptions={{ hideAttribution: true }}
        >
          <Background variant={BackgroundVariant.Lines} gap={gridGap} lineWidth={1} color={gridColorFor(gridBase)} />
          <Controls showInteractive={false}>
            <ResetZoomButton />
            <ControlButton
              title={minimapVisible ? "隐藏缩略图" : "显示缩略图"}
              aria-label={minimapVisible ? "隐藏缩略图" : "显示缩略图"}
              onClick={onToggleMinimap}
            >
              {minimapVisible ? <VisibilityOffOutlinedIcon sx={{ fontSize: 14 }} /> : <MapOutlinedIcon sx={{ fontSize: 14 }} />}
            </ControlButton>
          </Controls>
          {minimapVisible && (
            <MiniMap
              pannable
              zoomable
              nodeColor={toolbarTone === "light" ? "#8791a3" : "#c7d0dd"}
              nodeStrokeColor={toolbarTone === "light" ? "#5a6474" : "#eef2f8"}
              maskColor={toolbarTone === "light" ? "rgba(255,255,255,0.68)" : "rgba(0,0,0,0.55)"}
              style={{
                backgroundColor: overlayTone.pillBg,
                border: `1px solid ${overlayTone.pillBorder}`,
                borderRadius: 6,
                boxShadow: overlayTone.shadow,
              }}
            />
          )}
        </ReactFlow>
      </ReactFlowProvider>
      <Chip
        size="small"
        label={`流程画布 · ${nodes.length} 个节点`}
        sx={{ position: "absolute", top: 8, left: 8, zIndex: 5, fontSize: 10, height: 22, bgcolor: "background.paper" }}
      />
      {/* 缩放比例读数（与编辑器同位置同样式） */}
      <Box
        title="当前缩放比例"
        sx={{
          position: "absolute", left: 52, bottom: 14, zIndex: 5,
          height: 26, px: 1, display: "flex", alignItems: "center",
          fontFamily: "monospace", fontSize: 11, fontWeight: 600,
          color: overlayTone.text, bgcolor: overlayTone.pillBg,
          border: `1px solid ${overlayTone.pillBorder}`,
          borderRadius: 1, boxShadow: overlayTone.shadow,
          userSelect: "none", pointerEvents: "none",
        }}
      >
        {Math.round(zoom * 100)}%
      </Box>
      {notice && (
        <Box sx={{
          position: "absolute", top: 8, left: "50%", transform: "translateX(-50%)", zIndex: 1001,
          px: 1.5, py: 0.6, borderRadius: 1.5, bgcolor: "error.main", color: "error.contrastText",
          fontSize: 11, boxShadow: 2,
        }}>{notice}</Box>
      )}
    </Box>
  );
}
