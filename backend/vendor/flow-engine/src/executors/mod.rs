//! 内建执行器注册（E2-M-B/M-C，2026-12-03）。
//!
//! 新协议接入惯例：新增 `executors/xxx.rs` + 在 `register_builtin` 追加一行登记——
//! graph 分类与 engine 分发都查 registry，内核零改动。
//!
//! - 恒等族（inject/debug/display/config）：透传 + 日志；
//! - 真变换族（scale/deadband）：M-C 落地，见 `transform.rs`；
//! - 真协议族（modbus_tcp / mqtt_out）：M-C 落地，见各自文件；
//! - 数据源族（db_query / db_write，编号 51/52）：真数据库读写，走共享驱动 crate，
//!   参数一律绑定不拼串；详见 `db_query.rs` / `db_write.rs` 头注释。

pub mod catch;
pub mod change;
pub mod db_common;
pub mod db_query;
pub mod db_stream;
pub mod db_write;
pub mod delay;
pub mod kafka_out;
pub mod modbus_rtu_in;
pub mod debug;
pub mod inject;
pub mod modbus_tcp;
pub mod mongo_write;
pub mod mqtt_in;
pub mod mqtt_out;
pub mod parse_generic;
pub mod range;
pub mod rbe;
pub mod redis_cmd;
pub mod s3_put;
pub mod opcua_in;
pub mod snmp_get;
pub mod switch;
pub mod transform;
pub mod tsdb_write;
pub mod ui_event;
pub mod ui_table;
pub mod spatial_screen;
pub mod ui_web;

use std::sync::Arc;

use serde_json::Value;

use async_trait::async_trait;

use super::graph::RuntimeNode;
use super::registry::{ExecutorRegistry, NodeExecutor, TransformOut};
use crate::error::FlowResult;

/// 恒等执行器的公共骨架：Inject / Debug / Display / Config 的透传语义都是"不改写数据"。
fn passthrough(_node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
    Ok(TransformOut::Value(payload))
}

macro_rules! passthrough_executor {
    ($name:ident, $handles:literal, $kind:expr, $log:literal) => {
        struct $name;
        impl NodeExecutor for $name {
            fn handles(&self) -> &'static str {
                $handles
            }
            fn kind(&self) -> super::graph::NodeKind {
                $kind
            }
            fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
                tracing::info!(node = %node.id, payload = %payload, $log);
                passthrough(node, payload)
            }
        }
    };
}

// 显示节点不改写数据：只作为画面绑定点，消息原文进 debug 回读供前端渲染。
passthrough_executor!(
    DisplayExec,
    "idaq-ui-value",
    super::graph::NodeKind::Display,
    "flow display sink"
);
passthrough_executor!(
    DisplayChartExec,
    "idaq-ui-chart",
    super::graph::NodeKind::Display,
    "flow display sink"
);
passthrough_executor!(
    DisplayStatusExec,
    "idaq-ui-status",
    super::graph::NodeKind::Display,
    "flow display sink"
);

// Config 类只承载共享参数，不进任务图、不执行 transform；登记只为让 registry
// 的 kind_of 认得它们（classify_type 才不会把配置节点错判成 Unsupported）。
passthrough_executor!(
    BrokerConfigExec,
    "idaq-broker-config",
    super::graph::NodeKind::Config,
    "flow config"
);
passthrough_executor!(
    ChannelConfigExec,
    "idaq-channel-config",
    super::graph::NodeKind::Config,
    "flow config"
);
// 数据库连接配置（能力编号之外，不进能力目录）：与 channel/broker 同款，只承载共享参数。
// 登记是为让 classify_type 判成 Config——否则带 z 的配置节点会被当成 Unsupported 进任务图。
passthrough_executor!(
    DbConfigExec,
    "idaq-db-config",
    super::graph::NodeKind::Config,
    "flow config"
);

