/**
 * runtime/console/shared/api/runtimeClient.ts — 网关运行时控制台的「数据层」（HTTP 适配器）。
 *
 * 位置：FSD 的 shared/api 层 —— 整个控制台**唯一**的 fetch 点（features / widgets / pages 都经它取数）。
 * 编辑器与运行时共用同一套 UI（entities/node/ui），仅数据来源不同：
 *   本文件（运行时 = 网关 HTTP）｜ 编辑器 = Tauri flowEngine* + flowStore
 *
 * 只读运行态：不写 flows.json（真源永远在编辑器侧）。
 */
import type { NodeStatus } from "../types";
import type { FlowNodeDef } from "../types";

/** 发布时注入页面的引导数据（gatewayRuntimeFrontend.ts 写入 window.__GATEWAY_CONSOLE__）。 */
export interface GatewayConsoleBootstrap {
  /** 工程名（页面标题） */
  name: string;
  /** 场景 flows（Node-RED 兼容 FlowNodeDef[]，与编辑器画布同一份数据） */
  flows: FlowNodeDef[];
  /** 场景画布底色配置（与编辑器 canvasConfig.background 同源） */
  canvasBg?: import("../types").CanvasBackground;
  /** 已生成运行画面的大屏 id 清单（screens/<id>/index.html）；大屏节点按它决定是否可打开画面 */
  screens?: string[];
  /** 主题模式（缺省 dark，与编辑器默认 settings.theme='dark' 一致） */
  themeMode?: "dark" | "light";
  /** 各流程视口存档（scene.flowViewports，与编辑器 flowViewports 同源） */
  viewports?: Record<string, { x: number; y: number; zoom: number }>;
  /** 网格步长（scene.flowGridGap，缺省 20） */
  gridGap?: number;
  /** 缩略图开关（scene.flowMinimapVisible，缺省 true） */
  minimapVisible?: boolean;
  /** 编辑器里隐藏的流程 id（scene.views[].hidden，运行时不显示该 tab） */
  hiddenTabs?: string[];
  /** 流程 tab 清单（scene.views 的非隐藏项，id + 名称；顺序即编辑器 tab 顺序） */
  tabs?: Array<{ id: string; name: string }>;
}

declare global {
  interface Window {
    __GATEWAY_CONSOLE__?: GatewayConsoleBootstrap;
  }
}

export interface RuntimeFlowSnapshot {
  id: string;
  name: string;
  node_count: number;
  edge_count: number;
  running: boolean;
  generation: number;
}

async function getJson<T>(url: string): Promise<T> {
  const res = await fetch(url, { headers: { Accept: "application/json" } });
  if (!res.ok) throw new Error(await errorText(res));
  return (await res.json()) as T;
}

/** 错误响应 → 可读文案：网关 400 的 JSON 形如 {"error":"流程 xxx 未运行"}，直接取 error 字段。 */
async function errorText(res: Response): Promise<string> {
  try {
    const body = (await res.json()) as { error?: unknown };
    if (typeof body?.error === "string" && body.error) return body.error;
  } catch { /* 非 JSON 错误体 */ }
  return `HTTP ${res.status}`;
}

/** 节点运行状态快照（与编辑器 flowEngineNodeStatus 同一契约：node_id/state/shape/text）。 */
export const fetchNodeStatuses = (): Promise<NodeStatus[]> => getJson<NodeStatus[]>("/nodes/status");

/** 运行中的流程实例（决定节点按钮是否可点，对齐编辑器「未标脏且运行中才可点」）。 */
export const fetchRunningFlows = (): Promise<RuntimeFlowSnapshot[]> => getJson<RuntimeFlowSnapshot[]>("/flows");

/** 注入一次（inject 节点左侧按钮）：POST /flows/:id/probe。 */
export async function probeNode(flowId: string, nodeId: string, payload: unknown = {}): Promise<void> {
  const res = await fetch(`/flows/${encodeURIComponent(flowId)}/probe`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ nodeId, payload }),
  });
  if (!res.ok) throw new Error(await errorText(res));
}

/** 调试捕获（debug 节点按钮 → 调试面板）：GET /flows/:id/debug?cursor=&nodeId=。 */
export const fetchDebugCapture = (flowId: string, cursor: number, nodeId?: string): Promise<{ cursor: number; debug: Array<Record<string, unknown>> }> =>
  getJson(`/flows/${encodeURIComponent(flowId)}/debug?cursor=${cursor}${nodeId ? `&nodeId=${encodeURIComponent(nodeId)}` : ""}`);

/** 该流程的运行时覆盖表（flowId → nodeId → {key: value}）：控制台据此显示「运行时覆盖 / 恢复默认」。 */
export const fetchFlowOverrides = (flowId: string): Promise<{ flowId: string; overrides: Record<string, Record<string, unknown>> }> =>
  getJson(`/flows/${encodeURIComponent(flowId)}/overrides`);

/**
 * 运行态调参（2026-12-29）：PATCH /flows/:id/nodes/:nodeId/params。
 * 只允许 manifest 里标了 runtimeTunable 的字段（网关侧校验）；值传 null = 清除覆盖（恢复编辑器默认）。
 * 网关写 gateway/runtime-overrides.json 并重载该流程。
 */
export async function setNodeParams(flowId: string, nodeId: string, params: Record<string, unknown>): Promise<void> {
  const res = await fetch(`/flows/${encodeURIComponent(flowId)}/nodes/${encodeURIComponent(nodeId)}/params`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ params }),
  });
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const body = (await res.json()) as { error?: string };
      if (body.error) msg = body.error;
    } catch { /* 非 JSON 错误体 */ }
    throw new Error(msg);
  }
}
