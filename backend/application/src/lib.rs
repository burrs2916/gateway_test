//! 用例编排：每个 tab 流程一个独立 FlowEngine（云端单独管理的最小单元）。
//! 各 flow id 隔离上下文与状态：一个流程的 deploy/probe 不影响其它流程。
//! 任意流程的 deploy / stop / probe 只动自己的引擎；其它流程不受影响。
//!
//! 本层只依赖 `ports` 里的 trait（仓库 / 静态资源）与 domain 的纯规则，
//! 不认识 infrastructure；具体实现由 system（组合根）装配注入。

pub mod ports;

use std::collections::HashMap;
use std::sync::Arc;

use flow_engine::manifest::CapabilityManifest;
use flow_engine::{build_graph, parse_flow_config, FlowEngine, NodeStatus};
use serde_json::{json, Map, Value};
use tokio::sync::RwLock;

use domain::{discover_http_routes, validate_runtime_params, FlowSnapshot, HttpRoute};
use ports::{FlowRepository, StaticAssets, StaticLookup};

pub struct FlowRuntimeService {
    repo: Arc<dyn FlowRepository>,
    assets: Arc<dyn StaticAssets>,
    engines: RwLock<HashMap<String, FlowEngine>>,
    manifest: Option<CapabilityManifest>,
}

impl FlowRuntimeService {
    pub async fn start(repo: Arc<dyn FlowRepository>, assets: Arc<dyn StaticAssets>) -> Self {
        let manifest = repo.manifest();
        let defs = repo.flow_defs();
        if let Some(m) = &manifest {
            for d in &defs {
                if let Some(ty) = d.get("type").and_then(Value::as_str) {
                    if !m.contains_type(ty) {
                        tracing::warn!(ty, "流程引用了能力清单未声明的类型（可能被当作 Unsupported）");
                    }
                }
            }
        }
        let service = Self { repo, assets, engines: RwLock::new(HashMap::new()), manifest };
        let parsed = parse_flow_config(&defs, None);
        for id in parsed.flows.keys() {
            if let Err(e) = service.spawn(&parsed, id).await {
                tracing::error!(flow = %id, error = %e, "流程引擎启动失败");
            }
        }
        service
    }

    async fn spawn(&self, parsed: &flow_engine::ParsedFlow, id: &str) -> Result<(), String> {
        let graph = build_graph(parsed, id).map_err(|e| e.to_string())?;
        let engine = FlowEngine::start(graph).await.map_err(|e| e.to_string())?;
        tracing::info!(flow = id, "流程引擎已启动（独立实例）");
        self.engines.write().await.insert(id.to_string(), engine);
        Ok(())
    }

    /// 单独重部署一个流程：先停旧实例，再按 flows.json 现况重建；其它流程不动。
    pub async fn deploy(&self, id: &str) -> Result<(), String> {
        if let Some(mut old) = self.engines.write().await.remove(id) {
            let _ = old.stop().await;
        }
        let defs = self.repo.flow_defs();
        let parsed = parse_flow_config(&defs, None);
        if !parsed.flows.contains_key(id) {
            return Err(format!("流程 {id} 不在 flows.json 中"));
        }
        self.spawn(&parsed, id).await
    }

    /// 运行态覆盖表（flowId → nodeId → {key: value}）：控制台据此显示「运行时覆盖 / 恢复默认」。
    pub async fn overrides(&self, flow_id: &str) -> Value {
        self.repo.runtime_overrides(flow_id)
    }

    /// 运行态调参（2026-12-29）：白名单 + 校验在 domain；落盘（不碰 flows.json）后重载该流程使其生效。
    pub async fn set_node_params(&self, flow_id: &str, node_id: &str, params: &Map<String, Value>) -> Result<Value, String> {
        let defs = self.repo.flow_defs();
        let node = defs.iter().find(|d| d.get("id").and_then(Value::as_str) == Some(node_id))
            .ok_or_else(|| format!("节点 {node_id} 不在 flows.json 中"))?;
        if node.get("z").and_then(Value::as_str) != Some(flow_id) {
            return Err(format!("节点 {node_id} 不属于流程 {flow_id}"));
        }
        let ty = node.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        let manifest = self.manifest.as_ref().ok_or_else(|| "capability-manifest.json 不在场，无法校验可调参数".to_string())?;
        let schema = manifest.schema_of(&ty).ok_or_else(|| format!("类型 {ty} 不在能力清单中"))?;
        let clean = validate_runtime_params(&ty, schema, params)?;
        let flow_overrides = self.repo.save_runtime_overrides(flow_id, node_id, &clean)?;
        self.deploy(flow_id).await?;
        Ok(json!({ "params": clean, "overrides": flow_overrides }))
    }