// link in/out（Node-RED 跨 tab 连线）：parse 层已把 links 折算成 wires（config.rs
// 第二轮折算，跨 tab 也生效），本体在图内是恒等透传——消息从 link-out 进来直接
// 按折算后的 wiring 下发到 link-in。
passthrough_executor!(
    LinkInExec,
    "link in",
    super::graph::NodeKind::Pass,
    "flow link-in"
);
passthrough_executor!(
    LinkOutExec,
    "link out",
    super::graph::NodeKind::Pass,
    "flow link-out"
);

// Node-RED common 分类补齐（用户拍板：定义照抄 Node-RED，实现走我们的 Rust 载体）。
// complete（完成事件监听）/ status（节点状态监听）的**事件订阅语义**后续接 engine
// 的完成广播与 NodeStatus 流；当前本体恒等透传，与 catch（错误路由在
// engine.route_error）同款——事件路由收口在引擎层，节点本体不携带逻辑。
passthrough_executor!(
    CompleteExec,
    "complete",
    super::graph::NodeKind::Pass,
    "flow complete"
);
passthrough_executor!(
    StatusExec,
    "status",
    super::graph::NodeKind::Pass,
    "flow status"
);
passthrough_executor!(
    LinkCallExec,
    "link call",
    super::graph::NodeKind::Pass,
    "flow link-call"
);
// comment 纯注释节点：无端口不收消息，登记只为让 kind_of 认得（不判 Unsupported）。
passthrough_executor!(
    CommentExec,
    "comment",
    super::graph::NodeKind::Pass,
    "flow comment"
);

// Node-RED function 分类补齐（function/template/trigger/exec，定义照抄 Node-RED）：
// 本体恒等透传，自定义脚本/模板渲染/触发调度/命令沙箱后续接入引擎。
passthrough_executor!(
    FunctionExec,
    "function",
    super::graph::NodeKind::Pass,
    "flow function"
);
passthrough_executor!(
    TemplateExec,
    "template",
    super::graph::NodeKind::Pass,
    "flow template"
);
passthrough_executor!(
    TriggerExec,
    "trigger",
    super::graph::NodeKind::Pass,
    "flow trigger"
);
passthrough_executor!(
    ExecExec,
    "exec",
    super::graph::NodeKind::Pass,
    "flow exec"
);

// Node-RED network 分类补齐（http×3/websocket×2/tcp×3/udp×2，定义照抄 Node-RED）：
// 本体恒等透传，服务端监听/请求发起/连接管理后续接入引擎。
passthrough_executor!(
    HttpInExec,
    "http in",
    super::graph::NodeKind::Pass,
    "flow http-in"
);
passthrough_executor!(
    HttpResponseExec,
    "http response",
    super::graph::NodeKind::Pass,
    "flow http-response"
);
passthrough_executor!(
    HttpRequestExec,
    "http request",
    super::graph::NodeKind::Pass,
    "flow http-request"
);
passthrough_executor!(
    WebsocketInExec,
    "websocket in",
    super::graph::NodeKind::Pass,
    "flow websocket-in"
);
passthrough_executor!(
    WebsocketOutExec,
    "websocket out",
    super::graph::NodeKind::Pass,
    "flow websocket-out"
);
passthrough_executor!(
    TcpInExec,
    "tcp in",
    super::graph::NodeKind::Pass,
    "flow tcp-in"
);
passthrough_executor!(
    TcpOutExec,
    "tcp out",
    super::graph::NodeKind::Pass,
    "flow tcp-out"
);
passthrough_executor!(
    TcpRequestExec,
    "tcp request",
    super::graph::NodeKind::Pass,
    "flow tcp-request"
);
passthrough_executor!(
    UdpInExec,
    "udp in",
    super::graph::NodeKind::Pass,
    "flow udp-in"
);
passthrough_executor!(
    UdpOutExec,
    "udp out",
    super::graph::NodeKind::Pass,
    "flow udp-out"
);

