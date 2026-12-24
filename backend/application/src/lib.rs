//! 用例编排：每个 tab 流程一个独立 FlowEngine（云端单独管理的最小单元）。
//! 各 flow id 隔离上下文与状态：一个流程的 deploy/probe 不影响其它流程。
//! 任意流程的 deploy / stop / probe 只动自己的引擎；其它流程不受影响。

use std::collections::HashMap;

use flow_engine::manifest::CapabilityManifest;
use flow_engine::{build_graph, parse_flow_config, FlowEngine, NodeStatus};
use tokio::sync::RwLock;

use domain::FlowSnapshot;
use infrastructure;

pub struct FlowRuntimeService {
    root: String,
    engines: RwLock<HashMap<String, FlowEngine>>,
    manifest: Option<CapabilityManifest>,
}

impl FlowRuntimeService {
    pub async fn start(root: &str) -> Self {
        let manifest = infrastructure::load_manifest(root);
        let defs = infrastructure::load_flow_defs(root);
        if let Some(m) = &manifest {
            for d in &defs {
                if let Some(ty) = d.get("type").and_then(Value::as_str) {
                    if !m.contains_type(ty) {
                        tracing::warn!(ty, "流程引用了能力清单未声明的类型（可能被当作 Unsupported）");
                    }
                }
            }
        }
        let service = Self { root: root.to_string(), engines: RwLock::new(HashMap::new()), manifest };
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
        let defs = infrastructure::load_flow_defs(&self.root);
        let parsed = parse_flow_config(&defs, None);
        if !parsed.flows.contains_key(id) {
            return Err(format!("流程 {id} 不在 flows.json 中"));
        }
        self.spawn(&parsed, id).await
    }

    fn snapshot(id: &str, engine: &FlowEngine) -> FlowSnapshot {
        let s: flow_engine::EngineStatus = engine.status();
        FlowSnapshot {
            id: id.to_string(),
            name: s.flow_id,
            node_count: s.node_count,
            edge_count: s.edge_count,
            running: s.running,
            generation: s.generation,
        }
    }

    pub async fn list(&self) -> Vec<FlowSnapshot> {
        let engines = self.engines.read().await;
        let mut out: Vec<_> = engines.iter().map(|(id, e)| Self::snapshot(id, e)).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub async fn status(&self, id: &str) -> Option<FlowSnapshot> {
        self.engines.read().await.get(id).map(|e| Self::snapshot(id, e))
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

    /// HTTP 入口用：工程根（frontend/dist 与 flows.json 都相对它）。
    pub fn root(&self) -> &str { &self.root }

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

use serde_json::{json, Value};
