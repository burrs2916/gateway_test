//! 节点执行器注册表：类型名 → 执行器（E2-M-B，2026-12-03）。
//!
//! 对齐 edge-conductor 的 ProtocolTrait/protocol_factory 控制权边界：
//! - 执行器只管"消费一条消息、产出变换后的消息"（以及 M-C 的 start_io 自持 IO 任务）；
//! - 生命周期（启停/重启/diff 热更新）仍由 `FlowEngine` 收口，执行器不自持停止权。
//!
//! 这是开闭原则的接入点：新增协议/能力节点 = 新增 `executors/xxx.rs` + 在
//! `executors::register_builtin`（或运行期 `register`）登记一行，**graph 分类、
//! engine 分发、config 白名单全部查表，内核零改动**。
//!
//! 缺省表：内建执行器在首次访问时装配（`builtin()`），测试可另建独立注册表。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use async_trait::async_trait;
use serde_json::Value;

use super::graph::{NodeKind, RuntimeNode};
use crate::error::{FlowError, FlowResult};

/// 消息变换产物：`Value` 正常下发；`Drop` 边缘自治判定丢弃（死区/坏值），不路由下游。
///
/// `Multi`（P0-1，对齐 Node-RED `node.send([msgs])` 语义）：外层下标 = 输出端口，
/// 内层 Vec = 同口多条消息；空内层 = 该端口不发。switch 条件路由节点的必备形态。
///
/// `Delayed`（P1，对齐 Node-RED delay 节点）：延时 `delay_ms` 后按端口矩阵下发
/// （引擎 route_payload sleep 后递归处理——消息整形，不阻塞上游）。
#[derive(Debug, Clone, PartialEq)]
pub enum TransformOut {
    Value(Value),
    /// 多端口多消息：`Multi[0]` 走输出 1，`Multi[1]` 走输出 2……空 Vec = 不发。
    Multi(Vec<Vec<Value>>),
    /// 延时下发（delay 节点）：payload 端口矩阵 + 延时毫秒。
    Delayed { payload: Vec<Vec<Value>>, delay_ms: u64 },
    /// 丢弃原因（进 debug 日志，不做静默丢数）。
    Drop(String),
    /// debug 节点专用：携带"要显示的调试值"及输出配置，由引擎统一处理捕获/日志/状态（不路由下游）。
    /// 对齐 Node-RED debug 全部输出去向：tosidebar / console / tostatus（含 counter）。
    Debug { value: Value, property: String, meta: DebugMeta },
}

/// debug 节点的输出去向配置（Node-RED 21-debug.js 的 tosidebar/console/tostatus/statusType 语义）。
#[derive(Debug, Clone, PartialEq)]
pub struct DebugMeta {
    /// 是否写入调试侧栏捕获通道（Node-RED `tosidebar`，默认 true）。
    pub to_sidebar: bool,
    /// 是否输出到运行时日志（Node-RED `console`）。
    pub console: bool,
    /// 节点状态显示配置（Node-RED `tostatus`）；None 表示不写状态。
    pub status: Option<DebugStatusMeta>,
}

/// debug 节点状态显示（Node-RED `statusType`: auto/msg/jsonata/counter + 错误/状态转发）。
#[derive(Debug, Clone, PartialEq)]
pub struct DebugStatusMeta {
    /// auto / msg / jsonata / counter。
    pub kind: String,
    /// 状态文案（auto/msg/jsonata 已求值；counter 时忽略）。
    pub text: String,
    /// auto 模式下入站带 msg.error → 红点，文案取 msg.error.message（对齐 Node-RED）。
    pub error_text: Option<String>,
    /// auto 模式下入站带 msg.status 时的 (fill, shape, text) 覆盖（在 error 之后应用，可覆盖红点）。
    pub status_override: Option<(String, String, String)>,
}

/// 节点执行器抽象。
#[async_trait]
pub trait NodeExecutor: Send + Sync {
    /// 能力组件类型名（如 "idaq-modbus-tcp-in"），与 TS capabilityCatalog.type 一致。
    fn handles(&self) -> &'static str;

    /// 节点分类：决定入图与路由行为（`Config` 不进任务图；未登记类型 → `Unsupported`）。
    fn kind(&self) -> NodeKind;

