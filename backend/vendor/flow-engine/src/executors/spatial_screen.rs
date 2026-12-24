//! 空间大屏汇（`idaq-spatial-screen`，能力编号 50，显示族）。
//!
//! 入 1 出 0：一条消息进来 → 归一成**大屏静态页能认领的画面补丁** → 不产生路由消息。
//! 与 62 `idaq-ui-table` / 63 `idaq-ui-web` 同构，画面从引擎状态快照的 `NodeStatus.latest`
//! 读产出，SSE `/flows/:id/ui/stream` 把补丁推给大屏页。
//!
//! 节点配置真源是 `gateway/screens/<screenId>.json`（profile），但本执行器**不读 profile**——
//! 它只做一件小事：把上游消息包成带 `ui.kind:"screen"` / `screenId` / `topicPrefix` 的补丁，
//! 连带 payload 原文。组件值到哪、怎么取值，由大屏页按 profile.bindings 的 path/target 认领
//! （前端 `bindingResolver` 同口径），执行器与画面解耦。
//!
//! 输出消息（写进 NodeStatus.latest）：
//!
//! ```text
//! {
//!   ui: { kind: "screen" },
//!   screenId,       // 节点绑定的大屏 id（SPS@<数字>）；空则 ""
//!   topicPrefix,    // 数据主题前缀（透传配置，供大屏页过滤）
//!   mode,           // design/preview/live
//!   payload,        // <进入消息原文>
//!   ts,             // 产生时刻 unix ms
//! }
//! ```
//!
//! 出 0 端口意味着「零下游」是正常拓扑，引擎不对汇节点告警；状态文案回报 screenId，
//! 现场看画布就知道大屏节点绑到了哪块屏。

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn cfg_str(node: &RuntimeNode, key: &str, default: &str) -> String {
    node.config
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

/// 纯函数：把进入消息归一成大屏画面补丁（可单测，零 IO）。
pub fn build_screen_patch(node: &RuntimeNode, payload: &Value) -> Value {
    let screen_id = cfg_str(node, "screenId", "");
    let topic_prefix = cfg_str(node, "topicPrefix", "");
    let mode = cfg_str(node, "mode", "live");
    json!({
        "ui": { "kind": "screen" },
        "screenId": screen_id,
        "topicPrefix": topic_prefix,
        "mode": mode,
        "payload": payload,
        "ts": now_ms(),
    })
}

pub struct SpatialScreenExec;

#[async_trait]
impl NodeExecutor for SpatialScreenExec {
    fn handles(&self) -> &'static str {
        "idaq-spatial-screen"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Display
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let patch = build_screen_patch(node, &payload);
        tracing::info!(node = %node.id, screen_id = %patch["screenId"], "spatial screen sink");
        // 出 0 端口：引擎把 Value 写进 NodeStatus.latest，不路由下游。
        Ok(TransformOut::Value(patch))
    }

    fn success_status(&self, node: &RuntimeNode, _out: &TransformOut) -> Option<String> {
        let screen_id = cfg_str(node, "screenId", "");
        Some(if screen_id.is_empty() {
            "大屏(未绑定)".to_string()
        } else {
            format!("大屏 {screen_id}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn node(config: Value) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        RuntimeNode {
            id: "scr1".into(),
            kind: NodeKind::Display,
            wires: Vec::new(),
            config,
            deps: HashMap::new(),
        }
    }

    #[test]
    fn patch_carries_screen_id_topic_and_payload() {
        let n = node(json!({"screenId": "SPS@123", "topicPrefix": "idaq/screen/1", "mode": "live"}));
        let out = build_screen_patch(&n, &json!({"temp": 42.5}));
        assert_eq!(out["ui"]["kind"], "screen");
        assert_eq!(out["screenId"], "SPS@123");
        assert_eq!(out["topicPrefix"], "idaq/screen/1");
        assert_eq!(out["mode"], "live");
        assert_eq!(out["payload"]["temp"], 42.5);
        assert!(out["ts"].as_u64().unwrap() > 0);
    }

    #[test]
    fn patch_defaults_when_config_missing() {
        let n = node(json!({}));
        let out = build_screen_patch(&n, &json!({"v": 1}));
        assert_eq!(out["screenId"], "");
        assert_eq!(out["mode"], "live");
        assert_eq!(out["payload"]["v"], 1);
    }

    #[tokio::test]
    async fn executor_handles_spatial_screen_and_emits_patch() {
        let exec = SpatialScreenExec;
        assert_eq!(exec.handles(), "idaq-spatial-screen");
        assert_eq!(exec.kind(), NodeKind::Display);
        let n = node(json!({"screenId": "SPS@9"}));
        let out = exec.transform(&n, json!({"x": 7})).unwrap();
        let TransformOut::Value(v) = out else { panic!("应产出 Value 补丁") };
        assert_eq!(v["ui"]["kind"], "screen");
        assert_eq!(v["screenId"], "SPS@9");
        assert_eq!(v["payload"]["x"], 7);
    }
}
