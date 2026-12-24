//! rbe 报告异常即报执行器（P0-6，2026-12-03）。
//!
//! 功能语义 1:1 对齐 Node-RED `rbe.js`（Report by Exception）：
//! - `rbe`        值变化才发（对象深比较）
//! - `rbei`       同 rbe，但首个值不发（previous 未建立前静默）
//! - `deadband`   |Δ| > gap 才发（超阈值上报）
//! - `deadbandEq` |Δ| ≥ gap 才发
//! - `narrowband` |Δ| < gap 发（正常恢复上报）+ |Δ| = gap 也发；首值按 start 建立基线
//! - `narrowbandEq` 同 narrowband，首值直接建立基线并比较 ≥/≤
//!
//! gap 支持 `"5"`（绝对）与 `"5%"`（相对前值百分比）。
//! `sepTopics`：按 topic（payload["topic"] 键，msg 契约约定）分桶独立比较——
//! 多传感器共用一个 rbe 节点时互不干扰（工业核心用法）。
//! `inout`：out=仅发送时更新基线（默认）；in=每次都更新基线。
//! `reset`：payload["reset"] 存在 → 清空该 topic（或全部）状态。
//!
//! 与 `idaq-deadband`（量程+死区过滤，丢弃语义）互补：rbe 是「变化触发」（通过才发）。

use std::sync::Mutex;
use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct RbeExec {
    /// node_id → (topic → 前值)。跨消息状态，注册表单例共享（deadband_shared 惯例）。
    previous: Mutex<HashMap<String, HashMap<String, Value>>>,
}

impl RbeExec {
    pub fn new() -> Self {
        Self {
            previous: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for RbeExec {
    fn default() -> Self {
        Self::new()
    }
}

/// 取 payload 上的属性值（点路径，兼容 "payload.a.b" 与 "a.b"）。
fn get_property<'a>(payload: &'a Value, property: &str) -> Option<&'a Value> {
    let path = property.strip_prefix("payload").unwrap_or(property);
    if path.is_empty() {
        return Some(payload);
    }
    let mut cur = payload;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 值等价：数值走 f64 比较（42 ≡ 42.0），其余 PartialEq（对象深比较）。
fn values_equal(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < f64::EPSILON,
        _ => a == b,
    }
}

/// gap 解析："5" → (5.0, false)；"5%" → (5.0, true)。
fn parse_gap(node: &RuntimeNode) -> (f64, bool) {
    let raw = node
        .config
        .get("gap")
        .and_then(|v| v.as_str())
        .unwrap_or("0")
        .trim()
        .to_string();
    if let Some(pct) = raw.strip_suffix('%') {
        (pct.trim().parse::<f64>().unwrap_or(0.0), true)
    } else {
        (raw.parse::<f64>().unwrap_or(0.0), false)
    }
}

fn extract_number(v: &Value) -> Option<f64> {
    v.as_f64()
}

#[async_trait]
impl NodeExecutor for RbeExec {
    fn handles(&self) -> &'static str {
        "idaq-rbe"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let func = node
            .config
            .get("func")
            .and_then(|v| v.as_str())
            .unwrap_or("rbe")
            .to_string();
        let property = node
            .config
            .get("property")
            .and_then(|v| v.as_str())
            .unwrap_or("payload");
        let sep_topics = node
            .config
            .get("sepTopics")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let inout_in = node
            .config
            .get("inout")
            .and_then(|v| v.as_str())
            .map(|s| s == "in")
            .unwrap_or(false);
        let (gap_base, gap_pct) = parse_gap(node);
        let start = node
            .config
            .get("start")
            .and_then(|v| v.as_f64());

        let topic = payload
            .get("topic")
            .and_then(|v| v.as_str())
            .unwrap_or("_no_topic")
            .to_string();
        let bucket = if sep_topics { topic.clone() } else { "_no_topic".to_string() };

        // reset 语义：清该 topic（或全部）状态，消息本身不转发（对齐 Node-RED）。
        if payload.get("reset").is_some() {
            let mut prev = self.previous.lock().unwrap();
            let node_state = prev.entry(node.id.clone()).or_default();
            if sep_topics {
                node_state.remove(&bucket);
            } else {
                node_state.clear();
            }
            return Ok(TransformOut::Drop("rbe reset".into()));
        }

