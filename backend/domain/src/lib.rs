//! 纯模型与规则：不碰 IO、不碰异步、不依赖任何框架。
//! 只依赖 serde / serde_json，供 application（用例）与 api（HTTP 适配）共用。
//!
//! 依赖方向（只许自上而下，禁止反向）：
//!   api / infrastructure → application → domain ； system 是组合根（装配一切）→ 全部
//!   application 只认 `ports` 里的 trait，不认识 infrastructure 的具体实现。

pub mod http_routes;
pub mod runtime_params;

pub use http_routes::{discover_http_routes, HttpRoute};
pub use runtime_params::{validate_runtime_params, writable_fields};

use serde::Serialize;

/// 流程运行快照：控制面回读用（GET /flows、GET /flows/:id/status）。
#[derive(Debug, Clone, Serialize)]
pub struct FlowSnapshot {
    pub id: String,
    /// 流程名（gateway/flows.index.json 的 name）；索引缺失时回退为 id。
    pub name: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub running: bool,
    pub generation: u64,
}
