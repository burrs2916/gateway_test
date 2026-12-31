/**
 * editor/flow/flowNodeVisual.tsx — 流程节点「长什么样」的单一真源（2026-12-29）。
 *
 * 用户口径（对齐 Node-RED：编辑器 UI 与运行时 UI 是同一份代码）：
 * 编辑区画布看到的节点 = 网关运行时控制台看到的节点——颜色、尺寸、图标、端口点、
 * 两侧按钮、运行状态角标全部来自本文件。编辑器（FlowCanvas）与运行时（runtime/console）
 * 都从这里取 `CapabilityNode` / `nodeTypes` / `toFlowNodes` / `toFlowEdges`，禁止另写一套。
 *
 * 纯渲染层：零 Tauri / 零 store 依赖，只吃 data + 能力目录（capabilityCatalog）。
 */
import { memo } from "react";
import { Box, Typography, Tooltip } from "@mui/material";
import { Handle, Position, type Edge, type Node, type NodeProps } from "@xyflow/react";
import { capabilityByType } from "../model/catalog";
import AccountTreeOutlinedIcon from "@mui/icons-material/AccountTreeOutlined";
import { TYPE_ICONS } from "../model/icons";
import type { FlowNodeDef } from "../../../shared/types";
import { parentGroupOf, toRfPosition } from "../../group";
import { FLOW_NODE_WIDTH } from "../model/sizing";
import { FLOW_EDGE_TYPE } from "../../flow";

/** 统一节点类型：泛型参数显式化，避免 RF 内部实例的 selected 可选性冲突。 */
export type CapNode = Node<Record<string, unknown>, "capability">;

/** 状态点色板（P0-2，对齐 Node-RED fill 语义：绿=运行 黄=丢弃 红=故障 蓝=已部署） */
export const STATUS_COLORS: Record<string, string> = {
  green: "#66bb6a",
  yellow: "#ffb300",
  red: "#e53935",
  blue: "#42a5f5",
  grey: "#9e9e9e",
};

/**
 * 节点按钮贴合位置（用户 2026-12-30：不留间隙、也不重叠，和节点像一体的）。
 * 做法：外框顶到节点 padding box 边缘（left/right = -32），多出来的那 1.5px 节点边框宽度
 * 正好落进节点边框盒里、被节点本体（外框 z-index:-1，画在节点本体之下）盖住——
 * 任何 DPR 下外框的可见部分都正好止于节点外缘：不露缝，也不会压在节点边框上。
 */
function nodeButtonPlacement(align: string): { left: number } | { right: number } {
  return align === "right" ? { right: -32 } : { left: -32 };
}

