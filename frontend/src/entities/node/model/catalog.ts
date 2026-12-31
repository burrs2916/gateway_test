/**
 * flowtypes/capabilityCatalog.ts — 网关能力组件目录（Node-RED 节点palette 元数据）。
 *
 * 2026-12-03 MVP：首批只定义**元数据**（type/分组/图标/颜色/端口/configSchema/defaultConfig），
 * 不注册进 componentRegistry（那是 UI 组件体系，互不干扰）。
 * 执行器在 Rust 引擎（步骤 3）实现；这里的表就是编辑器与引擎共同的能力契约。
 *
 * 对照 Node-RED 节点元数据（10-mqtt.html:822-852 等）：category/color/icon/inputs/outputs/
 * defaults(configSchema)/credentials/config 引用型字段。
 */
import type { ConfigField } from "../../../shared/types";

export type CapabilityFamily =
  | "common"
  | "function"
  | "network"
  | "datasource"
  | "sequence"
  | "parser"
  | "storage"
  | "display";

/** 节点画布按钮（Node-RED `_def.button` 的数据化投影）：只有声明了 button 的节点才渲染。
 *  action: inject=触发一次；toggle=切换配置布尔字段。
 *  visibleWhen / enabledWhen 都是纯数据，能随 flow_catalog 与 capability-manifest 给 AI 看。 */
export interface NodeButtonSpec {
  action: "inject" | "toggle";
  align?: "left" | "right";
  toggleKey?: string;
  visibleWhen?: { key: string; equals: unknown };
  enabledWhen?: { requireSaved?: boolean; requireRunning?: boolean };
}

/** 右栏可选页签（API/联动/模型图）：流程节点默认都不需要，按能力目录声明开启。
 *  与 configSchema.group 同一套思路：一处声明、人与 AI 同构（flow_catalog 展开即用）。 */
export type OptionalRightPanelTab = "api" | "linkage" | "model";
export const OPTIONAL_RIGHT_PANEL_TABS: readonly OptionalRightPanelTab[] = ["api", "linkage", "model"];

export interface CapabilityDefinition {
  type: string;
  family: CapabilityFamily;
  /** 英文短名（palette 主标签，对齐 Node-RED 专业名词；中文进 tooltip） */
  enName?: string;
  name: string;
  description: string;
  color: string;
  /** 输入端口数量（0 = 源节点） */
  inputs: number;
  /** 输出端口数量（0 = 汇节点） */
  outputs: number;
  /** 属性面板的 configSchema（复用现有 SchemaFieldRow 渲染器） */
  configSchema: ConfigField[];
  /** 右栏可选页签：默认不显示；只有声明了才在该节点选中时出现（后期节点按需开启） */
  rightPanelTabs?: OptionalRightPanelTab[];
  /** 画布节点上的触发按钮（Node-RED inject/debug 同款），默认无 */
  button?: NodeButtonSpec;
  /** 输出端口标签（Node-RED `_def.outputLabels`）：画布节点下方显示，如 inject「payload: 字符串」。
   *  函数字段，只进画布渲染，不进 manifest（manifest 只投影可序列化字段）。 */
  outputLabels?: (config: Record<string, unknown>) => string[];
  defaultConfig: Record<string, unknown>;
  /** 引用的共享配置节点类型（如 broker / channel；对应 Node-RED defaults[k].type） */
  configNodeType?: string;
  /** 领域扩展节点（Node-RED 无对应名）：已实现可执行，palette 暂不上架，扩展期放开 */
  extension?: boolean;
}

export const FAMILY_LABELS: Record<CapabilityFamily, string> = {
  common: "通用",
  function: "功能",
  network: "网络",
  // Node-RED 两个存储类分组被拆成两组：写入数据库/时序库/缓存/对象存储属「数据源」，
  // 读写本机文件属「存储」（原有三个节点一个都不改名、不挪窝）。
  datasource: "数据源",
  sequence: "序列",
  parser: "解析",
  storage: "存储",
  // 节点库分组叫「显示」（Node-RED display 口径）；「运行画面」只描述成品运行态，不作分组名。
  display: "显示",
};

/** 可选 group：给属性面板分段用；不传＝平铺（其余节点零影响）。 */
const num = (key: string, label: string, defaultValue: number, min = 0, max = 86400000, group?: string): ConfigField =>
  ({ key, label, type: "number", defaultValue, min, max, group }) as ConfigField;
const text = (key: string, label: string, defaultValue = "", group?: string): ConfigField =>
  ({ key, label, type: "text", defaultValue, group }) as ConfigField;
const toggle = (key: string, label: string, defaultValue = false, group?: string): ConfigField =>
  ({ key, label, type: "toggle", defaultValue, group }) as ConfigField;
/**
 * 生产可调标记（2026-12-29）：运行态（预览/生产）允许现场调整的字段。
 * 单一真源：运行时控制台按它决定只读/可编辑，manifest 带入后网关写接口按它做白名单校验；
 * 未标注 = 编辑器专属或只读（增删节点/连线/分组/协议地址等一律不标）。
 */
const rt = <T extends ConfigField>(f: T): T => ({ ...f, runtimeTunable: true });

/**
 * inject 节点输出端口标签（对齐 Node-RED 20-inject.html `outputLabels`，2026-12-31）。
 * 画布节点下方一行「payload: 字符串」「payload: 数值 · topic: 字符串」之类的小字，
 * 一眼看懂这个触发节点会发什么。纯函数：只吃节点配置，不碰 React / 引擎。
 *
 * Node-RED 口径：props 不是数组（老数据）→ 视为 payload + topic 两条；最多列 5 条，
 * 更多给「... +N」；vt=json 按解析后的实际类型显示（对象 / 数组 / 数值 / 无效的JSON对象）。
 */
const INJECT_TYPE_LABELS: Record<string, string> = {
  str: "字符串",
  num: "数值",
  bool: "布尔值",
  json: "JSON对象",
  bin: "buffer",
  date: "时间戳",
  env: "环境变量",
  flow: "flow.",
  global: "global.",
  msg: "msg.",
  jsonata: "表达式",
  object: "对象",
  string: "字符串",
  boolean: "布尔值",
  number: "数值",
  Array: "数组",
  invalid: "无效的JSON对象",
};

export function injectOutputLabel(config: Record<string, unknown>): string {
  const props: Array<Record<string, unknown>> = Array.isArray(config.props)
    ? (config.props as Array<Record<string, unknown>>)
    : [
        { p: "payload", v: config.payload, vt: config.payloadType ?? "str" },
        { p: "topic", v: config.topic, vt: "str" },
      ];
  const parts: string[] = [];
  for (let i = 0; i < props.length; i++) {
    if (i === 5) {
      parts.push(`... +${props.length - 5}`);
      break;
    }
    const prop = props[i] ?? {};
    const name = String(prop.p ?? "payload");
    let type = String(prop.vt ?? "str");
    const raw = name === "payload" ? (prop.v ?? config.payload ?? "") : prop.v;
    if (type === "json") {
      try {
        const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
        type = typeof parsed;
        if (type === "object" && Array.isArray(parsed)) type = "Array";
      } catch {
        type = "invalid";
      }
    }
    parts.push(`${name}: ${INJECT_TYPE_LABELS[type] ?? type}`);
  }
  return parts.join(" · ");
}
const select = (
  key: string,
  label: string,
  defaultValue: string,
  options: Array<[string, string]>,
  group?: string,
): ConfigField =>
  ({
    key,
    label,
    type: "select",
    defaultValue,
    options: options.map(([value, label]) => ({ label, value })),
    group,
  }) as ConfigField;
/** 多行文本（SQL 语句用；单行 text 看不全一条 SELECT）。 */
const area = (key: string, label: string, defaultValue = "", placeholder = ""): ConfigField =>
  ({ key, label, type: "textarea", defaultValue, placeholder }) as ConfigField;
/**
 * change 节点规则：历史默认配置存的是 JSON **字符串**，而 Rust change.rs 读 `.as_array()` 期望**数组**。
 * 可视化编辑器（list-editor）统一用这两个钩子：读出时兼容「字符串 / 数组」两态，写回时**永远输出数组**
 * —— 这样默认节点一改就修好了「字符串规则被引擎当成空」的隐藏缺陷，且老配置不丢。
 */
const normalizeChangeRules = (raw: unknown): Record<string, unknown>[] => {
  let parsed = raw;
  if (typeof parsed === "string") {
    try { parsed = JSON.parse(parsed); } catch { return []; }
  }
  return Array.isArray(parsed) ? (parsed as Record<string, unknown>[]) : [];
};
const serializeChangeRules = (items: Record<string, unknown>[]): Record<string, unknown>[] => items;

/** JSON 字段（数组/对象都收；解析失败时值退化成字符串，由 diagnose 出声）。 */
const jsonBox = (
  key: string,
  label: string,
  defaultValue: unknown,
  placeholder = "",
  help = "",
): ConfigField =>
  ({ key, label, type: "json", defaultValue, placeholder, help }) as ConfigField;

