//! flow-engine —— Node-RED 范式的流程执行内核（同核共享 crate，E3.1a，2026-12-03）。
//!
//! 编辑器（idaq-craft src-tauri）与网关工程 backend 引用同一 crate：
//! 编辑器 probe ≡ 生产行为，单一事实源，不存在第二个引擎需要对账。
//!
//! 契约来源：`src/flowtypes/*`（TS 侧 validate / parse / diff 是契约真源，本模块逐条镜像）。
//! 边界：这里**不跑 Node.js**。Flow JSON 是数据契约，运行时是 Tokio 任务图。
//!
//! 分层归属（E2-M-A，2026-12-03）：本模块住 `core`（运行时层）；错误与缺陷模型是纯领域
//! 概念，住 `domain::flow::error`——运行时不自持错误真源，统一从领域层引。
//!
//! 模块：
//! - `config`  扁平 FlowNodeDef[] → tab / subflow / config / instance 分类（镜像 Node-RED parseConfig）；
//! - `graph`   单个 tab 的节点 + wires → 可执行任务图；
//! - `diff`    部署时只重启 changed nodes，wiring 变化走路由表热更新；
//! - `engine`  Tokio 任务宿主：消息路由、emit 探针、debug 回读、15s 优雅关闭。
//!
//! 本轮刻意不做真实协议 IO（Modbus / MQTT 步骤 4 落地）；未实现类型以 `Unsupported`
//! 占位透传并打 warn，绝不假装已经采集或上报。
//!
//! E2-M-B（2026-12-03）：`registry` 执行器注册表落地——graph 分类与 engine 分发改查表，
//! 新增协议 = `executors/` 新文件 + `register_builtin` 追加一行，内核零改动。

pub mod config;
pub mod context;
pub mod cron;
pub mod error;
pub mod parse_engine;
pub mod diff;
pub mod engine;
pub mod executors;
pub mod graph;
pub mod jsonata;
pub mod manifest;
pub mod registry;

pub use crate::error::{FlowDefect, FlowError, FlowResult};
pub use config::{
    builtin_types, has_xy, links_of, parse_flow_config, str_field, validate_config, wires_of,
    ContainerKind, FlowContainer, Node, ParsedFlow,
};
pub use diff::{diff_graphs, GraphDiff};
pub use engine::{DebugMessage, EngineStatus, FlowEngine, NodeStatus, RoutedMessage};
pub use graph::{build_graph, classify_type, FlowGraph, NodeKind, RuntimeNode};
pub use manifest::{CapabilityManifest, CapabilityManifestEntry};