/** 两色线性混合（t=0 → a，t=1 → b）；任一不是 #rrggbb 时原样返回 a。 */
function mixHex(a: string, b: string, t: number): string {
  const parse = (h: string): [number, number, number] | null => {
    const m = /^#([0-9a-f]{6})$/i.exec(h.trim());
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const pa = parse(a);
  const pb = parse(b);
  if (!pa || !pb) return a;
  const mix = pa.map((v, i) => Math.round(v * (1 - t) + pb[i] * t));
  return `rgb(${mix[0]}, ${mix[1]}, ${mix[2]})`;
}

/** 状态产生时间（unix ms）→ HH:MM:SS（本机时区）；缺 ts 返回空串。 */
function statusClock(ts: unknown): string {
  if (typeof ts !== "number" || !Number.isFinite(ts) || ts <= 0) return "";
  const d = new Date(ts);
  const p = (v: number) => String(v).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

/** 画布节点：自定义渲染（颜色/图标/端口数与能力目录一致 + 运行状态角标）。 */
// memo 化：RF 节点组件必须 memo，否则父组件每次渲染（800ms 状态轮询/selection/视口）
// 都会重渲染全部节点——节点一多就是明显卡顿。rfNodes 稳定时 data 引用不变，memo 生效。
export const CapabilityNode = memo(function CapabilityNode({ id, data, selected }: NodeProps<CapNode>) {
  const d = data;
  // 节点按钮是渲染层派生数据，数据槽是 Record<string, unknown>，此处显式收口类型
  const btn = d.button as {
    action: string; align: string; flowId: string; toggleKey: string;
    visible: boolean; enabled: boolean; toggled: boolean;
  } | undefined;
  const onButton = d.onNodeButton as ((nodeId: string, spec: Record<string, unknown>) => void) | undefined;
  // 流程视觉分组：不参与连线、不占端口，只做逻辑子系统边界与整组操作入口
  if (d.kind === "flow-group") {
    const stroke = String(d.stroke ?? "#8c9bb0");
    const fill = String(d.fill ?? "rgba(140,155,176,0.08)");
    return (
      <Box
        sx={{
          width: "100%", height: "100%", minWidth: 60, minHeight: 40,
          border: `1.5px ${d.disabled ? "dotted" : "dashed"}`, borderColor: stroke,
          bgcolor: fill, borderRadius: 1.5, position: "relative",
          opacity: d.disabled ? 0.6 : 1, pointerEvents: "all",
        }}
      >
        <Box
          sx={{
            position: "absolute", top: -11, left: 8, px: 0.7, height: 18,
            display: "flex", alignItems: "center", bgcolor: "background.paper",
            border: `1px solid ${stroke}`, borderRadius: 0.8,
            fontSize: 10, fontWeight: 800, color: stroke, whiteSpace: "nowrap",
          }}
        >
          {String(d.label ?? "分组")}{d.locked ? " · 已锁定" : ""}{d.disabled ? " · 已停用" : ""}
        </Box>
      </Box>
    );
  }
  // 子流程 in/out 端口节点（Node-RED red-ui-flow-subflow-port：fill #eee / stroke #999 占位样式）
  if (d.kind === "subflow-port") {
    const kind = d.portKind === "in" ? "输入" : d.portKind === "status" ? "状态" : "输出";
    return (
      <Box
        sx={{
          display: "flex", alignItems: "center", gap: 0.5, px: 1, py: 0.4,
          borderRadius: 1, bgcolor: "#eee", border: "1.5px solid #999",
          opacity: selected ? 0.85 : 1, boxShadow: selected ? 2 : 0,
        }}
      >
        {d.portKind === "in" ? <Handle type="source" position={Position.Right} style={{ background: "#999", width: 8, height: 8 }} /> : <Handle type="target" position={Position.Left} style={{ background: "#999", width: 8, height: 8 }} />}
        <Typography variant="caption" sx={{ fontSize: 10, fontWeight: 700, color: "#555" }}>{kind}</Typography>
      </Box>
    );
  }
  const def = capabilityByType(String(d.capabilityType ?? ""));
  // Handle/配色优先吃 data 注入（子流程实例等无 catalog 类型），缺省回退 catalog
  const inputs = (d.inputs as number | undefined) ?? def?.inputs;
  const outputs = (d.outputs as number | undefined) ?? def?.outputs;
  const color = (d.headerColor as string | undefined) ?? def?.color ?? "#90a4ae";
  const label = String(d.label ?? id);
  // 画布背景亮度（0-1）：驱动节点文字/图标槽/描边/端口点取色（颜色适配性设计 2026-12-04）
  const bgLum = (d.bgLum as number | undefined) ?? 0.2;
  // 白底画布上浅色外框会消失：按画布亮度取一组可读的描边/底色（Node-RED 靠 CSS 变量做同一件事）
  const lightCanvas = bgLum > 0.55;
  // 画布底色（状态行与按钮外框的衬底都取它；缺省按画布亮度兜底）
  const canvasBg = (d.bgColor as string | undefined) ?? (lightCanvas ? "#ffffff" : "#1b1e26");
  // 按钮外框 = 节点色混向画布底色的同色系浅色衬底（比节点本体浅一档 → 像节点自己长出来的一块）；
  // hover 再加深一档作点击反馈。内钮取节点色略深一档（与节点中间区域有点区分，仍同色系）。
  const btnFrameBg = mixHex(color, canvasBg, 0.82);
  const btnFrameHoverBg = mixHex(color, canvasBg, 0.68);
  const btnInnerBg = lightCanvas ? mixHex(color, "#000000", 0.10) : color;
  // 外框描边只画三面（贴节点的那面不画，否则在节点边上压出一条竖线，像把节点盖住）
  const btnFrameEdge = lightCanvas ? "rgba(60,70,66,0.22)" : "rgba(255,255,255,0.26)";
  const status = d.status as { state: string; shape?: string; text: string; ts?: number } | undefined;
  const disabled = d.disabled === true;
  const dot = status ? STATUS_COLORS[status.state] ?? STATUS_COLORS.grey : null;
  // 输出端口标签（Node-RED `_def.outputLabels`）：inject 节点下方显示「payload: 字符串」之类的小字。
  const portLabel = typeof d.portLabel === "string" && d.portLabel ? d.portLabel : undefined;
  // 状态行底色取画布底色（Node-RED .red-ui-flow-node-status-background = view-background），
  // 文案用中性色（Node-RED .red-ui-flow-node-status-label = secondary-text-color），状态语义由圆点承担。
  const statusBg = canvasBg;
  const statusText = lightCanvas ? "rgba(30,35,33,0.86)" : "rgba(255,255,255,0.8)";
  // 图标与 palette 行同一张表（flowNodeIcons.ts 唯一真源）；子流程实例用树图标（palette SubflowPaletteRow 同款）
  const isSubflowInstance = /^subflow:/.test(String(d.capabilityType ?? ""));
  const Icon = isSubflowInstance ? AccountTreeOutlinedIcon : TYPE_ICONS[String(d.capabilityType ?? "")];
  return (
    /* 画布节点 = palette 节点行的画布放大版（用户拍板 2026-12-04：左侧导航栏什么样式，
       拖进画布就是什么样式）：整块功能色填充 + 左图标槽 + 深色短名 label + 方形端口点。
       无 overflow:hidden——端口点半嵌露在节点外（palette 同规格），被裁 = 被边框遮住（用户指出） */
    <Box
      sx={{
        display: "flex", alignItems: "stretch", width: FLOW_NODE_WIDTH, boxSizing: "border-box",
        borderRadius: "5px", position: "relative",
        bgcolor: color, color: nodeTextColor(color),
        border: "1.5px solid", borderColor: selected ? "primary.main" : separationBorderFor(color, bgLum),
        boxShadow: selected ? 3 : 1,
        opacity: disabled ? 0.45 : 1,
        filter: disabled ? "grayscale(1)" : undefined,
      }}
    >
      {/* Handle 定位交给 React Flow 默认（骑在边框上外露半嵌，palette 同观感）——
          不要注入 left/right/top（v12 内部会生成定位 style，注入即冲突错位）；只管视觉 */}
      {inputs ? <Handle type="target" position={Position.Left} style={{ background: handleColorFor(bgLum).bg, border: `1px solid ${handleColorFor(bgLum).border}`, borderRadius: 3, width: 10, height: 10 }} /> : null}
      {/* 左图标槽（palette 同款 24px rgba(0,0,0,.05)；左上/左下角随节点圆角内收） */}
      <Box sx={{ width: 24, flexShrink: 0, display: "flex", alignItems: "center", justifyContent: "center", bgcolor: iconOverlayFor(color), borderRadius: "4px 0 0 4px" }}>
        {Icon ? <Icon sx={{ fontSize: 14, opacity: 0.8 }} /> : null}
      </Box>
      {/* Node-RED 节点按钮（_def.button）：贴在节点框外侧——源节点左侧、汇节点右侧。
          尺寸照 flow.scss:5654（外框 32×(h-4)，内按钮 16×(h-12)）；点击 stopPropagation 不选中/拖拽。
          贴合：外框顶到节点边框盒边缘（零间隙、零重叠），贴节点那面不描边、直角收口，
          外框填色 = 节点色混向画布底色的浅色衬底 → 看起来是节点本体的一部分，只是颜色浅一档。 */}
      {btn?.visible && (
        <Tooltip title={btn.action === "inject" ? "注入一次（按当前 props）" : "启用/停用调试"} arrow>
          <Box
            data-node-button={btn.action}
            data-node-button-align={btn.align}
            data-node-button-enabled={btn.enabled ? "true" : "false"}
            onMouseDown={(e) => e.stopPropagation()}
            onMouseUp={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              if (btn.enabled) onButton?.(id, btn);
            }}
            sx={{
              // zIndex:-1：外框在节点本体之下，贴节点那 1.5px 被节点盖住 → 贴合处无缝无压线
              position: "absolute", top: 2, zIndex: -1,
              ...nodeButtonPlacement(btn.align),
              // Node-RED view.js:5661/5671：外框 32×(node_height-4)，内钮 16×(node_height-12)。
              width: 32, height: 26, boxSizing: "border-box",
              display: "flex", alignItems: "center", justifyContent: "center",
              bgcolor: btnFrameBg,
              // 描边只画三面：贴节点那面不画，节点边缘就是两者的分界
              borderTop: `1px solid ${btnFrameEdge}`, borderBottom: `1px solid ${btnFrameEdge}`,
              ...(btn.align === "right" ? { borderRight: `1px solid ${btnFrameEdge}` } : { borderLeft: `1px solid ${btnFrameEdge}` }),
              // 外圆角在远离节点一侧；贴节点一侧直角，外框填色直接顶到节点边缘
              borderRadius: btn.align === "right" ? "0 5px 5px 0" : "5px 0 0 5px",
              cursor: btn.enabled ? "pointer" : "default",
              opacity: btn.enabled ? 1 : 0.4,
              ...(btn.enabled ? { "&:hover": { bgcolor: btnFrameHoverBg } } : {}),
            }}
          >
            <Box
              sx={{
                width: 16, height: 18, borderRadius: "4px",
                // Node-RED mouseout：toggle off 时 fill-opacity=0.2（半透明节点色，不是纯透明）。
                bgcolor: btnInnerBg,
                opacity: btn.toggled === false ? 0.2 : 1,
                transition: "opacity .12s",
              }}
            />
          </Box>
        </Tooltip>
      )}
      {/* label 区（palette 同款 13px 深字；d.disabled 提示合并进来） */}
      <Box sx={{ px: 1, display: "flex", alignItems: "center", minWidth: 0, flex: 1 }}>
        <Typography variant="caption" noWrap sx={{ fontSize: 13, fontWeight: 400, lineHeight: "30px", color: "inherit" }}>
          {label}{disabled ? "（已停用）" : ""}
        </Typography>
      </Box>
      {/* P0-2 运行状态行（Node-RED status 语义，画在节点本体之外）：
          对齐 Node-RED view.js:5296 —— 状态组 translate(3, d.h+3)，即节点正下方 3px、左缩进 3px；
          节点本体只留 label（节点只有 30px 高，文字压进去看不清）。
          一行 = 9×9 圆角方块状态点（fill=颜色 / shape=dot 实心或 ring 空心环）+ 状态文案；
          底色 = 画布底色（Node-RED .red-ui-flow-node-status-background），文案中性色、过长省略，
          悬停 Tooltip 给全文 + 状态产生时间 + 节点名。试运行/网关监控与画布同源。 */}
      {dot && (
        <Tooltip title={`${status?.text ?? ""}${statusClock(status?.ts) ? ` · ${statusClock(status?.ts)}` : ""} · ${label}`} arrow>
          <Box
            data-status-state={status?.state}
            data-status-shape={status?.shape ?? "dot"}
            data-status-row="below"
            sx={{
              // 有端口标签时状态行顺延到标签下方（Node-RED 同位置：标签在上、状态在下）
              position: "absolute", left: 3, top: portLabel ? "calc(100% + 20px)" : "calc(100% + 4px)", zIndex: 1,
              display: "flex", alignItems: "center", gap: "5px",
              height: 14, pl: "3px", pr: "4px", borderRadius: "2px",
              bgcolor: statusBg, maxWidth: 260, minWidth: 0,
              cursor: "default",
            }}
          >
            <Box sx={{
              width: 9, height: 9, borderRadius: "2px", flexShrink: 0,
              // ring=空心环（Node-RED shape:ring），dot=实心（默认）。
              bgcolor: (status?.shape ?? "dot") === "ring" ? "transparent" : dot,
              border: (status?.shape ?? "dot") === "ring" ? `2px solid ${dot}` : "0",
              boxSizing: "border-box",
            }} />
            {status?.text ? (
              <Typography component="span" sx={{
                fontSize: 10, lineHeight: 1, color: statusText, fontWeight: 400,
                overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap",
              }}>{status.text}</Typography>
            ) : null}
          </Box>
        </Tooltip>
      )}
      {portLabel && (
        <Tooltip title={portLabel} arrow>
          <Box
            data-port-label="below"
            sx={{
              position: "absolute", left: 3, top: "calc(100% + 4px)", zIndex: 1,
              maxWidth: 240, minWidth: 0, height: 14, display: "flex", alignItems: "center",
              bgcolor: statusBg, px: "3px", borderRadius: "2px", pointerEvents: "auto",
            }}
          >
            <Typography component="span" sx={{
              fontSize: 10, lineHeight: 1, color: statusText, fontWeight: 400,
              overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap",
            }}>{portLabel}</Typography>
          </Box>
        </Tooltip>
      )}
      {outputs ? <Handle type="source" position={Position.Right} style={{ background: handleColorFor(bgLum).bg, border: `1px solid ${handleColorFor(bgLum).border}`, borderRadius: 3, width: 10, height: 10 }} /> : null}
    </Box>
  );
});

export const nodeTypes = { capability: CapabilityNode };

/**
 * 相对亮度（0-1）：按画布底色自适应网格色（亮底暗格 / 暗底亮格，Node-RED 网格同思路）。
 */
export function colorLuminance(hex: string): number {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!m) return 0.5;
  const [r, g, b] = [1, 2, 3].map((i) => parseInt(m[i], 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function gridColorFor(bgColor: string): string {
  return colorLuminance(bgColor) > 0.5 ? "rgba(0,0,0,0.12)" : "rgba(255,255,255,0.10)";
}

/**
 * 画布底色适配（用户 2026-12-04：画布颜色可调，节点/文字/端口必须随背景自动适配防冲突）。
 * 全部以背景亮度 bgLum（0-1）为基准：
 * - 节点文字：亮填充深字 / 暗填充亮字（按节点色亮度，与背景无关）；
 * - 图标槽 overlay：亮节点压暗、暗节点提亮；
 * - 端口点：亮底深点、暗底亮点；
 * - 分离描边：节点色与背景亮度差 < 0.18（对比不足会淹没）时给反色描边拉开层次。
 */
const TEXT_DARK = "#10131a";
const TEXT_LIGHT = "rgba(255,255,255,0.94)";
export function nodeTextColor(nodeColor: string): string {
  return colorLuminance(nodeColor) > 0.5 ? TEXT_DARK : TEXT_LIGHT;
}
export function iconOverlayFor(nodeColor: string): string {
  return colorLuminance(nodeColor) > 0.5 ? "rgba(0,0,0,0.06)" : "rgba(255,255,255,0.14)";
}
export function handleColorFor(bgLum: number): { bg: string; border: string } {
  return bgLum > 0.5 ? { bg: "#9aa0a8", border: "#5f6368" } : { bg: "#d9d9d9", border: "#999" };
}
export function separationBorderFor(nodeColor: string, bgLum: number): string {
  const delta = Math.abs(colorLuminance(nodeColor) - bgLum);
  if (delta >= 0.18) return "transparent";
  // 对比不足：按背景亮度给反色描边，节点从背景里拎出来
  return bgLum > 0.5 ? "rgba(0,0,0,0.38)" : "rgba(255,255,255,0.45)";
}

/** FlowNodeDef[] → React Flow nodes（只当前视图实例节点；全局配置节点不占画布）。 */
export function toFlowNodes(
  flows: FlowNodeDef[],
  viewId: string,
  viewLocked = false,
  buttonCtx?: { dirty: boolean; running: boolean },
): CapNode[] {
  const items = flows.filter((n) => n.z === viewId && n.x !== undefined && n.y !== undefined);
  // 组必须排在子节点前面：RF parentId 要求父节点先于子节点出现
  const depthOf = (id: string, seen = new Set<string>()): number => {
    if (seen.has(id)) return 0;
    seen.add(id);
    const p = parentGroupOf(flows, id);
    return p ? 1 + depthOf(p.id, seen) : 0;
  };
  items.sort((a, b) => depthOf(a.id) - depthOf(b.id));
  return items.map((n) => {
    const def = capabilityByType(n.type);
    // 子流程实例（subflow:<id>）：Handle 数量与配色来自定义（缺省 #DDAA99 照 Node-RED appearance.js:217）
    const m = /^subflow:(.+)$/.exec(n.type);
    const subDef = m ? flows.find((f) => f.id === m[1] && f.type === "subflow") : null;
    const parent = parentGroupOf(flows, n.id);
    const isGroup = n.type === "group";
    const style = isGroup ? (n.style ?? {}) as Record<string, unknown> : {};
    const gw = typeof n.w === "number" && Number.isFinite(n.w) ? n.w : 180;
    const gh = typeof n.h === "number" && Number.isFinite(n.h) ? n.h : 80;
    return {
      id: n.id,
      type: "capability",
      // 真源是绝对坐标；RF parentId 要求相对父组，仅渲染层换算
      position: toRfPosition(flows, n.id),
      ...(parent ? { parentId: parent.id } : {}),
      // Node-RED 口径（flow.scss:71/119）：节点/组框 hover = move；画布空白 = crosshair。
      // 锁定视图（workspace-locked）保持 pointer，与 Node-RED 一致。
      style: { cursor: viewLocked ? "pointer" : "move", ...(isGroup ? { width: gw, height: gh } : {}) },
      ...(isGroup ? { zIndex: -1 } : {}),
      selected: false,
      data: isGroup
        ? { kind: "flow-group", label: String(n.name ?? "分组"), stroke: style.stroke, fill: style.fill, disabled: n.d === true, locked: n.locked === true }
        : {
            capabilityType: n.type,
            label: String(n.name ?? def?.enName ?? def?.name ?? n.id),
            disabled: n.d === true,
            inputs: def?.inputs ?? (subDef ? (subDef.in?.length ?? 0) : undefined),
            outputs: def?.outputs ?? (subDef ? (subDef.out?.length ?? 0) : undefined),
            headerColor: def?.color ?? (subDef ? String(subDef.color ?? "#DDAA99") : undefined),
            flowId: viewId,
            button: def?.button ? {
              action: def.button.action,
              align: def.button.align ?? "left",
              flowId: viewId,
              toggleKey: def.button.toggleKey ?? "active",
              // 缺字段时按 defaultConfig 兜底（对齐 Node-RED oneditprepare 对 undefined 补默认）——
              // 老工程/AI 只写部分字段的 debug 节点没有 tosidebar 键，不能因此让按钮消失。
              visible: (() => {
                const vw = def?.button?.visibleWhen;
                if (!vw) return true;
                const raw = n[vw.key as keyof FlowNodeDef];
                const effective = raw !== undefined ? raw : def?.defaultConfig?.[vw.key];
                return effective === vw.equals;
              })(),
              enabled: buttonCtx ? !buttonCtx.dirty && buttonCtx.running && n.d !== true : false,
              toggled: def.button.toggleKey ? n[def.button.toggleKey as keyof FlowNodeDef] !== false : true,
            } : undefined,
            // 输出端口标签（Node-RED `_def.outputLabels`；函数字段不进 manifest，画布渲染时现算）
            portLabel: def?.outputLabels
              ? def.outputLabels(n as unknown as Record<string, unknown>).filter(Boolean).join(" · ")
              : undefined,
          },
    };
  });
}

/** wires → React Flow edges（目标节点必须也在当前视图，避免悬空线）。 */
export function toFlowEdges(flows: FlowNodeDef[], viewId: string): Edge[] {
  const inView = new Set(flows.filter((n) => n.z === viewId).map((n) => n.id));
  const edges: Edge[] = [];
  for (const n of flows) {
    (n.wires ?? []).forEach((port, output) => {
      port.forEach((target) => {
        if (!inView.has(target)) return;
        edges.push({
          id: `${n.id}:${output}->${target}`,
          source: n.id,
          target,
          sourceHandle: null,
          targetHandle: null,
          type: FLOW_EDGE_TYPE,
        });
      });
    });
  }
  return edges;
}