/**
 * 各库缺省端口（与 Rust 侧 `db-driver` 的 `DatabaseType::default_port` 逐项对齐）。
 * 只用于面板诊断文案；真正填空由引擎在连接配置折叠时按同一张表补，SQLite 为 0（无端口）。
 */
const DB_DEFAULT_PORTS: Record<string, number> = {
  mysql: 3306,
  postgresql: 5432,
  greptimedb: 4003,
  mongodb: 27017,
  redis: 6379,
  influxdb: 8086,
  clickhouse: 8123,
  sqlite: 0,
};

/** 能力组件目录（MVP 六件：一条最小链路 + 两个辅助件）。 */
export const CAPABILITIES: CapabilityDefinition[] = [
  {
    type: "idaq-inject",
    family: "common",
    name: "定时触发",
    enName: "inject",
    description:
      "源节点：四模式触发（不触发 / 每 N 秒分时 / 时段内每 N 分钟 / 指定时刻），对齐 Node-RED inject；props 多属性注入 / once 首发延迟",
    color: "#a6bbc7",
    inputs: 0,
    outputs: 1,
    button: { action: "inject", align: "left", enabledWhen: { requireSaved: true, requireRunning: true } },
    outputLabels: (c) => [injectOutputLabel(c)],
    configSchema: [
      // group 分段（2026-12-16）：人（属性面板）与 AI（flow_catalog）共用同一份 schema，
      // 一处标注、两边同构——「属性」决定发什么消息，「触发」决定何时发。
      // 2026-12-19 对齐 Node-RED：名称「标签在左、输入框在右」同排（labelInline）。
      { ...text("name", "节点名称", "定时触发", "属性"), labelInline: true } as ConfigField,
      // Node-RED props 多属性注入：[{p, v, vt}]（vt: str/num/bool/json）
      // props 用通用 list-editor 承载 Node-RED 的 [{p,v,vt}] 多属性注入：
      // 属性名 + 类型 + 值可增删，不再让用户手写 JSON；默认值也改成数组，
      // 与 Rust inject poll() 的 props 实读口径一致（字符串默认值会被当作未配置）。
      {
        key: "props",
        label: "注入属性",
        type: "list-editor",
        inline: true, // 2026-12-19 对齐 Node-RED：属性行平铺，属性名 = 值一眼可见，不折叠
        inlineFooterInject: true, // Node-RED 属性区底部右「立即注入」；与画布节点按钮同一条腿
        group: "属性",
        runtimeTunable: true, // 运行态可改注入属性（值/类型）
        defaultValue: [{ p: "payload", v: "", vt: "str" }],
        itemLabelKey: "p",
        itemSummaryKeys: ["vt", "v"],
        addItemLabel: "添加注入属性",
        itemFields: [
          // 2026-12-19 重构：对齐 debug 节点/Node-RED 原版——值用「一个 typed-input」承载
          // 类型按钮 + 值框（不再 select + text 三分离手填）。选 jsonata 自动挂通用表达式编辑器，
          // 选 msg/flow/global/env 直接填路径，date 无值（hasValue:false）。
          { ...text("p", "属性名", "payload"), prefix: "msg." } as ConfigField,
          {
            key: "v",
            label: "值",
            separatorBefore: "=", // Node-RED「msg. payload = 值」的等号（纯视觉）
            type: "typed-input",
            typeKey: "vt",
            defaultValue: "",
            // 类型标签逐字对齐 Node-RED zh-CN messages.json 的 inject.label.*：
            // str=字符串 num=数值 bool=布尔值 json=JSON对象 bin=buffer date=时间戳 env=环境变量。
            valueTypes: [
              { value: "str", label: "字符串" },
              { value: "num", label: "数值" },
              { value: "bool", label: "布尔值" },
              { value: "json", label: "JSON对象" },
              { value: "bin", label: "buffer" },
              { value: "date", label: "时间戳", hasValue: false },
              { value: "flow", label: "flow." },
              { value: "global", label: "global." },
              { value: "env", label: "环境变量" },
              { value: "msg", label: "msg." },
              { value: "jsonata", label: "表达式" },
            ],
            help: "类型按钮在框内左侧；点框尾图标打开该类型的值助手（候选点选/专用编辑器）。JSON对象用 Monaco 编辑器、buffer 可文本↔Base64、时间戳点选毫秒/秒/ISO；flow./global./env/msg. 填路径。",
          } as ConfigField,
        ],
      } as ConfigField,
      // 老数据兼容：只有没有 props 数组的旧节点才用 payload/topic，现代节点这两行不显示。
      { ...rt(text("payload", "payload（无 props 时）", "", "属性")), hidden: (c: Record<string, unknown>) => Array.isArray(c.props) } as ConfigField,
      { ...rt(text("topic", "topic", "", "属性")), hidden: (c: Record<string, unknown>) => Array.isArray(c.props) } as ConfigField,
      // 定时重构（2026-12-17，对标 Node-RED 20-inject 四模式）：把裸 repeat 数字框 + crontab
      // 文本框合成一个可视化定时器——不触发/按间隔/时段内/指定时刻，内部仍编译成 repeat+crontab
      // 两键，与 Rust CronExpr / Agent API 消费同一份存储结构。repeat/crontab 保留在 defaultConfig
      // 里（写闸门放行、AI 可见），只是不再有独立输入行。
      {
        key: "schedule",
        label: "触发方式",
        type: "schedule",
        group: "触发",
        runtimeTunable: true, // 运行态可改触发节奏（写回 repeat + crontab）
        scheduleKeys: { repeat: "repeat", crontab: "crontab" },
      } as ConfigField,
      // 被 schedule 合并写回的两个键，保留隐藏声明：身份/白名单/AI 可见性不丢，UI 不重复。
      { ...num("repeat", "间隔(秒)", 5, 0, 86400, "触发"), hidden: () => true, runtimeTunable: true } as ConfigField,
      { ...text("crontab", "cron 表达式", "", "触发"), hidden: () => true, runtimeTunable: true } as ConfigField,
      toggle("once", "部署后立即注入一次", false, "触发"),
      // 对齐 Node-RED：once 没勾时「首发延迟」整行不显示。
      { ...rt(num("onceDelay", "首发延迟(s)", 0.1, 0, 86400, "触发")), hidden: (c: Record<string, unknown>) => c.once !== true } as ConfigField,
    ],
    defaultConfig: {
      name: "定时触发",
      props: [{ p: "payload", v: "", vt: "str" }],
      payload: "",
      topic: "",
      repeat: 5,
      once: false,
      onceDelay: 0.1,
      crontab: "",
    },
  },
  {
    type: "idaq-debug",
    family: "common",
    name: "调试输出",
    enName: "debug",
    description: "把流经的消息输出到调试侧栏 / 运行时日志 / 节点状态（汇节点，无输出）；支持 msg 属性 / 完整消息 / JSONata 三种取值",
    color: "#87a980",
    inputs: 1,
    outputs: 0,
    button: {
      action: "toggle",
      align: "right",
      toggleKey: "active",
      visibleWhen: { key: "tosidebar", equals: true },
    },
    configSchema: [
      // 属性栏重构（2026-12-17，对标 Node-RED 21-debug）：typed-input 把「类型+值」合成一个
      // 控件（msg/full/jsonata 无值类型自动隐藏输入框），tostatus 打开才显示状态取值——
      // 两段心智：输出（去哪、打什么）、状态（节点上方徽标）；name/active 不分组、平铺在顶部。
      text("name", "节点名称", "调试输出"),
      rt(toggle("active", "启用调试", true)),
      {
        key: "complete",
        label: "输出内容",
        type: "typed-input",
        group: "输出",
        typeKey: "targetType",
        defaultValue: "payload",
        valueTypes: [
          { value: "msg", label: "msg." },
          { value: "full", label: "完整消息对象", hasValue: false },
          { value: "jsonata", label: "JSONata 表达式" },
        ],
        help: "msg 填属性路径（payload / payload.temp）；jsonata 填表达式；full 不看值。",
      } as ConfigField,
      rt(toggle("tosidebar", "输出到调试侧栏", true, "输出")),
      toggle("console", "输出到运行时日志", false, "输出"),
      rt(toggle("tostatus", "输出到节点状态", false, "状态")),
      {
        key: "statusVal",
        label: "状态显示取值",
        type: "typed-input",
        group: "状态",
        typeKey: "statusType",
        defaultValue: "",
        valueTypes: [
          { value: "auto", label: "自动（同输出内容）", hasValue: false },
          { value: "msg", label: "msg." },
          { value: "jsonata", label: "JSONata 表达式" },
          { value: "counter", label: "消息计数", hasValue: false },
        ],
        // 对齐 Node-RED：tostatus 关着时整行不显示（状态与输出无关时别打扰用户）。
        hidden: (c: Record<string, unknown>) => c.tostatus !== true,
      } as ConfigField,
      // 下面三项被上面的 typed-input 合并在一个控件里写回，这里保留**隐藏声明**：
      // key 身份 / group / 写闸门白名单 / AI（flow_catalog）可见性全部不丢，UI 不重复出行。
      { ...text("targetType", "输出类型", "msg", "输出"), hidden: () => true } as ConfigField,
      { ...text("statusType", "状态类型", "auto", "状态"), hidden: () => true } as ConfigField,
      { ...text("expression", "JSONata 表达式", "", "输出"), hidden: () => true } as ConfigField,
    ],
    defaultConfig: {
      name: "调试输出", targetType: "msg", complete: "payload", expression: "",
      tosidebar: true, console: false, tostatus: false, statusType: "auto", statusVal: "", active: true,
    },
  },
  {
    type: "idaq-modbus-tcp-in",
    family: "network",
    name: "Modbus TCP 轮询",
    enName: "modbus in",
    description: "南向采集：按通道配置轮询从站寄存器（源节点）",
    color: "#c0c0c0",
    inputs: 0,
    outputs: 1,
    configNodeType: "idaq-channel-config",
    configSchema: [
      text("name", "节点名称", "Modbus 从站"),
      // 配置节点引用	type：MVP 用 text 承载 id（Node-RED 里是 config 引用型字段），
      // 完整 config-node 选择器随步骤 4 补——先让字段出现在属性面板里、可编辑、可落库。
      text("channel", "通道配置 ID", "cfg-channel-1"),
      num("unitId", "从站地址", 1, 1, 247),
      text("startAddress", "起始寄存器", "0"),
      rt(num("quantity", "寄存器数量", 1, 1, 125)),
      rt(num("pollInterval", "轮询间隔(ms)", 5000, 100, 86400000)),
    ],
    defaultConfig: { name: "Modbus 从站", unitId: 1, startAddress: "0", quantity: 1, pollInterval: 5000 },
  },
  {
    type: "idaq-mqtt-in",
    family: "network",
    name: "MQTT 订阅",
    enName: "mqtt in",
    description: "南向下行：订阅 broker topic，把下行控制消息注入流程（源节点）",
    color: "#d8bfd8",
    inputs: 0,
    outputs: 1,
    configNodeType: "idaq-broker-config",
    configSchema: [
      text("name", "节点名称", "MQTT 订阅"),
      text("broker", "Broker 配置 ID", "cfg-broker-1"),
      text("topic", "Topic（支持 +/# 通配）", "edge/+/down"),
      num("qos", "QoS", 0, 0, 2),
      rt(num("pollInterval", "收取间隔(ms)", 1000, 100, 60000)),
    ],
    defaultConfig: {
      name: "MQTT 订阅", broker: "cfg-broker-1", topic: "edge/+/down", qos: 0, pollInterval: 1000,
    },
  },
  {
    type: "idaq-scale",
    family: "function",
    extension: true,
    name: "缩放系数",
    enName: "scale",
    description: "解析：按 系数×原值+偏移 换算工程量",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "缩放"),
      rt(num("factor", "系数", 1, -1000000, 1000000)),
      rt(num("offset", "偏移", 0, -1000000, 1000000)),
      rt(num("precision", "小数位", 2, 0, 8)),
    ],
    defaultConfig: { name: "缩放", factor: 1, offset: 0, precision: 2 },
  },
  {
    type: "idaq-deadband",
    family: "function",
    extension: true,
    name: "坏值/死区过滤",
    enName: "deadband",
    description: "边缘自治：跳过超量程与微小抖动值",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "坏值过滤"),
      rt(num("min", "量程下限", 0, -1e9, 1e9)),
      rt(num("max", "量程上限", 100, -1e9, 1e9)),
      rt(num("deadband", "死区", 0, 0, 1e6)),
      toggle("dropInvalid", "丢弃超量程值", true),
    ],
    defaultConfig: { name: "坏值过滤", min: 0, max: 100, deadband: 0, dropInvalid: true },
  },
  {
    type: "idaq-mqtt-out",
    family: "network",
    name: "MQTT 上报",
    enName: "mqtt out",
    description: "北向：把消息发布到 MQTT topic（汇节点）",
    color: "#d8bfd8",
    inputs: 1,
    outputs: 0,
    configNodeType: "idaq-broker-config",
    configSchema: [
      text("name", "节点名称", "MQTT 上报"),
      // 同上：配置节点引用先用 text 承载 id，完整选择器随步骤 4 补
      text("broker", "Broker 配置 ID", "cfg-broker-1"),
      text("topic", "Topic", "edge/{node}/sensors"),
      num("qos", "QoS", 0, 0, 2),
      toggle("retain", "Retain", false),
    ],
    defaultConfig: { name: "MQTT 上报", topic: "edge/{node}/sensors", qos: 0, retain: false },
  },
  {
    // Node-RED network 分类对齐（12 个：mqtt in,out / http in,response,request / websocket in,out / tcp in,out,request / udp in,out；顺序颜色端口形态照抄）
    type: "http in",
    family: "network",
    name: "HTTP 入口",
    enName: "http in",
    description:
      "提供 HTTP 服务端点：独立网关进程按 url 真实监听，请求投进流程、由 http response 回包（对齐 Node-RED http in）",
    color: "#e7e7ae",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "HTTP 入口"),
      text("url", "监听路径", "/"),
    ],
    defaultConfig: { name: "HTTP 入口", url: "/" },
  },
  {
    type: "http response",
    family: "network",
    name: "HTTP 响应",
    enName: "http response",
    description:
      "把消息作为 HTTP 响应回给请求方：状态码取 statusCode，独立网关进程按同 msg_id 认领回包（对齐 Node-RED http response）",
    color: "#e7e7ae",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "HTTP 响应"),
      num("statusCode", "状态码", 200, 100, 599),
    ],
    defaultConfig: { name: "HTTP 响应", statusCode: 200 },
  },
  {
    type: "http request",
    family: "network",
    name: "HTTP 请求",
    enName: "http request",
    description:
      "向远端发起 HTTP 请求并把响应转成消息（对齐 Node-RED http request；本体恒等透传，请求发起后续接入引擎）",
    color: "#e7e7ae",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "HTTP 请求"),
      text("url", "请求地址", ""),
      select("method", "方法", "GET", [["GET", "GET"], ["POST", "POST"], ["PUT", "PUT"], ["DELETE", "DELETE"]]),
    ],
    defaultConfig: { name: "HTTP 请求", url: "", method: "GET" },
  },
  {
    type: "websocket in",
    family: "network",
    name: "WebSocket 接入",
    enName: "websocket in",
    description:
      "监听 WebSocket 连接收到的消息（对齐 Node-RED websocket in；本体恒等透传，连接监听后续接入引擎）",
    color: "#d7d7a0",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "WebSocket 接入"),
      text("url", "服务地址", ""),
    ],
    defaultConfig: { name: "WebSocket 接入", url: "" },
  },
  {
    type: "websocket out",
    family: "network",
    name: "WebSocket 发送",
    enName: "websocket out",
    description:
      "把消息推送到 WebSocket 连接（对齐 Node-RED websocket out；本体恒等透传，推送后续接入引擎）",
    color: "#d7d7a0",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "WebSocket 发送"),
      text("url", "服务地址", ""),
    ],
    defaultConfig: { name: "WebSocket 发送", url: "" },
  },
  {
    type: "tcp in",
    family: "network",
    name: "TCP 接入",
    enName: "tcp in",
    description:
      "从 TCP 连接读取数据流（对齐 Node-RED tcp in；本体恒等透传，TCP 客户端后续接入引擎）",
    color: "#c0c0c0",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "TCP 接入"),
      text("host", "主机", ""),
      num("port", "端口", 0, 0, 65535),
    ],
    defaultConfig: { name: "TCP 接入", host: "", port: 0 },
  },
  {
    type: "tcp out",
    family: "network",
    name: "TCP 发送",
    enName: "tcp out",
    description:
      "把消息写入 TCP 连接（对齐 Node-RED tcp out；本体恒等透传，TCP 客户端后续接入引擎）",
    color: "#c0c0c0",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "TCP 发送"),
      text("host", "主机", ""),
      num("port", "端口", 0, 0, 65535),
    ],
    defaultConfig: { name: "TCP 发送", host: "", port: 0 },
  },
  {
    type: "tcp request",
    family: "network",
    name: "TCP 请求",
    enName: "tcp request",
    description:
      "发起 TCP 请求-应答并把回复转成消息（对齐 Node-RED tcp request；本体恒等透传，后续接入引擎）",
    color: "#c0c0c0",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "TCP 请求"),
      text("host", "主机", ""),
      num("port", "端口", 0, 0, 65535),
    ],
    defaultConfig: { name: "TCP 请求", host: "", port: 0 },
  },
  {
    type: "udp in",
    family: "network",
    name: "UDP 接入",
    enName: "udp in",
    description:
      "监听 UDP 端口收到的数据报（对齐 Node-RED udp in；本体恒等透传，UDP 监听后续接入引擎）",
    color: "#c0c0c0",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "UDP 接入"),
      num("port", "监听端口", 0, 0, 65535),
    ],
    defaultConfig: { name: "UDP 接入", port: 0 },
  },
  {
    type: "udp out",
    family: "network",
    name: "UDP 发送",
    enName: "udp out",
    description:
      "把消息作为 UDP 数据报发出（对齐 Node-RED udp out；本体恒等透传，UDP 发送后续接入引擎）",
    color: "#c0c0c0",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "UDP 发送"),
      text("host", "主机", ""),
      num("port", "端口", 0, 0, 65535),
    ],
    defaultConfig: { name: "UDP 发送", host: "", port: 0 },
  },
  {
    // Node-RED sequence 分类对齐（4 个：split/join/sort/batch，颜色端口形态照抄）
    type: "split",
    family: "sequence",
    name: "拆分",
    enName: "split",
    description:
      "把数组/字符串/对象按规则拆成多条消息逐条下发（对齐 Node-RED split；本体恒等透传，拆分逻辑后续接入引擎）",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "拆分"),
    ],
    defaultConfig: { name: "拆分" },
  },
  {
    type: "join",
    family: "sequence",
    name: "合并",
    enName: "join",
    description:
      "把多条消息按规则合并成一条（与 split 配对；对齐 Node-RED join；本体恒等透传，合并逻辑后续接入引擎）",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "合并"),
    ],
    defaultConfig: { name: "合并" },
  },
  {
    type: "sort",
    family: "sequence",
    name: "排序",
    enName: "sort",
    description:
      "对消息序列或数组按属性排序（对齐 Node-RED sort；本体恒等透传，排序逻辑后续接入引擎）",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "排序"),
      text("target", "排序属性", "payload"),
    ],
    defaultConfig: { name: "排序", target: "payload" },
  },
  {
    type: "batch",
    family: "sequence",
    name: "分批",
    enName: "batch",
    description:
      "把连续消息按数量/时间窗/拼接规则分批（对齐 Node-RED batch；本体恒等透传，分批逻辑后续接入引擎）",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "分批"),
      rt(num("count", "每批条数", 1, 1, 10000)),
    ],
    defaultConfig: { name: "分批", count: 1 },
  },
  {
    type: "idaq-parse-generic",
    family: "parser",
    name: "通用帧解析",
    enName: "parse",
    description:
      "解析：按帧识别（5 种）+ DataSchema 字段表把 hex 帧解析成 JSON；类型查表由 fieldSchema 数据驱动",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "通用帧解析"),
      select(
        "frameDetection",
        "帧识别方式",
        "header_trailer",
        [
          ["header_trailer", "帧头+帧尾"],
          ["header_length", "帧头+长度域"],
          ["fixed_length", "固定长度"],
          ["delimiter", "定界符"],
          ["json", "JSON"],
        ],
      ),
      text("headerHex", "帧头(hex)", ""),
      text("trailerHex", "帧尾(hex)", ""),
      text("delimiter", "定界符(hex)", ""),
      num("fixedDataLength", "固定数据长度", 0, 0, 4096),
      num("lengthFieldOffset", "长度域偏移", 2, 0, 4096),
      num("lengthFieldLength", "长度域宽度", 2, 1, 4),
      select("byteOrder", "字节序", "big", [["big", "大端"], ["little", "小端"]]),
      text("schema", "字段表(DataSchema JSON)", '{"type":"object","fields":[]}'),
      text("fieldSchema", "类型包(fieldSchema JSON)", ""),
    ],
    defaultConfig: {
      name: "通用帧解析",
      frameDetection: "header_trailer",
      headerHex: "",
      trailerHex: "",
      delimiter: "",
      fixedDataLength: 0,
      lengthFieldOffset: 2,
      lengthFieldLength: 2,
      byteOrder: "big",
      schema: '{"type":"object","fields":[]}',
      fieldSchema: "",
    },
  },
  {
    // Node-RED function 分类对齐（9 个：function,switch,change,range,template,delay,trigger,exec,filter）
    type: "function",
    family: "function",
    name: "自定义代码",
    enName: "function",
    description:
      "对消息执行自定义脚本后继续传递（对齐 Node-RED function；本体恒等透传，脚本执行后续接入引擎）",
    color: "#fdd0a2",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "自定义代码"),
      text("func", "脚本(JS)", "return msg;"),
    ],
    defaultConfig: { name: "自定义代码", func: "return msg;" },
  },
  {
    type: "idaq-switch",
    family: "function",
    name: "条件分流",
    enName: "switch",
    description:
      "按规则把消息路由到不同输出端口（==/!=/区间/包含/类型/空值/JSONata 表达式/else 兜底）；多输出对应多条规则",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "条件分流"),
      // 规则数组 [{t, v, v2, ty}]，P0 用 text 承载 JSON（专用规则编辑器随 P1）
      {
        ...text("rules", "规则(JSON)", '[{"t":"lt","v":10},{"t":"else"}]'),
        help: "规则 [{t,v,v2,ty,vt,v2t}]。JSONata：t:exp 时 v 是表达式判据（真走该口）；vt/v2t:jsonata 时 v/v2 是运行时求值的表达式。右侧属性里选 jsonata 类型可打开带函数手册的编辑器。",
      } as ConfigField,
      text("property", "判据属性", "payload"),
      toggle("checkall", "全部匹配各自发（关=首个匹配停发）", true),
    ],
    defaultConfig: {
      name: "条件分流",
      rules: '[{"t":"lt","v":10},{"t":"else"}]',
      property: "payload",
      checkall: true,
    },
  },
  {
    type: "idaq-change",
    family: "function",
    name: "规则改写",
    enName: "change",
    description: "规则链改写消息：set 设置（支持 JSONata 表达式） / change 替换 / delete 删除 / move 移动，顺序执行",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "规则改写"),
      // 2026-12-18 可视化规则编辑器（取代手写 JSON）：逐条 set/change/delete/move，
      // 按 t 只显示相关字段（hidden 判据收当前条目）；p 可写 payload.x / flow.x / global.x，
      // 后者写入运行时上下文、inject 的 vt=flow/global 才能读到——这就是「接口→使用方式」闭环的关键。
      {
        key: "rules",
        label: "改写规则",
        type: "list-editor",
        help: "规则按顺序执行。p 写 payload.x 改消息，写 flow.x / global.x 改运行时上下文（inject 的 flow/global 从这里读）。set 可设 tot:jsonata，to 填表达式对当前消息求值。",
        defaultValue: [{ p: "payload", t: "set", to: "", tot: "str" }],
        itemLabelKey: "p",
        itemSummaryKeys: ["t", "to"],
        addItemLabel: "添加规则",
        itemNormalize: normalizeChangeRules,
        itemSerialize: serializeChangeRules,
        itemFields: [
          text("p", "目标属性", "payload"),
          select("t", "操作", "set", [
            ["set", "设置 set"],
            ["change", "替换 change"],
            ["delete", "删除 delete"],
            ["move", "移动 move"],
          ]),
          // change 需要 from（匹配串）；set/change/move 需要 to；set 需要 tot（值类型）。
          ...(function () {
            const totField = select("tot", "值类型", "str", [
              ["str", "字符串"],
              ["num", "数字"],
              ["bool", "布尔"],
              ["json", "JSON"],
              ["jsonata", "JSONata 表达式"],
              ["bin", "二进制(base64)"],
            ]);
            totField.hidden = (item: Record<string, unknown>) => item.t !== "set";
            const toField = text("to", "值 / 目标路径", "");
            toField.hidden = (item: Record<string, unknown>) => item.t === "delete";
            // set 且 tot=jsonata 时挂通用表达式编辑器（与 inject 同一组件，零重复实现）
            toField.expressionFor = { typeKey: "tot", equals: "jsonata" };
            const fromField: ConfigField = {
              key: "from", label: "匹配 from", type: "text", defaultValue: "",
              hidden: (item: Record<string, unknown>) => item.t !== "change",
            } as ConfigField;
            return [fromField, toField, totField];
          })(),
        ],
      } as ConfigField,
    ],
    defaultConfig: {
      name: "规则改写",
      rules: [{ p: "payload", t: "set", to: "", tot: "str" }],
    },
  },
  {
    type: "idaq-range",
    family: "function",
    name: "量程映射",
    enName: "range",
    description: "双端量程线性映射（原始值→工程量）；越界 clamp 夹取 / drop 丢弃 / roll 环形",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "量程映射"),
      rt(num("minin", "输入下限", 0, -1e9, 1e9)),
      rt(num("maxin", "输入上限", 100, -1e9, 1e9)),
      rt(num("minout", "输出下限", 0, -1e9, 1e9)),
      rt(num("maxout", "输出上限", 100, -1e9, 1e9)),
      select("action", "越界处理", "clamp", [
        ["clamp", "夹取到量程"],
        ["drop", "丢弃越界值"],
        ["roll", "环形滚动"],
        ["limit", "不处理"],
      ]),
      toggle("round", "输出取整", false),
      text("property", "映射属性", "payload"),
    ],
    defaultConfig: {
      name: "量程映射",
      minin: 0, maxin: 100, minout: 0, maxout: 100,
      action: "clamp", round: false, property: "payload",
    },
  },
  {
    type: "template",
    family: "function",
    name: "消息模板",
    enName: "template",
    description:
      "按模板文本生成 msg.payload（对齐 Node-RED template；本体恒等透传，模板渲染后续接入引擎）",
    color: "#f3b567",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "消息模板"),
      text("template", "模板文本", "{{payload}}"),
    ],
    defaultConfig: { name: "消息模板", template: "{{payload}}" },
  },
  {
    type: "idaq-delay",
    family: "function",
    name: "延时/限流",
    enName: "delay",
    description:
      "消息整形：固定延时后转发（delay）/ 令牌桶限流（rate，间隔内丢弃，按 topic 分桶）",
    color: "#e6e0f8",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "延时/限流"),
      select("mode", "模式", "delay", [["delay", "固定延时"], ["rate", "限流"]]),
      rt(num("timeout", "延时(ms)", 0, 0, 60000)),
      rt(num("rate", "速率(条)", 1, 0.1, 10000)),
      num("rateUnits", "每(秒)", 1, 0.1, 3600),
      toggle("sepTopics", "按 topic 分桶限流", true),
    ],
    defaultConfig: {
      name: "延时/限流", mode: "delay", timeout: 0, rate: 1, rateUnits: 1, sepTopics: true,
    },
  },
  {
    type: "trigger",
    family: "function",
    name: "触发器",
    enName: "trigger",
    description:
      "按间隔/重发规则主动产生消息（对齐 Node-RED trigger；本体恒等透传，触发调度后续接入引擎）",
    color: "#e6e0f8",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "触发器"),
      rt(num("interval", "间隔(秒)", 1, 1, 86400)),
    ],
    defaultConfig: { name: "触发器", interval: 1 },
  },
  {
    type: "exec",
    family: "function",
    name: "执行命令",
    enName: "exec",
    description:
      "运行系统命令并返回输出（对齐 Node-RED exec；本体恒等透传，命令执行与安全沙箱后续接入引擎）",
    color: "#e9967a",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "执行命令"),
      text("command", "命令", ""),
    ],
    defaultConfig: { name: "执行命令", command: "" },
  },
  {
    type: "idaq-rbe",
    family: "function",
    name: "变化上报",
    enName: "filter",
    description:
      "报告异常即报：值变化才发（rbe）/ 变化超阈值才发（deadband 支持百分比）/ 恢复窄带内上报（narrowband）；按 topic 分桶互不干扰",
    color: "#e2d96e",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "变化上报"),
      select("func", "模式", "rbe", [
        ["rbe", "值变化才发"],
        ["rbei", "值变化才发（首值不发）"],
        ["deadband", "变化超阈值才发"],
        ["deadbandEq", "变化达到阈值才发"],
        ["narrowband", "恢复窄带内上报"],
        ["narrowbandEq", "恢复窄带内上报（首值即基线）"],
      ]),
      text("gap", "阈值（数值或百分比%）", "0"),
      text("property", "比较属性", "payload"),
      toggle("sepTopics", "按 topic 分桶", true),
      select("inout", "基线更新", "out", [
        ["out", "仅发送时更新基线"],
        ["in", "每次都更新基线"],
      ]),
    ],
    defaultConfig: {
      name: "变化上报", func: "rbe", gap: "0", property: "payload", sepTopics: true, inout: "out",
    },
  },
  {
    // Node-RED common 分类对齐（用户拍板：定义照抄 Node-RED，序=inject,debug,complete,catch,status,link in,link call,link out,comment）
    type: "complete",
    family: "common",
    name: "完成监听",
    enName: "complete",
    description:
      "捕获监听节点的完成事件并继续传递消息（对齐 Node-RED complete；本体恒等透传，事件路由收口在引擎层）",
    color: "#c0edc0",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "完成监听"),
      text("scope", "监听节点ID(JSON数组)", "[]"),
    ],
    defaultConfig: { name: "完成监听", scope: "[]" },
  },
  {
    type: "idaq-catch",
    family: "common",
    name: "错误捕获",
    enName: "catch",
    description:
      "捕获监听节点抛出的错误（采集失败/配置错误），输出 {error:{source,message}} 到告警流",
    color: "#e49191",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "错误捕获"),
      // scope 数组：空=监听同流程全部节点
      text("scope", "监听节点ID(JSON数组)", "[]"),
    ],
    defaultConfig: { name: "错误捕获", scope: "[]" },
  },
  {
    type: "status",
    family: "common",
    name: "状态监听",
    enName: "status",
    description:
      "把画布节点的运行状态变化转成消息输出（对齐 Node-RED status；状态源 = 引擎 NodeStatus 广播）",
    color: "#94c1d0",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "状态监听"),
      text("scope", "监听节点ID(JSON数组)", "[]"),
    ],
    defaultConfig: { name: "状态监听", scope: "[]" },
  },
  {
    type: "link in",
    family: "common",
    name: "链接输入",
    enName: "link in",
    description: "接收链接输出转投来的消息（跨视图连线的入口，可再连线到下游）",
    color: "#dddddd",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "链接输入"),
    ],
    defaultConfig: { name: "链接输入" },
  },
  {
    type: "link call",
    family: "common",
    name: "链接调用",
    enName: "link call",
    description:
      "把消息转入对应链接输入起点的子流并等待返回后继续（对齐 Node-RED link call；目标 id 列表由 links 表达）",
    color: "#dddddd",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "链接调用"),
      text("links", "目标链接输入 id(JSON数组)", "[]"),
    ],
    defaultConfig: { name: "链接调用", links: "[]" },
  },
  {
    type: "link out",
    family: "common",
    name: "链接输出",
    enName: "link out",
    description: "把消息发到跨视图的链接输入（parse 层折算连线；目标 id 列表由 links 表达）",
    color: "#dddddd",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "链接输出"),
      text("links", "目标链接输入 id(JSON数组)", "[]"),
    ],
    defaultConfig: { name: "链接输出", links: "[]" },
  },
  {
    type: "comment",
    family: "common",
    name: "注释",
    enName: "comment",
    description: "画布排版说明节点，不参与消息流（无端口，纯视觉锚点）",
    color: "#ffffff",
    inputs: 0,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "注释"),
      text("info", "说明文字", ""),
    ],
    defaultConfig: { name: "注释", info: "" },
  },
  {
    // Node-RED parser 分类对齐（5 个：csv/html/json/xml/yaml，颜色端口形态照抄）
    type: "csv",
    family: "parser",
    name: "CSV 解析",
    enName: "csv",
    description:
      "CSV 文本与 JSON 对象互转（对齐 Node-RED csv；本体恒等透传，CSV 编解码后续接入引擎）",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "CSV 解析"),
    ],
    defaultConfig: { name: "CSV 解析" },
  },
  {
    type: "html",
    family: "parser",
    name: "HTML 提取",
    enName: "html",
    description:
      "用 CSS 选择器从 HTML 文档提取内容（对齐 Node-RED html；本体恒等透传，选择器提取后续接入引擎）",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "HTML 提取"),
      text("selector", "CSS 选择器", ""),
    ],
    defaultConfig: { name: "HTML 提取", selector: "" },
  },
  {
    type: "json",
    family: "parser",
    name: "JSON 解析",
    enName: "json",
    description:
      "JSON 文本与 JS 对象互转（对齐 Node-RED json；本体恒等透传，JSON 编解码后续接入引擎）",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "JSON 解析"),
    ],
    defaultConfig: { name: "JSON 解析" },
  },
  {
    type: "xml",
    family: "parser",
    name: "XML 解析",
    enName: "xml",
    description:
      "XML 文本与 JSON 对象互转（对齐 Node-RED xml；本体恒等透传，XML 编解码后续接入引擎）",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "XML 解析"),
    ],
    defaultConfig: { name: "XML 解析" },
  },
  {
    type: "yaml",
    family: "parser",
    name: "YAML 解析",
    enName: "yaml",
    description:
      "YAML 文本与 JSON 对象互转（对齐 Node-RED yaml；本体恒等透传，YAML 编解码后续接入引擎）",
    color: "#debd5c",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "YAML 解析"),
    ],
    defaultConfig: { name: "YAML 解析" },
  },
  {
    // Node-RED storage 分类对齐（3 个：file/file in/watch；enName 用英文版 label，中文进 tooltip）
    type: "file",
    family: "storage",
    name: "写入文件",
    enName: "write file",
    description:
      "把 msg.payload 写入文件（对齐 Node-RED file；本体恒等透传，文件写入后续接入引擎）",
    color: "#deb887",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "写入文件"),
      text("filename", "文件路径", ""),
    ],
    defaultConfig: { name: "写入文件", filename: "" },
  },
  {
    type: "file in",
    family: "storage",
    name: "读取文件",
    enName: "read file",
    description:
      "读取文件内容为字符串或 Buffer（对齐 Node-RED file in；本体恒等透传，文件读取后续接入引擎）",
    color: "#deb887",
    inputs: 1,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "读取文件"),
      text("filename", "文件路径", ""),
    ],
    defaultConfig: { name: "读取文件", filename: "" },
  },
  {
    type: "watch",
    family: "storage",
    name: "监视文件",
    enName: "watch",
    description:
      "监视文件/目录变化并触发消息（对齐 Node-RED watch；本体恒等透传，文件监视后续接入引擎）",
    color: "#deb887",
    inputs: 0,
    outputs: 1,
    configSchema: [
      text("name", "节点名称", "监视文件"),
      text("path", "监视路径", ""),
    ],
    defaultConfig: { name: "监视文件", path: "" },
  },

  // ── 运行画面：不是独立编辑器，而是流程末端的显示节点 ──
  // 采集 → 解析 → 显示，绑定关系由 wires 表达；画面只消费流经它的消息。
  {
    type: "idaq-ui-value",
    family: "display",
    name: "数值卡片",
    enName: "ui value",
    description: "运行画面：把上游消息的指定字段显示为数值卡片（汇节点）",
    color: "#4dd0e1",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "数值卡片"),
      text("title", "显示标题", "实时测点"),
      text("field", "绑定字段", "payload.value"),
      text("unit", "单位", ""),
      num("precision", "小数位", 2, 0, 8),
      num("min", "量程下限", 0, -1e9, 1e9),
      num("max", "量程上限", 100, -1e9, 1e9),
      text("panel", "画面分组", "默认画面"),
      num("width", "栅格宽度", 2, 1, 12),
      num("height", "栅格高度", 1, 1, 6),
    ],
    defaultConfig: {
      name: "数值卡片", title: "实时测点", field: "payload.value", unit: "",
      precision: 2, min: 0, max: 100, panel: "默认画面", width: 2, height: 1,
    },
  },
  {
    type: "idaq-ui-chart",
    family: "display",
    name: "实时曲线",
    enName: "ui chart",
    description: "运行画面：按上游消息字段绘制实时折线（汇节点）",
    color: "#7e57c2",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "实时曲线"),
      text("title", "显示标题", "趋势"),
      text("field", "绑定字段", "payload.value"),
      text("unit", "单位", ""),
      rt(num("points", "保留点数", 60, 2, 600)),
      rt(num("min", "纵轴下限", 0, -1e9, 1e9)),
      rt(num("max", "纵轴上限", 100, -1e9, 1e9)),
      text("panel", "画面分组", "默认画面"),
      num("width", "栅格宽度", 6, 1, 12),
      num("height", "栅格高度", 2, 1, 6),
    ],
    defaultConfig: {
      name: "实时曲线", title: "趋势", field: "payload.value", unit: "",
      points: 60, min: 0, max: 100, panel: "默认画面", width: 6, height: 2,
    },
  },
  {
    type: "idaq-ui-status",
    family: "display",
    name: "状态指示",
    enName: "ui status",
    description: "运行画面：按上游消息字段显示在线/离线等状态（汇节点）",
    color: "#66bb6a",
    inputs: 1,
    outputs: 0,
    configSchema: [
      text("name", "节点名称", "状态指示"),
      text("title", "显示标题", "设备状态"),
      text("field", "绑定字段", "payload.value"),
      text("onValue", "正常值", "1"),
      text("offValue", "异常值", "0"),
      text("panel", "画面分组", "默认画面"),
      select("size", "尺寸", "medium", [["small", "小"], ["medium", "中"], ["large", "大"]]),
      num("width", "栅格宽度", 2, 1, 12),
      num("height", "栅格高度", 1, 1, 6),
    ],
    defaultConfig: {
      name: "状态指示", title: "设备状态", field: "payload.value",
      onValue: "1", offValue: "0", panel: "默认画面", size: "medium", width: 2, height: 1,
    },
  },
  {
    // 空间大屏：设计期入口节点。画面本体不塞进节点配置，全部落 gateway/screens/<id>.json。
    // 节点只持有 screenId 与启动策略；发布时通用桌面壳读同一份 profile，不重编 App。
    type: "idaq-spatial-screen",
    family: "display",
    name: "空间大屏",
    enName: "spatial screen",
    description: "运行画面：把上游消息送进独立桌面大屏；配置真源是 gateway/screens/<id>.json，发布只出配置包不重编壳",
    color: "#26a69a",
    inputs: 1,
    outputs: 0,
    configSchema: [
      // screenId 不进通用 configSchema：它由专属面板自动生成（SPS@<纯数字>），
      // 生成后与项目/流程绑定、不可修改，故不暴露为可写 text 字段。
      text("name", "节点名称", "空间大屏"),
      select("mode", "模式", "live", [["design", "设计"], ["preview", "预览"], ["live", "运行"]]),
      text("topicPrefix", "数据主题前缀", ""),
      toggle("fullscreen", "全屏启动", true),
      toggle("kiosk", "Kiosk 模式", true),
      text("fallback", "无 broker 兜底文件", ""),
      num("refreshMs", "兜底轮询(ms)", 1000, 100, 600000),
    ],
    defaultConfig: {
      name: "空间大屏", screenId: "", mode: "live", topicPrefix: "",
      fullscreen: true, kiosk: true, fallback: "", refreshMs: 1000,
    },
  },

  // ── 数据源族（编号 51–52）：把消息落到库、从库取数回来 ──
  // 与「存储」族的分工：存储读写本机文件，数据源走数据库/时序库的 SQL 通路。
  // 两个节点都靠 `db: "<配置节点 id>"` 引用 idaq-db-config；引用字段由属性面板的
  // 「引用全局配置」块写入（不进 configSchema，避免与引用块重复渲染）。
  {
    type: "idaq-db-query",
    family: "datasource",
    name: "数据库查询",
    enName: "db query",
    description:
      "按 SQL 查询数据库（参数走绑定不拼串），结果按 rows / first / count 折进 payload（一对一出消息）",
    color: "#7ea6e0",
    inputs: 1,
    outputs: 1,
    configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "数据库查询"),
      area(
        "sql",
        "SQL 语句",
        "",
        "SELECT temp, humi FROM meter WHERE ts > ? ORDER BY ts DESC LIMIT 100",
      ),
      jsonBox(
        "params",
        "参数取值路径（JSON 数组）",
        [],
        '["payload.temp", "payload.humi"]',
        "第 n 项填到第 n 个占位符（? 或 $n），按顺序绑定；留空即无参查询。路径相对消息取，payload.temp 与 $.payload.temp 等价。",
      ),
      num("timeout", "超时(ms)", 15000, 100, 600000),
      num("maxRow", "返回行数上限", 0, 0, 1000000),
      select("output", "输出形态", "rows", [
        ["rows", "全部行（数组）"],
        ["first", "第一行（对象）"],
        ["count", "行数（数字）"],
      ]),
    ],
    defaultConfig: {
      name: "数据库查询", db: "", sql: "", params: [], timeout: 15000, maxRow: 0, output: "rows",
    },
  },
  {
    type: "idaq-db-write",
    family: "datasource",
    name: "数据库写入",
    enName: "db write",
    description:
      "把消息（对象或对象数组）写成一条多值 INSERT；回执带写入行数与耗时，下游可判定到底写进去没有",
    color: "#5a86c4",
    inputs: 1,
    outputs: 1,
    configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "数据库写入"),
      text("table", "目标表", ""),
      select("mode", "写入模式", "insert", [
        ["insert", "追加（INSERT）"],
        ["upsert", "存在即更新（UPSERT）"],
        ["replace", "整行替换（REPLACE）"],
      ]),
      jsonBox(
        "fields",
        "列映射（JSON 数组）",
        [],
        '[{"column":"temp","path":"payload.temp"}]',
        "每项 {column, path}；path 相对行对象取，留空即取同名列（与 column 同名）。整组留空则直接按行对象的键推导列。",
      ),
      {
        ...jsonBox(
          "keyColumns",
          "冲突键（JSON 数组）",
          [],
          '["meter_id", "ts"]',
          "upsert / replace 判定「同一行」的列；追加模式用不到。",
        ),
        hidden: (c: Record<string, unknown>) => String(c.mode ?? "insert") === "insert",
      },
      text("tsColumn", "时间戳列", ""),
      select("tsMode", "时间戳来源", "msg", [
        ["msg", "消息时间（缺省）"],
        ["now", "写入时刻"],
        ["fixed", "固定值"],
      ]),
      {
        ...text("tsValue", "固定时间值", ""),
        placeholder: "2026-12-14 12:00:00",
        help: "按字符串原样写；数字时间戳会自动识别秒/毫秒。",
        hidden: (c: Record<string, unknown>) => String(c.tsMode ?? "msg") !== "fixed",
      },
      num("timeout", "超时(ms)", 15000, 100, 600000),
      select("onError", "写入失败时", "raise", [
        ["raise", "抛错（交给错误捕获节点）"],
        ["drop", "丢弃消息（保持链路活性）"],
      ]),
    ],
    defaultConfig: {
      name: "数据库写入", db: "", table: "", mode: "insert", fields: [], keyColumns: [],
      tsColumn: "", tsMode: "msg", tsValue: "", timeout: 15000, onError: "raise",
    },
  },

  // ── 数据源族第二批（编号 53–61）：执行器已在共享 flow-engine 实现，目录此前只上架 51/52 ──
  {
    type: "idaq-tsdb-write",
    family: "datasource",
    name: "时序库写入",
    enName: "tsdb write",
    description: "把测点写成行协议或 ClickHouse 多值 INSERT，支持标签/字段模板、时间戳来源与精度",
    color: "#6f9fd8",
    inputs: 1, outputs: 1, configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "时序库写入"),
      select("protocol", "写入协议", "line", [["line", "行协议（InfluxDB/GreptimeDB）"], ["sql", "SQL（ClickHouse）"]]),
      {...text("measurement", "测点名模板", ""), help: "支持 ${payload.device}"},
      jsonBox("tags", "标签映射", {}, '{"device":"$.payload.device"}'),
      jsonBox("fields", "字段映射", {}, '{"temp":"$.payload.temp"}', "留空则从 payload 推导"),
      select("tsMode", "时间戳来源", "msg", [["msg", "消息时间"], ["now", "写入时刻"], ["fixed", "固定值"]]),
      text("tsColumn", "时间戳字段", ""),
      text("tsValue", "固定时间值", ""),
      select("precision", "时间精度", "ms", [["ns", "纳秒"], ["us", "微秒"], ["ms", "毫秒"], ["s", "秒"]]),
      num("timeout", "超时(ms)", 15000, 100, 600000),
      select("onError", "失败时", "raise", [["raise", "抛错进 catch"], ["drop", "丢弃并转黄"]]),
    ],
    defaultConfig: { name: "时序库写入", protocol: "line", measurement: "", tags: {}, fields: {}, tsMode: "msg", tsColumn: "", tsValue: "", precision: "ms", timeout: 15000, onError: "raise" },
  },
  {
    type: "idaq-redis-cmd",
    family: "datasource",
    name: "Redis 命令",
    enName: "redis cmd",
    description: "执行白名单 Redis 命令；payload 原样保留，结果放 result/value，不打断下游链路",
    color: "#d8837f",
    inputs: 1, outputs: 1, configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "Redis 命令"),
      select("command", "命令", "GET", [["GET", "GET"], ["SET", "SET"], ["SETNX", "SETNX"], ["HGET", "HGET"], ["HSET", "HSET"], ["LPUSH", "LPUSH"], ["RPUSH", "RPUSH"], ["INCR", "INCR"], ["EXPIRE", "EXPIRE"], ["PING", "PING"], ["DBSIZE", "DBSIZE"]]),
      {...text("key", "键名模板", ""), help: "支持 ${payload.device}"},
      text("valuePath", "值路径", "payload"),
      text("value", "静态值", ""),
      num("ttl", "过期秒数", 0, 0, 86400000),
      select("resultShape", "结果形态", "value", [["value", "压成标量"], ["raw", "保留 RESP 结构"]]),
    ],
    defaultConfig: { name: "Redis 命令", command: "GET", key: "", valuePath: "payload", value: "", ttl: 0, resultShape: "value" },
  },
  {
    type: "idaq-mongo-write",
    family: "datasource",
    name: "文档库写入",
    enName: "mongo write",
    description: "把消息写成 MongoDB 文档，支持 insert/update/replace 与模板集合名",
    color: "#79a86a",
    inputs: 1, outputs: 1, configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "文档库写入"),
      {...text("collection", "集合名", ""), help: "支持 ${payload.device}"},
      select("op", "操作", "insertOne", [["insertOne", "插入一条"], ["insertMany", "批量插入"], ["updateOne", "更新一条"], ["updateMany", "批量更新"], ["replaceOne", "替换一条"]]),
      jsonBox("docTemplate", "文档模板", {}, "留空从 payload 推导"),
      {...text("filterPath", "过滤条件路径", ""), help: "更新/替换类必填，除非文档自带 _id"},
      toggle("upsert", "未命中则插入", false),
    ],
    defaultConfig: { name: "文档库写入", collection: "", op: "insertOne", docTemplate: {}, filterPath: "", upsert: false },
  },
  {
    type: "idaq-db-stream",
    family: "datasource",
    name: "库端订阅",
    enName: "db stream",
    description: "Redis Pub/Sub、Mongo Change Stream、pg-notify 或 SQL 轮询，作为流程自持数据源入口",
    color: "#8d8bc7",
    inputs: 0, outputs: 1, configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "库端订阅"),
      select("mode", "订阅模型", "redis-sub", [["redis-sub", "Redis Pub/Sub"], ["mongo-change", "MongoDB Change Stream"], ["pg-notify", "PostgreSQL NOTIFY"], ["sql-poll", "SQL 轮询 + 指纹"]]),
      text("channel", "频道 / 通道", ""),
      area("sql", "轮询 SQL", "", "SELECT ... WHERE ts > ?"),
      rt(num("pollMs", "轮询间隔(ms)", 1000, 100, 600000)),
      num("reconnectMs", "重连间隔(ms)", 3000, 100, 600000),
    ],
    defaultConfig: { name: "库端订阅", mode: "redis-sub", channel: "", sql: "", pollMs: 1000, reconnectMs: 3000 },
  },
  {
    type: "idaq-s3-put",
    family: "datasource",
    name: "对象存储写入",
    enName: "s3 put",
    description: "SigV4 上传对象；字符串按 UTF-8 写，对象/数组序列化为紧凑 JSON",
    color: "#c39b6e",
    inputs: 1, outputs: 1, configNodeType: "idaq-db-config",
    configSchema: [
      text("name", "节点名称", "对象存储写入"),
      {...text("bucket", "桶名", ""), help: "留空用连接配置的 database"},
      {...text("prefix", "对象名前缀", ""), help: "如 meter/${payload.site}"},
      {...text("objectName", "对象名模板", ""), help: "留空按时间戳.扩展名生成"},
      text("contentType", "Content-Type", "application/octet-stream"),
      toggle("overwrite", "允许覆盖同 key", false),
    ],
    defaultConfig: { name: "对象存储写入", bucket: "", prefix: "", objectName: "", contentType: "application/octet-stream", overwrite: false },
  },
  {
    type: "idaq-modbus-rtu-in",
    family: "datasource",
    name: "Modbus RTU 采集",
    enName: "modbus rtu in",
    description: "串口 RTU 轮询，输出与 Modbus TCP 同构；仅工程量换算留给下游",
    color: "#7fa8b8",
    inputs: 0, outputs: 1,
    configSchema: [
      text("name", "节点名称", "Modbus RTU 采集"),
      text("port", "串口", "/dev/ttyUSB0"),
      num("baudRate", "波特率", 9600, 1200, 115200),
      num("unitId", "从站地址", 1, 1, 247),
      num("startAddress", "起始寄存器", 0, 0, 65535),
      num("count", "寄存器数量", 1, 1, 125),
      rt(num("period", "轮询周期(ms)", 1000, 50, 600000)),
    ],
    defaultConfig: { name: "Modbus RTU 采集", port: "/dev/ttyUSB0", baudRate: 9600, unitId: 1, startAddress: 0, count: 1, period: 1000 },
  },
  {
    type: "idaq-opc-ua-in",
    family: "datasource",
    name: "OPC UA 订阅",
    enName: "opc ua in",
    description: "opc.tcp 明文订阅节点变化；一条消息一个节点值，失败如实报错进 catch",
    color: "#86a7c9",
    inputs: 0, outputs: 1,
    configSchema: [
      text("name", "节点名称", "OPC UA 订阅"),
      text("endpoint", "Endpoint URL", "opc.tcp://127.0.0.1:4840"),
      jsonBox("nodeIds", "订阅节点列表", [], '["ns=2;s=Temperature"]'),
      rt(num("publishingMs", "发布间隔(ms)", 1000, 100, 600000)),
      text("username", "用户名", ""),
      text("password", "密码", ""),
    ],
    defaultConfig: { name: "OPC UA 订阅", endpoint: "opc.tcp://127.0.0.1:4840", nodeIds: [], publishingMs: 1000, username: "", password: "" },
  },
  {
    type: "idaq-snmp-get",
    family: "datasource",
    name: "SNMP GET",
    enName: "snmp get",
    description: "SNMP v1/v2c GET 轮询，自研 BER 编解码，不引入 OpenSSL 依赖",
    color: "#9b9fb0",
    inputs: 0, outputs: 1,
    configSchema: [
      text("name", "节点名称", "SNMP GET"),
      text("host", "设备地址", "127.0.0.1"),
      num("port", "端口", 161, 1, 65535),
      text("community", "团体字", "public"),
      select("version", "版本", "v2c", [["v1", "v1"], ["v2c", "v2c"]]),
      jsonBox("oids", "OID 列表", [], '["1.3.6.1.2.1.1.1.0"]'),
      rt(num("period", "轮询周期(ms)", 5000, 200, 600000)),
    ],
    defaultConfig: { name: "SNMP GET", host: "127.0.0.1", port: 161, community: "public", oids: [], version: "v2c", period: 5000 },
  },
  {
    type: "idaq-kafka-out",
    family: "datasource",
    name: "Kafka 上报",
    enName: "kafka out",
    description: "真 Kafka 线协议生产消息，支持多 broker 引导、批次打包与 ack 档位",
    color: "#c27ba0",
    inputs: 1, outputs: 0, configNodeType: "idaq-broker-config",
    configSchema: [
      text("name", "节点名称", "Kafka 上报"),
      {...text("brokers", "Broker 列表", ""), help: "h1:9092,h2:9092；留空用引用的 broker 配置"},
      text("topic", "Topic", ""),
      text("keyPath", "消息键路径", ""),
      rt(num("batchSize", "批次条数", 1, 1, 1000)),
      select("acks", "确认级别", "1", [["0", "不等回执"], ["1", "leader 确认"], ["all", "全部副本"]]),
      rt(num("timeout", "超时(ms)", 15000, 100, 600000)),
    ],
    defaultConfig: { name: "Kafka 上报", brokers: "", topic: "", keyPath: "", batchSize: 1, acks: "1", timeout: 15000 },
  },
  // ── 显示族收口（编号 62–64）：表格/网页汇 + 画面事件入口 ──
  {
    type: "idaq-ui-table",
    family: "display",
    name: "画面表格",
    enName: "ui table",
    description: "把消息归一成运行画面可渲染的表格补丁，产出只进 NodeStatus.latest",
    color: "#8fb8a8",
    inputs: 1, outputs: 0,
    configSchema: [
      text("name", "节点名称", "画面表格"),
      text("title", "表格标题", ""),
      text("dataPath", "数据路径", "payload"),
      jsonBox("columns", "列定义", [], '[{"key":"temp","label":"温度","unit":"℃"}]'),
      rt(num("pageSize", "每页行数", 20, 1, 1000)),
      text("emptyText", "空数据文案", "暂无数据"),
    ],
    defaultConfig: { name: "画面表格", title: "", dataPath: "payload", columns: [], pageSize: 20, emptyText: "暂无数据" },
  },
  {
    type: "idaq-ui-web",
    family: "display",
    name: "画面网页",
    enName: "ui web",
    description: "拼出运行画面 iframe 要加载的最终 URL，产出只进 NodeStatus.latest",
    color: "#8fb8d8",
    inputs: 1, outputs: 0,
    configSchema: [
      text("name", "节点名称", "画面网页"),
      {...text("urlTemplate", "URL 模板", ""), help: "支持 ${payload.site}"},
      jsonBox("params", "查询参数映射", {}, '{"id":"$.payload.id"}'),
      rt(num("refreshMs", "刷新间隔(ms)", 0, 0, 86400000)),
    ],
    defaultConfig: { name: "画面网页", urlTemplate: "", params: {}, refreshMs: 0 },
  },
  {
    type: "idaq-ui-event",
    family: "display",
    name: "画面事件",
    enName: "ui event",
    description: "画面 → 流程反向通道：flow_engine_emit 把点击/输入投进节点后从端口 0 下发",
    color: "#d8b78f",
    inputs: 0, outputs: 1,
    configSchema: [
      text("name", "节点名称", "画面事件"),
      text("component", "触发组件", ""),
      text("eventType", "事件类型", "click"),
      text("topic", "事件主题", ""),
      {...text("payloadTemplate", "载荷模板", ""), help: "支持 ${payload.*}"},
    ],
    defaultConfig: { name: "画面事件", component: "", eventType: "click", topic: "", payloadTemplate: "" },
  },
];