    /// 消息变换。恒等实现返回 `TransformOut::Value(payload)`。
    ///
    /// 同步入口是绝大多数执行器的唯一入口；需要真异步 IO 的执行器（数据库读写）另实现
    /// [`NodeExecutor::transform_async`]，引擎分发一律走异步入口。同步入口保留给测试与
    /// 纯计算执行器，不要在异步执行器里用它做事（会拿不到 IO 结果）。
    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut>;

    /// 异步变换入口。缺省委托同步 [`NodeExecutor::transform`]，既有执行器零改动；
    /// 只有需要真异步 IO 的执行器覆盖它。引擎的分发与路由只看这一个入口。
    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        self.transform(node, payload)
    }

    /// 处理成功时节点状态文案（如「查询成功 12 行 · 8ms」）。
    /// None = 引擎沿用通用文案「运行中」。
    fn success_status(&self, _node: &RuntimeNode, _out: &TransformOut) -> Option<String> {
        None
    }

    /// IO 型源节点（南向轮询）的周期；None = 非源节点，engine 不为其起 IO 循环。
    fn io_period_ms(&self, _node: &RuntimeNode) -> Option<u64> {
        None
    }

    /// IO 型源节点的首次 poll 延时（P0-8 inject「部署后 onceDelay 再发」语义）；缺省 0。
    fn initial_delay_ms(&self, _node: &RuntimeNode) -> u64 {
        0
    }

    /// 一次性触发延时（Node-RED inject `once`：部署后延时这么久先发一次，之后才按
    /// repeat/crontab 起周期轮询）。与 `io_period_ms` 独立可叠加：没有周期配置也照样发。
    /// None = 无一次性触发。
    fn once_delay_ms(&self, _node: &RuntimeNode) -> Option<u64> {
        None
    }

    /// 一次性触发的消息（inject once 走与定时触发同一条 props 求值路径，
    /// 不受 crontab 是否命中约束）。缺省委托 [`NodeExecutor::poll`]。
    async fn fire_once(&self, node: &RuntimeNode) -> FlowResult<Value> {
        self.poll(node).await
    }

    /// IO 型源节点的一次读取（Modbus 轮询等）。失败如实上抛，engine 负责退避重试。
    async fn poll(&self, _node: &RuntimeNode) -> FlowResult<Value> {
        Err(FlowError::UnknownType("executor has no io poll".into()))
    }
}

/// 注册表：type → executor。
pub struct ExecutorRegistry {
    executors: RwLock<HashMap<String, Arc<dyn NodeExecutor>>>,
}

impl Default for ExecutorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutorRegistry {
    pub fn new() -> Self {
        Self {
            executors: RwLock::new(HashMap::new()),
        }
    }

    /// 登记一个执行器（同类型名后到者覆盖——测试替身依赖这个语义）。
    pub fn register(&self, exec: Arc<dyn NodeExecutor>) {
        self.executors
            .write()
            .expect("executor registry poisoned")
            .insert(exec.handles().to_string(), exec);
    }

    pub fn get(&self, ty: &str) -> Option<Arc<dyn NodeExecutor>> {
        self.executors
            .read()
            .expect("executor registry poisoned")
            .get(ty)
            .cloned()
    }

    /// 类型分类查表：未登记 → `Unsupported`（透传 + warn，绝不伪装已生效）。
    pub fn kind_of(&self, ty: &str) -> NodeKind {
        self.get(ty)
            .map(|e| e.kind())
            .unwrap_or(NodeKind::Unsupported)
    }