    fn snapshot(id: &str, engine: &FlowEngine, names: &HashMap<String, String>) -> FlowSnapshot {
        let s: flow_engine::EngineStatus = engine.status();
        FlowSnapshot {
            id: id.to_string(),
            name: names.get(id).cloned().unwrap_or_else(|| id.to_string()),
            node_count: s.node_count,
            edge_count: s.edge_count,
            running: s.running,
            generation: s.generation,
        }
    }

    pub async fn list(&self) -> Vec<FlowSnapshot> {
        let names = self.repo.flow_names();
        let engines = self.engines.read().await;
        let mut out: Vec<_> = engines.iter().map(|(id, e)| Self::snapshot(id, e, &names)).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub async fn status(&self, id: &str) -> Option<FlowSnapshot> {
        let names = self.repo.flow_names();
        self.engines.read().await.get(id).map(|e| Self::snapshot(id, e, &names))
    }

    pub async fn node_status(&self) -> Vec<NodeStatus> {
        let mut out = Vec::new();
        for engine in self.engines.read().await.values() {
            out.extend(engine.node_status_snapshot().await);
        }
        out
    }

    pub async fn probe(&self, id: &str, node_id: &str, payload: Value) -> Result<Value, String> {
        let engines = self.engines.read().await;
        let engine = engines.get(id).ok_or_else(|| format!("流程 {id} 未运行"))?;
        engine.emit(node_id, payload).await.map_err(|e| e.to_string())?;
        // 探针命中节点的 debug 捕获一起回（与编辑器 flow_probe 同构，AI 看得见）。
        let (_, captured) = engine.debug_capture_since(0).await;
        let debug: Vec<Value> = captured.into_iter()
            .filter(|m| m.node_id == node_id)
            .rev().take(20).collect::<Vec<_>>().into_iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null)).collect();
        Ok(json!({ "ok": true, "debug": debug }))
    }

    /// debug 节点捕获消息增量回读（按 flow id 隔离，云端/AI/编辑器同源）。
    pub async fn debug_capture_since(&self, id: &str, cursor: usize) -> Result<(usize, Vec<Value>), String> {
        let engines = self.engines.read().await;
        let engine = engines.get(id).ok_or_else(|| format!("流程 {id} 未运行"))?;
        let (next, captured) = engine.debug_capture_since(cursor).await;
        let out = captured.into_iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null)).collect();
        Ok((next, out))
    }

    pub fn manifest(&self) -> Option<&CapabilityManifest> {
        self.manifest.as_ref()
    }

    /// HTTP 入口用：当前 http in 端点清单（规则在 domain，定义取自仓库）。
    pub fn http_routes(&self) -> Vec<HttpRoute> {
        discover_http_routes(&self.repo.flow_defs())
    }

    /// HTTP 入口用：取静态资源（SPA 回退/越界判定在端口实现里）。
    pub fn static_asset(&self, rel: &str) -> StaticLookup {
        self.assets.resolve(rel)
    }

    /// HTTP 入口用：向节点投消息并回传 msg_id，供按 msg_id 认领 http response 回包。
    pub async fn emit_traced(&self, flow_id: &str, node_id: &str, payload: Value) -> Result<String, String> {
        let engines = self.engines.read().await;
        let engine = engines.get(flow_id).ok_or_else(|| format!("流程 {flow_id} 未运行"))?;
        engine.emit_with_msg_id(node_id, payload).await.map_err(|e| e.to_string())
    }

    /// HTTP 入口用：读路由日志（含 msg_id / to / payload），用于认领回包。
    pub async fn route_since(&self, flow_id: &str, cursor: usize) -> Result<(usize, Vec<flow_engine::RoutedMessage>), String> {
        let engines = self.engines.read().await;
        let engine = engines.get(flow_id).ok_or_else(|| format!("流程 {flow_id} 未运行"))?;
        Ok(engine.debug_since(cursor).await)
    }

    /// SSE 用：某流程所有节点状态快照（含 UI 节点的 latest 画面补丁）。
    pub async fn ui_snapshot(&self, flow_id: &str) -> Result<Vec<flow_engine::NodeStatus>, String> {
        let engines = self.engines.read().await;
        let engine = engines.get(flow_id).ok_or_else(|| format!("流程 {flow_id} 未运行"))?;
        Ok(engine.node_status_snapshot().await)
    }
}