// Node-RED sequence 分类补齐（split/join/sort/batch，定义照抄 Node-RED）：
// 本体恒等透传，消息拆分/合并/排序/分批的跨消息状态机后续接入引擎。
passthrough_executor!(
    SplitExec,
    "split",
    super::graph::NodeKind::Pass,
    "flow split"
);
passthrough_executor!(
    JoinExec,
    "join",
    super::graph::NodeKind::Pass,
    "flow join"
);
passthrough_executor!(
    SortExec,
    "sort",
    super::graph::NodeKind::Pass,
    "flow sort"
);
passthrough_executor!(
    BatchExec,
    "batch",
    super::graph::NodeKind::Pass,
    "flow batch"
);

// Node-RED parser 分类补齐（csv/html/json/xml/yaml，定义照抄 Node-RED）：
// 本体恒等透传，各格式编解码后续接入引擎。
passthrough_executor!(
    CsvExec,
    "csv",
    super::graph::NodeKind::Pass,
    "flow csv"
);
passthrough_executor!(
    HtmlExec,
    "html",
    super::graph::NodeKind::Pass,
    "flow html"
);
passthrough_executor!(
    JsonExec,
    "json",
    super::graph::NodeKind::Pass,
    "flow json"
);
passthrough_executor!(
    XmlExec,
    "xml",
    super::graph::NodeKind::Pass,
    "flow xml"
);
passthrough_executor!(
    YamlExec,
    "yaml",
    super::graph::NodeKind::Pass,
    "flow yaml"
);

// Node-RED storage 分类补齐（file/file in/watch，定义照抄 Node-RED）：
// 本体恒等透传，文件读写/监视后续接入引擎。
passthrough_executor!(
    FileExec,
    "file",
    super::graph::NodeKind::Pass,
    "flow file"
);
passthrough_executor!(
    FileInExec,
    "file in",
    super::graph::NodeKind::Pass,
    "flow file-in"
);
passthrough_executor!(
    WatchExec,
    "watch",
    super::graph::NodeKind::Pass,
    "flow watch"
);