    /// 已登记执行器的 (type, kind) 全集——反推保真对账的引擎真源。
    /// 返回按 type 排序的稳定清单，供导出成 engine-executors.json 与前端能力目录对账。
    pub fn registered_types(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .executors
            .read()
            .expect("executor registry poisoned")
            .iter()
            .map(|(ty, exec)| (ty.clone(), format!("{:?}", exec.kind())))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

static BUILTIN: OnceLock<Arc<ExecutorRegistry>> = OnceLock::new();

/// 全局缺省注册表（内建执行器）。graph 分类与 engine 分发都查它。
pub fn builtin() -> Arc<ExecutorRegistry> {
    BUILTIN
        .get_or_init(|| {
            let reg = ExecutorRegistry::new();
            super::executors::register_builtin(&reg);
            Arc::new(reg)
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Doubler;
    impl NodeExecutor for Doubler {
        fn handles(&self) -> &'static str {
            "idaq-test-double"
        }
        fn kind(&self) -> NodeKind {
            NodeKind::Pass
        }
        fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
            Ok(TransformOut::Value(json!(
                payload.as_i64().unwrap_or(0) * 2
            )))
        }
    }

    #[test]
    fn register_overrides_and_kind_of_falls_back_to_unsupported() {
        let reg = ExecutorRegistry::new();
        assert_eq!(reg.kind_of("idaq-test-double"), NodeKind::Unsupported);
        reg.register(Arc::new(Doubler));
        assert_eq!(reg.kind_of("idaq-test-double"), NodeKind::Pass);
        reg.register(Arc::new(Doubler)); // 覆盖登记不炸
        assert_eq!(reg.kind_of("idaq-test-double"), NodeKind::Pass);
    }

    #[test]
    fn builtin_registry_has_inject_debug_display_pass() {
        let reg = builtin();
        assert_eq!(reg.kind_of("idaq-inject"), NodeKind::Inject);
        assert_eq!(reg.kind_of("idaq-debug"), NodeKind::Debug);
        assert_eq!(reg.kind_of("idaq-ui-value"), NodeKind::Display);
        assert_eq!(reg.kind_of("idaq-ui-chart"), NodeKind::Display);
        assert_eq!(reg.kind_of("idaq-ui-status"), NodeKind::Display);
        assert_eq!(reg.kind_of("idaq-scale"), NodeKind::Pass);
        assert_eq!(reg.kind_of("idaq-deadband"), NodeKind::Pass);
        assert_eq!(reg.kind_of("idaq-broker-config"), NodeKind::Config);
        assert_eq!(reg.kind_of("idaq-channel-config"), NodeKind::Config);
        // M-C 真协议已登记：modbus 源节点 → Inject；mqtt 汇节点 → Debug
        assert_eq!(reg.kind_of("idaq-modbus-tcp-in"), NodeKind::Inject);
        assert_eq!(reg.kind_of("idaq-mqtt-out"), NodeKind::Debug);
        // E3.1c 通用帧解析已登记：真变换 → Pass
        assert_eq!(reg.kind_of("idaq-parse-generic"), NodeKind::Pass);
        // P0-3 switch 条件路由已登记：多端口路由 → Pass
        assert_eq!(reg.kind_of("idaq-switch"), NodeKind::Pass);
        // P0-4 change 规则链已登记：真变换 → Pass
        assert_eq!(reg.kind_of("idaq-change"), NodeKind::Pass);
        // P0-5 range 量程映射已登记：真变换 → Pass
        assert_eq!(reg.kind_of("idaq-range"), NodeKind::Pass);
        // P0-6 rbe 报告异常即报已登记：变化触发 → Pass
        assert_eq!(reg.kind_of("idaq-rbe"), NodeKind::Pass);
        // P0-7 catch 错误捕获已登记：恒等透传 → Pass
        assert_eq!(reg.kind_of("idaq-catch"), NodeKind::Pass);
        // P1 delay/rate 延时限流已登记：消息整形 → Pass
        assert_eq!(reg.kind_of("idaq-delay"), NodeKind::Pass);
        // P1 mqtt-in 南向订阅已登记：源节点 → Inject
        assert_eq!(reg.kind_of("idaq-mqtt-in"), NodeKind::Inject);
        // P1 link 跨 tab 连线已登记（parse 层折算 wires）：本体恒等 → Pass
        assert_eq!(reg.kind_of("link in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("link out"), NodeKind::Pass);
        // Node-RED common 补齐（complete/status/link call/comment）：本体恒等 → Pass
        assert_eq!(reg.kind_of("complete"), NodeKind::Pass);
        assert_eq!(reg.kind_of("status"), NodeKind::Pass);
        assert_eq!(reg.kind_of("link call"), NodeKind::Pass);
        assert_eq!(reg.kind_of("comment"), NodeKind::Pass);
        // Node-RED function 补齐（function/template/trigger/exec）：本体恒等 → Pass
        assert_eq!(reg.kind_of("function"), NodeKind::Pass);
        assert_eq!(reg.kind_of("template"), NodeKind::Pass);
        assert_eq!(reg.kind_of("trigger"), NodeKind::Pass);
        assert_eq!(reg.kind_of("exec"), NodeKind::Pass);
        // Node-RED network 补齐（http/websocket/tcp/udp 10 个）：本体恒等 → Pass
        assert_eq!(reg.kind_of("http in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("http response"), NodeKind::Pass);
        assert_eq!(reg.kind_of("http request"), NodeKind::Pass);
        assert_eq!(reg.kind_of("websocket in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("websocket out"), NodeKind::Pass);
        assert_eq!(reg.kind_of("tcp in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("tcp out"), NodeKind::Pass);
        assert_eq!(reg.kind_of("tcp request"), NodeKind::Pass);
        assert_eq!(reg.kind_of("udp in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("udp out"), NodeKind::Pass);
        // Node-RED sequence 补齐（split/join/sort/batch）：本体恒等 → Pass
        assert_eq!(reg.kind_of("split"), NodeKind::Pass);
        assert_eq!(reg.kind_of("join"), NodeKind::Pass);
        assert_eq!(reg.kind_of("sort"), NodeKind::Pass);
        assert_eq!(reg.kind_of("batch"), NodeKind::Pass);
        // Node-RED parser 补齐（csv/html/json/xml/yaml）：本体恒等 → Pass
        assert_eq!(reg.kind_of("csv"), NodeKind::Pass);
        assert_eq!(reg.kind_of("html"), NodeKind::Pass);
        assert_eq!(reg.kind_of("json"), NodeKind::Pass);
        assert_eq!(reg.kind_of("xml"), NodeKind::Pass);
        assert_eq!(reg.kind_of("yaml"), NodeKind::Pass);
        // Node-RED storage 补齐（file/file in/watch）：本体恒等 → Pass
        assert_eq!(reg.kind_of("file"), NodeKind::Pass);
        assert_eq!(reg.kind_of("file in"), NodeKind::Pass);
        assert_eq!(reg.kind_of("watch"), NodeKind::Pass);
        // 新增网络采集节点（58–61）已登记真实执行体
        assert_eq!(reg.kind_of("idaq-modbus-rtu-in"), NodeKind::Inject);
        assert_eq!(reg.kind_of("idaq-opc-ua-in"), NodeKind::Inject);
        assert_eq!(reg.kind_of("idaq-snmp-get"), NodeKind::Inject);
        assert_eq!(reg.kind_of("idaq-kafka-out"), NodeKind::Debug);
        // 未登记类型：Unsupported 身份保持（不假装采集成功）
        assert_eq!(reg.kind_of("idaq-not-registered"), NodeKind::Unsupported);
    }


    /// 反推保真：把引擎执行器真源导出成 agent-api/engine-executors.json，供前端能力目录对账。
    /// 内容确定性（按 type 排序），每次 cargo test 都刷新，保证清单永不漂移。
    #[test]
    fn export_engine_executors_manifest() {
        let reg = builtin();
        let types = reg.registered_types();
        assert!(!types.is_empty(), "执行器注册表为空——register_builtin 没点火");

        let caps: Vec<serde_json::Value> = types
            .iter()
            .map(|(ty, kind)| {
                serde_json::json!({ "type": ty, "kind": kind })
            })
            .collect();
        let doc = serde_json::json!({
            "schemaVersion": 1,
            "generatedBy": "flow-engine/registry::registered_types",
            "executorCount": caps.len(),
            "executors": caps,
        });
        let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";

        // crate 根 = <repo>/crates/flow-engine；上两级到 repo 根。
        let crate_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo = crate_dir.parent().and_then(|p| p.parent()).expect("workspace 根");
        let out = repo.join("agent-api").join("engine-executors.json");
        let existing = std::fs::read_to_string(&out).unwrap_or_default();
        if existing != text {
            std::fs::write(&out, &text).unwrap_or_else(|e| panic!("写 {} 失败: {e}", out.display()));
        }
        // 回读自洽：导出即真源（防写了一半）
        let reread = std::fs::read_to_string(&out).unwrap();
        assert_eq!(reread, text, "engine-executors.json 导出不一致");
    }
}