        let Some(value) = get_property(&payload, property).cloned() else {
            return Ok(TransformOut::Drop("rbe: 属性缺失".into()));
        };

        let mut prev = self.previous.lock().unwrap();
        let node_state = prev.entry(node.id.clone()).or_default();

        if func == "rbe" || func == "rbei" {
            let has_prev = node_state.contains_key(&bucket);
            let changed = match node_state.get(&bucket) {
                Some(old) => !values_equal(old, &value),
                None => true,
            };
            let do_send = changed && (func != "rbei" || has_prev);
            node_state.insert(bucket.clone(), value);
            if do_send {
                return Ok(TransformOut::Value(payload));
            }
            return Ok(TransformOut::Drop(format!(
                "rbe: {func} 值未变化（{bucket}）"
            )));
        }

        // deadband / deadbandEq / narrowband / narrowbandEq：数值域
        let Some(n) = extract_number(&value) else {
            return Ok(TransformOut::Drop("rbe: 非数值读数".into()));
        };
        let narrowband = func.starts_with("narrowband");
        let eq_mode = func.ends_with("Eq");

        let mut old = node_state.get(&bucket).and_then(|v| v.as_f64());
        if old.is_none() && narrowband {
            // narrowband 首值建立基线（start 或当前值，对齐 Node-RED）
            node_state.insert(bucket.clone(), Value::from(start.unwrap_or(n)));
            old = node_state.get(&bucket).and_then(|v| v.as_f64());
        }
        let Some(baseline) = old else {
            // deadband 族首值：建立基线并放行（对齐 Node-RED previous[t] = n - gap - 1 放行路径）
            node_state.insert(bucket.clone(), Value::from(n));
            return Ok(TransformOut::Value(payload));
        };

        let gap = if gap_pct {
            (baseline.abs() * gap_base / 100.0).abs()
        } else {
            gap_base
        };
        let delta = (n - baseline).abs();
        let delta_eq = (delta - gap).abs() < f64::EPSILON;

        let send = if delta_eq {
            eq_mode || narrowband // deadbandEq/narrowband 在 |Δ|==gap 时发
        } else if delta > gap {
            func == "deadband" || eq_mode // deadband 族超阈发
        } else {
            narrowband // 恢复（<gap）时 narrowband 族发
        };

        // inout：out=仅发送时更新基线；in=总是更新（对齐 Node-RED）
        if send || inout_in {
            node_state.insert(bucket.clone(), Value::from(n));
        }

        if send {
            Ok(TransformOut::Value(payload))
        } else {
            Ok(TransformOut::Drop(format!(
                "rbe: {func} |Δ|={delta} gap={gap}（{bucket}）"
            )))
        }
    }
}

/// 注册表单例入口（rbe 状态跨消息共享，所有同类型节点共用一份执行器实例）。
pub fn rbe_shared() -> Arc<RbeExec> {
    Arc::new(RbeExec::new())
}

