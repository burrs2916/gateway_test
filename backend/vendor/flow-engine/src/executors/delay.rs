//! delay 延时/限流执行器（P1，2026-12-03）。
//!
//! 功能语义对齐 Node-RED `89-delay.js` 的工业子集：
//! - `delay` 模式：固定延时后转发（`Delayed` 变体——引擎 sleep 后下发，消息整形
//!   不阻塞上游；封顶 60s 防呆）
//! - `rate` 模式：令牌桶限流——每 `rate` 条 / 每 `rateUnits` 秒放行一条；
//!   间隔内的消息按 Node-RED rate+drop 语义丢弃（不静默，黄点可见）
//!   按 topic 分桶独立限流（sepTopics，多源共用一个 delay 节点互不干扰）
//!
//! delay 模式对齐 Node-RED「Fixed Delay」；random/trigger 随 P2 按需补。

use std::sync::Mutex;
use std::collections::HashMap;
use std::time::Instant;

use async_trait::async_trait;
use serde_json::Value;

use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct DelayExec {
    /// node_id → (topic → 上次放行时刻)（rate 模式令牌桶状态）。
    last_sent: Mutex<HashMap<String, HashMap<String, Instant>>>,
}

impl DelayExec {
    pub fn new() -> Self {
        Self {
            last_sent: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for DelayExec {
    fn default() -> Self {
        Self::new()
    }
}

fn get_topic(payload: &Value) -> String {
    payload
        .get("topic")
        .and_then(|v| v.as_str())
        .unwrap_or("_no_topic")
        .to_string()
}

#[async_trait]
impl NodeExecutor for DelayExec {
    fn handles(&self) -> &'static str {
        "idaq-delay"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let mode = node
            .config
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("delay");

        if mode == "rate" {
            let rate = node.config.get("rate").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let units = node
                .config
                .get("rateUnits")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0)
                .max(0.001);
            let interval_ms = (1000.0 / rate.max(0.001) * units) as u64;
            let sep_topics = node
                .config
                .get("sepTopics")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let topic = get_topic(&payload);
            let bucket = if sep_topics { topic } else { "_no_topic".to_string() };

            let mut last = self.last_sent.lock().unwrap();
            let node_state = last.entry(node.id.clone()).or_default();
            let elapsed = node_state
                .get(&bucket)
                .map(|t: &Instant| t.elapsed().as_millis() as u64)
                .unwrap_or(u64::MAX);
            if elapsed >= interval_ms {
                node_state.insert(bucket, Instant::now());
                tracing::debug!(node = %node.id, interval_ms, "flow rate pass");
                Ok(TransformOut::Value(payload))
            } else {
                // Node-RED rate+drop：间隔内丢弃（不静默）
                Ok(TransformOut::Drop(format!(
                    "rate 限流：间隔 {interval_ms}ms 内第 {}ms，丢弃（{bucket}）",
                    if elapsed == u64::MAX { 0 } else { elapsed }
                )))
            }
        } else {
            // delay 模式：固定延时转发
            let timeout_ms = node
                .config
                .get("timeout")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                .min(60_000);
            Ok(TransformOut::Delayed {
                payload: vec![vec![payload]],
                delay_ms: timeout_ms,
            })
        }
    }
}

/// 注册表单例（rate 令牌桶状态跨消息共享）。
pub fn delay_shared() -> std::sync::Arc<DelayExec> {
    std::sync::Arc::new(DelayExec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "dl".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    #[test]
    fn delay_mode_returns_delayed_output() {
        let mut cfg = serde_json::Map::new();
        cfg.insert("mode".into(), json!("delay"));
        cfg.insert("timeout".into(), json!(500));
        let exec = DelayExec::new();
        let out = exec.transform(&node(cfg), json!(1)).unwrap();
        match out {
            TransformOut::Delayed { payload, delay_ms } => {
                assert_eq!(delay_ms, 500);
                assert_eq!(payload, vec![vec![json!(1)]]);
            }
            other => panic!("期望 Delayed，实际 {other:?}"),
        }
    }

    #[test]
    fn delay_capped_at_60s() {
        let mut cfg = serde_json::Map::new();
        cfg.insert("mode".into(), json!("delay"));
        cfg.insert("timeout".into(), json!(999_999));
        let exec = DelayExec::new();
        match exec.transform(&node(cfg), json!(1)).unwrap() {
            TransformOut::Delayed { delay_ms, .. } => assert_eq!(delay_ms, 60_000, "封顶 60s 防呆"),
            other => panic!("期望 Delayed，实际 {other:?}"),
        }
    }

    #[test]
    fn rate_mode_token_bucket() {
        let mut cfg = serde_json::Map::new();
        cfg.insert("mode".into(), json!("rate"));
        cfg.insert("rate".into(), json!(2)); // 每秒 2 条 → 间隔 500ms
        cfg.insert("rateUnits".into(), json!(1));
        let exec = DelayExec::new();
        // 首条放行
        assert!(matches!(exec.transform(&node(cfg.clone()), json!(1)).unwrap(), TransformOut::Value(_)));
        // 立即第二条 → 限流丢弃
        assert!(matches!(exec.transform(&node(cfg), json!(2)).unwrap(), TransformOut::Drop(_)));
    }

    #[test]
    fn rate_topics_isolated() {
        let mut cfg = serde_json::Map::new();
        cfg.insert("mode".into(), json!("rate"));
        cfg.insert("rate".into(), json!(2));
        cfg.insert("rateUnits".into(), json!(1));
        let exec = DelayExec::new();
        let m1 = json!({"topic": "A", "payload": 1});
        let m2 = json!({"topic": "B", "payload": 1});
        assert!(matches!(exec.transform(&node(cfg.clone()), m1).unwrap(), TransformOut::Value(_)));
        assert!(matches!(exec.transform(&node(cfg), m2).unwrap(), TransformOut::Value(_)), "topic 分桶独立限流");
    }
}
