/**
 * runtime/console/components/InspectorPanel.tsx — 右侧面板（二选一）：
 * - 调试抽屉：debug 节点按钮打开，列出该节点的捕获消息（Node-RED debug 侧栏语义）；
 * - 属性面板：选中节点的只读属性视图（FlowNodePropertyView，与编辑器同源），
 *   只有 manifest 标了 runtimeTunable 的字段可现场调整（PATCH → runtime-overrides.json）。
 */
import { Box, Typography, Paper, Button } from "@mui/material";
import { FlowNodePropertyView } from "../../../entities/node";
import type { NodeStatus } from "../../../shared/types";
import type { FlowNodeDef } from "../../../shared/types";
import type { DebugEntry } from "../../../features/debug-drawer";

export interface InspectorPanelProps {
  tabId: string;
  tabName: (id: string) => string;
  selected: FlowNodeDef | null;
  debugNode: string | null;
  debugList: DebugEntry[];
  overrides: Record<string, Record<string, unknown>>;
  saving: boolean;
  statusMap: Record<string, NodeStatus>;
  flows: FlowNodeDef[];
  screens: string[];
  screenIdOf: (n: FlowNodeDef) => string;
  openScreen: (n: FlowNodeDef) => void;
  patchParams: (nodeId: string, params: Record<string, unknown>) => Promise<void>;
}

export function InspectorPanel(props: InspectorPanelProps) {
  const { tabId, tabName, selected, debugNode, debugList, overrides, saving, statusMap, flows, screens, screenIdOf, openScreen, patchParams } = props;
  return (
    <Paper square elevation={0} sx={{ width: 320, flexShrink: 0, borderLeft: "1px solid", borderColor: "divider", overflow: "auto", p: 1.5, py: 1.25 }}>
      {debugNode ? (
        <>
          <Typography variant="subtitle2" sx={{ mb: 1 }}>调试输出 · {tabName(tabId)}</Typography>
          {debugList.length === 0 ? (
            <Typography variant="caption" sx={{ color: "text.secondary" }}>暂无消息（点击左侧 inject 按钮触发一次）</Typography>
          ) : debugList.map((m, i) => (
            <pre key={i} style={{ whiteSpace: "pre-wrap", wordBreak: "break-all", fontSize: 11, margin: "0 0 8px", padding: 8, borderRadius: 4, border: "1px solid #333" }}>
              {JSON.stringify(m, null, 2)}
            </pre>
          ))}
        </>
      ) : selected ? (
        <>
          {selected.type === "idaq-spatial-screen" && (
            <Box sx={{ mb: 1, p: 1, borderRadius: 1, border: "1px solid", borderColor: "divider", display: "flex", alignItems: "center", gap: 1 }}>
              <Typography sx={{ fontSize: 11, flex: 1, color: "text.secondary" }}>
                {(() => {
                  const sid = screenIdOf(selected);
                  return sid && screens.includes(sid) ? `运行画面 · ${sid}` : sid ? `画面 ${sid} 尚未生成` : "未生成画面 ID";
                })()}
              </Typography>
              <Button size="small" variant="contained" onClick={() => openScreen(selected)} sx={{ fontSize: 10, py: 0.25 }}>打开画面</Button>
            </Box>
          )}
          <Typography variant="caption" sx={{ display: "block", mb: 1, fontSize: 10, color: "text.disabled", lineHeight: 1.5 }}>
            运行态：绿条字段可现场调整（阈值/节奏/调试开关），其余只读；节点不可删除、拖动或连线。
          </Typography>
          <FlowNodePropertyView
            node={{ ...selected, ...(overrides[selected.id] ?? {}) }}
            flows={flows}
            status={statusMap[selected.id] ? { state: statusMap[selected.id].state, text: statusMap[selected.id].text } : undefined}
            onChange={(k, v) => void patchParams(selected.id, { [k]: v })}
            onPatch={(patch) => void patchParams(selected.id, patch)}
            overrides={overrides[selected.id]}
            busy={saving}
          />
        </>
      ) : null}
    </Paper>
  );
}
