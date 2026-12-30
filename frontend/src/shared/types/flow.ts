/**
 * flowtypes/types.ts — GatewayFlowDSL v1（流程画布的持久化契约）。
 *
 * 用户 2026-12-02 定案：网关编辑采用 Node-RED 范式（流程 = 节点 + 连线），
 * 底层 Rust 执行引擎；本模块是前端侧的契约真源，Rust 引擎（网关工程 backend）
 * 按同一契约解析同一批 flow 文件。字段语义与 Node-RED flow JSON 一字不差
 * （对照 node-red-main @node-red/runtime/lib/flows/util.js），保证 Golden 测试
 * 可以直接拿真实 Node-RED 导出文件做回归。
 *
 * 结构判据（照抄 util.js parseConfig:390-408）：
 * - 有 x/y            ⇒ 实例节点（画布上有位置）
 * - 无 x/y            ⇒ 全局配置节点（如 MQTT broker、Modbus 通道，多实例共享）
 * - type === "tab"    ⇒ 流程页（= 网关编辑器的视图 View）
 * - type === "subflow" ⇒ 子流程定义；type === "subflow:<id>" ⇒ 子流程实例
 * - type === "group"  ⇒ 视觉分组
 * - wires[输出端口] = [目标节点id...] 二维数组表达连线
 */

/** subflow 定义的 in/out 端口（wires 为 {id, port} 对象形态，照抄真实导出 subflow JSON）。 */
export interface SubflowPort {
  x: number;
  y: number;
  wires?: Array<{ id: string; port?: string | number }>;
}

/** flow JSON 数组的一个原始条目（字段与 Node-RED 完全兼容）。 */
export interface FlowNodeDef {
  /** 全局唯一 id（禁 __proto__ / constructor / prototype，照抄 util.js:281） */
  id: string;
  /** 节点类型：'tab' | 'subflow' | 'subflow:<id>' | 'group' | 能力组件 type（idaq-*） */
  type: string;
  /** 所属 tab/subflow 的 id（顶层配置节点可缺省） */
  z?: string;
  /** 画布坐标：同时存在 = 实例节点；缺任一 = 全局配置节点 */
  x?: number;
  y?: number;
  /** 所属视觉分组 id */
  g?: string;
  /** 节点停用（Node-RED `d: true`） */
  d?: boolean;
  /** 连线：按输出端口序的二维数组；wires[0] = 第 0 个输出端口的目标 id 列表 */
  wires?: string[][];
  /** link in/out 的跨视图连接目标 id（解析时折算成 wires） */
  links?: string[];
  /** 仅 subflow 定义：输入端口 */
  in?: SubflowPort[];
  /** 仅 subflow 定义：输出端口 */
  out?: SubflowPort[];
  /** 仅 subflow 定义：状态端口 */
  status?: SubflowPort;
  /** 节点自有配置字段——由能力组件的 configSchema 决定（如 broker/unitId/factor） */
  [key: string]: unknown;
}

/** 解析后的容器：tab（视图）或 subflow 定义。 */
export interface FlowContainer {
  id: string;
  kind: "tab" | "subflow";
  def: FlowNodeDef;
  /** 容器内的实例节点（有 x/y） */
  nodes: Record<string, FlowNodeDef>;
  /** 容器内的配置节点（无 x/y，引用型） */
  configs: Record<string, FlowNodeDef>;
  /** 容器内的视觉分组 */
  groups: Record<string, FlowNodeDef>;
  /** 仅 subflow：引用本子流程的实例节点清单 */
  instances: FlowNodeDef[];
}

/** 解析后的全局配置节点（顶层无 z 或 z 不指向任何容器的无坐标节点）。 */
export interface FlowConfigNode extends FlowNodeDef {
  /** 反向引用：哪些节点在配置字段里引用了本配置节点（照抄 util.js:439-444） */
  _users: string[];
}