/// 把内建执行器登记进注册表。新增内建类型时在这里追加一行。
pub fn register_builtin(reg: &ExecutorRegistry) {
    reg.register(self::inject::executor());
    reg.register(self::debug::executor());
    reg.register(Arc::new(DisplayExec));
    reg.register(Arc::new(DisplayChartExec));
    reg.register(Arc::new(DisplayStatusExec));
    reg.register(Arc::new(BrokerConfigExec));
    reg.register(Arc::new(ChannelConfigExec));
    reg.register(Arc::new(DbConfigExec));
    // P1（Node-RED parity）：link in/out 跨 tab 连线（parse 折算 wires，本体恒等）。
    reg.register(Arc::new(LinkInExec));
    reg.register(Arc::new(LinkOutExec));
    // Node-RED common 补齐：complete/status/link call/comment（本体恒等，事件路由收口引擎层）。
    reg.register(Arc::new(CompleteExec));
    reg.register(Arc::new(StatusExec));
    reg.register(Arc::new(LinkCallExec));
    reg.register(Arc::new(CommentExec));
    // Node-RED function 补齐：function/template/trigger/exec（本体恒等，语义后续接引擎）。
    reg.register(Arc::new(FunctionExec));
    reg.register(Arc::new(TemplateExec));
    reg.register(Arc::new(TriggerExec));
    reg.register(Arc::new(ExecExec));
    // Node-RED network 补齐：http×3/websocket×2/tcp×3/udp×2（本体恒等，语义后续接引擎）。
    reg.register(Arc::new(HttpInExec));
    reg.register(Arc::new(HttpResponseExec));
    reg.register(Arc::new(HttpRequestExec));
    reg.register(Arc::new(WebsocketInExec));
    reg.register(Arc::new(WebsocketOutExec));
    reg.register(Arc::new(TcpInExec));
    reg.register(Arc::new(TcpOutExec));
    reg.register(Arc::new(TcpRequestExec));
    reg.register(Arc::new(UdpInExec));
    reg.register(Arc::new(UdpOutExec));
    // Node-RED sequence 补齐：split/join/sort/batch（本体恒等，语义后续接引擎）。
    reg.register(Arc::new(SplitExec));
    reg.register(Arc::new(JoinExec));
    reg.register(Arc::new(SortExec));
    reg.register(Arc::new(BatchExec));
    // Node-RED parser 补齐：csv/html/json/xml/yaml（本体恒等，语义后续接引擎）。
    reg.register(Arc::new(CsvExec));
    reg.register(Arc::new(HtmlExec));
    reg.register(Arc::new(JsonExec));
    reg.register(Arc::new(XmlExec));
    reg.register(Arc::new(YamlExec));
    // Node-RED storage 补齐：file/file in/watch（本体恒等，语义后续接引擎）。
    reg.register(Arc::new(FileExec));
    reg.register(Arc::new(FileInExec));
    reg.register(Arc::new(WatchExec));
    // 真变换族（M-C）：scale 纯函数；deadband 跨消息状态（共享单例）。
    reg.register(Arc::new(self::transform::ScaleExec));
    reg.register(self::transform::deadband_shared());
    // 真协议族（M-C）：南向 Modbus TCP 轮询 + 北向 MQTT 发布。
    reg.register(Arc::new(self::modbus_tcp::ModbusTcpInExec));
    reg.register(Arc::new(self::mqtt_out::MqttOutExec::new()));
    // P1（Node-RED parity）：南向 MQTT 订阅（下行控制反向通道，事件流桥接轮询模型）。
    reg.register(Arc::new(self::mqtt_in::MqttInExec::new()));
    // 真变换族（E3.1c）：通用帧解析（帧识别 5 种 + SchemaParser，规则即数据）。
    reg.register(Arc::new(self::parse_generic::ParseGenericExec));
    // P0-3（Node-RED parity）：switch 条件路由（多端口 Multi 输出）。
    reg.register(Arc::new(self::switch::SwitchExec));
    // P0-4（Node-RED parity）：change 规则链（set/change/delete/move）。
    reg.register(Arc::new(self::change::ChangeExec));
    // P0-5（Node-RED parity）：range 双端量程映射（clamp/drop/roll/round）。
    reg.register(Arc::new(self::range::RangeExec));
    // P0-6（Node-RED parity）：rbe 报告异常即报（变化触发，跨消息状态单例）。
    reg.register(self::rbe::rbe_shared());
    // P0-7（Node-RED parity）：catch 错误捕获（本体恒等；路由机制在 engine.route_error）。
    reg.register(Arc::new(self::catch::CatchExec));
    // P1（Node-RED parity）：delay/rate 延时限流（消息整形，令牌桶跨消息单例）。
    reg.register(self::delay::delay_shared());
    // 数据源族（能力编号 51/52）：真实数据库查询与写入。执行体无条件登记——否则这两个
    // 类型会被判成 Unsupported；关闭 datasource-sql feature 时执行返回显式错误，不透传伪装。
    reg.register(Arc::new(self::db_query::DbQueryExec));
    reg.register(Arc::new(self::db_write::DbWriteExec));
    // 数据源族（能力编号 53–57）：时序库写入 / 缓存命令 / 文档写入 / 库端订阅 / 对象存储写入。
    // 同上——无条件登记，feature 关闭时执行体自己报「本构建未启用」，不退化成透传。
    reg.register(Arc::new(self::tsdb_write::TsdbWriteExec));
    reg.register(Arc::new(self::redis_cmd::RedisCmdExec));
    reg.register(Arc::new(self::mongo_write::MongoWriteExec));
    reg.register(Arc::new(self::s3_put::S3PutExec));
    reg.register(Arc::new(self::db_stream::DbStreamExec::new()));
    // 数据源族（能力编号 58–61）：协议型采集/上报——Modbus RTU 串口、OPC UA、SNMP、Kafka。
    // 与上面同一原则：无条件登记，端口/设备不可达时如实报错走 engine 退避。
    reg.register(Arc::new(self::modbus_rtu_in::ModbusRtuInExec));
    reg.register(Arc::new(self::opcua_in::OpcUaInExec::new()));
    reg.register(Arc::new(self::snmp_get::SnmpGetExec));
    reg.register(Arc::new(self::kafka_out::KafkaOutExec));
    // 显示族（能力编号 62/63/64）：画面表格汇、画面网页汇、画面事件入口。
    // 62/63 是出 0 端口的显示汇——产出只进 NodeStatus.latest（表 18）供运行画面读取；
    // 64 是入 0 端口的入口节点，靠 flow_engine_emit 驱动、端口 0 下发进流程。
    reg.register(Arc::new(self::ui_table::UiTableExec));
    reg.register(Arc::new(self::spatial_screen::SpatialScreenExec));
    reg.register(Arc::new(self::ui_web::UiWebExec));
    reg.register(Arc::new(self::ui_event::UiEventExec));
}

