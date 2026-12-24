//! range 量程映射执行器（P0-5，2026-12-03）。
//!
//! 功能语义 1:1 对齐 Node-RED `16-range.js`：
//! - 线性映射 minin~maxin → minout~maxout（入端 minin>maxin 自动对调，出端同步对调）
//! - `action`：clamp（越界夹到量程）/ drop（越界丢弃 → TransformOut::Drop 不静默）/
//!   roll（环形滚动）/ limit（默认不处理越界，Node-RED 默认行为）
//! - `round`（取整）
//! - 数值提取：number 直用 / boolean 按 1/0 / 数字字符串可解析；其余（null/空串/对象）
//!   按 Node-RED「非读数」语义 → Drop 不静默
//! - `property` 点路径：写回原位（payload 裸值或 payload.a.b）
//!
//! 与 scale（系数×原值+偏移）互补：range 是双端量程映射（传感器原始值 → 工程量）。

use serde_json::Value;

use crate::graph::RuntimeNode;
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct RangeExec;

/// 数值提取（对齐 Node-RED：bool=1/0、数字字符串可解析，其余 NaN 不缩放）。
fn extract_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                t.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

struct RangeConfig {
    action: String,
    round: bool,
    minin: f64,
    maxin: f64,
    minout: f64,
    maxout: f64,
}

impl RangeConfig {
    fn from_node(node: &RuntimeNode) -> Self {
        let f = |k: &str, d: f64| -> f64 {
            node.config.get(k).and_then(|v| v.as_f64()).unwrap_or(d)
        };
        let (mut minin, mut maxin) = (f("minin", 0.0), f("maxin", 100.0));
        let (mut minout, mut maxout) = (f("minout", 0.0), f("maxout", 100.0));
        // 入端对调时出端同步对调（对齐 Node-RED）
        if minin > maxin {
            std::mem::swap(&mut minin, &mut maxin);
            std::mem::swap(&mut minout, &mut maxout);
        }
        Self {
            action: node
                .config
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("limit")
                .to_string(),
            round: node.config.get("round").and_then(|v| v.as_bool()).unwrap_or(false),
            minin,
            maxin,
            minout,
            maxout,
        }
    }
}

fn write_back(payload: &mut Value, path: &[&str], value: Value) {
    if path.is_empty() {
        *payload = value;
        return;
    }
    let mut cur = payload;
    for seg in &path[..path.len() - 1] {
        // 中间缺对象自动补（change 的 set_at 同款惯例）
        if cur.is_null() {
            *cur = Value::Object(serde_json::Map::new());
        }
        if !cur.is_object() {
            return;
        }
        let obj = cur.as_object_mut().unwrap();
        cur = obj.entry((*seg).to_string()).or_insert(Value::Object(serde_json::Map::new()));
    }
    if cur.is_null() {
        *cur = Value::Object(serde_json::Map::new());
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.insert(path[path.len() - 1].to_string(), value);
    }
}

