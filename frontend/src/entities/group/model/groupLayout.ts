/**
 * flowtypes/groupLayout.ts — 流程画布「视觉分组」的纯函数层。
 *
 * 设计要点（2026-12-05）：
 * - 真源始终是 FlowNodeDef 上的**绝对画布坐标** x/y（Node-RED flow JSON 口径），
 *   与 z/g/wires 一起原样进 gateway/flows.json；引擎把 type=group 归容器、不进执行图。
 * - React Flow 的 parentId 只是渲染层手段：子节点 position 必须相对父组，
 *   所以 toRfPosition/fromRfPosition 成对出现，必须有往返幂等测试兜底。
 * - 组框边界按子节点 min/max + margin 自动算（Node-RED view.js:6600+ 同口径），
 *   不是用户手拖出来的框；节点尺寸优先吃 RF 实测值，缺尺寸时用常量兜底。
 */
import type { FlowNodeDef } from "../../../shared/types";

/** 组框与子节点之间的留白（对齐 Node-RED view.js margin=26） */
export const GROUP_MARGIN = 26;
/** 无实测尺寸时的兜底：capability 节点渲染宽 138~194、高约 44 */
export const DEFAULT_NODE_W = 180;
export const DEFAULT_NODE_H = 44;
const MIN_GROUP_W = 80;
const MIN_GROUP_H = 48;

export interface GroupBounds { x: number; y: number; w: number; h: number }

const num = (v: unknown): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : undefined);

/** 节点尺寸：优先节点自身 w/h，其次外部（RF measured）注入，最后兜底常量 */
export function nodeSizeOf(n: FlowNodeDef, measured?: { width?: number; height?: number }): { w: number; h: number } {
  return {
    w: num(n.w) ?? num(measured?.width) ?? DEFAULT_NODE_W,
    h: num(n.h) ?? num(measured?.height) ?? DEFAULT_NODE_H,
  };
}

/** 直接子节点（不递归） */
export function directGroupChildren(flows: FlowNodeDef[], groupId: string): FlowNodeDef[] {
  return flows.filter((n) => n.g === groupId);
}

/** 全部后代（含嵌套组自身与其后代），带环保护 */
export function groupDescendants(flows: FlowNodeDef[], groupId: string): FlowNodeDef[] {
  const out: FlowNodeDef[] = [];
  const seen = new Set<string>([groupId]);
  const walk = (id: string) => {
    for (const n of flows) {
      if (n.g !== id || seen.has(n.id)) continue;
      seen.add(n.id);
      out.push(n);
      walk(n.id);
    }
  };
  walk(groupId);
  return out;
}

/** 直接父组（不存在返回 null） */
export function parentGroupOf(flows: FlowNodeDef[], id: string): FlowNodeDef | null {
  const node = flows.find((n) => n.id === id);
  if (!node?.g) return null;
  return flows.find((n) => n.id === node.g && n.type === "group") ?? null;
}

/** 按绝对坐标重算组框；measured 提供 RF 实测尺寸，缺的回退常量。组子节点本身用其 w/h。 */
export function computeGroupBounds(
  flows: FlowNodeDef[],
  groupId: string,
  measured?: Record<string, { width?: number; height?: number }>,
): GroupBounds {
  const children = directGroupChildren(flows, groupId);
  if (children.length === 0) {
    const g = flows.find((n) => n.id === groupId);
    return { x: num(g?.x) ?? 0, y: num(g?.y) ?? 0, w: MIN_GROUP_W, h: MIN_GROUP_H };
  }
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const n of children) {
    const x = num(n.x) ?? 0, y = num(n.y) ?? 0;
    if (n.type === "group") {
      // 子组以自身 x/y/w/h 为矩形（w/h 由它自己的子节点算好）
      const w = num(n.w) ?? MIN_GROUP_W, h = num(n.h) ?? MIN_GROUP_H;
      minX = Math.min(minX, x - GROUP_MARGIN);
      minY = Math.min(minY, y - GROUP_MARGIN);
      maxX = Math.max(maxX, x + w + GROUP_MARGIN);
      maxY = Math.max(maxY, y + h + GROUP_MARGIN);
    } else {
      const { w, h } = nodeSizeOf(n, measured?.[n.id]);
      // 我们的节点坐标是左上角（RF position），Node-RED 是中心点；这里按左上角口径
      minX = Math.min(minX, x - GROUP_MARGIN);
      minY = Math.min(minY, y - GROUP_MARGIN);
      maxX = Math.max(maxX, x + w + GROUP_MARGIN);
      maxY = Math.max(maxY, y + h + GROUP_MARGIN);
    }
  }
  return {
    x: Math.round(minX), y: Math.round(minY),
    w: Math.max(MIN_GROUP_W, Math.round(maxX - minX)),
    h: Math.max(MIN_GROUP_H, Math.round(maxY - minY)),
  };
}

/** 渲染层：把绝对坐标换成相对直接父组的 position（RF parentId 要求） */
export function toRfPosition(flows: FlowNodeDef[], id: string): { x: number; y: number } {
  const n = flows.find((f) => f.id === id);
  if (!n) return { x: 0, y: 0 };
  const parent = parentGroupOf(flows, id);
  return { x: (num(n.x) ?? 0) - (num(parent?.x) ?? 0), y: (num(n.y) ?? 0) - (num(parent?.y) ?? 0) };
}

/** 渲染层：RF 拖后相对 position 换回绝对坐标 */
export function fromRfPosition(flows: FlowNodeDef[], id: string, position: { x: number; y: number }): { x: number; y: number } {
  const parent = parentGroupOf(flows, id);
  return {
    x: Math.round(position.x + (num(parent?.x) ?? 0)),
    y: Math.round(position.y + (num(parent?.y) ?? 0)),
  };
}

/** 成组前置校验：同容器、同父组、非容器节点、不可自嵌套 */
export function validateGroupMembers(
  flows: FlowNodeDef[],
  ids: string[],
): { ok: boolean; error?: string; z?: string; parentGroupId?: string; members?: FlowNodeDef[] } {
  if (!ids.length) return { ok: false, error: "没有选中任何节点" };
  const members: FlowNodeDef[] = [];
  for (const id of ids) {
    const n = flows.find((f) => f.id === id);
    if (!n) return { ok: false, error: `节点不存在：${id}` };
    if (n.type === "tab" || n.type === "subflow") return { ok: false, error: "视图/子流程定义本身不能成组" };
    members.push(n);
  }
  const z = members[0].z;
  if (!z || members.some((n) => n.z !== z)) return { ok: false, error: "只能把同一视图内的节点成组" };
  const parentGroupId = members[0].g;
  if (members.some((n) => n.g !== parentGroupId)) return { ok: false, error: "选中的节点分属不同分组，请先分别解组" };
  if (parentGroupId && members.some((n) => n.id === parentGroupId)) return { ok: false, error: "不能把分组加入它自己" };
  return { ok: true, z, parentGroupId, members };
}

/** 新组节点（Node-RED group JSON 形态） */
export function makeGroupDef(
  id: string,
  z: string,
  members: FlowNodeDef[],
  opts?: { name?: string; parentGroupId?: string; style?: Record<string, unknown> },
): FlowNodeDef {
  return {
    id, type: "group", z,
    ...(opts?.parentGroupId ? { g: opts.parentGroupId } : {}),
    x: 0, y: 0, w: MIN_GROUP_W, h: MIN_GROUP_H,
    name: opts?.name ?? "分组",
    nodes: members.map((n) => n.id),
    style: opts?.style ?? { label: true, "label-position": "nw" },
  } as FlowNodeDef;
}