// 端到端验收（真实数据库）：按投递时间戳、双表读写回读、断连退避与恢复连回。
// 独立成文件，避免把需要真实 IO 的用例混进纯单元测试模块。
#[cfg(all(test, feature = "datasource-sql"))]
mod db_e2e_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(ty: &str) -> RuntimeNode {
        RuntimeNode {
            id: "n1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config: serde_json::Map::from_iter([
                ("id".to_string(), json!("n1")),
                ("type".to_string(), json!(ty)),
            ]),
            deps: HashMap::new(),
        }
    }

    #[test]
    fn identity_executors_are_still_identity() {
        let reg = ExecutorRegistry::new();
        register_builtin(&reg);
        // idaq-debug 已于 2026-12-17 从恒等透传改为 Debug 捕获（汇节点，产出调试观测），
        // 其语义由 executors/debug.rs 的测试锁覆盖，不再属于恒等族。
        for ty in [
            "idaq-inject",
            "idaq-ui-value",
            "idaq-ui-chart",
            "idaq-ui-status",
        ] {
            let exec = reg.get(ty).expect(ty);
            let out = exec.transform(&node(ty), json!({"v": 42})).unwrap();
            assert_eq!(
                out,
                TransformOut::Value(json!({"v": 42})),
                "{ty} 恒等语义被改动"
            );
        }
    }

    #[test]
    fn all_builtin_types_are_classifiable() {
        let reg = ExecutorRegistry::new();
        register_builtin(&reg);
        let expects: &[(&str, NodeKind)] = &[
            ("idaq-inject", NodeKind::Inject),
            ("idaq-debug", NodeKind::Debug),
            ("idaq-ui-value", NodeKind::Display),
            ("idaq-ui-chart", NodeKind::Display),
            ("idaq-ui-status", NodeKind::Display),
            ("idaq-ui-table", NodeKind::Display),
            ("idaq-spatial-screen", NodeKind::Display),
            ("idaq-ui-web", NodeKind::Display),
            ("idaq-ui-event", NodeKind::Inject),
            ("idaq-scale", NodeKind::Pass),
            ("idaq-deadband", NodeKind::Pass),
            ("idaq-broker-config", NodeKind::Config),
            ("idaq-channel-config", NodeKind::Config),
            ("idaq-db-config", NodeKind::Config),
            ("idaq-db-query", NodeKind::Pass),
            ("idaq-db-write", NodeKind::Pass),
            ("idaq-modbus-tcp-in", NodeKind::Inject),
            ("idaq-mqtt-out", NodeKind::Debug),
            ("idaq-parse-generic", NodeKind::Pass),
        ];
        for (ty, want) in expects {
            assert_eq!(reg.kind_of(ty), *want, "{ty} 分类漂移");
        }
    }
}