/** parseFlowConfig 的产物（结构与 Node-RED parseConfig 同形，零遗漏归类）。 */
export interface ParsedFlow {
  allNodes: Record<string, FlowNodeDef>;
  /** 流程页（tab）按 id 索引 */
  flows: Record<string, FlowContainer>;
  /** 子流程定义按 id 索引 */
  subflows: Record<string, FlowContainer>;
  /** 顶层全局配置节点（z 缺省或悬空） */
  configs: Record<string, FlowConfigNode>;
  /** 类型注册表查不到的节点类型（unknown 兜底的输入） */
  missingTypes: string[];
}

/** diffFlowConfig 的产物：四桶语义照抄 Node-RED deploy diff（util.js:473+）。 */
export interface FlowDiffResult {
  /** 新增节点（含重新启用的容器） */
  added: Record<string, FlowNodeDef>;
  /** 移除节点（含被移除/停用的容器下的全部成员） */
  removed: Record<string, FlowNodeDef>;
  /** 配置变化（非 x/y/wires 键变了 → 该节点重启） */
  changed: Record<string, FlowNodeDef>;
  /** 仅连线变化（配置没变 → 不重启节点，只重连线路） */
  wiringChanged: Record<string, FlowNodeDef>;
}

/** validateFlowConfig 的缺陷。结构闸唯一 code = invalid_flow_id（对齐 Node-RED err.code）。 */
export interface FlowValidationError {
  code: "invalid_flow_id";
  /** 人话描述（上屏用） */
  message: string;
  /** 关联节点 id（可缺省） */
  nodeId?: string;
}

export const isUnsafeFlowId = (id: unknown): boolean =>
  id === "__proto__" || id === "constructor" || id === "prototype";

/**
 * 流程画布视口（React Flow 的 {x,y,zoom}）——单一真源。
 * 随场景落库（SceneDSL.flowViewports，按 containerId 分键），用户手动调好的缩放/平移永久记住。
 * 定义放这里而非 scene.ts：与 flows 契约同源，scene / store / 画布三方都引用这一份。
 */
export interface FlowViewport {
  x: number;
  y: number;
  zoom: number;
}

/** 视口存档表：containerId → FlowViewport。 */
export type FlowViewportMap = Record<string, FlowViewport>;

/** zoom 允许范围（与 RF minZoom/maxZoom 对齐；留窄边界避免存档越界）。 */
export const FLOW_ZOOM_MIN = 0.1;
export const FLOW_ZOOM_MAX = 5;

/**
 * 单个视口校验：脏数据（NaN / Infinity / 非数 / zoom<=0）返回 null，绝不进 store。
 * 数据流：落库 metadata → SceneDSL → flowStore，各层都过这一道闸。
 */
export function normalizeFlowViewport(v: unknown): FlowViewport | null {
  if (!v || typeof v !== "object") return null;
  const { x, y, zoom } = v as Record<string, unknown>;
  if (typeof x !== "number" || typeof y !== "number" || typeof zoom !== "number") return null;
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(zoom)) return null;
  if (zoom <= 0) return null;
  return {
    x,
    y,
    zoom: Math.min(FLOW_ZOOM_MAX, Math.max(FLOW_ZOOM_MIN, zoom)),
  };
}

/**
 * 整包视口表校验：逐项过 normalizeFlowViewport，丢掉脏项和原型键（__proto__ 等）。
 * 空/坏表返回 {}，保证 store 永远拿到干净对象。
 */
export function normalizeFlowViewportMap(v: unknown): FlowViewportMap {
  if (!v || typeof v !== "object" || Array.isArray(v)) return {};
  const out: FlowViewportMap = {};
  for (const [key, value] of Object.entries(v as Record<string, unknown>)) {
    if (isUnsafeFlowId(key)) continue;
    const vp = normalizeFlowViewport(value);
    if (vp) out[key] = vp;
  }
  return out;
}