/** 共享配置节点类型（全局配置节点，无 x/y，多节点引用）。 */
export const CONFIG_NODE_TYPES: Record<string, { name: string; configSchema: ConfigField[]; defaultConfig: Record<string, unknown> }> = {
  "idaq-channel-config": {
    name: "采集通道",
    configSchema: [text("host", "设备地址", "127.0.0.1"), num("port", "端口", 502, 1, 65535), num("timeout", "超时(ms)", 3000, 100, 60000)],
    defaultConfig: { host: "127.0.0.1", port: 502, timeout: 3000 },
  },
  "idaq-broker-config": {
    name: "MQTT Broker",
    configSchema: [text("host", "Broker 地址", "127.0.0.1"), num("port", "端口", 1883, 1, 65535), text("clientId", "Client ID", "ec-001")],
    defaultConfig: { host: "127.0.0.1", port: 1883, clientId: "ec-001" },
  },
  // 数据源族两个节点的共享连接配置（idaq-db-query / idaq-db-write 用 `db: "<id>"` 引用，
  // 对齐 Node-RED defaults[k].type）。配置节点不进能力目录、不占 typeNo 编号。
  "idaq-db-config": {
    name: "数据库连接",
    configSchema: [
      select("dbType", "库型", "mysql", [
        ["mysql", "MySQL"],
        ["postgresql", "PostgreSQL"],
        ["greptimedb", "GreptimeDB"],
        ["mongodb", "MongoDB"],
        ["redis", "Redis"],
        ["influxdb", "InfluxDB"],
        ["clickhouse", "ClickHouse"],
        ["sqlite", "SQLite 文件"],
      ]),
      {
        ...select("connectionMode", "连接模式", "postgresql", [
          ["postgresql", "PostgreSQL 协议"],
          ["mysql", "MySQL 协议"],
          ["http-sql", "HTTP SQL"],
          ["http-promql", "HTTP PromQL"],
        ]),
        help: "只有 GreptimeDB 有多种接入方式；其他库直接用各自协议，不需要选。",
        hidden: (c: Record<string, unknown>) => String(c.dbType ?? "mysql") !== "greptimedb",
      },
      {
        ...text("host", "主机 / 地址", "127.0.0.1"),
        hidden: (c: Record<string, unknown>) => c.dbType === "sqlite",
      },
      {
        ...num("port", "端口", 0, 0, 65535),
        placeholder: "0 = 按库型缺省",
        help: "留 0 时按库型取缺省端口（MySQL 3306 / PostgreSQL 5432 / GreptimeDB 4003 / MongoDB 27017 / Redis 6379 / InfluxDB 8086 / ClickHouse 8123）；SQLite 无端口。",
        hidden: (c: Record<string, unknown>) => c.dbType === "sqlite",
        diagnose: (c: Record<string, unknown>) => {
          if (c.dbType === "sqlite") return null;
          const port = Number(c.port ?? 0);
          if (Number.isFinite(port) && port > 0) return { level: "ok" as const, text: `连接端口 ${port}` };
          const fallback = DB_DEFAULT_PORTS[String(c.dbType ?? "mysql")];
          return { level: "info" as const, text: fallback ? `按缺省端口 ${fallback} 连接` : "缺省端口未知，请显式填写" };
        },
      },
      {
        ...text("username", "账号", ""),
        hidden: (c: Record<string, unknown>) => c.dbType === "sqlite",
      },
      {
        ...text("password", "密码", ""),
        help: "密码只写在流程文件里（gateway/flows.json）；导出工程即等于交付凭据，按需要给流程目录单独授权。",
        hidden: (c: Record<string, unknown>) => c.dbType === "sqlite",
      },
      {
        ...text("database", "库名 / 文件路径", ""),
        help: "SQLite 填数据库文件的绝对路径；其他库填库名（MongoDB 填库名，Redis 用序号选库）。",
      },
      {
        ...num("maxConns", "连接池上限", 4, 1, 64),
        help: "同一条连接串共享一个池；调小或调大都要重连后才生效（断连会自动重建池）。",
      },
      {
        ...num("acquireTimeoutMs", "取连接超时(ms)", 10000, 100, 120000),
        help: "池里拿不到空闲连接时的等待上限；取不到即按超时失败，由节点自己的超时兜底。",
      },
      {
        key: "options",
        label: "连接选项（JSON）",
        type: "json",
        defaultValue: {},
        placeholder: '{"sslmode":"require"}',
        help: "键值对；PostgreSQL 用 sslmode，MySQL 用 ssl-mode。重试策略也在这里：retryAttempts 总尝试次数（缺省 3）、retryBaseMs 首次退避毫秒（缺省 250，第 n 次重试按 2^(n-1) 增长、单次封顶 5s）。值只支持字符串/数字/布尔。",
        diagnose: (c: Record<string, unknown>) => {
          if (typeof c.options === "string") {
            return { level: "error" as const, text: "这段 JSON 没解析成功，驱动会忽略整组连接选项" };
          }
          return null;
        },
      },
    ],
    defaultConfig: {
      dbType: "mysql",
      connectionMode: "postgresql",
      host: "127.0.0.1",
      port: 0,
      username: "",
      password: "",
      database: "",
      maxConns: 4,
      acquireTimeoutMs: 10000,
      options: {},
    },
  },
};

/**
 * 能力节点里「引用共享配置节点」的字段名（对齐引擎 `graph::build_graph` 解析的 deps 键）。
 * 能力节点写 `<refKey>: "<config-id>"`；配置节点自身不写这个字段。
 */
export const CONFIG_REF_KEYS: Record<string, "channel" | "broker" | "db"> = {
  "idaq-channel-config": "channel",
  "idaq-broker-config": "broker",
  "idaq-db-config": "db",
};

export const capabilityByType = (type: string): CapabilityDefinition | undefined =>
  CAPABILITIES.find((c) => c.type === type);
