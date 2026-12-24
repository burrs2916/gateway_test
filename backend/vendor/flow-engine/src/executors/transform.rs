//! 解析族真变换执行器：scale（系数×原值+偏移）、deadband（量程/死区过滤）。
//!
//! 契约来源：`src/flowtypes/capabilityCatalog.ts`（factor/offset/precision、
//! min/max/deadband/dropInvalid——字段名与默认值逐字对齐，别在这里发明第二套）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

/// 从消息里提取待变换数值：数字 payload 直取；对象取 `value` 字段；其余 None。
fn extract_value(payload: &Value) -> Option<f64> {
    match payload {
        Value::Number(n) => n.as_f64(),
        Value::Object(map) => map.get("value").and_then(Value::as_f64),
        _ => None,
    }
}

/// 把变换结果写回消息：数字 payload 保持数字形态；对象替换 `value` 字段。
fn write_value(payload: Value, v: f64) -> Value {
    let rounded = json!(v);
    match payload {
        Value::Number(_) => rounded,
        Value::Object(mut map) => {
            map.insert("value".into(), rounded);
            Value::Object(map)
        }
        other => other,
    }
}

fn num_field(node: &RuntimeNode, key: &str, default: f64) -> f64 {
    node.config
        .get(key)
        .and_then(Value::as_f64)
        .unwrap_or(default)
}

/// 缩放系数：out = 原值 × factor + offset，按 precision 舍入。
pub struct ScaleExec;

#[async_trait]
impl NodeExecutor for ScaleExec {
    fn handles(&self) -> &'static str {
        "idaq-scale"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }
    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let Some(raw) = extract_value(&payload) else {
            // 非数值消息不换算也不吞：如实透传，由下游决定怎么处理。
            tracing::warn!(node = %node.id, "scale got non-numeric payload; passing through");
            return Ok(TransformOut::Value(payload));
        };
        let factor = num_field(node, "factor", 1.0);
        let offset = num_field(node, "offset", 0.0);
        let precision = num_field(node, "precision", 2.0).clamp(0.0, 8.0);
        let pow = 10f64.powf(precision);
        let out = (raw * factor + offset) * pow;
        let out = out.round() / pow;
        Ok(TransformOut::Value(write_value(payload, out)))
    }
}

/// 坏值/死区过滤（边缘自治）：跨消息状态（每个节点的上次通过值）。
/// - 超量程且 dropInvalid ⇒ Drop；dropInvalid=false ⇒ 透传（由下游处理）；
/// - |v − last| ≤ deadband ⇒ Drop（微小抖动不上报）；
/// - 通过 ⇒ 更新 last 并下发。
pub struct DeadbandExec {
    last: Mutex<HashMap<String, f64>>,
}

impl DeadbandExec {
    pub fn new() -> Self {
        Self {
            last: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for DeadbandExec {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NodeExecutor for DeadbandExec {
    fn handles(&self) -> &'static str {
        "idaq-deadband"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }
    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let Some(v) = extract_value(&payload) else {
            tracing::warn!(node = %node.id, "deadband got non-numeric payload; passing through");
            return Ok(TransformOut::Value(payload));
        };
        let min = num_field(node, "min", 0.0);
        let max = num_field(node, "max", 100.0);
        let deadband = num_field(node, "deadband", 0.0);
        let drop_invalid = node
            .config
            .get("dropInvalid")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        if v < min || v > max {
            return if drop_invalid {
                Ok(TransformOut::Drop(format!("超量程 {v} ∉ [{min}, {max}]")))
            } else {
                Ok(TransformOut::Value(payload))
            };
        }

        let mut last = self.last.lock().expect("deadband state poisoned");
        if let Some(prev) = last.get(&node.id) {
            if (v - prev).abs() <= deadband {
                return Ok(TransformOut::Drop(format!(
                    "死区抖动 |{v} − {prev}| ≤ {deadband}"
                )));
            }
        }
        last.insert(node.id.clone(), v);
        drop(last);
        Ok(TransformOut::Value(write_value(payload, v)))
    }
}

/// 共享单例：registry 需要跨消息状态的执行器在这里构造一次。
pub fn deadband_shared() -> Arc<DeadbandExec> {
    Arc::new(DeadbandExec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn node(cfg: Value) -> RuntimeNode {
        RuntimeNode {
            id: "s1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config: cfg.as_object().cloned().unwrap_or_default(),
            deps: HashMap::new(),
        }
    }

    #[test]
    fn scale_applies_factor_offset_precision() {
        let exec = ScaleExec;
        let cfg = node(json!({"type":"idaq-scale","factor":10,"offset":1,"precision":1}));
        let out = exec.transform(&cfg, json!(4)).unwrap();
        assert_eq!(out, TransformOut::Value(json!(41.0)));
        // 对象形态：替换 value 字段
        let out = exec
            .transform(&cfg, json!({"value": 4.25, "unit": "℃"}))
            .unwrap();
        let v = out.expect_value();
        assert_eq!(v["value"], json!(43.5));
        assert_eq!(v["unit"], json!("℃"));
        // 非数值透传
        let out = exec.transform(&cfg, json!("hello")).unwrap();
        assert_eq!(out, TransformOut::Value(json!("hello")));
    }

    #[test]
    fn deadband_drops_out_of_range_and_jitter() {
        let exec = DeadbandExec::new();
        let cfg =
            node(json!({"type":"idaq-deadband","min":0,"max":100,"deadband":1,"dropInvalid":true}));
        // 超量程 → Drop
        let out = exec.transform(&cfg, json!(150)).unwrap();
        assert!(matches!(out, TransformOut::Drop(_)));
        // 通过 → 下发并记录 last
        let out = exec.transform(&cfg, json!(50)).unwrap();
        assert_eq!(out.expect_value().as_f64(), Some(50.0));
        // 死区抖动 → Drop
        let out = exec.transform(&cfg, json!(50.5)).unwrap();
        assert!(matches!(out, TransformOut::Drop(_)));
        // 跳变 → 下发
        let out = exec.transform(&cfg, json!(60)).unwrap();
        assert_eq!(out.expect_value().as_f64(), Some(60.0));
    }

    #[test]
    fn deadband_keep_invalid_passes_through_when_drop_invalid_off() {
        let exec = DeadbandExec::new();
        let cfg = node(
            json!({"type":"idaq-deadband","min":0,"max":100,"deadband":0,"dropInvalid":false}),
        );
        let out = exec.transform(&cfg, json!(150)).unwrap();
        assert_eq!(out.expect_value().as_f64(), Some(150.0));
    }

    #[test]
    fn extract_and_write_roundtrip_object_and_number() {
        assert_eq!(extract_value(&json!(3)), Some(3.0));
        assert_eq!(extract_value(&json!({"value": 3.5})), Some(3.5));
        assert_eq!(extract_value(&json!({"other": 1})), None);
        let mut m = Map::new();
        m.insert("value".into(), json!(1));
        write_value(Value::Object(m), 9.0);
    }
}

impl TransformOut {
    /// 测试辅助：取出 Value 形态（Drop/Multi/Delayed 会 panic，别在生产代码用）。
    pub fn expect_value(self) -> Value {
        match self {
            TransformOut::Value(v) => v,
            TransformOut::Drop(r) => panic!("expected value, got drop: {r}"),
            TransformOut::Multi(_) => panic!("expected value, got multi-port output"),
            TransformOut::Delayed { .. } => panic!("expected value, got delayed output"),
            TransformOut::Debug { .. } => panic!("expected value, got debug output"),
        }
    }
}
