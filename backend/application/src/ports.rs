//! 端口（六边形架构的 port）：用例需要的外界能力，由 infrastructure 实现、system 装配注入。
//! application 因此不依赖任何具体 IO —— 测试注入内存实现，生产注入读盘实现。

use std::collections::HashMap;

use flow_engine::manifest::CapabilityManifest;
use serde_json::{Map, Value};

/// 流程仓库：flows.json（已叠加运行态覆盖的节点定义）+ 能力清单 + 流程名索引 + 运行态覆盖表。
pub trait FlowRepository: Send + Sync {
    /// 节点定义（已叠加 gateway/runtime-overrides.json 的运行态覆盖）。
    fn flow_defs(&self) -> Vec<Map<String, Value>>;
    /// 能力清单；文件不在场/非法 = None。
    fn manifest(&self) -> Option<CapabilityManifest>;
    /// flowId → 流程名（来自 gateway/flows.index.json）；索引缺失时为空表。
    fn flow_names(&self) -> HashMap<String, String> {
        HashMap::new()
    }
    /// 某流程的运行态覆盖表 `{ nodeId: { key: value } }`；没有 = `{}`。
    fn runtime_overrides(&self, flow_id: &str) -> Value {
        let _ = flow_id;
        Value::Object(Map::new())
    }
    /// 合并写覆盖（null = 清除该键；空节点/空流程自动清理），返回该流程最新的覆盖表。
    fn save_runtime_overrides(
        &self,
        flow_id: &str,
        node_id: &str,
        params: &Map<String, Value>,
    ) -> Result<Value, String>;
}

/// 静态资源（frontend/dist）：SPA 回退与路径穿越防护都在实现里，api 只负责挑状态码与 content-type。
pub trait StaticAssets: Send + Sync {
    /// `rel` 为去掉前导 `/` 的请求路径（空串按 index.html 处理）。
    fn resolve(&self, rel: &str) -> StaticLookup;
}

/// 命中的静态文件：`path` 是相对 frontend/dist 的实际路径（SPA 回退后为 index.html），用于判定 content-type。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticAsset {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticLookup {
    Found(StaticAsset),
    /// 路径穿越（含 `..` / 绝对路径）——拒绝。
    Forbidden,
    /// 文件不在场（且 index.html 也不在）。
    NotFound,
}
