/**
 * runtime/console/components/InspectorPanel.tsx — 右侧属性面板：
 * 选中节点的只读属性视图（FlowNodePropertyView，与编辑器同源），
 * 只有 manifest 标了 runtimeTunable 的字段可现场调整（PATCH → runtime-overrides.json）。
 * （调试输出不在这里：点 debug 节点右侧按钮弹独立弹窗，见 features/debug-drawer。）
 */
import { Box, Typography, Paper, Button } from "@mui/material";
import { FlowNodePropertyView } from "../../../entities/node";
import type { NodeStatus } from "../../../shared/types";
import type { FlowNodeDef } from "../../../shared/types";

export interface InspectorPanelProps {
  selected: FlowNodeDef | null;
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
  const { selected, overrides, saving, statusMap, flows, screens, screenIdOf, openScreen, patchParams } = props;
  if (!selected) return null;
  return (
    <Paper square elevation={0} sx={{ width: 320, flexShrink: 0, borderLeft: "1px solid", borderColor: "divider", overflow: "auto", p: 1.5, py: 1.25 }}>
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
    </Paper>
  );
}