impl NodeExecutor for RangeExec {
    fn handles(&self) -> &'static str {
        "idaq-range"
    }

    fn kind(&self) -> crate::graph::NodeKind {
        crate::graph::NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, mut payload: Value) -> FlowResult<TransformOut> {
        let cfg = RangeConfig::from_node(node);
        let property = node
            .config
            .get("property")
            .and_then(|v| v.as_str())
            .unwrap_or("payload");
        let path: Vec<&str> = property
            .strip_prefix("payload")
            .unwrap_or(property)
            .split('.')
            .filter(|s| !s.is_empty())
            .collect();

        let pointer = if path.is_empty() {
            None
        } else {
            Some(format!("/{}", path.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("/")))
        };
        let current = match (&pointer, path.is_empty()) {
            (Some(p), _) => payload
                .pointer(p)
                .cloned()
                .ok_or_else(|| crate::error::FlowError::Config("range: 属性路径不存在".into()))?,
            (None, _) => payload.clone(),
        };

        let Some(mut n) = extract_number(&current) else {
            return Ok(TransformOut::Drop(format!(
                "range: 非数值读数（{current}），不缩放"
            )));
        };

        if cfg.action == "drop" {
            if n < cfg.minin || n > cfg.maxin {
                return Ok(TransformOut::Drop(format!(
                    "range: 值 {n} 超出量程 [{}, {}]",
                    cfg.minin, cfg.maxin
                )));
            }
        } else if cfg.action == "clamp" {
            n = n.clamp(cfg.minin, cfg.maxin);
        } else if cfg.action == "roll" {
            let divisor = cfg.maxin - cfg.minin;
            if divisor != 0.0 {
                n = ((n - cfg.minin) % divisor + divisor) % divisor + cfg.minin;
            }
        }

        let mut out = if cfg.maxin == cfg.minin {
            cfg.minout
        } else {
            (n - cfg.minin) / (cfg.maxin - cfg.minin) * (cfg.maxout - cfg.minout) + cfg.minout
        };
        if cfg.round {
            out = out.round();
        }
        let mapped = if cfg.round {
            serde_json::json!(out as i64)
        } else {
            serde_json::json!(out)
        };

        write_back(&mut payload, &path, mapped);
        tracing::debug!(node = %node.id, raw = n, mapped = out, "flow range mapped");
        Ok(TransformOut::Value(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "rg".into(),
            kind: crate::graph::NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    fn range_node(extra: serde_json::Map<String, Value>) -> RuntimeNode {
        let mut cfg = serde_json::Map::new();
        cfg.insert("minin".into(), json!(0));
        cfg.insert("maxin".into(), json!(100));
        cfg.insert("minout".into(), json!(0));
        cfg.insert("maxout".into(), json!(1));
        for (k, v) in extra {
            cfg.insert(k, v);
        }
        node(cfg)
    }

    #[test]
    fn linear_mapping() {
        let exec = RangeExec;
        let out = exec.transform(&range_node(serde_json::Map::new()), json!(50)).unwrap().expect_value();
        assert_eq!(out, json!(0.5));
    }

    #[test]
    fn clamp_and_drop() {
        let exec = RangeExec;
        // clamp：-10 → 0 → 映射 0
        let mut extra = serde_json::Map::new();
        extra.insert("action".into(), json!("clamp"));
        let out = exec.transform(&range_node(extra), json!(-10)).unwrap().expect_value();
        assert_eq!(out, json!(0.0));

        // drop：150 超量程 → Drop 不静默
        let mut extra = serde_json::Map::new();
        extra.insert("action".into(), json!("drop"));
        let out = exec.transform(&range_node(extra), json!(150)).unwrap();
        assert!(matches!(out, TransformOut::Drop(_)));
    }

    #[test]
    fn round_output() {
        let exec = RangeExec;
        let mut extra = serde_json::Map::new();
        extra.insert("round".into(), json!(true));
        extra.insert("maxout".into(), json!(100));
        // 33 → 0.33 → 33
        let out = exec.transform(&range_node(extra), json!(33)).unwrap().expect_value();
        assert_eq!(out, json!(33));
    }

    #[test]
    fn numeric_string_and_boolean_inputs() {
        let exec = RangeExec;
        // "25" 数字字符串
        let out = exec.transform(&range_node(serde_json::Map::new()), json!("25")).unwrap().expect_value();
        assert_eq!(out, json!(0.25));
        // 非数值 → Drop
        let out = exec.transform(&range_node(serde_json::Map::new()), json!(null)).unwrap();
        assert!(matches!(out, TransformOut::Drop(_)));
    }

    #[test]
    fn write_back_to_nested_path() {
        let exec = RangeExec;
        let mut extra = serde_json::Map::new();
        extra.insert("property".into(), json!("payload.temp"));
        extra.insert("maxout".into(), json!(100));
        let out = exec
            .transform(&range_node(extra), json!({"temp": 25, "unit": "℃"}))
            .unwrap()
            .expect_value();
        assert_eq!(out["temp"], json!(25.0));
        assert_eq!(out["unit"], json!("℃"), "其余字段不动");
    }

    #[test]
    fn inverted_input_range_swaps() {
        // 入端 100~0（反转）→ 出端同步对调
        let exec = RangeExec;
        let mut cfg = serde_json::Map::new();
        cfg.insert("minin".into(), json!(100));
        cfg.insert("maxin".into(), json!(0));
        cfg.insert("minout".into(), json!(100));
        cfg.insert("maxout".into(), json!(0));
        // 75：对调后 minin=0,maxin=100,minout=0,maxout=100 → 75
        let out = exec.transform(&node(cfg), json!(75)).unwrap().expect_value();
        assert_eq!(out, json!(75.0));
    }
}