use std::sync::Arc;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "rbe1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    fn rbe_node(func: &str, gap: &str) -> RuntimeNode {
        let mut cfg = serde_json::Map::new();
        cfg.insert("func".into(), json!(func));
        cfg.insert("gap".into(), json!(gap));
        node(cfg)
    }

    #[test]
    fn rbe_sends_only_on_change() {
        let exec = RbeExec::new();
        let n = rbe_node("rbe", "0");
        // 首值发
        assert!(matches!(exec.transform(&n, json!(25)).unwrap(), TransformOut::Value(_)));
        // 同值不发
        assert!(matches!(exec.transform(&n, json!(25)).unwrap(), TransformOut::Drop(_)));
        // 变化发
        assert!(matches!(exec.transform(&n, json!(26)).unwrap(), TransformOut::Value(_)));
        // 回到旧值也算变化（previous=26 → 25 变化）
        assert!(matches!(exec.transform(&n, json!(25)).unwrap(), TransformOut::Value(_)));
    }

    #[test]
    fn rbei_swallows_first_value() {
        let exec = RbeExec::new();
        let n = rbe_node("rbei", "0");
        assert!(matches!(exec.transform(&n, json!(1)).unwrap(), TransformOut::Drop(_)));
        assert!(matches!(exec.transform(&n, json!(2)).unwrap(), TransformOut::Value(_)));
    }

    #[test]
    fn deadband_gap_threshold() {
        let exec = RbeExec::new();
        let n = rbe_node("deadband", "2");
        // 首值建立基线并放行
        assert!(matches!(exec.transform(&n, json!(10)).unwrap(), TransformOut::Value(_)));
        // Δ=1 < 2 → 不发
        assert!(matches!(exec.transform(&n, json!(11)).unwrap(), TransformOut::Drop(_)));
        // Δ=3 > 2 → 发，基线=13
        assert!(matches!(exec.transform(&n, json!(13)).unwrap(), TransformOut::Value(_)));
        // Δ=0 → 不发
        assert!(matches!(exec.transform(&n, json!(13)).unwrap(), TransformOut::Drop(_)));
    }

    #[test]
    fn percent_gap_relative_to_baseline() {
        let exec = RbeExec::new();
        let n = rbe_node("deadband", "10%");
        assert!(matches!(exec.transform(&n, json!(100)).unwrap(), TransformOut::Value(_)));
        // 10% of 100 = 10：Δ=5 → 不发
        assert!(matches!(exec.transform(&n, json!(105)).unwrap(), TransformOut::Drop(_)));
        // Δ=15 > 10 → 发
        assert!(matches!(exec.transform(&n, json!(115)).unwrap(), TransformOut::Value(_)));
    }

    #[test]
    fn narrowband_sends_recovery_values() {
        let exec = RbeExec::new();
        let n = rbe_node("narrowband", "2");
        // 首值建立基线 10（不发送——Node-RED narrowband 首值只建基线）
        // Δ=0 <2 → 发（窄带内=正常恢复）
        assert!(matches!(exec.transform(&n, json!(10)).unwrap(), TransformOut::Value(_)));
        // Δ=5 >2 → 不发（窄带外）
        assert!(matches!(exec.transform(&n, json!(15)).unwrap(), TransformOut::Drop(_)));
        // 回到 11：Δ=1 <2（基线仍是 10，out 模式未更新）→ 窄带内恢复 → 发
        assert!(matches!(exec.transform(&n, json!(11)).unwrap(), TransformOut::Value(_)));
        // 基线更新为 11 后，Δ=6 >2 → 窄带外不发
        assert!(matches!(exec.transform(&n, json!(17)).unwrap(), TransformOut::Drop(_)));
    }

    #[test]
    fn topics_are_isolated() {
        let exec = RbeExec::new();
        let n = rbe_node("rbe", "0");
        let m1 = json!({"topic": "sensorA", "payload": 1});
        let m2 = json!({"topic": "sensorB", "payload": 1});
        let m3 = json!({"topic": "sensorA", "payload": 1});
        assert!(matches!(exec.transform(&n, m1).unwrap(), TransformOut::Value(_)));
        // sensorB 首值：独立桶 → 发
        assert!(matches!(exec.transform(&n, m2).unwrap(), TransformOut::Value(_)));
        // sensorA 同值（独立桶互不干扰）→ 不发
        assert!(matches!(exec.transform(&n, m3).unwrap(), TransformOut::Drop(_)));
    }

    #[test]
    fn reset_clears_topic_state() {
        let exec = RbeExec::new();
        let n = rbe_node("rbei", "0");
        assert!(matches!(exec.transform(&n, json!(1)).unwrap(), TransformOut::Drop(_)));
        // reset 清状态
        let _ = exec.transform(&n, json!({"reset": true, "payload": 0})).unwrap();
        // 清后首值：rbei 又不发（previous 未建立）
        assert!(matches!(exec.transform(&n, json!(1)).unwrap(), TransformOut::Drop(_)));
        // 变化 → 发
        assert!(matches!(exec.transform(&n, json!(2)).unwrap(), TransformOut::Value(_)));
    }
}
